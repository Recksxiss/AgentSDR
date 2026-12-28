use crate::{
    ai::{AiCompletionRequest, AiMessage, AiRouter},
    comms::{insert_conversation, schedule_followup, send_message, SendMessageRequest},
    config::Config,
    error::{AppError, AppResult},
    models::{
        AgentConfig, ConversationMessage, CreateKnowledgeDocument, EloLead, FollowUpTask,
        KnowledgeDocument, NewLeadInput, ToolAuditLog, UpdateAgentConfig,
    },
    prospecting::{
        lookup_brasilapi_cnpj, parse_csv_leads, parse_xlsx_leads, search_bigquery, upsert_lead,
        BigQuerySearchParams, ImportSummary,
    },
    tools::{
        detect_intent, execute_tool, get_metrics, qualify_lead, record_optout, tool_definitions,
    },
};
use axum::{
    extract::{Multipart, Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{delete, get, post},
    Json, Router,
};
use chrono::{Duration as ChronoDuration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use subtle::ConstantTimeEq;
use uuid::Uuid;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub config: Config,
    pub ai: AiRouter,
    pub http: reqwest::Client,
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/ready", get(ready))
        .route("/metrics", get(metrics_prometheus))
        .route("/api/v1/config", get(get_config).put(update_config))
        .route("/api/v1/knowledge", get(list_knowledge).post(create_knowledge))
        .route("/api/v1/knowledge/{id}", delete(delete_knowledge))
        .route("/api/v1/leads", get(list_leads).post(create_lead))
        .route("/api/v1/leads/{id}", get(get_lead))
        .route("/api/v1/leads/{id}/qualify", post(qualify_lead_route))
        .route("/api/v1/leads/{id}/optout", post(optout_lead_route))
        .route("/api/v1/leads/{id}/memory", get(get_lead_memory))
        .route("/api/v1/prospecting/brasilapi/{cnpj}", get(brasilapi_route))
        .route("/api/v1/prospecting/search", post(bigquery_search_route))
        .route("/api/v1/prospecting/import", post(import_leads_route))
        .route("/api/v1/prospecting/quotas", get(get_quotas_route))
        .route("/api/v1/agent/tools", get(list_tools_and_audit))
        .route("/api/v1/agent/run", post(run_agent_route))
        .route("/api/v1/messages/draft", post(draft_message_route))
        .route("/api/v1/messages/send", post(send_message_route))
        .route("/api/v1/followups", get(list_followups).post(create_followup))
        .route("/api/v1/dashboard/metrics", get(dashboard_metrics))
        .route(
            "/api/v1/webhooks/whatsapp",
            get(whatsapp_verify).post(whatsapp_inbound),
        )
        .route("/api/v1/webhooks/wuzapi", post(wuzapi_inbound))
        .route("/api/v1/whatsapp/wuzapi/status", get(wuzapi_status))
        .route("/api/v1/whatsapp/wuzapi/qr", post(wuzapi_qr))
        .route("/api/v1/whatsapp/wuzapi/disconnect", post(wuzapi_disconnect))
        .with_state(state)
}

fn authorize(headers: &HeaderMap, config: &Config) -> AppResult<String> {
    if !config.internal_secret.is_empty() {
        let provided = headers
            .get("x-elo-internal-secret")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        let ok = provided
            .as_bytes()
            .ct_eq(config.internal_secret.as_bytes())
            .unwrap_u8()
            == 1;
        if !ok {
            return Err(AppError::Unauthorized(
                "X-Elo-Internal-Secret inválido".to_string(),
            ));
        }
    }

    let org_id = headers
        .get("x-elo-organization-id")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "default".to_string());

    Ok(org_id)
}

async fn ensure_agent_config(pool: &PgPool, config: &Config, org_id: &str) -> AppResult<AgentConfig> {
    let existing: Option<AgentConfig> =
        sqlx::query_as("SELECT * FROM elo_agent_configs WHERE organization_id = $1")
            .bind(org_id)
            .fetch_optional(pool)
            .await?;

    if let Some(cfg) = existing {
        return Ok(cfg);
    }

    let created: AgentConfig = sqlx::query_as(
        r#"
        INSERT INTO elo_agent_configs (
            organization_id, primary_provider, primary_model, fallback_provider,
            fallback_model, daily_token_limit, daily_cost_limit_usd, simulation_mode
        )
        VALUES ($1, 'groq', $2, 'cloudflare', $3, $4, $5, $6)
        ON CONFLICT (organization_id) DO UPDATE SET organization_id = EXCLUDED.organization_id
        RETURNING *
        "#,
    )
    .bind(org_id)
    .bind(&config.groq_model)
    .bind(&config.cloudflare_ai_model)
    .bind(config.ai_daily_token_limit)
    .bind(config.ai_daily_cost_limit_usd)
    .bind(config.simulation_mode)
    .fetch_one(pool)
    .await?;

    Ok(created)
}

