use crate::{
    ai::{enforce_sdr_style, AiCompletionRequest, AiMessage, AiRouter, ToolDefinition, ToolFunctionDef},
    comms::{schedule_followup, send_message, SendMessageRequest},
    config::Config,
    error::{AppError, AppResult},
    models::{AgentConfig, EloLead, MetricsSnapshot, QualificationResult},
    prospecting::{is_priority_cnae, lookup_brasilapi_cnpj, upsert_lead},
};
use chrono::{Duration as ChronoDuration, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;
use std::time::Instant;
use uuid::Uuid;

/// Returns JSON schemas for all 13 real Elo Sales agent tools.
pub fn tool_definitions() -> Vec<ToolDefinition> {
    vec![
        def("search_leads", "Busca leads de corretores imobiliários por UF, cidade, estágio ou tipo (pj/pf).", json!({
            "type": "object",
            "properties": {
                "state": { "type": "string" },
                "city": { "type": "string" },
                "person_type": { "type": "string", "enum": ["pj", "pf"] },
                "stage": { "type": "string" },
                "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
            }
        })),
        def("enrich_lead", "Enriquece dados comerciais de um lead PJ via BrasilAPI com cache.", json!({
            "type": "object",
            "required": ["lead_id"],
            "properties": { "lead_id": { "type": "string" } }
        })),
        def("qualify_opportunity", "Calcula score (0-100) e estágio comercial de um lead.", json!({
            "type": "object",
            "required": ["lead_id"],
            "properties": { "lead_id": { "type": "string" } }
        })),
        def("get_conversation_history", "Consulta o histórico de mensagens de um lead.", json!({
            "type": "object",
            "required": ["lead_id"],
            "properties": {
                "lead_id": { "type": "string" },
                "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
            }
        })),
        def("search_elo_knowledge", "Consulta a base de conhecimento verificada sobre o aplicativo Elo (anti-alucinação).", json!({
            "type": "object",
            "required": ["query"],
            "properties": { "query": { "type": "string" } }
        })),
        def("draft_message", "Elabora uma mensagem curta (<=180 caracteres) e natural com apenas 1 pergunta.", json!({
            "type": "object",
            "required": ["lead_id"],
            "properties": {
                "lead_id": { "type": "string" },
                "goal": { "type": "string" }
            }
        })),
        def("send_authorized_message", "Envia mensagem autorizada respeitando modo de autonomia, simulação e opt-out LGPD.", json!({
            "type": "object",
            "required": ["lead_id", "channel", "body"],
            "properties": {
                "lead_id": { "type": "string" },
                "channel": { "type": "string", "enum": ["whatsapp", "email", "webhook", "simulation"] },
                "body": { "type": "string" },
                "human_approved": { "type": "boolean" }
            }
        })),
        def("schedule_followup", "Agenda um follow-up contextualizado na fila persistente.", json!({
            "type": "object",
            "required": ["lead_id", "hours_from_now", "channel"],
            "properties": {
                "lead_id": { "type": "string" },
                "hours_from_now": { "type": "integer", "minimum": 1, "maximum": 720 },
                "channel": { "type": "string" },
                "context_hint": { "type": "string" }
            }
        })),
        def("update_crm", "Atualiza estágio, intenção ou memória persistente do lead.", json!({
            "type": "object",
            "required": ["lead_id"],
            "properties": {
                "lead_id": { "type": "string" },
                "stage": { "type": "string" },
                "intent": { "type": "string" },
                "memory_note": { "type": "string" }
            }
        })),
        def("detect_commercial_intent", "Classifica intenção de compra/resposta de um texto recebido.", json!({
            "type": "object",
            "required": ["text"],
            "properties": { "text": { "type": "string" } }
        })),
        def("escalate_hot_lead", "Encaminha lead quente para atendimento humano.", json!({
            "type": "object",
            "required": ["lead_id", "reason"],
            "properties": {
                "lead_id": { "type": "string" },
                "reason": { "type": "string" }
            }
        })),
        def("record_optout", "Registra recusa (LGPD) e bloqueia novos contatos permanentemente.", json!({
            "type": "object",
            "required": ["lead_id", "reason"],
            "properties": {
                "lead_id": { "type": "string" },
                "reason": { "type": "string" }
            }
        })),
        def("get_metrics", "Consulta métricas consolidadas de funil, envios e consumo de IA.", json!({
            "type": "object",
            "properties": {}
        })),
    ]
}

fn def(name: &str, description: &str, parameters: Value) -> ToolDefinition {
    ToolDefinition {
        r#type: "function".to_string(),
        function: ToolFunctionDef {
            name: name.to_string(),
            description: description.to_string(),
            parameters,
        },
    }
}

/// Executes a named tool with validation, permission/LGPD checks, and audit logging.
#[allow(clippy::too_many_arguments)]
pub async fn execute_tool(
    http: &reqwest::Client,
    config: &Config,
    ai: &AiRouter,
    pool: &PgPool,
    org_id: &str,
    agent_cfg: &AgentConfig,
    actor: &str,
    tool_name: &str,
    args: Value,
) -> AppResult<Value> {
    let started = Instant::now();
    let lead_id_opt = args
        .get("lead_id")
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok());

    let result = match tool_name {
        "search_leads" => tool_search_leads(pool, org_id, &args).await,
        "enrich_lead" => {
            let lid = require_lead_id(&args)?;
            tool_enrich_lead(http, config, pool, org_id, lid).await
        }
        "qualify_opportunity" => {
            let lid = require_lead_id(&args)?;
            qualify_lead(pool, org_id, lid).await.map(|q| json!(q))
        }
        "get_conversation_history" => {
            let lid = require_lead_id(&args)?;
            let limit = args["limit"].as_i64().unwrap_or(20).clamp(1, 50);
            let msgs: Vec<crate::models::ConversationMessage> = sqlx::query_as(
                "SELECT * FROM elo_conversations WHERE organization_id = $1 AND lead_id = $2 ORDER BY created_at DESC LIMIT $3",
            )
            .bind(org_id)
            .bind(lid)
            .bind(limit)
            .fetch_all(pool)
            .await?;
            Ok(json!({ "messages": msgs }))
        }
        "search_elo_knowledge" => {
            let q = args["query"].as_str().unwrap_or("").trim();
            tool_search_knowledge(pool, org_id, q).await
        }
        "draft_message" => {
            let lid = require_lead_id(&args)?;
            let goal = args["goal"].as_str().unwrap_or("abrir conversa consultiva");
            tool_draft_message(ai, pool, org_id, agent_cfg, lid, goal).await
        }
        "send_authorized_message" => {
            let lid = require_lead_id(&args)?;
            let channel = args["channel"].as_str().unwrap_or("simulation").to_string();
            let body = args["body"].as_str().unwrap_or("").trim().to_string();
            if body.is_empty() {
                Err(AppError::BadRequest("campo 'body' obrigatório".to_string()))
            } else {
                let human_approved = args["human_approved"].as_bool().unwrap_or(false);
                let out = send_message(
                    http,
                    config,
                    pool,
                    org_id,
                    &agent_cfg.autonomy_mode,
                    agent_cfg.simulation_mode,
                    &SendMessageRequest {
                        lead_id: lid,
                        channel,
                        body,
                        idempotency_key: None,
                        ai_model: None,
                        tokens_used: None,
                        cost_usd: None,
                        human_approved,
                    },
                )
                .await?;
                Ok(json!(out))
            }
        }
        "schedule_followup" => {
            let lid = require_lead_id(&args)?;
            let hours = args["hours_from_now"].as_i64().unwrap_or(24).clamp(1, 720);
            let channel = args["channel"].as_str().unwrap_or("whatsapp");
            let hint = args["context_hint"].as_str();
            let when = Utc::now() + ChronoDuration::hours(hours);
            let id = schedule_followup(pool, org_id, lid, when, channel, hint, None, None).await?;
            Ok(json!({ "followup_id": id, "scheduled_at": when }))
        }
        "update_crm" => {
            let lid = require_lead_id(&args)?;
            tool_update_crm(pool, org_id, lid, &args).await
        }
        "detect_commercial_intent" => {
            let text = args["text"].as_str().unwrap_or("");
            Ok(detect_intent(text))
        }
        "escalate_hot_lead" => {
            let lid = require_lead_id(&args)?;
            let reason = args["reason"].as_str().unwrap_or("interesse comercial alto");
            let lead: EloLead = sqlx::query_as(
                r#"
                UPDATE elo_leads
                SET stage = 'escalated',
                    intent = 'meeting',
                    agent_memory = agent_memory || jsonb_build_object('escalated_reason', $3::text, 'escalated_at', NOW()::text),
                    updated_at = NOW()
                WHERE id = $1 AND organization_id = $2
                RETURNING *
                "#,
            )
            .bind(lid)
            .bind(org_id)
            .bind(reason)
            .fetch_one(pool)
            .await?;
            Ok(json!({ "escalated": true, "lead_id": lead.id, "stage": lead.stage, "reason": reason }))
        }
        "record_optout" => {
            let lid = require_lead_id(&args)?;
            let reason = args["reason"].as_str().unwrap_or("solicitado pelo lead");
            record_optout(pool, org_id, lid, reason).await
        }
        "get_metrics" => get_metrics(pool, org_id).await.map(|m| json!(m)),
        other => Err(AppError::BadRequest(format!("ferramenta desconhecida: {other}"))),
    };

    let duration_ms = started.elapsed().as_millis() as i32;
    let (status, output_json) = match &result {
        Ok(v) => ("ok", v.clone()),
        Err(AppError::Forbidden(m)) => ("denied", json!({ "error": m })),
        Err(e) => ("error", json!({ "error": e.to_string() })),
    };

    let _ = sqlx::query(
        r#"
        INSERT INTO elo_tool_audit_logs (
            organization_id, lead_id, tool_name, input_json, output_json, status, duration_ms, actor
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        "#,
    )
    .bind(org_id)
    .bind(lead_id_opt)
    .bind(tool_name)
    .bind(&args)
    .bind(&output_json)
    .bind(status)
    .bind(duration_ms)
    .bind(actor)
    .execute(pool)
    .await;

    result
}

fn require_lead_id(args: &Value) -> AppResult<Uuid> {
    args.get("lead_id")
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(|| AppError::BadRequest("campo 'lead_id' UUID inválido ou ausente".to_string()))
}

async fn tool_search_leads(pool: &PgPool, org_id: &str, args: &Value) -> AppResult<Value> {
    let limit = args["limit"].as_i64().unwrap_or(20).clamp(1, 50);
    let state = args["state"].as_str().map(|s| s.trim().to_uppercase());
    let stage = args["stage"].as_str().map(|s| s.trim().to_lowercase());
    let person_type = args["person_type"].as_str().map(|s| s.trim().to_lowercase());

    let leads: Vec<EloLead> = sqlx::query_as(
        r#"
        SELECT * FROM elo_leads
        WHERE organization_id = $1
          AND ($2::text IS NULL OR state = $2)
          AND ($3::text IS NULL OR stage = $3)
          AND ($4::text IS NULL OR person_type = $4)
        ORDER BY score DESC, updated_at DESC
        LIMIT $5
        "#,
    )
    .bind(org_id)
    .bind(state)
    .bind(stage)
    .bind(person_type)
    .bind(limit)
    .fetch_all(pool)
    .await?;

    Ok(json!({ "count": leads.len(), "leads": leads }))
}

async fn tool_enrich_lead(
    http: &reqwest::Client,
    config: &Config,
    pool: &PgPool,
    org_id: &str,
    lead_id: Uuid,
) -> AppResult<Value> {
    let lead: EloLead =
        sqlx::query_as("SELECT * FROM elo_leads WHERE id = $1 AND organization_id = $2")
            .bind(lead_id)
            .bind(org_id)
            .fetch_optional(pool)
            .await?
            .ok_or_else(|| AppError::NotFound("lead não encontrado".to_string()))?;

    let Some(cnpj) = lead.cnpj.as_deref() else {
        return Ok(json!({
            "enriched": false,
            "reason": "lead PF/autônomo sem CNPJ — enriquecimento BrasilAPI não aplicável"
        }));
    };

    let enriched_input = lookup_brasilapi_cnpj(http, config, pool, org_id, cnpj).await?;
    let updated = upsert_lead(pool, org_id, &enriched_input).await?;
    Ok(json!({ "enriched": true, "lead": updated }))
}

/// Deterministic qualification scoring (saves AI tokens!).
pub async fn qualify_lead(
    pool: &PgPool,
    org_id: &str,
    lead_id: Uuid,
) -> AppResult<QualificationResult> {
    let lead: EloLead =
        sqlx::query_as("SELECT * FROM elo_leads WHERE id = $1 AND organization_id = $2")
            .bind(lead_id)
            .bind(org_id)
            .fetch_optional(pool)
            .await?
            .ok_or_else(|| AppError::NotFound("lead não encontrado".to_string()))?;

    if lead.do_not_contact {
        return Ok(QualificationResult {
            score: 0,
            stage: "opt_out".to_string(),
            reasons: vec!["lead em opt-out/LGPD".to_string()],
            is_broker_cnae: is_priority_cnae(lead.cnae.as_deref()),
            has_contact_channel: false,
            person_type: lead.person_type,
        });
    }

    let mut score = 0i32;
    let mut reasons = Vec::new();
    let is_broker_cnae = is_priority_cnae(lead.cnae.as_deref());

    if is_broker_cnae {
        score += 35;
        reasons.push(format!("CNAE prioritário ({})", lead.cnae.as_deref().unwrap_or("")));
    }
    if lead.creci.as_deref().is_some_and(|s| !s.is_empty()) {
        score += 25;
        reasons.push("CRECI identificado".to_string());
    }
    if lead
        .registration_status
        .as_deref()
        .is_some_and(|s| s.to_uppercase().contains("ATIV"))
    {
        score += 15;
        reasons.push("situação cadastral ativa".to_string());
    }

    let has_whatsapp = lead.whatsapp.as_deref().is_some_and(|s| !s.is_empty());
    let has_phone = lead.phone.as_deref().is_some_and(|s| !s.is_empty());
    let has_email = lead.email.as_deref().is_some_and(|s| !s.is_empty());
    let has_contact_channel = has_whatsapp || has_phone || has_email;

    if has_whatsapp {
        score += 15;
        reasons.push("possui WhatsApp".to_string());
    } else if has_phone {
        score += 10;
        reasons.push("possui telefone".to_string());
    }
    if has_email {
        score += 10;
        reasons.push("possui e-mail".to_string());
    }
    if lead.city.is_some() && lead.state.is_some() {
        score += 5;
        reasons.push("localização completa".to_string());
    }

    score = score.clamp(0, 100);
    let stage = if score >= 75 {
        "hot"
    } else if score >= 45 {
        "qualified"
    } else if has_contact_channel {
        "enriched"
    } else {
        "disqualified"
    }
    .to_string();

    sqlx::query("UPDATE elo_leads SET score = $3, stage = $4, updated_at = NOW() WHERE id = $1 AND organization_id = $2")
        .bind(lead_id)
        .bind(org_id)
        .bind(score)
        .bind(&stage)
        .execute(pool)
        .await?;

    Ok(QualificationResult {
        score,
        stage,
        reasons,
        is_broker_cnae,
        has_contact_channel,
        person_type: lead.person_type,
    })
}

async fn tool_search_knowledge(pool: &PgPool, org_id: &str, query: &str) -> AppResult<Value> {
    let pattern = format!("%{}%", query.trim());
    let docs: Vec<crate::models::KnowledgeDocument> = sqlx::query_as(
        r#"
        SELECT * FROM elo_knowledge_documents
        WHERE organization_id = $1 AND active = true AND verified = true
          AND ($2 = '%%' OR title ILIKE $2 OR content ILIKE $2 OR category ILIKE $2)
        ORDER BY updated_at DESC
        LIMIT 5
        "#,
    )
    .bind(org_id)
    .bind(&pattern)
    .fetch_all(pool)
    .await?;

    Ok(json!({ "count": docs.len(), "documents": docs }))
}

async fn tool_draft_message(
    ai: &AiRouter,
    pool: &PgPool,
    org_id: &str,
    cfg: &AgentConfig,
    lead_id: Uuid,
    goal: &str,
) -> AppResult<Value> {
    let lead: EloLead =
        sqlx::query_as("SELECT * FROM elo_leads WHERE id = $1 AND organization_id = $2")
            .bind(lead_id)
            .bind(org_id)
            .fetch_optional(pool)
            .await?
            .ok_or_else(|| AppError::NotFound("lead não encontrado".to_string()))?;

    let kb = tool_search_knowledge(pool, org_id, "Elo").await?;
    let max_chars = cfg.max_message_chars.clamp(60, 280) as usize;

    let system_prompt = format!(
        "Você é o Elo Sales, um SDR humano, consultivo e objetivo para corretores imobiliários.\n\
        Personalidade: {}\nObjetivos: {}\n\
        REGRAS RÍGIDAS:\n\
        1. Máximo de {max_chars} caracteres.\n\
        2. Apenas UMA pergunta por mensagem.\n\
        3. NUNCA invente funcionalidades, benefícios ou preços do aplicativo Elo.\n\
        4. Use APENAS fatos verificados da base de conhecimento: {kb}\n\
        5. Responda apenas com o texto da mensagem em português do Brasil.",
        cfg.personality, cfg.goals
    );

    let lead_summary = format!(
        "Lead: {} | Empresa: {} | Tipo: {} | Cidade/UF: {}/{} | CNAE: {} | Objetivo: {}",
        lead.full_name.as_deref().unwrap_or("Corretor"),
        lead.company_name.as_deref().unwrap_or("-"),
        lead.person_type,
        lead.city.as_deref().unwrap_or("-"),
        lead.state.as_deref().unwrap_or("-"),
        lead.cnae.as_deref().unwrap_or("-"),
        goal
    );

    let resp = ai
        .complete(
            pool,
            org_id,
            &AiCompletionRequest {
                messages: vec![AiMessage::system(system_prompt), AiMessage::user(lead_summary)],
                tools: Vec::new(),
                max_tokens: cfg.max_tokens_per_msg.clamp(64, 512),
                temperature: 0.4,
                primary_model: Some(cfg.primary_model.clone()),
                fallback_model: cfg.fallback_model.clone(),
                openai_compat_base_url: cfg.openai_compat_base_url.clone(),
                daily_token_limit: cfg.daily_token_limit,
                daily_cost_limit_usd: cfg.daily_cost_limit_usd,
            },
        )
        .await?;

    let message = enforce_sdr_style(resp.content.as_deref().unwrap_or(""), max_chars);
    Ok(json!({
        "lead_id": lead_id,
        "draft": message,
        "chars": message.chars().count(),
        "provider": resp.provider,
        "model": resp.model,
        "cached": resp.cached,
        "total_tokens": resp.total_tokens,
        "cost_usd": resp.cost_usd
    }))
}

async fn tool_update_crm(
    pool: &PgPool,
    org_id: &str,
    lead_id: Uuid,
    args: &Value,
) -> AppResult<Value> {
    let stage = args.get("stage").and_then(|v| v.as_str());
    let intent = args.get("intent").and_then(|v| v.as_str());
    let memory_note = args.get("memory_note").and_then(|v| v.as_str());

    let updated: EloLead = sqlx::query_as(
        r#"
        UPDATE elo_leads
        SET stage = COALESCE($3, stage),
            intent = COALESCE($4, intent),
            agent_memory = CASE
                WHEN $5::text IS NOT NULL THEN agent_memory || jsonb_build_object('last_note', $5::text, 'updated_at', NOW()::text)
                ELSE agent_memory
            END,
            updated_at = NOW()
        WHERE id = $1 AND organization_id = $2
        RETURNING *
        "#,
    )
    .bind(lead_id)
    .bind(org_id)
    .bind(stage)
    .bind(intent)
    .bind(memory_note)
    .fetch_one(pool)
    .await?;

    Ok(json!({ "updated": true, "lead": updated }))
}

/// Fast deterministic intent detection (avoids unnecessary AI calls!).
pub fn detect_intent(text: &str) -> Value {
    let t = text.to_lowercase();
    let (intent, confidence, should_escalate, should_optout) =
        if ["sair", "parar", "não me mande", "nao me mande", "remover", "bloquear", "cancelar", "pare", "stop"]
            .iter()
            .any(|k| t.contains(k))
        {
            ("opt_out", 0.95, false, true)
        } else if ["agendar", "reunião", "reuniao", "demonstração", "demonstracao", "demo", "ligar", "call", "quero testar"]
            .iter()
            .any(|k| t.contains(k))
        {
            ("meeting", 0.90, true, false)
        } else if ["interesse", "quero saber", "como funciona", "pode mandar", "sim", "legal", "manda mais"]
            .iter()
            .any(|k| t.contains(k))
        {
            ("interested", 0.80, false, false)
        } else if ["agora não", "agora nao", "mês que vem", "mes que vem", "depois", "ocupado"]
            .iter()
            .any(|k| t.contains(k))
        {
            ("not_now", 0.78, false, false)
        } else if ["caro", "já uso", "ja uso", "não preciso", "nao preciso", "preço", "preco"]
            .iter()
            .any(|k| t.contains(k))
        {
            ("objection", 0.72, false, false)
        } else {
            ("curious", 0.45, false, false)
        };

    json!({
        "intent": intent,
        "confidence": confidence,
        "should_escalate": should_escalate,
        "should_optout": should_optout,
        "method": "deterministic"
    })
}

pub async fn record_optout(
    pool: &PgPool,
    org_id: &str,
    lead_id: Uuid,
    reason: &str,
) -> AppResult<Value> {
    let lead: EloLead = sqlx::query_as(
        r#"
        UPDATE elo_leads
        SET do_not_contact = true,
            stage = 'opt_out',
            intent = 'opt_out',
            opt_out_reason = $3,
            opt_out_at = NOW(),
            updated_at = NOW()
        WHERE id = $1 AND organization_id = $2
        RETURNING *
        "#,
    )
    .bind(lead_id)
    .bind(org_id)
    .bind(reason)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::NotFound("lead não encontrado".to_string()))?;

    // Cancel pending follow-ups immediately
    let _ = sqlx::query(
        "UPDATE elo_followups SET status = 'cancelled', updated_at = NOW() WHERE organization_id = $1 AND lead_id = $2 AND status = 'pending'",
    )
    .bind(org_id)
    .bind(lead_id)
    .execute(pool)
    .await;

    // Insert into global suppression list for every known identifier
    for (id_type, val) in [
        ("email", lead.email.as_deref()),
        ("phone", lead.phone.as_deref()),
        ("phone", lead.whatsapp.as_deref()),
        ("cnpj", lead.cnpj.as_deref()),
        ("cpf_hash", lead.cpf_hash.as_deref()),
        ("creci", lead.creci.as_deref()),
    ] {
        if let Some(v) = val.filter(|s| !s.is_empty()) {
            let _ = sqlx::query(
                r#"
                INSERT INTO elo_suppression_list (organization_id, identifier_type, identifier_value, reason, source)
                VALUES ($1, $2, $3, $4, 'agent_optout')
                ON CONFLICT (organization_id, identifier_type, identifier_value) DO NOTHING
                "#,
            )
            .bind(org_id)
            .bind(id_type)
            .bind(v)
            .bind(reason)
            .execute(pool)
            .await;
        }
    }

    Ok(json!({ "opted_out": true, "lead_id": lead_id, "reason": reason }))
}

