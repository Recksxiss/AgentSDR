use crate::{
    config::Config,
    error::{AppError, AppResult},
    models::ConversationMessage,
};
use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::Sha256;
use sqlx::PgPool;
use std::time::Duration;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendMessageRequest {
    pub lead_id: Uuid,
    pub channel: String,
    pub body: String,
    pub idempotency_key: Option<String>,
    pub ai_model: Option<String>,
    pub tokens_used: Option<i32>,
    pub cost_usd: Option<f64>,
    #[serde(default)]
    pub human_approved: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendOutcome {
    pub message: ConversationMessage,
    pub simulated: bool,
    pub blocked: bool,
    pub reason: Option<String>,
}

/// Checks global LGPD suppression list and lead `do_not_contact` flag.
pub async fn is_contact_blocked(
    pool: &PgPool,
    org_id: &str,
    lead_id: Uuid,
) -> AppResult<Option<String>> {
    let lead: Option<(bool, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>)> =
        sqlx::query_as(
            r#"
            SELECT do_not_contact, opt_out_reason, email, phone, whatsapp, cnpj
            FROM elo_leads
            WHERE id = $1 AND organization_id = $2
            "#,
        )
        .bind(lead_id)
        .bind(org_id)
        .fetch_optional(pool)
        .await?;

    let Some((dnc, reason, email, phone, whatsapp, cnpj)) = lead else {
        return Err(AppError::NotFound("lead não encontrado".to_string()));
    };

    if dnc {
        return Ok(Some(
            reason.unwrap_or_else(|| "opt-out registrado no lead".to_string()),
        ));
    }

    let candidates: Vec<(&str, String)> = [
        ("email", email),
        ("phone", phone),
        ("phone", whatsapp),
        ("cnpj", cnpj),
    ]
    .into_iter()
    .filter_map(|(k, v)| v.filter(|s| !s.is_empty()).map(|s| (k, s)))
    .collect();

    for (id_type, id_val) in candidates {
        let suppressed: Option<(String,)> = sqlx::query_as(
            r#"
            SELECT reason FROM elo_suppression_list
            WHERE organization_id = $1 AND identifier_type = $2 AND identifier_value = $3
            LIMIT 1
            "#,
        )
        .bind(org_id)
        .bind(id_type)
        .bind(id_val)
        .fetch_optional(pool)
        .await?;

        if let Some((r,)) = suppressed {
            return Ok(Some(format!("bloqueado pela lista LGPD ({id_type}): {r}")));
        }
    }

    Ok(None)
}

/// Sends a message respecting autonomy mode, LGPD opt-out, idempotency, and simulation mode.
pub async fn send_message(
    http: &reqwest::Client,
    config: &Config,
    pool: &PgPool,
    org_id: &str,
    autonomy_mode: &str,
    org_simulation_mode: bool,
    req: &SendMessageRequest,
) -> AppResult<SendOutcome> {
    let channel = req.channel.trim().to_lowercase();
    if !matches!(channel.as_str(), "whatsapp" | "email" | "webhook" | "simulation") {
        return Err(AppError::BadRequest(format!(
            "canal não suportado: {channel}"
        )));
    }

    let idem_key = req.idempotency_key.clone().unwrap_or_else(|| {
        format!(
            "msg:{}:{}:{}",
            req.lead_id,
            channel,
            Uuid::new_v4()
        )
    });

    // Idempotency: return existing message if already processed
    if let Some(existing) = sqlx::query_as::<_, ConversationMessage>(
        "SELECT * FROM elo_conversations WHERE idempotency_key = $1 LIMIT 1",
    )
    .bind(&idem_key)
    .fetch_optional(pool)
    .await?
    {
        return Ok(SendOutcome {
            simulated: existing.status == "simulated",
            blocked: existing.status == "blocked",
            reason: Some("envio idempotente: mensagem já registrada".to_string()),
            message: existing,
        });
    }

    // LGPD opt-out check
    if let Some(block_reason) = is_contact_blocked(pool, org_id, req.lead_id).await? {
        let msg = insert_conversation(
            pool,
            org_id,
            req.lead_id,
            "outbound",
            &channel,
            &req.body,
            "blocked",
            Some(&idem_key),
            None,
            req.ai_model.as_deref(),
            req.tokens_used,
            req.cost_usd,
            json!({ "block_reason": block_reason }),
        )
        .await?;
        return Ok(SendOutcome {
            message: msg,
            simulated: false,
            blocked: true,
            reason: Some(block_reason),
        });
    }

    // Autonomy gate
    let is_manual_required = autonomy_mode == "manual" || !config.auto_send_enabled;
    if is_manual_required && !req.human_approved {
        let msg = insert_conversation(
            pool,
            org_id,
            req.lead_id,
            "outbound",
            &channel,
            &req.body,
            "draft",
            Some(&idem_key),
            None,
            req.ai_model.as_deref(),
            req.tokens_used,
            req.cost_usd,
            json!({ "note": "aguardando aprovação humana" }),
        )
        .await?;
        return Ok(SendOutcome {
            message: msg,
            simulated: true,
            blocked: false,
            reason: Some("salvo como rascunho: modo manual/aprovação obrigatória".to_string()),
        });
    }

    // Simulation mode (always safe by default)
    let simulate = config.simulation_mode || org_simulation_mode || channel == "simulation";
    if simulate {
        let msg = insert_conversation(
            pool,
            org_id,
            req.lead_id,
            "outbound",
            &channel,
            &req.body,
            "simulated",
            Some(&idem_key),
            Some(&format!("sim-{}", Uuid::new_v4())),
            req.ai_model.as_deref(),
            req.tokens_used,
            req.cost_usd,
            json!({ "simulated": true }),
        )
        .await?;
        return Ok(SendOutcome {
            message: msg,
            simulated: true,
            blocked: false,
            reason: Some("simulação ativa: nenhum envio externo realizado".to_string()),
        });
    }

    // Real channel dispatch (only when simulation_mode = false AND auto/approved)
    let external_id = match channel.as_str() {
        "whatsapp" => dispatch_whatsapp_official(http, config, pool, org_id, req.lead_id, &req.body).await?,
        "email" => dispatch_email_webhook(http, config, pool, org_id, req.lead_id, &req.body).await?,
        "webhook" => dispatch_signed_webhook(http, config, org_id, req.lead_id, &req.body).await?,
        _ => return Err(AppError::BadRequest("canal inválido".to_string())),
    };

    let msg = insert_conversation(
        pool,
        org_id,
        req.lead_id,
        "outbound",
        &channel,
        &req.body,
        "sent",
        Some(&idem_key),
        Some(&external_id),
        req.ai_model.as_deref(),
        req.tokens_used,
        req.cost_usd,
        json!({ "simulated": false }),
    )
    .await?;

    let _ = sqlx::query(
        "UPDATE elo_leads SET stage = CASE WHEN stage IN ('new','enriched','qualified') THEN 'contacted' ELSE stage END, updated_at = NOW() WHERE id = $1 AND organization_id = $2",
    )
    .bind(req.lead_id)
    .bind(org_id)
    .execute(pool)
    .await;

    Ok(SendOutcome {
        message: msg,
        simulated: false,
        blocked: false,
        reason: None,
    })
}

async fn dispatch_whatsapp_official(
    http: &reqwest::Client,
    config: &Config,
    pool: &PgPool,
    org_id: &str,
    lead_id: Uuid,
    body: &str,
) -> AppResult<String> {
    let dest: Option<(Option<String>, Option<String>)> =
        sqlx::query_as("SELECT whatsapp, phone FROM elo_leads WHERE id = $1 AND organization_id = $2")
            .bind(lead_id)
            .bind(org_id)
            .fetch_optional(pool)
            .await?;

    let to = dest
        .and_then(|(w, p)| w.or(p))
        .ok_or_else(|| AppError::BadRequest("lead sem telefone/WhatsApp cadastrado".to_string()))?;

    // 1. Official Meta WhatsApp Cloud API (preferred when configured)
    if let (Some(token), Some(phone_id)) = (
        config.whatsapp_api_token.as_deref(),
        config.whatsapp_phone_number_id.as_deref(),
    ) {
        let url = format!("https://graph.facebook.com/v21.0/{phone_id}/messages");
        let resp = http
            .post(&url)
            .bearer_auth(token)
            .json(&json!({
                "messaging_product": "whatsapp",
                "to": to,
                "type": "text",
                "text": { "body": body }
            }))
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(AppError::internal(format!(
                "WhatsApp Cloud API falhou ({status}): {text}"
            )));
        }
        let json: Value = resp.json().await?;
        return Ok(json["messages"][0]["id"]
            .as_str()
            .unwrap_or("wa-sent")
            .to_string());
    }

    // 2. Lightweight self-hosted WuzAPI (Go / whatsmeow, ~20-50 MB RAM, ARM64)
    if let (Some(base_url), Some(user_token)) = (
        config.wuzapi_base_url.as_deref(),
        config.wuzapi_user_token.as_deref(),
    ) {
        let url = format!("{}/chat/send/text", base_url.trim_end_matches('/'));
        let digits: String = to.chars().filter(|c| c.is_ascii_digit()).collect();
        let resp = http
            .post(&url)
            .header("token", user_token)
            .json(&json!({
                "Phone": digits,
                "Body": body
            }))
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(AppError::internal(format!(
                "WuzAPI falhou ({status}): {text}"
            )));
        }
        let json: Value = resp.json().await.unwrap_or_else(|_| json!({}));
        return Ok(json["data"]["Id"]
            .as_str()
            .or_else(|| json["id"].as_str())
            .unwrap_or("wuzapi-sent")
            .to_string());
    }

    Err(AppError::BadRequest(
        "WhatsApp não configurado: defina WHATSAPP_CLOUD_API_TOKEN+WHATSAPP_PHONE_NUMBER_ID ou WUZAPI_BASE_URL+WUZAPI_USER_TOKEN"
            .to_string(),
    ))
}