async fn health(State(state): State<AppState>) -> Json<Value> {
    Json(json!({
        "ok": true,
        "service": "elo-core",
        "version": env!("CARGO_PKG_VERSION"),
        "simulation_mode": state.config.simulation_mode,
        "auto_send_enabled": state.config.auto_send_enabled,
        "ai_configured": state.config.has_any_ai_provider(),
    }))
}

async fn ready(State(state): State<AppState>) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    match sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&state.pool)
        .await
    {
        Ok(_) => Ok(Json(json!({ "ok": true, "database": "up" }))),
        Err(e) => Err((
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "ok": false, "database": "down", "error": e.to_string() })),
        )),
    }
}

async fn metrics_prometheus(State(state): State<AppState>) -> String {
    let leads: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM elo_leads")
        .fetch_one(&state.pool)
        .await
        .unwrap_or(0);
    let followups: i64 =
        sqlx::query_scalar("SELECT COUNT(*)::bigint FROM elo_followups WHERE status = 'pending'")
            .fetch_one(&state.pool)
            .await
            .unwrap_or(0);
    format!(
        "# HELP elo_leads_total Total leads stored in Elo Core\n# TYPE elo_leads_total gauge\nelo_leads_total {leads}\n# HELP elo_followups_pending Pending follow-up tasks\n# TYPE elo_followups_pending gauge\nelo_followups_pending {followups}\n"
    )
}

async fn get_config(State(state): State<AppState>, headers: HeaderMap) -> AppResult<Json<Value>> {
    let org_id = authorize(&headers, &state.config)?;
    let cfg = ensure_agent_config(&state.pool, &state.config, &org_id).await?;
    Ok(Json(json!({ "ok": true, "config": cfg })))
}

async fn update_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<UpdateAgentConfig>,
) -> AppResult<Json<Value>> {
    let org_id = authorize(&headers, &state.config)?;
    let _ = ensure_agent_config(&state.pool, &state.config, &org_id).await?;

    let updated: AgentConfig = sqlx::query_as(
        r#"
        UPDATE elo_agent_configs SET
            personality = COALESCE($2, personality),
            goals = COALESCE($3, goals),
            autonomy_mode = COALESCE($4, autonomy_mode),
            primary_provider = COALESCE($5, primary_provider),
            primary_model = COALESCE($6, primary_model),
            fallback_provider = COALESCE($7, fallback_provider),
            fallback_model = COALESCE($8, fallback_model),
            openai_compat_base_url = COALESCE($9, openai_compat_base_url),
            max_tokens_per_msg = COALESCE($10, max_tokens_per_msg),
            daily_token_limit = COALESCE($11, daily_token_limit),
            daily_cost_limit_usd = COALESCE($12, daily_cost_limit_usd),
            max_message_chars = COALESCE($13, max_message_chars),
            simulation_mode = COALESCE($14, simulation_mode),
            active = COALESCE($15, active),
            updated_at = NOW()
        WHERE organization_id = $1
        RETURNING *
        "#,
    )
    .bind(&org_id)
    .bind(body.personality)
    .bind(body.goals)
    .bind(body.autonomy_mode)
    .bind(body.primary_provider)
    .bind(body.primary_model)
    .bind(body.fallback_provider)
    .bind(body.fallback_model)
    .bind(body.openai_compat_base_url)
    .bind(body.max_tokens_per_msg)
    .bind(body.daily_token_limit)
    .bind(body.daily_cost_limit_usd)
    .bind(body.max_message_chars)
    .bind(body.simulation_mode)
    .bind(body.active)
    .fetch_one(&state.pool)
    .await?;

    Ok(Json(json!({ "ok": true, "config": updated })))
}

