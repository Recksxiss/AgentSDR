use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AutonomyMode {
    Manual,
    SemiAuto,
    Auto,
}

impl AutonomyMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            AutonomyMode::Manual => "manual",
            AutonomyMode::SemiAuto => "semi_auto",
            AutonomyMode::Auto => "auto",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "auto" => AutonomyMode::Auto,
            "semi_auto" => AutonomyMode::SemiAuto,
            _ => AutonomyMode::Manual,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct AgentConfig {
    pub organization_id: String,
    pub personality: String,
    pub goals: String,
    pub autonomy_mode: String,
    pub primary_provider: String,
    pub primary_model: String,
    pub fallback_provider: Option<String>,
    pub fallback_model: Option<String>,
    pub openai_compat_base_url: Option<String>,
    pub max_tokens_per_msg: i32,
    pub daily_token_limit: i64,
    pub daily_cost_limit_usd: f64,
    pub max_message_chars: i32,
    pub simulation_mode: bool,
    pub active: bool,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateAgentConfig {
    pub personality: Option<String>,
    pub goals: Option<String>,
    pub autonomy_mode: Option<String>,
    pub primary_provider: Option<String>,
    pub primary_model: Option<String>,
    pub fallback_provider: Option<String>,
    pub fallback_model: Option<String>,
    pub openai_compat_base_url: Option<String>,
    pub max_tokens_per_msg: Option<i32>,
    pub daily_token_limit: Option<i64>,
    pub daily_cost_limit_usd: Option<f64>,
    pub max_message_chars: Option<i32>,
    pub simulation_mode: Option<bool>,
    pub active: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct KnowledgeDocument {
    pub id: Uuid,
    pub organization_id: String,
    pub title: String,
    pub category: String,
    pub content: String,
    pub tags: Vec<String>,
    pub verified: bool,
    pub active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateKnowledgeDocument {
    pub title: String,
    #[serde(default = "default_category")]
    pub category: String,
    pub content: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default = "default_true")]
    pub verified: bool,
}

fn default_category() -> String {
    "produto".to_string()
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct EloLead {
    pub id: Uuid,
    pub organization_id: String,
    pub person_type: String,
    pub full_name: Option<String>,
    pub company_name: Option<String>,
    pub cnpj: Option<String>,
    pub cpf_hash: Option<String>,
    pub creci: Option<String>,
    pub cnae: Option<String>,
    pub city: Option<String>,
    pub state: Option<String>,
    pub neighborhood: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub whatsapp: Option<String>,
    pub registration_status: Option<String>,
    pub source: String,
    pub dedup_key: String,
    pub score: i32,
    pub stage: String,
    pub intent: String,
    pub do_not_contact: bool,
    pub opt_out_reason: Option<String>,
    pub opt_out_at: Option<DateTime<Utc>>,
    pub raw_metadata: Value,
    pub agent_memory: Value,
    pub external_crm_id: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NewLeadInput {
    pub person_type: Option<String>,
    pub full_name: Option<String>,
    pub company_name: Option<String>,
    pub cnpj: Option<String>,
    pub cpf: Option<String>,
    pub creci: Option<String>,
    pub cnae: Option<String>,
    pub city: Option<String>,
    pub state: Option<String>,
    pub neighborhood: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub whatsapp: Option<String>,
    pub registration_status: Option<String>,
    pub source: Option<String>,
    pub raw_metadata: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ConversationMessage {
    pub id: Uuid,
    pub organization_id: String,
    pub lead_id: Uuid,
    pub direction: String,
    pub channel: String,
    pub body: String,
    pub status: String,
    pub idempotency_key: Option<String>,
    pub external_message_id: Option<String>,
    pub ai_model: Option<String>,
    pub tokens_used: Option<i32>,
    pub cost_usd: Option<f64>,
    pub metadata: Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct FollowUpTask {
    pub id: Uuid,
    pub organization_id: String,
    pub lead_id: Uuid,
    pub scheduled_at: DateTime<Utc>,
    pub status: String,
    pub channel: String,
    pub context_hint: Option<String>,
    pub draft_message: Option<String>,
    pub attempts: i32,
    pub max_attempts: i32,
    pub idempotency_key: Option<String>,
    pub last_error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ToolAuditLog {
    pub id: Uuid,
    pub organization_id: String,
    pub lead_id: Option<Uuid>,
    pub tool_name: String,
    pub input_json: Value,
    pub output_json: Value,
    pub status: String,
    pub duration_ms: i32,
    pub actor: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QualificationResult {
    pub score: i32,
    pub stage: String,
    pub reasons: Vec<String>,
    pub is_broker_cnae: bool,
    pub has_contact_channel: bool,
    pub person_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricsSnapshot {
    pub total_leads: i64,
    pub qualified_leads: i64,
    pub hot_leads: i64,
    pub opt_out_leads: i64,
    pub pending_followups: i64,
    pub messages_simulated: i64,
    pub messages_sent: i64,
    pub ai_tokens_today: i64,
    pub ai_cost_today_usd: f64,
    pub ai_cache_hits_today: i64,
    pub ai_requests_today: i64,
}