async fn dispatch_email_webhook(
    http: &reqwest::Client,
    config: &Config,
    pool: &PgPool,
    org_id: &str,
    lead_id: Uuid,
    body: &str,
) -> AppResult<String> {
    let url = config
        .email_webhook_url
        .as_deref()
        .ok_or_else(|| AppError::BadRequest("EMAIL_WEBHOOK_URL não configurado".to_string()))?;

    let to: Option<String> =
        sqlx::query_scalar("SELECT email FROM elo_leads WHERE id = $1 AND organization_id = $2")
            .bind(lead_id)
            .bind(org_id)
            .fetch_optional(pool)
            .await?
            .flatten();

    let to = to.ok_or_else(|| AppError::BadRequest("lead sem e-mail cadastrado".to_string()))?;

    let payload = json!({
        "from": config.email_from.as_deref().unwrap_or("elo@example.com"),
        "to": to,
        "text": body,
        "organization_id": org_id,
        "lead_id": lead_id,
    });

    let mut req = http.post(url).json(&payload);
    if let Some(ref secret) = config.webhook_signing_secret {
        let sig = sign_hmac_sha256(secret, &serde_json::to_string(&payload).unwrap_or_default());
        req = req.header("X-Elo-Signature", sig);
    }

    let resp = req.send().await?;
    if !resp.status().is_success() {
        return Err(AppError::internal(format!(
            "webhook de e-mail retornou HTTP {}",
            resp.status()
        )));
    }
    Ok(format!("email-{}", Uuid::new_v4()))
}