async fn list_knowledge(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let org_id = authorize(&headers, &state.config)?;
    let docs: Vec<KnowledgeDocument> = sqlx::query_as(
        "SELECT * FROM elo_knowledge_documents WHERE organization_id = $1 AND active = true ORDER BY updated_at DESC",
    )
    .bind(&org_id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(json!({ "ok": true, "documents": docs })))
}

async fn create_knowledge(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateKnowledgeDocument>,
) -> AppResult<Json<Value>> {
    let org_id = authorize(&headers, &state.config)?;
    if body.title.trim().is_empty() || body.content.trim().is_empty() {
        return Err(AppError::BadRequest(
            "título e conteúdo são obrigatórios".to_string(),
        ));
    }
    let doc: KnowledgeDocument = sqlx::query_as(
        r#"
        INSERT INTO elo_knowledge_documents (organization_id, title, category, content, tags, verified)
        VALUES ($1, $2, $3, $4, $5, $6)
        RETURNING *
        "#,
    )
    .bind(&org_id)
    .bind(body.title.trim())
    .bind(body.category.trim())
    .bind(body.content.trim())
    .bind(body.tags)
    .bind(body.verified)
    .fetch_one(&state.pool)
    .await?;
    Ok(Json(json!({ "ok": true, "document": doc })))
}

async fn delete_knowledge(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    let org_id = authorize(&headers, &state.config)?;
    sqlx::query(
        "UPDATE elo_knowledge_documents SET active = false, updated_at = NOW() WHERE id = $1 AND organization_id = $2",
    )
    .bind(id)
    .bind(&org_id)
    .execute(&state.pool)
    .await?;
    Ok(Json(json!({ "ok": true, "deleted": id })))
}

#[derive(Deserialize)]
struct LeadFilter {
    state: Option<String>,
    stage: Option<String>,
    person_type: Option<String>,
    cnae: Option<String>,
    q: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
}

async fn list_leads(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(filter): Query<LeadFilter>,
) -> AppResult<Json<Value>> {
    let org_id = authorize(&headers, &state.config)?;
    let limit = filter.limit.unwrap_or(50).clamp(1, 200);
    let offset = filter.offset.unwrap_or(0).max(0);
    let q = filter.q.map(|s| format!("%{}%", s.trim()));

    let leads: Vec<EloLead> = sqlx::query_as(
        r#"
        SELECT * FROM elo_leads
        WHERE organization_id = $1
          AND ($2::text IS NULL OR state = UPPER($2))
          AND ($3::text IS NULL OR stage = $3)
          AND ($4::text IS NULL OR person_type = $4)
          AND ($5::text IS NULL OR cnae = $5)
          AND ($6::text IS NULL OR full_name ILIKE $6 OR company_name ILIKE $6 OR city ILIKE $6 OR email ILIKE $6)
        ORDER BY score DESC, updated_at DESC
        LIMIT $7 OFFSET $8
        "#,
    )
    .bind(&org_id)
    .bind(filter.state)
    .bind(filter.stage)
    .bind(filter.person_type)
    .bind(filter.cnae)
    .bind(q)
    .bind(limit)
    .bind(offset)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(json!({ "ok": true, "count": leads.len(), "leads": leads })))
}

async fn create_lead(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<NewLeadInput>,
) -> AppResult<Json<Value>> {
    let org_id = authorize(&headers, &state.config)?;
    let lead = upsert_lead(&state.pool, &org_id, &body).await?;
    Ok(Json(json!({ "ok": true, "lead": lead })))
}

async fn get_lead(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    let org_id = authorize(&headers, &state.config)?;
    let lead: EloLead =
        sqlx::query_as("SELECT * FROM elo_leads WHERE id = $1 AND organization_id = $2")
            .bind(id)
            .bind(&org_id)
            .fetch_optional(&state.pool)
            .await?
            .ok_or_else(|| AppError::NotFound("lead não encontrado".to_string()))?;

    let messages: Vec<ConversationMessage> = sqlx::query_as(
        "SELECT * FROM elo_conversations WHERE organization_id = $1 AND lead_id = $2 ORDER BY created_at ASC LIMIT 100",
    )
    .bind(&org_id)
    .bind(id)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(json!({ "ok": true, "lead": lead, "messages": messages })))
}

