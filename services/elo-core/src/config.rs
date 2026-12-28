use std::env;

#[derive(Debug, Clone)]
pub struct Config {
    pub bind_addr: String,
    pub database_url: String,
    pub db_max_connections: u32,
    pub migrations_dir: String,
    pub internal_secret: String,

    // Safety & autonomy kill switches
    pub simulation_mode: bool,
    pub auto_send_enabled: bool,
    pub worker_enabled: bool,
    pub worker_poll_ms: u64,
    pub worker_concurrency: usize,
    pub stale_lock_seconds: i64,

    // AI providers (provider-agnostic, priority: Groq -> Cloudflare Workers AI -> OpenAI-compat)
    pub groq_api_key: Option<String>,
    pub groq_model: String,
    pub cloudflare_account_id: Option<String>,
    pub cloudflare_ai_api_token: Option<String>,
    pub cloudflare_ai_model: String,
    pub openai_compat_base_url: Option<String>,
    pub openai_compat_api_key: Option<String>,
    pub openai_compat_model: String,
    pub ai_daily_token_limit: i64,
    pub ai_daily_cost_limit_usd: f64,
    pub ai_cache_ttl_seconds: i64,

    // Prospecting sources
    pub bigquery_project_id: Option<String>,
    pub bigquery_access_token: Option<String>,
    pub bigquery_credentials_json: Option<String>,
    pub bigquery_max_bytes_billed: i64,
    pub bigquery_daily_query_limit: i64,
    pub brasilapi_base_url: String,
    pub cnpj_public_base_url: Option<String>,

    // Communications
    pub whatsapp_api_token: Option<String>,
    pub whatsapp_phone_number_id: Option<String>,
    pub whatsapp_verify_token: Option<String>,
    pub wuzapi_base_url: Option<String>,
    pub wuzapi_user_token: Option<String>,
    pub email_webhook_url: Option<String>,
    pub email_from: Option<String>,
    pub webhook_signing_secret: Option<String>,
}

impl Config {
    pub fn from_env() -> Self {
        let _ = dotenvy::dotenv();

        Self {
            bind_addr: env_str("ELO_BIND_ADDR", "0.0.0.0:8080"),
            database_url: env_str(
                "DATABASE_URL",
                "postgres://agentsdr:change-me@localhost:5432/agentsdr",
            ),
            db_max_connections: env_parse("ELO_DB_MAX_CONNECTIONS", 6),
            migrations_dir: env_str("ELO_MIGRATIONS_DIR", "migrations"),
            internal_secret: env_str("ELO_INTERNAL_SECRET", ""),

            simulation_mode: env_bool("ELO_SIMULATION_MODE", true),
            auto_send_enabled: env_bool("ELO_AUTO_SEND_ENABLED", false),
            worker_enabled: env_bool("ELO_WORKER_ENABLED", true),
            worker_poll_ms: env_parse("ELO_WORKER_POLL_MS", 1500),
            worker_concurrency: env_parse("ELO_WORKER_CONCURRENCY", 2),
            stale_lock_seconds: env_parse("ELO_STALE_LOCK_SECONDS", 300),

            groq_api_key: env_opt("GROQ_API_KEY"),
            groq_model: env_str("GROQ_MODEL", "openai/gpt-oss-20b"),
            cloudflare_account_id: env_opt("CLOUDFLARE_ACCOUNT_ID"),
            cloudflare_ai_api_token: env_opt("CLOUDFLARE_AI_API_TOKEN"),
            cloudflare_ai_model: env_str("CLOUDFLARE_AI_MODEL", "@cf/openai/gpt-oss-20b"),
            openai_compat_base_url: env_opt("OPENAI_COMPAT_BASE_URL"),
            openai_compat_api_key: env_opt("OPENAI_COMPAT_API_KEY"),
            openai_compat_model: env_str("OPENAI_COMPAT_MODEL", "openai/gpt-oss-20b"),
            ai_daily_token_limit: env_parse("AI_DAILY_TOKEN_LIMIT", 500_000),
            ai_daily_cost_limit_usd: env_parse("AI_DAILY_COST_LIMIT_USD", 5.0),
            ai_cache_ttl_seconds: env_parse("ELO_AI_CACHE_TTL_SECONDS", 3600),

            bigquery_project_id: env_opt("BIGQUERY_PROJECT_ID"),
            bigquery_access_token: env_opt("BIGQUERY_ACCESS_TOKEN"),
            bigquery_credentials_json: env_opt("BIGQUERY_CREDENTIALS_JSON"),
            // Hard cap: 100 MB per query by default (safe for free tier 1 TB/month)
            bigquery_max_bytes_billed: env_parse("BIGQUERY_MAX_BYTES_BILLED", 104_857_600),
            bigquery_daily_query_limit: env_parse("BIGQUERY_DAILY_QUERY_LIMIT", 50),
            brasilapi_base_url: env_str("BRASILAPI_BASE_URL", "https://brasilapi.com.br/api"),
            cnpj_public_base_url: env_opt("CNPJ_PUBLIC_BASE_URL"),

            whatsapp_api_token: env_opt("WHATSAPP_CLOUD_API_TOKEN"),
            whatsapp_phone_number_id: env_opt("WHATSAPP_PHONE_NUMBER_ID"),
            whatsapp_verify_token: env_opt("WHATSAPP_VERIFY_TOKEN"),
            wuzapi_base_url: env_opt("WUZAPI_BASE_URL"),
            wuzapi_user_token: env_opt("WUZAPI_USER_TOKEN"),
            email_webhook_url: env_opt("EMAIL_WEBHOOK_URL"),
            email_from: env_opt("EMAIL_FROM"),
            webhook_signing_secret: env_opt("WEBHOOK_SIGNING_SECRET"),
        }
    }

    pub fn has_any_ai_provider(&self) -> bool {
        self.groq_api_key.is_some()
            || (self.cloudflare_account_id.is_some() && self.cloudflare_ai_api_token.is_some())
            || (self.openai_compat_base_url.is_some() && self.openai_compat_api_key.is_some())
    }
}

fn env_str(key: &str, default: &str) -> String {
    env::var(key)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| default.to_string())
}

fn env_opt(key: &str) -> Option<String> {
    env::var(key)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn env_bool(key: &str, default: bool) -> bool {
    match env::var(key).ok().map(|v| v.trim().to_lowercase()).as_deref() {
        Some("1" | "true" | "yes" | "on") => true,
        Some("0" | "false" | "no" | "off") => false,
        _ => default,
    }
}

fn env_parse<T: std::str::FromStr>(key: &str, default: T) -> T {
    env::var(key)
        .ok()
        .and_then(|v| v.trim().parse::<T>().ok())
        .unwrap_or(default)
}