async fn dispatch_signed_webhook(
    http: &reqwest::Client,
    config: &Config,
    org_id: &str,
    lead_id: Uuid,
    body: &str,
) -> AppResult<String> {
    let Some(ref url) = config.email_webhook_url else {
        return Err(AppError::BadRequest(
            "URL de webhook de saída não configurada".to_string(),
        ));
    };
    let payload = json!({
        "event": "elo.message.outbound",
        "organization_id": org_id,
        "lead_id": lead_id,
        "body": body,
        "timestamp": Utc::now().to_rfc3339(),
    });
    let raw = serde_json::to_string(&payload).unwrap_or_default();
    let mut req = http.post(url).header("Content-Type", "application/json").body(raw.clone());
    if let Some(ref secret) = config.webhook_signing_secret {
        req = req.header("X-Elo-Signature", sign_hmac_sha256(secret, &raw));
    }
    let resp = req.send().await?;
    if !resp.status().is_success() {
        return Err(AppError::internal(format!(
            "webhook retornou HTTP {}",
            resp.status()
        )));
    }
    Ok(format!("wh-{}", Uuid::new_v4()))
}

pub fn sign_hmac_sha256(secret: &str, payload: &str) -> String {
    let mut mac =
        HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC can take key of any size");
    mac.update(payload.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

#[allow(clippy::too_many_arguments)]
pub async fn insert_conversation(
    pool: &PgPool,
    org_id: &str,
    lead_id: Uuid,
    direction: &str,
    channel: &str,
    body: &str,
    status: &str,
    idempotency_key: Option<&str>,
    external_message_id: Option<&str>,
    ai_model: Option<&str>,
    tokens_used: Option<i32>,
    cost_usd: Option<f64>,
    metadata: Value,
) -> AppResult<ConversationMessage> {
    let msg: ConversationMessage = sqlx::query_as(
        r#"
        INSERT INTO elo_conversations (
            organization_id, lead_id, direction, channel, body, status,
            idempotency_key, external_message_id, ai_model, tokens_used, cost_usd, metadata
        )
        VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)
        RETURNING *
        "#,
    )
    .bind(org_id)
    .bind(lead_id)
    .bind(direction)
    .bind(channel)
    .bind(body)
    .bind(status)
    .bind(idempotency_key)
    .bind(external_message_id)
    .bind(ai_model)
    .bind(tokens_used)
    .bind(cost_usd)
    .bind(metadata)
    .fetch_one(pool)
    .await?;

    Ok(msg)
}

/// Schedules a contextual follow-up with idempotency.
pub async fn schedule_followup(
    pool: &PgPool,
    org_id: &str,
    lead_id: Uuid,
    scheduled_at: DateTime<Utc>,
    channel: &str,
    context_hint: Option<&str>,
    draft_message: Option<&str>,
    idempotency_key: Option<&str>,
) -> AppResult<Uuid> {
    let key = idempotency_key
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("fu:{lead_id}:{}", scheduled_at.timestamp()));

    let row: (Uuid,) = sqlx::query_as(
        r#"
        INSERT INTO elo_followups (
            organization_id, lead_id, scheduled_at, status, channel,
            context_hint, draft_message, idempotency_key
        )
        VALUES ($1, $2, $3, 'pending', $4, $5, $6, $7)
        ON CONFLICT (idempotency_key) WHERE idempotency_key IS NOT NULL DO UPDATE SET
            context_hint = COALESCE(EXCLUDED.context_hint, elo_followups.context_hint),
            draft_message = COALESCE(EXCLUDED.draft_message, elo_followups.draft_message),
            updated_at = NOW()
        RETURNING id
        "#,
    )
    .bind(org_id)
    .bind(lead_id)
    .bind(scheduled_at)
    .bind(channel)
    .bind(context_hint)
    .bind(draft_message)
    .bind(&key)
    .fetch_one(pool)
    .await?;

    Ok(row.0)
}