async fn get_lead_memory(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    let org_id = authorize(&headers, &state.config)?;
    let memory: Option<(Value,)> = sqlx::query_as(
        "SELECT agent_memory FROM elo_leads WHERE id = $1 AND organization_id = $2",
    )
    .bind(id)
    .bind(&org_id)
    .fetch_optional(&state.pool)
    .await?;
    let (mem,) = memory.ok_or_else(|| AppError::NotFound("lead não encontrado".to_string()))?;
    Ok(Json(json!({ "ok": true, "lead_id": id, "memory": mem })))
}

async fn qualify_lead_route(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    let org_id = authorize(&headers, &state.config)?;
    let res = qualify_lead(&state.pool, &org_id, id).await?;
    Ok(Json(json!({ "ok": true, "qualification": res })))
}

#[derive(Deserialize)]
struct OptOutBody {
    reason: Option<String>,
}

async fn optout_lead_route(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<OptOutBody>,
) -> AppResult<Json<Value>> {
    let org_id = authorize(&headers, &state.config)?;
    let res = record_optout(
        &state.pool,
        &org_id,
        id,
        body.reason.as_deref().unwrap_or("solicitado via painel"),
    )
    .await?;
    Ok(Json(json!({ "ok": true, "result": res })))
}

async fn brasilapi_route(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(cnpj): Path<String>,
) -> AppResult<Json<Value>> {
    let org_id = authorize(&headers, &state.config)?;
    let data = lookup_brasilapi_cnpj(&state.http, &state.config, &state.pool, &org_id, &cnpj).await?;
    Ok(Json(json!({ "ok": true, "data": data })))
}

async fn bigquery_search_route(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(params): Json<BigQuerySearchParams>,
) -> AppResult<Json<Value>> {
    let org_id = authorize(&headers, &state.config)?;
    let res = search_bigquery(&state.http, &state.config, &state.pool, &org_id, &params).await?;
    Ok(Json(json!({ "ok": true, "result": res })))
}

async fn import_leads_route(
    State(state): State<AppState>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> AppResult<Json<Value>> {
    let org_id = authorize(&headers, &state.config)?;
    let mut rows = Vec::new();

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("upload inválido: {e}")))?
    {
        let filename = field
            .file_name()
            .unwrap_or("upload.csv")
            .to_lowercase();
        let bytes = field
            .bytes()
            .await
            .map_err(|e| AppError::BadRequest(format!("erro ao ler arquivo: {e}")))?;

        if filename.ends_with(".xlsx") {
            rows.extend(parse_xlsx_leads(&bytes)?);
        } else {
            rows.extend(parse_csv_leads(&bytes)?);
        }
    }

    let total_rows = rows.len();
    let mut imported = 0usize;
    let mut skipped = 0usize;
    let mut errors = Vec::new();

    for (idx, row) in rows.into_iter().enumerate() {
        match upsert_lead(&state.pool, &org_id, &row).await {
            Ok(_) => imported += 1,
            Err(e) => {
                skipped += 1;
                if errors.len() < 10 {
                    errors.push(format!("linha {}: {e}", idx + 2));
                }
            }
        }
    }

    Ok(Json(json!({
        "ok": true,
        "summary": ImportSummary { total_rows, imported, skipped, errors }
    })))
}

async fn get_quotas_route(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let org_id = authorize(&headers, &state.config)?;
    let rows: Vec<Value> = sqlx::query_scalar(
        r#"
        SELECT jsonb_build_object(
            'quota_date', quota_date,
            'source', source,
            'queries_count', queries_count,
            'bytes_billed', bytes_billed,
            'updated_at', updated_at
        )
        FROM elo_prospect_quotas
        WHERE organization_id = $1
        ORDER BY quota_date DESC, source ASC
        LIMIT 30
        "#,
    )
    .bind(&org_id)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(json!({
        "ok": true,
        "limits": {
            "bigquery_max_bytes_billed": state.config.bigquery_max_bytes_billed,
            "bigquery_daily_query_limit": state.config.bigquery_daily_query_limit,
            "ai_daily_token_limit": state.config.ai_daily_token_limit,
            "ai_daily_cost_limit_usd": state.config.ai_daily_cost_limit_usd,
        },
        "quotas": rows
    })))
}