pub async fn get_metrics(pool: &PgPool, org_id: &str) -> AppResult<MetricsSnapshot> {
    let today = Utc::now().date_naive();

    let lead_counts: (i64, i64, i64, i64) = sqlx::query_as(
        r#"
        SELECT
            COUNT(*)::bigint,
            COUNT(*) FILTER (WHERE stage IN ('qualified', 'contacted', 'replied', 'hot', 'escalated', 'converted'))::bigint,
            COUNT(*) FILTER (WHERE stage IN ('hot', 'escalated'))::bigint,
            COUNT(*) FILTER (WHERE do_not_contact = true)::bigint
        FROM elo_leads
        WHERE organization_id = $1
        "#,
    )
    .bind(org_id)
    .fetch_one(pool)
    .await?;

    let pending_followups: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM elo_followups WHERE organization_id = $1 AND status = 'pending'",
    )
    .bind(org_id)
    .fetch_one(pool)
    .await?;

    let msg_counts: (i64, i64) = sqlx::query_as(
        r#"
        SELECT
            COUNT(*) FILTER (WHERE status = 'simulated')::bigint,
            COUNT(*) FILTER (WHERE status IN ('sent', 'delivered'))::bigint
        FROM elo_conversations
        WHERE organization_id = $1
        "#,
    )
    .bind(org_id)
    .fetch_one(pool)
    .await?;

    let ai_counts: (Option<i64>, Option<f64>, Option<i64>, Option<i64>) = sqlx::query_as(
        r#"
        SELECT
            COALESCE(SUM(total_tokens), 0)::bigint,
            COALESCE(SUM(cost_usd), 0)::double precision,
            COALESCE(SUM(cache_hits), 0)::bigint,
            COALESCE(SUM(requests_count), 0)::bigint
        FROM elo_ai_usage
        WHERE organization_id = $1 AND usage_date = $2
        "#,
    )
    .bind(org_id)
    .bind(today)
    .fetch_one(pool)
    .await?;

    Ok(MetricsSnapshot {
        total_leads: lead_counts.0,
        qualified_leads: lead_counts.1,
        hot_leads: lead_counts.2,
        opt_out_leads: lead_counts.3,
        pending_followups,
        messages_simulated: msg_counts.0,
        messages_sent: msg_counts.1,
        ai_tokens_today: ai_counts.0.unwrap_or(0),
        ai_cost_today_usd: ai_counts.1.unwrap_or(0.0),
        ai_cache_hits_today: ai_counts.2.unwrap_or(0),
        ai_requests_today: ai_counts.3.unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intent_detection_handles_optout_and_meeting() {
        let opt = detect_intent("Por favor, pare de me mandar mensagens");
        assert_eq!(opt["intent"], "opt_out");
        assert_eq!(opt["should_optout"], true);

        let meet = detect_intent("Gostei, podemos agendar uma demo?");
        assert_eq!(meet["intent"], "meeting");
        assert_eq!(meet["should_escalate"], true);
    }

    #[test]
    fn exposes_all_13_agent_tools() {
        assert_eq!(tool_definitions().len(), 13);
    }
}
