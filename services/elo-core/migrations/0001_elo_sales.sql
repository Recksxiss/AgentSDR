-- Elo Sales — migração inicial PostgreSQL 16+ / 18
-- Idempotente: CREATE TABLE IF NOT EXISTS / CREATE [UNIQUE] INDEX IF NOT EXISTS.
-- Todas as tabelas usam exclusivamente o prefixo `elo_` para não conflitar com o
-- allowlist OWNED_TABLES do drizzle-kit (drizzle.config.ts) nem com as tabelas
-- Prisma/Drizzle do AgentSDR compartilhadas no mesmo banco.
-- Aplicada por services/elo-core/src/db.rs::run_migrations (registro em _elo_migrations).
-- Não requer extensões: gen_random_uuid() é nativo desde o PostgreSQL 13.

-- ---------------------------------------------------------------------------
-- 1. Configuração do agente por organização
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS elo_agent_configs (
    organization_id         TEXT PRIMARY KEY,
    personality             TEXT NOT NULL DEFAULT 'Assistente comercial do Elo Sales: objetivo, cordial e factual. Responde somente com base em documentos verificados da base de conhecimento; nunca inventa preços, taxas, condições ou prazos.',
    goals                   TEXT NOT NULL DEFAULT 'Qualificar corretores imobiliários (PJ e PF), registrar interesse e agendar follow-ups contextuais, respeitando opt-out e modo de simulação.',
    autonomy_mode           TEXT NOT NULL DEFAULT 'manual'
                            CHECK (autonomy_mode IN ('manual', 'semi_auto', 'auto')),
    primary_provider        TEXT NOT NULL DEFAULT 'groq',
    primary_model           TEXT NOT NULL DEFAULT 'openai/gpt-oss-20b',
    fallback_provider       TEXT DEFAULT 'cloudflare_workers_ai',
    fallback_model          TEXT DEFAULT '@cf/openai/gpt-oss-20b',
    openai_compat_base_url  TEXT,
    max_tokens_per_msg      INTEGER NOT NULL DEFAULT 1024 CHECK (max_tokens_per_msg > 0),
    daily_token_limit       BIGINT NOT NULL DEFAULT 500000 CHECK (daily_token_limit > 0),
    daily_cost_limit_usd    DOUBLE PRECISION NOT NULL DEFAULT 5.0 CHECK (daily_cost_limit_usd >= 0),
    max_message_chars       INTEGER NOT NULL DEFAULT 180 CHECK (max_message_chars > 0),
    simulation_mode         BOOLEAN NOT NULL DEFAULT TRUE,
    active                  BOOLEAN NOT NULL DEFAULT TRUE,
    created_at              TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at              TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS elo_agent_configs_active_idx
    ON elo_agent_configs (active);

-- ---------------------------------------------------------------------------
-- 2. Base de conhecimento editável sobre o aplicativo Elo
--    Regra anti-alucinação: apenas documentos com verified = TRUE e active = TRUE
--    devem ser usados como contexto pelo agente.
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS elo_knowledge_documents (
    id               UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id  TEXT NOT NULL,
    title            TEXT NOT NULL CHECK (length(btrim(title)) > 0),
    category         TEXT NOT NULL DEFAULT 'produto',
    content          TEXT NOT NULL CHECK (length(btrim(content)) > 0),
    tags             TEXT[] NOT NULL DEFAULT '{}',
    verified         BOOLEAN NOT NULL DEFAULT FALSE,
    active           BOOLEAN NOT NULL DEFAULT TRUE,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at       TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS elo_knowledge_documents_org_active_verified_idx
    ON elo_knowledge_documents (organization_id, active, verified, category);
CREATE INDEX IF NOT EXISTS elo_knowledge_documents_tags_gin_idx
    ON elo_knowledge_documents USING GIN (tags);

-- ---------------------------------------------------------------------------
-- 3. Leads de corretores imobiliários (PJ com CNPJ / PF autônomo com CRECI)
--    CPF nunca é armazenado puro: apenas cpf_hash (SHA-256 com salt interno).
--    dedup_key é estável por organização e normalizada antes da inserção.
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS elo_leads (
    id                  UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id     TEXT NOT NULL,
    person_type         TEXT NOT NULL CHECK (person_type IN ('pj', 'pf')),
    full_name           TEXT,
    company_name        TEXT,
    cnpj                TEXT,
    cpf_hash            TEXT,
    creci               TEXT,
    cnae                TEXT,
    city                TEXT,
    state               TEXT,
    neighborhood        TEXT,
    email               TEXT,
    phone               TEXT,
    whatsapp            TEXT,
    registration_status TEXT,
    source              TEXT NOT NULL DEFAULT 'manual'
                        CHECK (source IN ('bigquery', 'cnpj_public', 'brasilapi', 'csv', 'xlsx', 'external_api', 'manual')),
    dedup_key           TEXT NOT NULL CHECK (length(btrim(dedup_key)) > 0),
    score               INTEGER NOT NULL DEFAULT 0 CHECK (score BETWEEN 0 AND 100),
    stage               TEXT NOT NULL DEFAULT 'new'
                        CHECK (stage IN ('new', 'enriched', 'qualified', 'contacted', 'replied', 'hot', 'escalated', 'converted', 'opt_out', 'disqualified')),
    intent              TEXT NOT NULL DEFAULT 'unknown'
                        CHECK (intent IN ('unknown', 'curious', 'interested', 'objection', 'meeting', 'not_now', 'opt_out')),
    do_not_contact      BOOLEAN NOT NULL DEFAULT FALSE,
    opt_out_reason      TEXT,
    opt_out_at          TIMESTAMPTZ,
    raw_metadata        JSONB NOT NULL DEFAULT '{}'::jsonb,
    agent_memory        JSONB NOT NULL DEFAULT '{}'::jsonb,
    external_crm_id     TEXT,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE UNIQUE INDEX IF NOT EXISTS elo_leads_org_dedup_key_uidx
    ON elo_leads (organization_id, dedup_key);
CREATE INDEX IF NOT EXISTS elo_leads_org_stage_score_idx
    ON elo_leads (organization_id, stage, score DESC);
CREATE INDEX IF NOT EXISTS elo_leads_org_source_idx
    ON elo_leads (organization_id, source, created_at DESC);
CREATE INDEX IF NOT EXISTS elo_leads_cnpj_idx
    ON elo_leads (cnpj) WHERE cnpj IS NOT NULL;
CREATE INDEX IF NOT EXISTS elo_leads_cpf_hash_idx
    ON elo_leads (cpf_hash) WHERE cpf_hash IS NOT NULL;
CREATE INDEX IF NOT EXISTS elo_leads_creci_idx
    ON elo_leads (creci) WHERE creci IS NOT NULL;
CREATE INDEX IF NOT EXISTS elo_leads_external_crm_id_idx
    ON elo_leads (external_crm_id) WHERE external_crm_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS elo_leads_do_not_contact_idx
    ON elo_leads (organization_id, updated_at DESC) WHERE do_not_contact = TRUE;

-- ---------------------------------------------------------------------------
-- 4. Histórico de mensagens por lead
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS elo_conversations (
    id                  UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id     TEXT NOT NULL,
    lead_id             UUID NOT NULL REFERENCES elo_leads (id) ON DELETE CASCADE,
    direction           TEXT NOT NULL CHECK (direction IN ('inbound', 'outbound', 'system')),
    channel             TEXT NOT NULL CHECK (channel IN ('whatsapp', 'email', 'webhook', 'simulation')),
    body                TEXT NOT NULL,
    status              TEXT NOT NULL DEFAULT 'draft'
                        CHECK (status IN ('draft', 'queued', 'simulated', 'sent', 'delivered', 'failed', 'blocked')),
    idempotency_key     TEXT,
    external_message_id TEXT,
    ai_model            TEXT,
    tokens_used         INTEGER,
    cost_usd            DOUBLE PRECISION,
    metadata            JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE UNIQUE INDEX IF NOT EXISTS elo_conversations_idempotency_key_uidx
    ON elo_conversations (idempotency_key) WHERE idempotency_key IS NOT NULL;
CREATE INDEX IF NOT EXISTS elo_conversations_lead_created_idx
    ON elo_conversations (lead_id, created_at);
CREATE INDEX IF NOT EXISTS elo_conversations_org_created_idx
    ON elo_conversations (organization_id, created_at DESC);
CREATE INDEX IF NOT EXISTS elo_conversations_status_created_idx
    ON elo_conversations (status, created_at) WHERE status IN ('draft', 'queued', 'failed');

-- ---------------------------------------------------------------------------
-- 5. Follow-ups contextuais agendados
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS elo_followups (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id TEXT NOT NULL,
    lead_id         UUID NOT NULL REFERENCES elo_leads (id) ON DELETE CASCADE,
    scheduled_at    TIMESTAMPTZ NOT NULL,
    status          TEXT NOT NULL DEFAULT 'pending'
                    CHECK (status IN ('pending', 'running', 'sent', 'cancelled', 'failed')),
    channel         TEXT NOT NULL DEFAULT 'simulation'
                    CHECK (channel IN ('whatsapp', 'email', 'webhook', 'simulation')),
    context_hint    TEXT,
    draft_message   TEXT,
    attempts        INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    max_attempts    INTEGER NOT NULL DEFAULT 3 CHECK (max_attempts > 0),
    idempotency_key TEXT,
    last_error      TEXT,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE UNIQUE INDEX IF NOT EXISTS elo_followups_idempotency_key_uidx
    ON elo_followups (idempotency_key) WHERE idempotency_key IS NOT NULL;
CREATE INDEX IF NOT EXISTS elo_followups_due_idx
    ON elo_followups (status, scheduled_at) WHERE status IN ('pending', 'running');
CREATE INDEX IF NOT EXISTS elo_followups_lead_scheduled_idx
    ON elo_followups (lead_id, scheduled_at DESC);
CREATE INDEX IF NOT EXISTS elo_followups_org_status_idx
    ON elo_followups (organization_id, status);

-- ---------------------------------------------------------------------------
-- 6. Fila persistente PostgreSQL (sem Redis)
--    Consumo recomendado:
--      SELECT * FROM elo_jobs
--       WHERE status = 'pending' AND run_at <= NOW()
--       ORDER BY priority DESC, run_at ASC
--       FOR UPDATE SKIP LOCKED LIMIT $n;
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS elo_jobs (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id TEXT NOT NULL,
    job_type        TEXT NOT NULL,
    payload         JSONB NOT NULL DEFAULT '{}'::jsonb,
    status          TEXT NOT NULL DEFAULT 'pending'
                    CHECK (status IN ('pending', 'running', 'completed', 'failed', 'dead_letter')),
    idempotency_key TEXT NOT NULL CHECK (length(btrim(idempotency_key)) > 0),
    priority        INTEGER NOT NULL DEFAULT 0,
    attempts        INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    max_attempts    INTEGER NOT NULL DEFAULT 5 CHECK (max_attempts > 0),
    run_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    locked_at       TIMESTAMPTZ,
    locked_by       TEXT,
    last_error      TEXT,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE UNIQUE INDEX IF NOT EXISTS elo_jobs_idempotency_key_uidx
    ON elo_jobs (idempotency_key);
CREATE INDEX IF NOT EXISTS elo_jobs_pending_queue_idx
    ON elo_jobs (priority DESC, run_at, created_at) WHERE status = 'pending';
CREATE INDEX IF NOT EXISTS elo_jobs_running_locks_idx
    ON elo_jobs (locked_at) WHERE status = 'running';
CREATE INDEX IF NOT EXISTS elo_jobs_org_status_idx
    ON elo_jobs (organization_id, status, created_at DESC);

-- ---------------------------------------------------------------------------
-- 7. Auditoria real de execução de ferramentas do agente
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS elo_tool_audit_logs (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id TEXT NOT NULL,
    lead_id         UUID REFERENCES elo_leads (id) ON DELETE SET NULL,
    tool_name       TEXT NOT NULL,
    input_json      JSONB NOT NULL DEFAULT '{}'::jsonb,
    output_json     JSONB NOT NULL DEFAULT '{}'::jsonb,
    status          TEXT NOT NULL CHECK (status IN ('ok', 'denied', 'error')),
    duration_ms     INTEGER NOT NULL DEFAULT 0 CHECK (duration_ms >= 0),
    actor           TEXT NOT NULL DEFAULT 'agent',
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS elo_tool_audit_logs_org_created_idx
    ON elo_tool_audit_logs (organization_id, created_at DESC);
CREATE INDEX IF NOT EXISTS elo_tool_audit_logs_lead_created_idx
    ON elo_tool_audit_logs (lead_id, created_at DESC) WHERE lead_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS elo_tool_audit_logs_tool_status_idx
    ON elo_tool_audit_logs (tool_name, status, created_at DESC);

-- ---------------------------------------------------------------------------
-- 8. Uso de IA por organização / dia / provedor / modelo
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS elo_ai_usage (
    id                UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id   TEXT NOT NULL,
    usage_date        DATE NOT NULL,
    provider          TEXT NOT NULL,
    model             TEXT NOT NULL,
    requests_count    INTEGER NOT NULL DEFAULT 0 CHECK (requests_count >= 0),
    prompt_tokens     BIGINT NOT NULL DEFAULT 0 CHECK (prompt_tokens >= 0),
    completion_tokens BIGINT NOT NULL DEFAULT 0 CHECK (completion_tokens >= 0),
    total_tokens      BIGINT NOT NULL DEFAULT 0 CHECK (total_tokens >= 0),
    cache_hits        INTEGER NOT NULL DEFAULT 0 CHECK (cache_hits >= 0),
    cost_usd          DOUBLE PRECISION NOT NULL DEFAULT 0 CHECK (cost_usd >= 0),
    created_at        TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at        TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE UNIQUE INDEX IF NOT EXISTS elo_ai_usage_org_date_provider_model_uidx
    ON elo_ai_usage (organization_id, usage_date, provider, model);
CREATE INDEX IF NOT EXISTS elo_ai_usage_date_idx
    ON elo_ai_usage (usage_date DESC);

-- ---------------------------------------------------------------------------
-- 9. Cotas diárias de prospecção por fonte
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS elo_prospect_quotas (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id TEXT NOT NULL,
    quota_date      DATE NOT NULL,
    source          TEXT NOT NULL CHECK (source IN ('bigquery', 'brasilapi', 'cnpj_public', 'external_api')),
    requests_count  INTEGER NOT NULL DEFAULT 0 CHECK (requests_count >= 0),
    queries_count   INTEGER NOT NULL DEFAULT 0 CHECK (queries_count >= 0),
    records_fetched INTEGER NOT NULL DEFAULT 0 CHECK (records_fetched >= 0),
    bytes_billed    BIGINT NOT NULL DEFAULT 0 CHECK (bytes_billed >= 0),
    cost_usd        DOUBLE PRECISION NOT NULL DEFAULT 0 CHECK (cost_usd >= 0),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE UNIQUE INDEX IF NOT EXISTS elo_prospect_quotas_org_date_source_uidx
    ON elo_prospect_quotas (organization_id, quota_date, source);
CREATE INDEX IF NOT EXISTS elo_prospect_quotas_date_idx
    ON elo_prospect_quotas (quota_date DESC);

-- ---------------------------------------------------------------------------
-- 10. Cache simples com TTL em PostgreSQL
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS elo_cache (
    cache_key  TEXT PRIMARY KEY,
    namespace  TEXT NOT NULL DEFAULT 'default',
    value_json JSONB NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS elo_cache_namespace_expires_idx
    ON elo_cache (namespace, expires_at);
CREATE INDEX IF NOT EXISTS elo_cache_expires_idx
    ON elo_cache (expires_at);

-- ---------------------------------------------------------------------------
-- 11. Lista global de bloqueio LGPD / opt-out por organização
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS elo_suppression_list (
    id               UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id  TEXT NOT NULL,
    identifier_type  TEXT NOT NULL CHECK (identifier_type IN ('phone', 'email', 'cnpj', 'creci', 'cpf_hash')),
    identifier_value TEXT NOT NULL CHECK (length(btrim(identifier_value)) > 0),
    reason           TEXT NOT NULL DEFAULT 'opt_out',
    source           TEXT NOT NULL DEFAULT 'lead',
    created_at       TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE UNIQUE INDEX IF NOT EXISTS elo_suppression_list_org_type_value_uidx
    ON elo_suppression_list (organization_id, identifier_type, identifier_value);
CREATE INDEX IF NOT EXISTS elo_suppression_list_type_value_idx
    ON elo_suppression_list (identifier_type, identifier_value);