async fn list_tools_and_audit(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let org_id = authorize(&headers, &state.config)?;
    let logs: Vec<ToolAuditLog> = sqlx::query_as(
        "SELECT * FROM elo_tool_audit_logs WHERE organization_id = $1 ORDER BY created_at DESC LIMIT 50",
    )
    .bind(&org_id)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(json!({
        "ok": true,
        "tools": tool_definitions(),
        "audit_logs": logs
    })))
}

#[derive(Deserialize)]
struct AgentRunRequest {
    lead_id: Uuid,
    prompt: Option<String>,
}

/// Runs a bounded real function-calling agent loop on a single lead.
async fn run_agent_route(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<AgentRunRequest>,
) -> AppResult<Json<Value>> {
    let org_id = authorize(&headers, &state.config)?;
    let cfg = ensure_agent_config(&state.pool, &state.config, &org_id).await?;
    let user_goal = body.prompt.unwrap_or_else(|| {
        format!(
            "Analise o lead {}, qualifique a oportunidade, consulte a base de conhecimento do Elo se necessário e elabore uma primeira abordagem curta (<= {} caracteres).",
            body.lead_id, cfg.max_message_chars
        )
    });

    let mut messages = vec![
        AiMessage::system(format!(
            "Você é o Elo Sales, SDR autônomo para corretores imobiliários.\n\
            Personalidade: {}\nObjetivos: {}\n\
            Sempre qualifique antes de abordar. Nunca invente preços ou recursos do Elo.\n\
            Modo de autonomia atual: {}. Simulação: {}.",
            cfg.personality, cfg.goals, cfg.autonomy_mode, cfg.simulation_mode
        )),
        AiMessage::user(user_goal),
    ];

    let tools = tool_definitions();
    let mut executed = Vec::new();
    let mut final_text = String::new();
    let mut total_tokens = 0i64;
    let mut total_cost = 0.0f64;
    let mut last_provider = String::new();
    let mut last_model = String::new();

    for _step in 0..4 {
        let resp = state
            .ai
            .complete(
                &state.pool,
                &org_id,
                &AiCompletionRequest {
                    messages: messages.clone(),
                    tools: tools.clone(),
                    max_tokens: cfg.max_tokens_per_msg.clamp(128, 1024),
                    temperature: 0.3,
                    primary_model: Some(cfg.primary_model.clone()),
                    fallback_model: cfg.fallback_model.clone(),
                    openai_compat_base_url: cfg.openai_compat_base_url.clone(),
                    daily_token_limit: cfg.daily_token_limit,
                    daily_cost_limit_usd: cfg.daily_cost_limit_usd,
                },
            )
            .await?;

        total_tokens += resp.total_tokens;
        total_cost += resp.cost_usd;
        last_provider = resp.provider.clone();
        last_model = resp.model.clone();

        if resp.tool_calls.is_empty() {
            final_text = resp.content.unwrap_or_default();
            // When running in deterministic simulation mode (no LLM key), run qualify + draft deterministically!
            if resp.provider == "simulation" && executed.is_empty() {
                let q = execute_tool(
                    &state.http,
                    &state.config,
                    &state.ai,
                    &state.pool,
                    &org_id,
                    &cfg,
                    "agent_simulation",
                    "qualify_opportunity",
                    json!({ "lead_id": body.lead_id }),
                )
                .await?;
                executed.push(json!({ "tool": "qualify_opportunity", "result": q }));

                let d = execute_tool(
                    &state.http,
                    &state.config,
                    &state.ai,
                    &state.pool,
                    &org_id,
                    &cfg,
                    "agent_simulation",
                    "draft_message",
                    json!({ "lead_id": body.lead_id, "goal": "primeiro contato consultivo" }),
                )
                .await?;
                if let Some(txt) = d["draft"].as_str() {
                    final_text = txt.to_string();
                }
                executed.push(json!({ "tool": "draft_message", "result": d }));
            }
            break;
        }

        messages.push(AiMessage {
            role: "assistant".to_string(),
            content: resp.content.clone(),
            tool_call_id: None,
            tool_calls: Some(resp.tool_calls.clone()),
        });

        for call in resp.tool_calls {
            let args: Value = serde_json::from_str(&call.function.arguments).unwrap_or(json!({}));
            let tool_out = match execute_tool(
                &state.http,
                &state.config,
                &state.ai,
                &state.pool,
                &org_id,
                &cfg,
                "agent",
                &call.function.name,
                args,
            )
            .await
            {
                Ok(v) => v,
                Err(e) => json!({ "error": e.to_string() }),
            };
            executed.push(json!({ "tool": call.function.name, "result": tool_out }));
            messages.push(AiMessage::tool(call.id, tool_out.to_string()));
        }
    }

    Ok(Json(json!({
        "ok": true,
        "provider": last_provider,
        "model": last_model,
        "tokens_used": total_tokens,
        "cost_usd": total_cost,
        "tool_calls": executed,
        "response": final_text
    })))
}

