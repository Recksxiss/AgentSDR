# 03 — Modelo de dados Elo Sales

O Elo Sales compartilha o mesmo PostgreSQL do AgentSDR, mas isola seu estado em tabelas com o prefixo exclusivo `elo_`. As migrações ficam em `services/elo-core/migrations/` e são aplicadas em ordem lexicográfica por `run_migrations` (`services/elo-core/src/db.rs`), que registra os arquivos executados em `_elo_migrations`.

Requisitos: PostgreSQL 16+ (testado também em 18). Não usa extensões externas nem Redis: `gen_random_uuid()` é nativo desde o PostgreSQL 13 e a fila de jobs usa `FOR UPDATE SKIP LOCKED`.

## Tabelas

| Tabela | Finalidade | Chave / unicidade |
| --- | --- | --- |
| `elo_agent_configs` | Configuração do agente por organização: personalidade, objetivos, `autonomy_mode` (`manual\|semi_auto\|auto`), provedor/modelo primário (Groq `openai/gpt-oss-20b`), fallback (Cloudflare Workers AI `@cf/openai/gpt-oss-20b`), `openai_compat_base_url`, limites (`max_tokens_per_msg`, `daily_token_limit`, `daily_cost_limit_usd`, `max_message_chars` = 180), `simulation_mode` = `true` e `active`. | `organization_id` (TEXT, PK) |
| `elo_knowledge_documents` | Base de conhecimento editável sobre o aplicativo Elo: `title`, `category`, `content`, `tags` (`TEXT[]`), `verified` (regra anti-alucinação: só documentos verificados e ativos devem ser usados como contexto), `active`, `organization_id`. | `id` (UUID) |
| `elo_leads` | Leads de corretores PJ (CNPJ, CNAE como `6821801`/`6821802`) e PF autônomo (CRECI, `cpf_hash` — nunca CPF puro). Contém `person_type`, dados de contato/localidade, `registration_status`, `source`, `dedup_key`, `score` (0..100), `stage`, `intent`, `do_not_contact`, `opt_out_reason`, `opt_out_at`, `raw_metadata`, `agent_memory` (JSONB) e `external_crm_id` (ponte opcional com `crm_records`/`people` do AgentSDR). | `id` (UUID); `UNIQUE (organization_id, dedup_key)` |
| `elo_conversations` | Histórico de mensagens por lead: `direction`, `channel`, `body`, `status`, `idempotency_key`, `external_message_id`, `ai_model`, `tokens_used`, `cost_usd`, `metadata`. | `id` (UUID); `idempotency_key` UNIQUE (quando não nulo) |
| `elo_followups` | Follow-ups contextuais: `scheduled_at`, `status`, `channel`, `context_hint`, `draft_message`, `attempts`/`max_attempts`, `idempotency_key`, `last_error`. | `id` (UUID); `idempotency_key` UNIQUE (quando não nulo) |
| `elo_jobs` | Fila persistente com `job_type`, `payload`, `status`, `idempotency_key`, `priority`, `attempts`/`max_attempts`, `run_at`, `locked_at`, `locked_by`, `last_error`. | `id` (UUID); `idempotency_key` UNIQUE global |
| `elo_tool_audit_logs` | Auditoria real de ferramentas executadas pelo agente: `tool_name`, `input_json`, `output_json`, `status` (`ok\|denied\|error`), `duration_ms`, `actor`, `created_at`. | `id` (UUID) |
| `elo_ai_usage` | Controle diário por organização/dia/provedor/modelo: `requests_count`, `prompt_tokens`, `completion_tokens`, `total_tokens`, `cache_hits`, `cost_usd`. | `UNIQUE (organization_id, usage_date, provider, model)` |
| `elo_prospect_quotas` | Cotas diárias por fonte (`bigquery`, `brasilapi`, `cnpj_public`, `external_api`): `requests_count`, `queries_count`, `records_fetched`, `bytes_billed`, `cost_usd`. | `UNIQUE (organization_id, quota_date, source)` |
| `elo_cache` | Cache com TTL em Postgres: `cache_key`, `namespace`, `value_json`, `expires_at`. | `cache_key` (TEXT, PK) |
| `elo_suppression_list` | Bloqueio LGPD/opt-out por organização: `identifier_type` (`phone\|email\|cnpj\|creci\|cpf_hash`), `identifier_value`, `reason`, `source`, `created_at`. | `UNIQUE (organization_id, identifier_type, identifier_value)` |

`organization_id` é `TEXT` para compatibilidade direta com os modelos Rust em `services/elo-core/src/models.rs` (não impõe FK à tabela `organizations` do AgentSDR, mantendo o acoplamento opcional).

