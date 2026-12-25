use crate::{
    config::Config,
    error::{AppError, AppResult},
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiMessage {
    pub role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCallRequest>>,
}

impl AiMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: "system".to_string(),
            content: Some(content.into()),
            tool_call_id: None,
            tool_calls: None,
        }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".to_string(),
            content: Some(content.into()),
            tool_call_id: None,
            tool_calls: None,
        }
    }

    pub fn tool(tool_call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: "tool".to_string(),
            content: Some(content.into()),
            tool_call_id: Some(tool_call_id.into()),
            tool_calls: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDefinition {
    pub r#type: String,
    pub function: ToolFunctionDef,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolFunctionDef {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallRequest {
    pub id: String,
    pub r#type: String,
    pub function: ToolFunctionCall,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolFunctionCall {
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiCompletionRequest {
    pub messages: Vec<AiMessage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ToolDefinition>,
    pub max_tokens: i32,
    pub temperature: f32,
    pub primary_model: Option<String>,
    pub fallback_model: Option<String>,
    pub openai_compat_base_url: Option<String>,
    pub daily_token_limit: i64,
    pub daily_cost_limit_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiCompletionResponse {
    pub provider: String,
    pub model: String,
    pub content: Option<String>,
    pub tool_calls: Vec<ToolCallRequest>,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
    pub cost_usd: f64,
    pub cached: bool,
}

#[derive(Clone)]
pub struct AiRouter {
    http: reqwest::Client,
    config: Config,
}

impl AiRouter {
    pub fn new(config: Config) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .expect("reqwest client build");
        Self { http, config }
    }

    pub async fn complete(
        &self,
        pool: &PgPool,
        organization_id: &str,
        req: &AiCompletionRequest,
    ) -> AppResult<AiCompletionResponse> {
        // 1. Quota guard (daily tokens & cost)
        let (tokens_today, cost_today) = get_daily_usage(pool, organization_id).await?;
        let token_limit = req.daily_token_limit.min(self.config.ai_daily_token_limit);
        let cost_limit = req.daily_cost_limit_usd.min(self.config.ai_daily_cost_limit_usd);

        if token_limit > 0 && tokens_today >= token_limit {
            return Err(AppError::QuotaExceeded(format!(
                "limite diário de tokens atingido ({tokens_today}/{token_limit})"
            )));
        }
        if cost_limit > 0.0 && cost_today >= cost_limit {
            return Err(AppError::QuotaExceeded(format!(
                "limite diário de custo atingido (${cost_today:.4}/${cost_limit:.4})"
            )));
        }

        // 2. Cache check (only for deterministic no-tool or read prompts)
        let cache_key = if req.tools.is_empty() {
            Some(compute_cache_key(organization_id, req))
        } else {
            None
        };
        if let Some(ref key) = cache_key {
            if let Some(cached) = get_cached_response(pool, key).await? {
                record_usage(pool, organization_id, &cached.provider, &cached.model, 0, 0.0, true)
                    .await?;
                return Ok(cached);
            }
        }

        // 3. Try providers in order: Groq -> Cloudflare Workers AI -> OpenAI-compatible
        let mut last_err: Option<String> = None;

        if let Some(ref api_key) = self.config.groq_api_key {
            let model = req
                .primary_model
                .clone()
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| self.config.groq_model.clone());
            match self
                .call_openai_compat(
                    "groq",
                    "https://api.groq.com/openai/v1/chat/completions",
                    api_key,
                    &model,
                    req,
                )
                .await
            {
                Ok(resp) => {
                    record_usage(
                        pool,
                        organization_id,
                        &resp.provider,
                        &resp.model,
                        resp.total_tokens,
                        resp.cost_usd,
                        false,
                    )
                    .await?;
                    if let Some(ref key) = cache_key {
                        let _ = store_cached_response(
                            pool,
                            key,
                            &resp,
                            self.config.ai_cache_ttl_seconds,
                        )
                        .await;
                    }
                    return Ok(resp);
                }
                Err(e) => {
                    tracing::warn!(provider = "groq", error = %e, "falha no provedor primário, tentando fallback");
                    last_err = Some(e.to_string());
                }
            }
        }

        if let (Some(ref account_id), Some(ref api_token)) = (
            &self.config.cloudflare_account_id,
            &self.config.cloudflare_ai_api_token,
        ) {
            let model = req
                .fallback_model
                .clone()
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| self.config.cloudflare_ai_model.clone());
            let url = format!(
                "https://api.cloudflare.com/client/v4/accounts/{account_id}/ai/v1/chat/completions"
            );
            match self
                .call_openai_compat("cloudflare", &url, api_token, &model, req)
                .await
            {
                Ok(resp) => {
                    record_usage(
                        pool,
                        organization_id,
                        &resp.provider,
                        &resp.model,
                        resp.total_tokens,
                        resp.cost_usd,
                        false,
                    )
                    .await?;
                    if let Some(ref key) = cache_key {
                        let _ = store_cached_response(
                            pool,
                            key,
                            &resp,
                            self.config.ai_cache_ttl_seconds,
                        )
                        .await;
                    }
                    return Ok(resp);
                }
                Err(e) => {
                    tracing::warn!(provider = "cloudflare", error = %e, "falha no fallback Cloudflare");
                    last_err = Some(e.to_string());
                }
            }
        }

        if let (Some(ref base_url), Some(ref api_key)) = (
            req.openai_compat_base_url
                .as_ref()
                .or(self.config.openai_compat_base_url.as_ref()),
            &self.config.openai_compat_api_key,
        ) {
            let url = format!("{}/chat/completions", base_url.trim_end_matches('/'));
            let model = req
                .primary_model
                .clone()
                .unwrap_or_else(|| self.config.openai_compat_model.clone());
            match self
                .call_openai_compat("openai_compat", &url, api_key, &model, req)
                .await
            {
                Ok(resp) => {
                    record_usage(
                        pool,
                        organization_id,
                        &resp.provider,
                        &resp.model,
                        resp.total_tokens,
                        resp.cost_usd,
                        false,
                    )
                    .await?;
                    if let Some(ref key) = cache_key {
                        let _ = store_cached_response(
                            pool,
                            key,
                            &resp,
                            self.config.ai_cache_ttl_seconds,
                        )
                        .await;
                    }
                    return Ok(resp);
                }
                Err(e) => {
                    tracing::warn!(provider = "openai_compat", error = %e, "falha no provedor OpenAI-compat");
                    last_err = Some(e.to_string());
                }
            }
        }

        // 4. Simulation fallback when no API key is configured (safe for tests/MVP)
        if !self.config.has_any_ai_provider() {
            let sim_text = req
                .messages
                .iter()
                .rev()
                .find(|m| m.role == "user")
                .and_then(|m| m.content.as_deref())
                .map(|u| {
                    if u.to_lowercase().contains("follow") {
                        "Oi! Passando rápido: ainda faz sentido conversar sobre como o Elo ajuda a organizar seus leads imobiliários?"
                    } else {
                        "Olá! Vi sua atuação no mercado imobiliário. Você usa hoje alguma ferramenta para gerenciar contatos e retornos de clientes?"
                    }
                })
                .unwrap_or("Olá! Tudo bem? Como você organiza hoje o acompanhamento dos seus contatos imobiliários?");

            return Ok(AiCompletionResponse {
                provider: "simulation".to_string(),
                model: "deterministic-fallback".to_string(),
                content: Some(enforce_sdr_style(sim_text, 180)),
                tool_calls: Vec::new(),
                prompt_tokens: 0,
                completion_tokens: 0,
                total_tokens: 0,
                cost_usd: 0.0,
                cached: false,
            });
        }

        Err(AppError::internal(format!(
            "todos os provedores de IA falharam: {}",
            last_err.unwrap_or_else(|| "erro desconhecido".to_string())
        )))
    }

    async fn call_openai_compat(
        &self,
        provider_name: &str,
        url: &str,
        api_key: &str,
        model: &str,
        req: &AiCompletionRequest,
    ) -> AppResult<AiCompletionResponse> {
        let mut payload = json!({
            "model": model,
            "messages": req.messages,
            "max_tokens": req.max_tokens,
            "temperature": req.temperature,
        });
        if !req.tools.is_empty() {
            payload["tools"] = serde_json::to_value(&req.tools).unwrap_or(json!([]));
            payload["tool_choice"] = json!("auto");
        }

        let resp = self
            .http
            .post(url)
            .bearer_auth(api_key)
            .json(&payload)
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(AppError::internal(format!(
                "{provider_name} retornou HTTP {status}: {text}"
            )));
        }

        let data: Value = resp.json().await?;
        let message = &data["choices"][0]["message"];
        let content = message["content"].as_str().map(|s| s.to_string());
        let tool_calls: Vec<ToolCallRequest> = message
            .get("tool_calls")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();

        let prompt_tokens = data["usage"]["prompt_tokens"].as_i64().unwrap_or(0);
        let completion_tokens = data["usage"]["completion_tokens"].as_i64().unwrap_or(0);
        let total_tokens = data["usage"]["total_tokens"]
            .as_i64()
            .unwrap_or(prompt_tokens + completion_tokens);

        // Conservative blended estimate for gpt-oss-20b-class models ($0.10 / 1M tokens)
        let cost_usd = estimate_cost_usd(provider_name, model, prompt_tokens, completion_tokens);

        Ok(AiCompletionResponse {
            provider: provider_name.to_string(),
            model: model.to_string(),
            content,
            tool_calls,
            prompt_tokens,
            completion_tokens,
            total_tokens,
            cost_usd,
            cached: false,
        })
    }
}

pub fn estimate_cost_usd(
    provider: &str,
    _model: &str,
    prompt_tokens: i64,
    completion_tokens: i64,
) -> f64 {
    let (in_per_m, out_per_m) = match provider {
        "groq" => (0.075, 0.30),
        "cloudflare" => (0.05, 0.15),
        "simulation" => (0.0, 0.0),
        _ => (0.10, 0.30),
    };
    (prompt_tokens as f64 / 1_000_000.0) * in_per_m
        + (completion_tokens as f64 / 1_000_000.0) * out_per_m
}

/// Ensures commercial SDR messages remain natural, concise (target <= max_chars),
/// and ask at most one question.
pub fn enforce_sdr_style(raw: &str, max_chars: usize) -> String {
    let cleaned = raw
        .replace('\n', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    // Keep at most one question mark
    let mut seen_q = false;
    let mut single_q = String::with_capacity(cleaned.len());
    for ch in cleaned.chars() {
        if ch == '?' {
            if !seen_q {
                seen_q = true;
                single_q.push(ch);
            } else {
                single_q.push('.');
            }
        } else {
            single_q.push(ch);
        }
    }

    if single_q.chars().count() <= max_chars {
        return single_q;
    }

    let truncated: String = single_q.chars().take(max_chars.saturating_sub(1)).collect();
    if let Some(last_space) = truncated.rfind(' ') {
        format!("{}…", &truncated[..last_space].trim_end())
    } else {
        format!("{truncated}…")
    }
}

fn compute_cache_key(org_id: &str, req: &AiCompletionRequest) -> String {
    let mut hasher = Sha256::new();
    hasher.update(org_id.as_bytes());
    hasher.update(
        serde_json::to_string(&req.messages)
            .unwrap_or_default()
            .as_bytes(),
    );
    hasher.update(req.primary_model.as_deref().unwrap_or("").as_bytes());
    format!("ai:{}", hex::encode(hasher.finalize()))
}

async fn get_cached_response(
    pool: &PgPool,
    cache_key: &str,
) -> AppResult<Option<AiCompletionResponse>> {
    let row: Option<(Value,)> = sqlx::query_as(
        "SELECT value_json FROM elo_cache WHERE cache_key = $1 AND expires_at > NOW()",
    )
    .bind(cache_key)
    .fetch_optional(pool)
    .await?;

    Ok(row.and_then(|(v,)| {
        let mut resp: AiCompletionResponse = serde_json::from_value(v).ok()?;
        resp.cached = true;
        resp.cost_usd = 0.0;
        Some(resp)
    }))
}

async fn store_cached_response(
    pool: &PgPool,
    cache_key: &str,
    resp: &AiCompletionResponse,
    ttl_seconds: i64,
) -> AppResult<()> {
    let val = serde_json::to_value(resp).unwrap_or(json!({}));
    sqlx::query(
        r#"
        INSERT INTO elo_cache (cache_key, namespace, value_json, expires_at)
        VALUES ($1, 'ai', $2, NOW() + make_interval(secs => $3::double precision))
        ON CONFLICT (cache_key)
        DO UPDATE SET value_json = EXCLUDED.value_json, expires_at = EXCLUDED.expires_at
        "#,
    )
    .bind(cache_key)
    .bind(val)
    .bind(ttl_seconds.max(60) as f64)
    .execute(pool)
    .await?;
    Ok(())
}

async fn get_daily_usage(pool: &PgPool, org_id: &str) -> AppResult<(i64, f64)> {
    let today = Utc::now().date_naive();
    let row: (Option<i64>, Option<f64>) = sqlx::query_as(
        r#"
        SELECT COALESCE(SUM(total_tokens), 0)::bigint,
               COALESCE(SUM(cost_usd), 0)::double precision
        FROM elo_ai_usage
        WHERE organization_id = $1 AND usage_date = $2
        "#,
    )
    .bind(org_id)
    .bind(today)
    .fetch_one(pool)
    .await?;

    Ok((row.0.unwrap_or(0), row.1.unwrap_or(0.0)))
}

async fn record_usage(
    pool: &PgPool,
    org_id: &str,
    provider: &str,
    model: &str,
    tokens: i64,
    cost_usd: f64,
    cache_hit: bool,
) -> AppResult<()> {
    let today = Utc::now().date_naive();
    let hits = if cache_hit { 1i64 } else { 0i64 };
    let reqs = if cache_hit { 0i64 } else { 1i64 };

    sqlx::query(
        r#"
        INSERT INTO elo_ai_usage (
            organization_id, usage_date, provider, model,
            requests_count, cache_hits, total_tokens, cost_usd
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        ON CONFLICT (organization_id, usage_date, provider, model)
        DO UPDATE SET
            requests_count = elo_ai_usage.requests_count + EXCLUDED.requests_count,
            cache_hits = elo_ai_usage.cache_hits + EXCLUDED.cache_hits,
            total_tokens = elo_ai_usage.total_tokens + EXCLUDED.total_tokens,
            cost_usd = elo_ai_usage.cost_usd + EXCLUDED.cost_usd,
            updated_at = NOW()
        "#,
    )
    .bind(org_id)
    .bind(today)
    .bind(provider)
    .bind(model)
    .bind(reqs)
    .bind(hits)
    .bind(tokens)
    .bind(cost_usd)
    .execute(pool)
    .await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_max_chars_and_single_question() {
        let input = "Olá João! Vi que você atua em SP? Você já usa algum CRM hoje? Quer ver uma demo rápida?";
        let out = enforce_sdr_style(input, 80);
        assert!(out.chars().count() <= 80);
        assert!(out.matches('?').count() <= 1);
    }

    #[test]
    fn cost_estimate_zero_for_simulation() {
        assert_eq!(estimate_cost_usd("simulation", "fallback", 1000, 500), 0.0);
        assert!(estimate_cost_usd("groq", "openai/gpt-oss-20b", 1000, 500) > 0.0);
    }
}