#[derive(Deserialize)]
struct DraftBody {
    lead_id: Uuid,
    goal: Option<String>,
}

async fn draft_message_route(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<DraftBody>,
) -> AppResult<Json<Value>> {
    let org_id = authorize(&headers, &state.config)?;
    let cfg = ensure_agent_config(&state.pool, &state.config, &org_id).await?;
    let res = execute_tool(
        &state.http,
        &state.config,
        &state.ai,
        &state.pool,
        &org_id,
        &cfg,
        "api",
        "draft_message",
        json!({ "lead_id": body.lead_id, "goal": body.goal.unwrap_or_else(|| "abrir conversa".into()) }),
    )
    .await?;
    Ok(Json(json!({ "ok": true, "draft": res })))
}

async fn send_message_route(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<SendMessageRequest>,
) -> AppResult<Json<Value>> {
    let org_id = authorize(&headers, &state.config)?;
    let cfg = ensure_agent_config(&state.pool, &state.config, &org_id).await?;
    let out = send_message(
        &state.http,
        &state.config,
        &state.pool,
        &org_id,
        &cfg.autonomy_mode,
        cfg.simulation_mode,
        &body,
    )
    .await?;
    Ok(Json(json!({ "ok": true, "outcome": out })))
}

async fn list_followups(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let org_id = authorize(&headers, &state.config)?;
    let items: Vec<FollowUpTask> = sqlx::query_as(
        "SELECT * FROM elo_followups WHERE organization_id = $1 ORDER BY scheduled_at ASC LIMIT 100",
    )
    .bind(&org_id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(json!({ "ok": true, "followups": items })))
}

#[derive(Deserialize)]
struct CreateFollowUpBody {
    lead_id: Uuid,
    hours_from_now: Option<i64>,
    channel: Option<String>,
    context_hint: Option<String>,
    draft_message: Option<String>,
}

async fn create_followup(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateFollowUpBody>,
) -> AppResult<Json<Value>> {
    let org_id = authorize(&headers, &state.config)?;
    let when = Utc::now() + ChronoDuration::hours(body.hours_from_now.unwrap_or(24).clamp(1, 720));
    let id = schedule_followup(
        &state.pool,
        &org_id,
        body.lead_id,
        when,
        body.channel.as_deref().unwrap_or("whatsapp"),
        body.context_hint.as_deref(),
        body.draft_message.as_deref(),
        None,
    )
    .await?;
    Ok(Json(json!({ "ok": true, "followup_id": id, "scheduled_at": when })))
}

async fn dashboard_metrics(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let org_id = authorize(&headers, &state.config)?;
    let metrics = get_metrics(&state.pool, &org_id).await?;
    Ok(Json(json!({ "ok": true, "metrics": metrics })))
}

#[derive(Deserialize)]
struct WaVerifyQuery {
    #[serde(rename = "hub.mode")]
    mode: Option<String>,
    #[serde(rename = "hub.verify_token")]
    verify_token: Option<String>,
    #[serde(rename = "hub.challenge")]
    challenge: Option<String>,
}

async fn whatsapp_verify(
    State(state): State<AppState>,
    Query(q): Query<WaVerifyQuery>,
) -> Result<String, StatusCode> {
    let expected = state.config.whatsapp_verify_token.as_deref().unwrap_or("");
    if q.mode.as_deref() == Some("subscribe")
        && !expected.is_empty()
        && q.verify_token.as_deref() == Some(expected)
    {
        Ok(q.challenge.unwrap_or_default())
    } else {
        Err(StatusCode::FORBIDDEN)
    }
}