## Índices principais

- `elo_leads`: `(organization_id, dedup_key)` único, `(organization_id, stage, score DESC)`, `(organization_id, source, created_at DESC)`, índices parciais para `cnpj`, `cpf_hash`, `creci`, `external_crm_id` e `do_not_contact = TRUE`.
- `elo_conversations`: único em `idempotency_key`, `(lead_id, created_at)`, `(organization_id, created_at DESC)`, `(status, created_at)` parcial para mensagens pendentes.
- `elo_followups`: único em `idempotency_key`, `(status, scheduled_at)` parcial para `pending|running`, `(lead_id, scheduled_at DESC)`, `(organization_id, status)`.
- `elo_jobs`: único global em `idempotency_key`, `(priority DESC, run_at, created_at)` parcial para `status = 'pending'` (consumo com `FOR UPDATE SKIP LOCKED`), `(locked_at)` parcial para `running`, `(organization_id, status, created_at DESC)`.
- `elo_knowledge_documents`: `(organization_id, active, verified, category)` e GIN em `tags`.
- `elo_tool_audit_logs`: `(organization_id, created_at DESC)`, `(lead_id, created_at DESC)`, `(tool_name, status, created_at DESC)`.
- `elo_ai_usage`, `elo_prospect_quotas`, `elo_suppression_list`: índices únicos compostos conforme a tabela acima, mais índices por data / identificador.
- `elo_cache`: `(namespace, expires_at)` e `(expires_at)` para limpeza de expirados.

Todos os índices usam `IF NOT EXISTS`, permitindo reexecução segura das migrações.

## Deduplicação e idempotência

- **Deduplicação de leads**: `dedup_key` é normalizada (trim/lowercase, sem pontuação) antes da escrita e combinada com `organization_id` em índice único. Inserções em lote devem usar `ON CONFLICT (organization_id, dedup_key) DO UPDATE` (ou `DO NOTHING`) para atualizar enriquecimento sem duplicar registros. A ponte `external_crm_id` permite reconciliar com `crm_records`/`people` quando existir.
- **Idempotência de mensagens, follow-ups e jobs**: `idempotency_key` é única. Em `elo_conversations` e `elo_followups` a unicidade é aplicada por índice único parcial (`WHERE idempotency_key IS NOT NULL`), permitindo múltiplos registros sem chave; em `elo_jobs` a chave é obrigatória e única globalmente. Retentativas do worker devem reutilizar a mesma chave para não duplicar efeitos.
- **Estatísticas diárias**: `elo_ai_usage` e `elo_prospect_quotas` são incrementadas com `ON CONFLICT (...) DO UPDATE SET ... = ... + EXCLUDED....`, garantindo idempotência por dia/fonte/modelo.
- **Anti-alucinação e segurança**: `elo_knowledge_documents.verified` controla o que pode ser citado; `cpf_hash` substitui CPF puro; `elo_suppression_list` e `elo_leads.do_not_contact` são consultados antes de qualquer envio, com `simulation_mode = true` por padrão.

## Compatibilidade com `drizzle-kit`

`drizzle.config.ts` usa `tablesFilter: OWNED_TABLES` (allowlist). Nenhuma tabela `elo_*` consta nessa lista, portanto `drizzle-kit push` **não** enxerga, altera ou remove as tabelas do Elo Sales — e as tabelas Prisma/Drizzle do AgentSDR também não são afetadas pelas migrações `elo_`. Para preservar essa separação:

1. Nunca adicionar tabelas `elo_*` ao `OWNED_TABLES` nem ao `src/lib/**/schema.ts`.
2. Manter o prefixo `elo_` em toda tabela/índice novo do Elo Sales; evite `crm_*`, `people`, `grid_*` ou nomes sem prefixo.
3. Aplicar `services/elo-core/migrations/0001_elo_sales.sql` e `0002_elo_seed_knowledge.sql` via `run_migrations` (ou `psql -f`), na ordem dos nomes.

## Fila sem Redis

Exemplo de aquisição atômica de lotes em `elo_jobs`:

```sql
SELECT id, job_type, payload
FROM elo_jobs
WHERE status = 'pending' AND run_at <= NOW()
ORDER BY priority DESC, run_at ASC
FOR UPDATE SKIP LOCKED
LIMIT 10;
```

Em seguida, marcar `status = 'running'`, `locked_at = NOW()`, `locked_by = $worker_id`, `attempts = attempts + 1` e liberar/reagendar em caso de falha ou lock obsoleto (`ELO_STALE_LOCK_SECONDS`).