/// Background worker loop backed purely by PostgreSQL (`FOR UPDATE SKIP LOCKED`),
/// with automatic stale-lock recovery after crashes/restarts.
pub async fn run_background_worker(
    pool: PgPool,
    config: Config,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) {
    let worker_id = format!("elo-worker-{}", Uuid::new_v4().simple());
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .expect("worker http client");
    let semaphore = std::sync::Arc::new(tokio::sync::Semaphore::new(
        config.worker_concurrency.max(1),
    ));

    tracing::info!(worker_id = %worker_id, poll_ms = config.worker_poll_ms, "elo-core worker iniciado");

    loop {
        if *shutdown.borrow() {
            tracing::info!("elo-core worker encerrando graciosamente");
            break;
        }

        // 1. Recover stale locks left behind by restarts
        let _ = sqlx::query(
            r#"
            UPDATE elo_followups
            SET status = 'pending', updated_at = NOW()
            WHERE status = 'running'
              AND updated_at < NOW() - make_interval(secs => $1::double precision)
            "#,
        )
        .bind(config.stale_lock_seconds as f64)
        .execute(&pool)
        .await;

        let _ = sqlx::query(
            r#"
            UPDATE elo_jobs
            SET status = 'pending', locked_at = NULL, locked_by = NULL, updated_at = NOW()
            WHERE status = 'running'
              AND locked_at < NOW() - make_interval(secs => $1::double precision)
            "#,
        )
        .bind(config.stale_lock_seconds as f64)
        .execute(&pool)
        .await;

        // 2. Claim due follow-ups safely with FOR UPDATE SKIP LOCKED
        if let Ok(permit) = semaphore.clone().try_acquire_owned() {
            let claimed: Result<Option<(Uuid, String, Uuid, String, Option<String>)>, _> =
                sqlx::query_as(
                    r#"
                    WITH due AS (
                        SELECT id FROM elo_followups
                        WHERE status = 'pending'
                          AND scheduled_at <= NOW()
                          AND attempts < max_attempts
                        ORDER BY scheduled_at ASC
                        LIMIT 1
                        FOR UPDATE SKIP LOCKED
                    )
                    UPDATE elo_followups f
                    SET status = 'running', attempts = f.attempts + 1, updated_at = NOW()
                    FROM due
                    WHERE f.id = due.id
                    RETURNING f.id, f.organization_id, f.lead_id, f.channel, f.draft_message
                    "#,
                )
                .fetch_optional(&pool)
                .await;

            if let Ok(Some((fu_id, org_id, lead_id, channel, draft))) = claimed {
                let pool_c = pool.clone();
                let cfg_c = config.clone();
                let http_c = http.clone();
                tokio::spawn(async move {
                    let _permit = permit;
                    let body = draft.unwrap_or_else(|| {
                        "Oi! Tudo bem? Ainda faz sentido conversarmos sobre como o Elo ajuda no acompanhamento dos seus clientes?"
                            .to_string()
                    });
                    let res = send_message(
                        &http_c,
                        &cfg_c,
                        &pool_c,
                        &org_id,
                        "semi_auto",
                        true,
                        &SendMessageRequest {
                            lead_id,
                            channel,
                            body,
                            idempotency_key: Some(format!("fu-send:{fu_id}")),
                            ai_model: None,
                            tokens_used: None,
                            cost_usd: None,
                            human_approved: false,
                        },
                    )
                    .await;

                    match res {
                        Ok(outcome) => {
                            let status = if outcome.blocked { "cancelled" } else { "sent" };
                            let _ = sqlx::query(
                                "UPDATE elo_followups SET status = $2, updated_at = NOW() WHERE id = $1",
                            )
                            .bind(fu_id)
                            .bind(status)
                            .execute(&pool_c)
                            .await;
                        }
                        Err(e) => {
                            let _ = sqlx::query(
                                "UPDATE elo_followups SET status = 'failed', last_error = $2, updated_at = NOW() WHERE id = $1",
                            )
                            .bind(fu_id)
                            .bind(e.to_string())
                            .execute(&pool_c)
                            .await;
                        }
                    }
                });
            }
        }

        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(config.worker_poll_ms)) => {},
            _ = shutdown.changed() => {},
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendDecision {
    BlockedOptOut,
    SaveDraftNeedsApproval,
    Simulate,
    DispatchExternal,
}

/// Pure policy function deciding how an outbound message must be handled.
pub fn decide_send_action(
    is_blocked: bool,
    autonomy_mode: &str,
    global_auto_send_enabled: bool,
    global_simulation_mode: bool,
    org_simulation_mode: bool,
    channel: &str,
    human_approved: bool,
) -> SendDecision {
    if is_blocked {
        return SendDecision::BlockedOptOut;
    }
    let manual_required = autonomy_mode == "manual" || !global_auto_send_enabled;
    if manual_required && !human_approved {
        return SendDecision::SaveDraftNeedsApproval;
    }
    if global_simulation_mode || org_simulation_mode || channel == "simulation" {
        return SendDecision::Simulate;
    }
    SendDecision::DispatchExternal
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_signature_is_deterministic_hex_sha256() {
        let sig1 = sign_hmac_sha256("elo-secret", "{\"ok\":true}");
        let sig2 = sign_hmac_sha256("elo-secret", "{\"ok\":true}");
        let sig3 = sign_hmac_sha256("other-secret", "{\"ok\":true}");
        assert_eq!(sig1, sig2);
        assert_ne!(sig1, sig3);
        assert_eq!(sig1.len(), 64);
    }

    #[test]
    fn send_policy_blocks_optout_even_when_auto_and_approved() {
        assert_eq!(
            decide_send_action(true, "auto", true, false, false, "whatsapp", true),
            SendDecision::BlockedOptOut
        );
    }

    #[test]
    fn send_policy_forces_draft_in_manual_or_when_auto_disabled() {
        assert_eq!(
            decide_send_action(false, "manual", true, false, false, "whatsapp", false),
            SendDecision::SaveDraftNeedsApproval
        );
        assert_eq!(
            decide_send_action(false, "auto", false, false, false, "whatsapp", false),
            SendDecision::SaveDraftNeedsApproval
        );
    }

    #[test]
    fn send_policy_simulates_by_default_and_dispatches_only_when_unlocked() {
        assert_eq!(
            decide_send_action(false, "auto", true, true, false, "whatsapp", true),
            SendDecision::Simulate
        );
        assert_eq!(
            decide_send_action(false, "auto", true, false, true, "whatsapp", true),
            SendDecision::Simulate
        );
        assert_eq!(
            decide_send_action(false, "auto", true, false, false, "whatsapp", true),
            SendDecision::DispatchExternal
        );
    }
}