async fn whatsapp_inbound(
    State(state): State<AppState>,
    Json(payload): Json<Value>,
) -> AppResult<Json<Value>> {
    let msg_obj = &payload["entry"][0]["changes"][0]["value"]["messages"][0];
    let from = msg_obj["from"].as_str().unwrap_or("");
    let text = msg_obj["text"]["body"].as_str().unwrap_or("");
    let wa_id = msg_obj["id"].as_str();

    if from.is_empty() || text.is_empty() {
        return Ok(Json(json!({ "ok": true, "ignored": true })));
    }

    let intent = detect_intent(text);
    let lead: Option<EloLead> = sqlx::query_as(
        "SELECT * FROM elo_leads WHERE whatsapp = $1 OR phone = $1 ORDER BY updated_at DESC LIMIT 1",
    )
    .bind(from)
    .fetch_optional(&state.pool)
    .await?;

    if let Some(lead) = lead {
        let _ = insert_conversation(
            &state.pool,
            &lead.organization_id,
            lead.id,
            "inbound",
            "whatsapp",
            text,
            "delivered",
            wa_id,
            wa_id,
            None,
            None,
            None,
            json!({ "intent": intent }),
        )
        .await;

        if intent["should_optout"].as_bool() == Some(true) {
            let _ = record_optout(&state.pool, &lead.organization_id, lead.id, text).await;
        } else if intent["should_escalate"].as_bool() == Some(true) {
            let _ = sqlx::query(
                "UPDATE elo_leads SET stage = 'hot', intent = 'meeting', updated_at = NOW() WHERE id = $1",
            )
            .bind(lead.id)
            .execute(&state.pool)
            .await;
        }
    }

    Ok(Json(json!({ "ok": true, "intent": intent })))
}

/// Inbound webhook for lightweight Go/whatsmeow WuzAPI (`POST /api/v1/webhooks/wuzapi`).
/// Supports both plain text and extendedTextMessage payloads.
async fn wuzapi_inbound(
    State(state): State<AppState>,
    Json(payload): Json<Value>,
) -> AppResult<Json<Value>> {
    let event = &payload["event"];
    let info = &event["Info"];
    let is_from_me = info["IsFromMe"].as_bool().unwrap_or(false);
    if is_from_me {
        return Ok(Json(json!({ "ok": true, "ignored": true, "reason": "from_me" })));
    }

    let raw_sender = info["Sender"]
        .as_str()
        .or_else(|| info["Chat"].as_str())
        .unwrap_or("");
    let from: String = raw_sender
        .split('@')
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();

    let msg = &event["Message"];
    let text = msg["conversation"]
        .as_str()
        .or_else(|| msg["extendedTextMessage"]["text"].as_str())
        .unwrap_or("")
        .trim();
    let msg_id = info["ID"].as_str();

    if from.is_empty() || text.is_empty() {
        return Ok(Json(json!({ "ok": true, "ignored": true })));
    }

    let intent = detect_intent(text);
    let lead: Option<EloLead> = sqlx::query_as(
        "SELECT * FROM elo_leads WHERE whatsapp = $1 OR phone = $1 ORDER BY updated_at DESC LIMIT 1",
    )
    .bind(&from)
    .fetch_optional(&state.pool)
    .await?;

    if let Some(lead) = lead {
        let _ = insert_conversation(
            &state.pool,
            &lead.organization_id,
            lead.id,
            "inbound",
            "whatsapp",
            text,
            "delivered",
            msg_id,
            msg_id,
            None,
            None,
            None,
            json!({ "provider": "wuzapi", "intent": intent }),
        )
        .await;

        if intent["should_optout"].as_bool() == Some(true) {
            let _ = record_optout(&state.pool, &lead.organization_id, lead.id, text).await;
        } else if intent["should_escalate"].as_bool() == Some(true) {
            let _ = sqlx::query(
                "UPDATE elo_leads SET stage = 'hot', intent = 'meeting', updated_at = NOW() WHERE id = $1",
            )
            .bind(lead.id)
            .execute(&state.pool)
            .await;
        }
    }

    Ok(Json(json!({ "ok": true, "provider": "wuzapi", "intent": intent })))
}

fn wuzapi_creds(config: &Config) -> Option<(&str, &str)> {
    match (
        config.wuzapi_base_url.as_deref(),
        config.wuzapi_user_token.as_deref(),
    ) {
        (Some(base), Some(token)) if !base.is_empty() && !token.is_empty() => Some((base, token)),
        _ => None,
    }
}

async fn wuzapi_status(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let _org_id = authorize(&headers, &state.config)?;
    let Some((base_url, token)) = wuzapi_creds(&state.config) else {
        return Ok(Json(json!({
            "ok": true,
            "configured": false,
            "connected": false,
            "logged_in": false,
            "error": "Defina WUZAPI_BASE_URL e WUZAPI_USER_TOKEN no ambiente."
        })));
    };

    let url = format!("{}/session/status", base_url.trim_end_matches('/'));
    let resp = state.http.get(&url).header("token", token).send().await;
    match resp {
        Ok(r) if r.status().is_success() => {
            let body: Value = r.json().await.unwrap_or_else(|_| json!({}));
            let data = body.get("data").unwrap_or(&body);
            let connected = data["connected"].as_bool().unwrap_or(false);
            let logged_in = data["loggedIn"].as_bool().unwrap_or(false);
            Ok(Json(json!({
                "ok": true,
                "configured": true,
                "connected": connected,
                "logged_in": logged_in
            })))
        }
        Ok(r) => {
            let status = r.status();
            let text = r.text().await.unwrap_or_default();
            Ok(Json(json!({
                "ok": true,
                "configured": true,
                "connected": false,
                "logged_in": false,
                "error": format!("WuzAPI HTTP {status}: {text}")
            })))
        }
        Err(e) => Ok(Json(json!({
            "ok": true,
            "configured": true,
            "connected": false,
            "logged_in": false,
            "error": format!("Falha ao conectar no WuzAPI: {e}")
        }))),
    }
}

async fn wuzapi_qr(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let _org_id = authorize(&headers, &state.config)?;
    let Some((base_url, token)) = wuzapi_creds(&state.config) else {
        return Err(AppError::BadRequest(
            "Defina WUZAPI_BASE_URL e WUZAPI_USER_TOKEN no ambiente.".to_string(),
        ));
    };

    let base = base_url.trim_end_matches('/');

    // 1. Check if already logged in
    if let Ok(r) = state
        .http
        .get(format!("{base}/session/status"))
        .header("token", token)
        .send()
        .await
    {
        if r.status().is_success() {
            let body: Value = r.json().await.unwrap_or_else(|_| json!({}));
            let data = body.get("data").unwrap_or(&body);
            if data["loggedIn"].as_bool() == Some(true) {
                return Ok(Json(json!({
                    "ok": true,
                    "connected": true,
                    "logged_in": true,
                    "qr_code": Value::Null
                })));
            }
            // 2. Connect if not connected yet
            if data["connected"].as_bool() != Some(true) {
                let _ = state
                    .http
                    .post(format!("{base}/session/connect"))
                    .header("token", token)
                    .json(&json!({ "Subscribe": ["Message"], "Immediate": false }))
                    .send()
                    .await;
                tokio::time::sleep(std::time::Duration::from_millis(800)).await;
            }
        }
    }

    // 3. Fetch QR code
    let qr_resp = state
        .http
        .get(format!("{base}/session/qr"))
        .header("token", token)
        .send()
        .await?;

    if !qr_resp.status().is_success() {
        let status = qr_resp.status();
        let text = qr_resp.text().await.unwrap_or_default();
        return Err(AppError::internal(format!(
            "WuzAPI /session/qr retornou HTTP {status}: {text}"
        )));
    }

    let body: Value = qr_resp.json().await.unwrap_or_else(|_| json!({}));
    let data = body.get("data").unwrap_or(&body);
    let qr_code = data["QRCode"]
        .as_str()
        .or_else(|| data["qr"].as_str())
        .or_else(|| body["QRCode"].as_str())
        .filter(|s| !s.is_empty());

    Ok(Json(json!({
        "ok": true,
        "connected": true,
        "logged_in": false,
        "qr_code": qr_code
    })))
}

async fn wuzapi_disconnect(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let _org_id = authorize(&headers, &state.config)?;
    let Some((base_url, token)) = wuzapi_creds(&state.config) else {
        return Err(AppError::BadRequest(
            "Defina WUZAPI_BASE_URL e WUZAPI_USER_TOKEN no ambiente.".to_string(),
        ));
    };

    let url = format!("{}/session/disconnect", base_url.trim_end_matches('/'));
    let resp = state.http.post(&url).header("token", token).send().await?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(AppError::internal(format!(
            "WuzAPI /session/disconnect retornou HTTP {status}: {text}"
        )));
    }

    Ok(Json(json!({ "ok": true, "disconnected": true })))
}
