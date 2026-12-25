# Auditoria Técnica — AgentSDR (upstream) → Elo Sales

> **Escopo:** auditoria somente-leitura do código existente em `D:\Projetos rick\dwello ia` (fork de `Kandid-ai/AgentSDR`, versão `0.4.0` no `package.json`, commit base `0eb81a2`). Nenhum arquivo do upstream foi modificado. Este relatório vive em `docs/elo-sales/`, que é ignorado pelo `.dockerignore` e não afeta o build da imagem.
>
> **Data da auditoria:** 2026-12-24.

---

## 1. Resumo executivo

O AgentSDR é uma aplicação **Next.js 16 (App Router) + React 19 + TypeScript + PostgreSQL 16+**, estilo monolito auto-hospedado, com ORM **Drizzle** sobre o driver `postgres` (postgres.js) e autenticação/multi-tenant via **Better Auth 1.7.22** (organizations + teams + OAuth provider para MCP).

Pontos-chave encontrados:

- **Licença MIT** (Copyright © 2026 Kandid). O fork Elo Sales pode ser mantido e modificado, inclusive com partes proprietárias, desde que o aviso de copyright e a permissão MIT sejam preservados em cópias/partes substanciais do software. O arquivo `LICENSE` deve continuar no repositório e nos artefatos distribuídos.
- **Banco único PostgreSQL** com **110 tabelas** no snapshot `db/schema.sql` (5.673 linhas, ~225 índices), divididas em domínios: auth/tenancy, leads (`people`/`companies`), CRM (30 tabelas), email outreach, LinkedIn (12 tabelas PascalCase herdadas do Prisma), WhatsApp/calling, meetings, grid de enriquecimento, inbox legado e filas internas.
- **Não há Redis, fila externa nem worker separado no upstream.** Todo o trabalho em background roda dentro do processo Next.js (`src/instrumentation.ts`): schedulers em memória, workers com `FOR UPDATE SKIP LOCKED` (`crm_jobs`, `grid_jobs`) e um `services/call-worker` externo em Node/Playwright para WhatsApp Web.
- **Restrição crítica de escala:** os loops de envio de email (`outreach`), campanhas WhatsApp e AI calling **não possuem lock distribuído** — a documentação e o código assumem **exatamente uma instância** do app Next.js. `crm` e `grid` workers são seguros para sobreposição por usarem `SKIP LOCKED`; os jobs agendados usam claims em `scheduled_job_runs`.
- **Multi-tenancy robusto e fail-closed:** toda tabela de negócio tem `organization_id` ou herda escopo por FK; o acesso é aberto por `runInOrganization(orgId, ...)` com `AsyncLocalStorage`; `src/lib/tenancy/registry.ts` classifica cada tabela e `bun run db:check` falha se alguma tabela ficar sem classificação.
- **Integrações pagas externas já são opcionais no design**: Unipile, Google Workspace, Cloudflare R2, OpenRouter, Langfuse, GoLogin, Cal.com, ElevenLabs, Fathom, Google OAuth e 17 provedores de enriquecimento são conectados **por organização** na UI (credenciais criptografadas em `grid_providers`/`grid_provider_credentials`), não por env. Apenas Resend (email transacional de auth) e Google OAuth de login são infraestrutura de instância via env. **Apollo** só permanece em dois pontos legados/opcionais: `APOLLO_API_KEY` (qualificação de domínios, marcada como “being retired”) e o conector Apollo do grid.
- **O serviço `services/elo-core` já existe como scaffold não rastreado** (fora do Git, criado no workspace): `Cargo.toml`, `Dockerfile`, `migrations/0001_elo_sales.sql`, `0002_elo_seed_knowledge.sql` e módulos em `src/` (axum/tokio/sqlx/reqwest; tabelas `elo_*`; `ELO_BIND_ADDR=0.0.0.0:8080`). O `tsconfig.json` já exclui `services`, e `drizzle.config.ts` usa allowlist, então o upstream não colide com esse diretório.
- **Reaproveitamento direto recomendado no Elo Sales:** frontend/CRM, auth multi-tenant (Better Auth), PostgreSQL + schema de leads/CRM, inbox, API pública (`/api/v1`), servidor MCP (`/api/mcp`), webhooks assinados, criptografia de credenciais, padrão de filas `SKIP LOCKED` e grid administrativo. **Opcional/substituível:** Unipile, Apollo, OpenRouter, enriquecimento pago, GoLogin/WhatsApp Web, ElevenLabs/Gemini, Cal.com/Fathom e Langfuse.

---

## 2. Licença e implicações para o fork

Arquivo `LICENSE`:

```text
MIT License
Copyright (c) 2026 Kandid
```

Obrigações e liberdades:

- Permitido usar, copiar, modificar, fundir, publicar, distribuir, sublicenciar e/ou vender cópias.
- **Obrigatório** incluir o aviso de copyright acima e a permissão MIT em todas as cópias ou partes substanciais do software.
- Fornecido “AS IS”, sem garantias.
- Não há obrigação de abrir o código de modificações, mas como o Elo Sales deriva do upstream, a prática recomendada é manter o `LICENSE` original e um `NOTICE` indicando derivação/fork.
- `package.json` declara `"license": "MIT"`; os arquivos de `docs/prisma-history/` são histórico arquivado e não executam.

---

## 3. Stack e dependências atuais

### Runtime e build

| Item | Versão / configuração |
|---|---|
| Framework | `next@16.4.6` (App Router, RSC, `output: "standalone"`, `distDir` configurável via `NEXT_DIST_DIR`) |
| UI | `react@19.2.4`, `react-dom@19.2.4`, Tailwind CSS 4 (`@tailwindcss/postcss`), Radix UI, `lucide-react`, `recharts`, `ag-grid-community/react` 36, Tiptap 3, AlignUI interno |
| Linguagem | TypeScript 5 (`strict: true`, `moduleResolution: bundler`, alias `@/* → ./src/*`; `services` excluído do `tsconfig`) |
| Runtime/gerenciador | Node `>=20.9.0`, Bun `>=1.2.0`; `packageManager: bun@1.3.14`; imagem Docker `oven/bun:1-alpine` |
| Banco | PostgreSQL 16+ (Compose usa `postgres:18-alpine`), `postgres@^3.4.9` (postgres.js) + `drizzle-orm@^0.45.2`, `drizzle-kit@^0.31.10` (dev) |
| Validação | `zod@4.6.7` |
| Auth | `better-auth@1.7.22` + `@better-auth/oauth-provider`, `@better-auth/mcp`, `@better-auth/cimd` |
| MCP | `@modelcontextprotocol/server@2.4.0` |
| IDs | UUID (`gen_random_uuid()`) nas tabelas snake_case; CUID2 (`@paralleldrive/cuid2`) nas tabelas LinkedIn legadas |

### Dependências externas declaradas (serviços/SDKs)

- **Mensageria/Unipile:** `unipile-node-sdk@^1.9.3`.
- **Email/Google:** `googleapis@^174`, `nodemailer@^10` (usado apenas para `MailComposer` e `addressparser`, não como transporte SMTP), `js-base64`.
- **Storage:** `@aws-sdk/client-s3` e `s3-request-presigner` (compatível com S3/R2).
- **AI:** `openai@6.45.0`, `@anthropic-ai/sdk@^0.120.0`, HTTP direto para OpenRouter/Gemini/ElevenLabs; `@formulajs/formulajs`, `quickjs-emscripten@0.32` (fórmulas do grid em sandbox), `lodash`, `moment`, `date-fns`/`date-fns-tz`.
- **Observabilidade:** `@langfuse/client`, `@opentelemetry/*`, `@langfuse/otel`, `@langfuse/tracing` (SDK v5 alinhado ao servidor Langfuse v3).
- **Outros:** `axios`, `libphonenumber-js`, `xlsx` (via tarball CDN SheetJS), `@remixicon/react`, `class-variance-authority`, `tailwind-merge`, `tailwind-variants`, `clsx`, `server-only`.

### Scripts npm/bun relevantes

- `dev`, `build` (`bun run package:recorder && next build`), `start`, `lint`, `typecheck`, `test` (`bun test --conditions=react-server`).
- `db:setup`, `db:seed:demo`, `db:rebuild:demo`, `db:schema:dump`, `db:check` (`scripts/check-organization-scope.ts --contract`).
- `preflight:people`, `postflight:people`, `audit:*`, `replay:linkedin-webhooks`, `rotate:integration-credentials`, `test:integrations:live`, `build:recorder`, `package:recorder`.

### TypeScript / Next config

- `next.config.ts`: `output: "standalone"`, redirects legados (`/grid → /tables`, settings antigos, `/people → /leads`), `outputFileTracingIncludes` para libs de fórmula (`/api/grid/**`) e zip do call recorder (`/downloads/call-recorder`).
- `tsconfig.json`: exclui `services` — **`services/elo-core` não interfere no typecheck/build do Next**.
- `drizzle.config.ts`: `schema: "./src/lib/schema.ts"`, `out: "./drizzle"` (inexistente — não há migrações geradas), `tablesFilter: OWNED_TABLES` (allowlist de tabelas gerenciáveis). **`people`, `companies`, `entity_columns`, `import_runs` e as 12 tabelas PascalCase do LinkedIn são deliberadamente excluídas.**

---

## 4. Mapa de diretórios relevantes

```text
.
├─ package.json / bun.lock / next.config.ts / tsconfig.json / LICENSE
├─ AGENTS.md / CLAUDE.md            # instruções de agentes e convenções profundas do upstream
├─ drizzle.config.ts                # allowlist OWNED_TABLES
├─ Dockerfile                       # multi-stage Bun/Next standalone
├─ docker-compose.yml               # db (postgres:18-alpine) + app
├─ docker-compose.build.yml         # build local da imagem
├─ docker-compose.external-db.yml   # usa Postgres externo
├─ .dockerignore / .env.example
├─ docker/entrypoint.sh             # APP_URL→BETTER_AUTH_URL, recusa secrets default, db:setup
├─ db/
│  ├─ schema.sql                    # snapshot completo (110 tabelas, 5.673 linhas)
│  └─ seed.sql                      # linhas de referência (categorias CRM/status)
├─ scripts/                         # ~189 arquivos: migrações one-shot, seeds, auditorias, e2e
│  └─ db/                           # setup.ts, dump-schema.ts, seed-demo.ts, demo-sync.ts...
├─ docs/                            # documentação Mintlify (architecture, database, self-hosting/dokploy, etc.)
├─ services/
│  ├─ call-worker/                  # worker Node externo (Playwright/GoLogin/WhatsApp Web)
│  └─ elo-core/                     # scaffold Rust (não rastreado no Git; ver §8)
├─ extensions/whatsapp-recorder/    # extensão Chrome MV3 (dialer/recorder WhatsApp Web)
├─ src/
│  ├─ proxy.ts                      # middleware/gate (equivalente ao middleware.ts)
│  ├─ instrumentation.ts            # boot dos workers/schedulers in-process
│  ├─ app/                          # 105 pages, 315 route handlers (API)
│  ├─ components/                   # ~367 arquivos React por domínio
│  ├─ lib/                          # ~675 arquivos TS de domínio (schema, queries, regras)
│  ├─ services/                     # unipile.service.ts, unipile.whatsapp.ts
│  ├─ jobs/                         # jobs LinkedIn (outreach, search queue, replay, reset)
│  └─ functions/                    # passos de envio LinkedIn
└─ tests/                           # fixtures/testes de migração
```

### Domínios em `src/lib/`

`ai`, `analytics`, `auth`, `calls`, `campaigns`, `channels`, `crm`, `demo`, `email`, `format`, `grid`, `http`, `inbox`, `integrations` (17 provedores + server), `leads`, `linkedin`, `mcp`, `meetings`, `migration`, `navigation`, `observability`, `outreach`, `platform`, `prompts`, `publicApi`, `qualification`, `scheduler`, `tenancy`, `whatsapp`.

### Arquivos centrais

- `src/lib/db.ts` — pool único `postgres()` com `DB_POOL_MAX` (default 8), SSL obrigatório salvo `DATABASE_SSL=disable`, criado sob demanda (lazy) para permitir `next build` sem DB.
- `src/lib/schema.ts` — entrypoint Drizzle que re-exporta todos os schemas de domínio.
- `src/lib/tenancy/scope.ts` — `runInOrganization`, `currentOrganizationId`, `inOrg`.
- `src/lib/tenancy/registry.ts` — classificação `SCOPED_TABLES` / `INHERITED` / `GLOBAL`.
- `src/lib/platform/catalog.ts` + `credentials.ts` — integrações de plataforma por organização.
- `src/lib/ai/` — runtime único de LLM (hoje só OpenRouter no catálogo) e `server/structuredCompletion.ts`.
- `src/lib/crm/worker.ts` + `queue.ts` — fila durável de classificação/drafts.
- `src/lib/scheduler/` — jobs agendados de plataforma + daily rollover por organização.
- `src/app/api/v1/*` — API pública com API keys.
- `src/lib/mcp/` + `src/app/api/mcp/route.ts` — servidor MCP Streamable HTTP.

---

## 5. Schema do banco de dados

### 5.1 Características gerais

- **PostgreSQL 16+**, um único banco; extensão de UUID (`gen_random_uuid()`).
- **110 tabelas** em `db/schema.sql` (12 PascalCase do LinkedIn + 98 snake_case), **~225 índices** (incluindo parciais/únicos por organização).
- **Escopo por organização:** praticamente todas as tabelas de negócio carregam `organization_id uuid NOT NULL REFERENCES organizations(id)`; tabelas filhas herdam via FK `NOT NULL`. Exceções globais: `domains`, `clean_domains`, identidades de provedor (ex.: conta Unipile, ids Gmail, `LinkedInAccount` ids) usadas para rotear webhooks, e tabelas do Better Auth/OAuth (`users`, `jwks`, `oauth_*`).
- **Unicidades por organização** (ex.: `people` únicos por org+email e org+linkedin_url parciais; `companies` org+domain; nomes de pipeline/campanha por org), exceto identidades de provedor que são globais.
- **JSONB extensível:** `people.custom`/`companies.custom` com registro em `entity_columns`; `crm_records.custom` com definições em `crm_record_fields`; `crm_drafts.request/response`; `crm_drafts.ai_body_text/html`, `crm_send_attempts`, `crm_events` (auditoria).
- **Otimistic locking/versionamento:** `crm_records.context_version`, `crm_drafts.expected_context_version`, `crm_drafts.revision`.
- **Filas no próprio Postgres:**
  - `crm_jobs` — kinds `classification`, `initial_draft`, `due_followup_draft`; `idempotency_key`, `attempts`, `max_attempts`, `run_after`, claim `SKIP LOCKED`.
  - `grid_jobs` / `grid_cell_runs` — enriquecimento/fórmulas por célula, `SKIP LOCKED`.
  - `outreach_mailbox_queue` — fila diária por mailbox (posição), reconstruída no daily rollover.
  - `scheduled_job_runs` — claims de slots dos jobs agendados (`linkedin-*`, `crm-*`, `meeting-sync`, `daily-rollover:<orgId>`).
  - `station_message_jobs`, `station_group_jobs`, `call_sessions` — filas do call-worker/WhatsApp Web.
  - `jobs` LinkedIn legados: `JobRun`, `JobLog`, `WebhookEvent`.
- **Sem `drizzle/` gerado.** `db/schema.sql` é o snapshot completo para banco vazio (`bun run db:setup`, aplica `schema.sql` + `seed.sql` em transação). Em bancos existentes, a evolução é feita por scripts one-shot em `scripts/` (189 arquivos) e `db:schema:dump` regenera o snapshot.

### 5.2 Tabelas por domínio

#### Auth / Tenancy / OAuth (Better Auth)

| Tabela | Papel |
|---|---|
| `users`, `sessions`, `accounts`, `verifications` | Identidade, sessão (com `active_organization_id`/`active_team_id`), credenciais (scrypt) e OAuth Google |
| `organizations`, `members`, `invitations`, `teams`, `team_members` | Tenant, papéis (`owner`/`admin`/`member`), convites e times (times não escopam dados) |
| `jwks`, `oauth_clients`, `oauth_resources`, `oauth_client_resources`, `oauth_refresh_tokens`, `oauth_access_tokens`, `oauth_consents`, `oauth_client_assertions` | Authorization Server OAuth para clientes MCP |

#### Leads

| Tabela | Papel |
|---|---|
| `companies` | Empresa única por `organization_id + domain`; `custom`/`raw` JSONB; `source` |
| `people` | Pessoa única por org+email e org+linkedin_url (índices parciais); `company_id` opcional; `phone`, `title`, `profile_picture_url`, `custom`/`raw` |
| `entity_columns` | Registro de colunas customizadas (`x_<slug>`) por org e entidade; metadados, tipo, posição, soft delete |
| `import_runs` | Histórico de importações |
| `domains`, `clean_domains` | Bases globais de domínios (legado/prospecção) |

Relacionamentos: `companies 1—N people`; `people` é referenciada por `crm_records.person_id`, `outreach_leads.person_id`, `call_campaign_contacts.person_id`, `crm_referrals` etc.

#### CRM (30 tabelas — `src/lib/crm/schema.ts`)

| Grupo | Tabelas |
|---|---|
| Taxonomia e configuração | `crm_pipelines`, `crm_categories`, `crm_subcategories`, `crm_settings`, `crm_record_fields`, `crm_board_views` |
| Registro e conversa | `crm_records`, `crm_conversations`, `crm_conversation_messages`, `crm_classifications`, `crm_events`, `crm_person_contact_policies` (DNC), `crm_identity_exceptions` |
| Sequências | `crm_sequences`, `crm_sequence_versions`, `crm_sequence_steps`, `crm_subcategory_sequence_assignments`, `crm_record_sequence_overrides`, `crm_sequence_runs`, `crm_sequence_step_runs` |
| Drafts e envio | `crm_drafts`, `crm_send_attempts`, `crm_knowledge_documents`, `crm_knowledge_document_versions`, `crm_draft_knowledge_citations` |
| Trabalho/fila | `crm_jobs`, `crm_stage_tasks`, `crm_record_tasks`, `crm_referrals`, `crm_meetings` |

Cadeia principal:

```text
organizations 1—N crm_pipelines 1—N crm_subcategories 1—N crm_subcategories/assignments
people 1—N crm_records (pipeline_id, subcategory_id, person_id; UNIQUE por pipeline+pessoa)
crm_records 1—N crm_conversations 1—N crm_conversation_messages
crm_conversations 1—N crm_classifications 1—N crm_drafts 1—N crm_send_attempts
crm_records 1—N crm_sequence_runs 1—N crm_sequence_step_runs
crm_records 1—N crm_meetings / crm_referrals / crm_record_tasks / crm_events
crm_knowledge_documents 1—N crm_knowledge_document_versions
crm_drafts N—N crm_knowledge_document_versions (via crm_draft_knowledge_citations)
```

Observações de negócio embutidas no schema: `crm_records.booking_code`, contadores de link de booking/case study, `crm_drafts.auto_send_at`/`meeting_action`, `crm_subcategories.when_quiet`/`quiet_after_days`/`handoff_subcategory_id`, `crm_referrals.kind`, `crm_meetings` ligado a `calendar_events`/`call_recordings`.

> Existe também o inbox legado (`crm_leads`, `crm_messages`, `crm_webhook_events`, `crm_lead_ccs`, `crm_email_drafts`, `crm_tasks`, `crm_notes`, `crm_status_config`, `crm_categories`), mantido para a tela Master Inbox/outreach.

#### Email outreach (`src/lib/outreach/schema.ts`)

| Tabela | Papel |
|---|---|
| `outreach_mailboxes` | Contas Gmail conectadas por organização; limite diário, `next_email_time`, assinatura, horário de trabalho, `last_history_id` |
| `outreach_campaigns` | Campanha de email com `sequence` JSONB (passos), prioridade, status, `mailbox_ids` |
| `outreach_leads` | Lead da campanha (`person_id`, status/step, `next_send_at`, `mailbox_id` fixo, `reply_thread`, cc/bcc) |
| `outreach_mailbox_queue` | Fila diária ordenada por mailbox/posição |
| `outreach_emails` | Mensagens enviadas/recebidas por lead (thread, message ids, erros) |
| `outreach_suppression_list` | Supressão por organização (emails/domínios) |

#### LinkedIn legado (12 tabelas PascalCase — `src/lib/linkedin/schema.ts`)

`LinkedInAccount`, `Campaign`, `CampaignAccount`, `Lead`, `Connection`, `Message`, `JobRun`, `JobLog`, `WebhookEvent`, `SearchBatch`, `SearchQuery`, `SearchResult`. IDs `text` (cuid), schema Prisma migrado para Drizzle por introspecção; fora do `drizzle-kit` (não estão em `OWNED_TABLES`).

#### WhatsApp e Calling (`whatsapp/schema.ts`, `calls/schema.ts`)

| Grupo | Tabelas |
|---|---|
| WhatsApp (Unipile ou station) | `whatsapp_accounts` (`provider` = `unipile` \| `station`, `station_id`), `whatsapp_chats`, `whatsapp_messages` |
| Campanhas WhatsApp | `whatsapp_campaigns`, `whatsapp_campaign_accounts`, `whatsapp_campaign_leads`, `whatsapp_campaign_sends` |
| Calling / estações | `calling_proxies`, `calling_stations`, `call_campaigns`, `call_campaign_stations`, `call_campaign_contacts`, `call_campaign_step_runs`, `call_sessions`, `call_messages`, `station_message_jobs`, `station_group_jobs`, `crm_whatsapp_groups`, `crm_whatsapp_group_members` |

#### Meetings & Calls (`src/lib/meetings/schema.ts`)

| Tabela | Papel |
|---|---|
| `member_connections` | Conexão **por pessoa** (Google Calendar / Fathom), credenciais criptografadas; UNIQUE org+user+provider |
| `calendar_events` | Eventos sincronizados do Google Calendar, `sync_token`, `review_state` |
| `call_recordings` | Gravações Fathom, summary/transcript, `review_state`, `crm_meeting_id`, `calendar_event_id` |

#### Grid / Tabelas (`src/lib/grid/schema.ts`)

`grid_folders` → `grid_workbooks` → `grid_tables` → `grid_columns` / `grid_rows`; execução em `grid_jobs` / `grid_cell_runs`; integrações/credenciais em `grid_providers` (marcador `platform-<key>`, `aiProviderKey`, `integrationKey`) e `grid_provider_credentials` (envelope encryption com `INTEGRATION_CREDENTIALS_KEY`).

#### Prospecção / legado

`campaigns`, `targeted_domains`, `qualification_jobs` (domínio qualification, marcado como “slated for removal” no CLAUDE.md; usa `APOLLO_API_KEY`).

#### Infra / settings

`api_keys` (hash SHA-256, escopos MCP/API), `channel_settings` (sending rules por org/canal), `scheduled_job_runs` (claims de slots), `call_messages`, `crm_webhook_events`.

### 5.3 Índices e integridade (destaques)

- Únicos parciais: `people` por org+email (`lower(email)`) e org+linkedin_url; `companies` org+domain; pipelines um default por org; conversações por thread de provedor+pessoa; `crm_drafts`/`crm_records` com constraints de status/contexto.
- Índices de escopo `organization_id` em quase todas as tabelas; índices compostos de fila/ordenação (ex.: status/próximo envio, prioridade de campanha).
- Constraints `CHECK` extensas para enums textuais (`channel`, `status`, `provider`, `workflow_state`, etc.).
- Foreign keys com `ON DELETE cascade/set null`; tabelas de fila/eventos preservam histórico.

---

## 6. Rotas de UI e API existentes

### 6.1 Páginas (105 `page.tsx`)

| Área | Rotas principais |
|---|---|
| Auth/onboarding | `/login`, `/sign-in`, `/sign-up`, `/forgot-password`, `/reset-password`, `/accept-invitation/[id]`, `/setup`, `/onboarding`, `/oauth/consent`, `/oauth/organization` |
| Leads / Tabelas | `/leads` (pessoas/empresas), `/tables`, `/tables/[workbookId]`, `/domains`, `/campaigns`, `/campaigns/[id]` |
| CRM | `/crm`, `/crm/pipeline`, `/crm/actions`, `/crm/meetings`, `/crm/tasks`, `/crm/sequences`, `/crm/sequences/[id]`, `/crm/records/[id]` |
| Email/Outreach | `/outreach/campaigns`, `/outreach/campaigns/new`, `/outreach/campaigns/[id]`, `/outreach/inbox`, `/outreach/notes`, `/outreach/tasks` |
| LinkedIn | `/linkedin`, `/linkedin/campaigns`, `/linkedin/campaigns/new`, `/linkedin/campaigns/[id]`, `/linkedin/leads`, `/linkedin/search`, `/linkedin/search/[id]`, `/linkedin/messages`, `/linkedin/connections`, `/linkedin/jobs`, `/linkedin/webhooks` |
| WhatsApp/Calling | `/whatsapp/campaigns` (+new/[id]), `/calling`, `/calling/campaigns`, `/calling/campaigns/[id]`, `/calling/campaigns/ai/new`, `/calling/campaigns/ai/[id]`, `/calling/messages`, `/calling/[id]` |
| Analytics | `/analytics` |
| Settings | `/settings` e subpáginas: `ai`, `ai-assistants`, `api-keys`, `appearance`, `columns`, `deal-fields`, `email-accounts`, `email-connection`, `email-rules`, `instructions`, `knowledge`, `lead-categories`, `linkedin-accounts`, `linkedin-connection`, `linkedin-rules`, `meetings`, `members`, `organization`, `teams`, `whatsapp-accounts`, `whatsapp-calling`, `whatsapp-connection`, `whatsapp-rules`, `whatsapp-stations` (+ modais interceptados em `@modal/(.)...`) |
| Público | `/unsubscribe`, `/downloads/call-recorder` |

### 6.2 API (315 `route.ts` handlers)

Agrupamento por prefixo:

| Prefixo | Exemplos/quantidade aproximada | Observação |
|---|---|---|
| `/api/auth/[...all]` | Better Auth | Público |
| `/api/crm/*` | records, drafts, classifications, sequences, pipelines, subcategories, referrals, meetings, tasks, fields, knowledge, actions, overview, settings | Núcleo do CRM; ações e envio de drafts |
| `/api/outreach/*` | campaigns, mailboxes, inbox, build-queue, tick, webhooks, unsubscribe | Tick/queue/watch públicos com segredo próprio; webhooks Gmail |
| `/api/linkedin/*` | accounts, campaigns, leads, messages, search, jobs/*, analytics | Jobs aceitam `Bearer CRON_SECRET` via `proxy.ts` |
| `/api/whatsapp/*` | accounts, campaigns, chats, people, send | Envio via Unipile ou station |
| `/api/calling/*`, `/api/calls/*` | campaigns, ai-campaigns, stations, proxies, contacts, calls/[id]/relay|recording|transcribe | Integra call-worker/extensão |
| `/api/call-worker/*`, `/api/call-recorder/*` | claim, leases, stations, messages, groups, calls, timeline | Públicos com autorização dedicada (`CALL_WORKER_SECRET`/token do recorder) |
| `/api/meetings/*`, `/api/integrations/*` | log, events, recordings, unmatched, connections, google-calendar, fathom, sync | Google Calendar OAuth e Fathom |
| `/api/webhooks/*` | `calcom`, `fathom`, `unipile-account`, `unipile-message`, `whatsapp-message`, `connection-accepted`, `message-received`, `[id]` | Públicos exceto `[id]` (autenticado); cada handler valida assinatura/segredo |
| `/api/grid/*`, `/api/leads/*` | workbooks, tables, columns, rows, cells, enrichments, runs, import, columns | CRUD e execução do grid |
| `/api/settings/*`, `/api/ai/openrouter/*` | integrations, api-keys, channel-rules, ai-assistants, openrouter settings/models | Configuração por org |
| `/api/v1/campaigns/*` | campanhas e leads | **API pública** com `withApiKey()`, escopos e `runInOrganization` |
| `/api/mcp` | Streamable HTTP MCP | OAuth ou API key |
| `.well-known/*` | oauth-authorization-server, oauth-protected-resource, openid-configuration | Descoberta MCP/OAuth |
| Legado | `/api/campaigns`, `/api/categories`, `/api/domains`, `/api/qualify`, `/api/targeted-domains`, `/api/parent-pending`, `/api/apps`, `/api/export`, `/api/nav`, `/api/debug-env` | Qualificação/legado; `/api/debug-env` merece revisão de exposição |

### 6.3 Gate de autenticação (`src/proxy.ts`)

- Tudo exige cookie de sessão Better Auth, exceto allowlist `PUBLIC`: `/api/auth`, páginas de login/signup/reset/convite/setup, `/api/setup`, `/unsubscribe`, `/api/outreach/{tick,build-queue,webhooks,mailboxes/watch,unsubscribe}`, `/api/webhooks/*` específicos (lista individual; `/api/webhooks/[id]` **não** é público), `/api/call-recorder/*`, `/api/call-worker/*`, `/api/v1/*`, `/api/mcp`, `/.well-known/*`.
- `/api/linkedin/jobs*` aceita `Authorization: Bearer $CRON_SECRET`.
- Kill switches de migração (`migrationMutationBlockReason`) bloqueiam mutações em rotas/API quando ativos; `DEMO_MODE` bloqueia escrita.
- Validação real de sessão/tenant ocorre na rota via `requireOrgContext` / `withOrgContext` / `requirePageOrgContext`, com revalidação de membership no banco.

---

## 7. Integrações e workers atuais (pago/opcional vs reutilizável)

### 7.1 Integrações

| Integração | Como é configurada | Onde é usada | Classificação | Estratégia Elo Sales |
|---|---|---|---|---|
| **Unipile** (LinkedIn + WhatsApp legado) | Por org (`grid_providers` como `platform-unipile`); credenciais criptografadas; webhooks registrados por org; secret `x-unipile-secret` | `src/services/unipile.service.ts`, `unipile.whatsapp.ts`; webhooks `/api/webhooks/unipile-*`, `connection-accepted`, `message-received`, `whatsapp-message`; LinkedIn outreach/search/messages e WhatsApp | **Pago, externo, substituível** | Opcional. Manter adaptadores atrás de flag; o Elo Core (Rust) pode assumir canais próprios (WhatsApp Cloud API, email webhook) e o app TS continua UI/CRM. Nenhuma feature deve *exigir* Unipile no Elo Sales. |
| **Apollo** | (a) `APOLLO_API_KEY` em env para qualification (legado, “slated for removal”); (b) conector Apollo em `src/lib/integrations/apollo` (por org, grid) | Qualification/prospecção e enriquecimento em Tabelas | **Pago, opcional** | Não tornar obrigatório. Desligar qualification legada; deixar conector como opção do grid. `services/elo-core` já prevê fontes alternativas (BigQuery/BrasilAPI/CNPJ). |
| **OpenRouter** | Por org em `grid_providers` (`aiProviderKey=openrouter`), com API key + management key; `src/lib/ai` | Classificação/drafts CRM, AI columns, notas de reunião, geração de fórmulas, etc. via `traceGeneration`/`completeStructuredWithOpenRouter` | **Pago (BYOK), opcional no código mas necessário para features de IA do TS** | Pode ser mantido como opção; Elo Core terá runtime próprio (Groq → Cloudflare Workers AI → OpenAI-compat, com limites diários). Evitar duplicar prompts: definir contrato/feature flag. |
| **SDKs OpenAI/Anthropic/Google diretos** | Pacotes e módulos em `src/lib/ai/providers|server`; chave `GEMINI_API_KEY` em env só para chamadas de voz (trial) | Alguns fluxos legados/calling; catálogo atual expõe OpenRouter | **Misto/opcional** | Não obrigatório; avaliar remoção ou manter como providers alternativos. |
| **Google Workspace / Gmail** | Por org (`platform-google`): service account com domain-wide delegation + Pub/Sub topic | `src/lib/outreach/gmail.ts`, `gmailSync.ts`, `mailboxWatch.ts`; envio/leitura de campanhas e inbox; `googleapis` | **Pago (Workspace), opcional/substituível** | Pode permanecer para clientes Google; para Elo Sales, suportar também email via webhook/serviço do Elo Core. |
| **Resend** | Env `RESEND_API_KEY` + `AUTH_EMAIL_FROM` | Apenas emails transacionais de auth (verificação, reset, convite); sem chave, escreve no log | **Opcional; freemium/pago** | Reutilizar (ou trocar por SMTP/HTTP próprio). Não é dependência funcional para instalar; é necessária para convidar usuários em produção. |
| **Cloudflare R2** | Por org (`platform-r2`: account, keys, bucket); SDK AWS S3 v3 | `src/lib/calls/storage.ts`, fotos de contato, gravações | **Pago (baixo custo), opcional** | Pode ser mantido ou trocado por MinIO/S3-compatível; `@aws-sdk/client-s3` já abstrai endpoint. |
| **Langfuse** | Por org (`platform-langfuse`); SDK v5; prompts versionados + tracing OTel | `src/lib/observability/*`, upload de prompts no save | **Opcional, self-hostable** | Manter desligado ou self-hosted; tracing pode ser desativado por `LANGFUSE_TRACING=off` sem quebrar prompts (fallback no código). |
| **GoLogin** | Por org (`platform-gologin`) | `services/call-worker`/calling stations; perfis de browser para WhatsApp Web | **Pago, opcional** | Despriorizar; só faz sentido para chamadas WhatsApp Web. |
| **Cal.com** | Por org (`platform-calcom`: webhook secret + API key opcional) | Webhook `/api/webhooks/calcom`, booking de meeting em drafts CRM, event types | **Freemium/pago, opcional** | Manter como integração opcional; não bloquear CRM básico. |
| **ElevenLabs / Gemini (voz)** | Por org (`platform-elevenlabs`) / env `GEMINI_API_KEY` (trial) | AI calling/voz e chamadas de rádio/relay; `src/lib/calls`, `services/call-worker` | **Pago/externo, opcional** | Fora do escopo inicial do Elo Core; manter atrás de flag. |
| **Fathom** | Por pessoa (`member_connections`), API key + webhook `/api/webhooks/fathom` | Gravações, notas AI, vínculo com CRM meetings | **Pago, opcional** | Opcional; `call_recordings`/`crm_meetings` reutilizáveis. |
| **Google Calendar (OAuth)** | Env global `GOOGLE_CLIENT_ID/SECRET`; conexão por pessoa em `member_connections` | `src/lib/meetings/google*`, `calendarSync.ts`, `/api/meetings/*` | **Gratuito (OAuth), opcional** | Pode reutilizar. |
| **Enriquecimento (17 provedores)** | Por org/conta em `grid_providers`/`grid_provider_credentials`; `src/lib/integrations/*` | Colunas de enriquecimento do grid: Apollo, Cleanlist, CompanyEnrich, Snov, MillionVerifier, ContactOut, Findymail, FullEnrich, Hunter, LeadMagic, Lusha, ZeroBounce, SimilarWeb, Semrush, RocketReach, Icypeas, Firecrawl | **Pagos, opcionais por definição** | Não obrigatórios; manter catálogo como marketplace. Elo Core implementa prospecção própria por fontes públicas. |
| **MCP (clientes)** | OAuth (`@better-auth/mcp`) ou API key `Bearer asdr_…` | `/api/mcp`, `src/lib/mcp/*` | **Reutilizável (padrão aberto)** | Excelente ponto de integração para agentes/automações; expor também tools do Elo Core no futuro. |
| **Better Auth** | Env `BETTER_AUTH_SECRET`, `BETTER_AUTH_URL`, opcional Google OAuth | Sessões, organizations, teams, OAuth server, MCP | **Reutilizável (MIT/self-host)** | Reaproveitar integralmente como IdP/tenant do Elo Sales. |
| **PostgreSQL 16+** | `DATABASE_URL`, `DATABASE_SSL`, `DB_POOL_MAX` | Toda a persistência | **Reutilizável (open source)** | Serviço compartilhado com o `elo-core` (ver §8). |

### 7.2 Workers, filas e schedulers

| Mecanismo | Onde | Disparo | Observações |
|---|---|---|---|
| **Outreach email scheduler** | `src/lib/outreach/internalScheduler.ts` | `instrumentation.ts`, produção, tick 60s (`OUTREACH_TICK_INTERVAL_MS`) | **Sem lock distribuído** → exige 1 instância do app. Drena `outreach_mailbox_queue`; reconcilia envios pendentes a cada ~15 ticks. |
| **WhatsApp campaign scheduler** | `src/lib/whatsapp/campaigns/internalScheduler.ts` | produção, tick 30s (`WHATSAPP_CAMPAIGN_TICK_INTERVAL_MS`) | **Sem lock distribuído**; passos claimados por linha. |
| **AI calling campaign scheduler** | `src/lib/calls/aiCampaigns/internalScheduler.ts` | produção, tick 20s (`AI_CALLING_TICK_INTERVAL_MS`) | **Sem lock distribuído**; `PAUSE_AI_CALLING`. |
| **Scheduled jobs (plataforma)** | `src/lib/scheduler/internalScheduler.ts` + `jobs.ts` + `schedules.ts` | tick 30s; claims em `scheduled_job_runs`; produção; `INTERNAL_SCHEDULER=false` desliga | Jobs: `linkedin-run-outreach` (30m), `linkedin-replay-webhooks` (10m), `crm-auto-follow-ups` (5m), `crm-due-follow-up-drafts` (5m), `crm-nothing-left` (15m), `meeting-sync` (5m), `history-prune` (diário UTC). `linkedin-run-search-queue` existe desabilitado. |
| **Daily rollover por organização** | `src/lib/scheduler/dailyRollover.ts` | no início do dia da org (timezone configurada em Settings) | Reconstrói filas de email, renova watches Gmail, reseta limites diários LinkedIn; claim `daily-rollover:<orgId>`. |
| **CRM worker** | `src/lib/crm/worker.ts` + `queue.ts` | `instrumentation.ts` (dev e prod); poll 1s (`CRM_WORKER_POLL_MS`), concorrência 4, stale lock 5min | `SKIP LOCKED`; safe em múltiplas instâncias; handlers registrados em `handlers.ts` (`classification`, `initial_draft`, `due_followup_draft`). |
| **Grid enrichment worker** | `src/lib/grid/worker.ts` + `queue.ts` | `instrumentation.ts` (dev e prod); poll 1s, concorrência 8, timeout célula 30s | `SKIP LOCKED`; safe em múltiplas instâncias; QuickJS sandbox para fórmulas. |
| **Call worker externo** | `services/call-worker/` (Node, não Bun; `playwright-core`, `gologin`, `cloakbrowser`) | processo separado; polling HTTP autenticado por `CALL_WORKER_SECRET` (`/api/call-worker/*`) | Gerencia WhatsApp Web em perfis de browser, chamadas, mensagens, grupos, chamadas recebidas; extensão Chrome `extensions/whatsapp-recorder`. |
| **Webhooks de entrada** | `/api/webhooks/*`, `/api/outreach/webhooks/gmail-watch`, `/api/call-worker/*`, `/api/call-recorder/*` | HTTP público validado por segredo/assinatura (Unipile, Cal.com `x-cal-signature-256`, Fathom Standard Webhooks, Gmail Pub/Sub, token por chamada) | Roteiam para a org a partir do dado (conta/mailbox/conexão), depois `runInOrganization`. |
| **Cron externo opcional** | `/api/linkedin/jobs/*`, `/api/outreach/{tick,build-queue,mailboxes/watch}` | `Bearer CRON_SECRET` / `x-tick-secret: OUTREACH_TICK_SECRET` | Só necessário se `INTERNAL_SCHEDULER=false` ou para chamadas manuais. |

### 7.3 Variáveis de ambiente (resumo)

- **Obrigatórias na origem:** `DATABASE_URL`, `BETTER_AUTH_URL` (ou `APP_URL` no compose), `BETTER_AUTH_SECRET`, `INTEGRATION_CREDENTIALS_KEY`, `UNSUBSCRIBE_SECRET`.
- **Compose:** `APP_URL`, `POSTGRES_PASSWORD`, `PORT`.
- **Opcionais:** `DATABASE_SSL`, `DB_POOL_MAX`, `AUTH_SIGNUP`, `RESEND_API_KEY`, `AUTH_EMAIL_FROM`, `GOOGLE_CLIENT_ID/SECRET`, `CRON_SECRET`, `OUTREACH_TICK_SECRET`, `INTERNAL_SCHEDULER`, knobs de workers (`CRM_WORKER_*`, `GRID_WORKER_*`, `*_TICK_INTERVAL_MS`), `DEFAULT_PHONE_COUNTRY`, `OPENROUTER_SITE_URL`, `DEMO_MODE`, `AGENTSDR_SKIP_DB_SETUP`, `LANGFUSE_TRACING*`, kill switches `PAUSE_*`/`PEOPLE_MIGRATION_MODE`.
- **Trial/legado:** `GEMINI_API_KEY`, `CALL_WORKER_SECRET`, `AGENT_SAVE_HEARD_AUDIO`, `APOLLO_*`, `ADS_*`.
- **Importante:** chaves de Unipile, Google Workspace, R2, OpenRouter, Langfuse, etc. **não são lidas de env** — ficam criptografadas no banco por organização.

---

## 8. Estratégia de arquitetura híbrida (Next.js/AgentSDR + `services/elo-core` em Rust)

### 8.1 Estado observado do scaffold `services/elo-core`

No momento da auditoria, `services/elo-core/` (não rastreado no Git) contém:

- `Cargo.toml`: `axum 0.8`, `tokio 1`, `tower-http`, `sqlx 0.8` (features `runtime-tokio`, `tls-rustls`, `postgres`, `uuid`, `chrono`, `json`, `migrate`), `reqwest 0.12` (`rustls-tls`), `serde`, `uuid`, `chrono`, `anyhow`/`thiserror`, `dotenvy`, `sha2`/`hmac`/`subtle`, `csv`, `calamine` (XLSX), `tracing`; perfil release com `lto="thin"`, `codegen-units=1`, `strip`.
- `Dockerfile`: builder `rust:1.86-alpine` (musl) → runner `alpine:3.21`, usuário `elo` (uid 1001), expõe `8080`, `HEALTHCHECK` em `/health`, defaults `ELO_SIMULATION_MODE=true`, `ELO_AUTO_SEND_ENABLED=false`, `ELO_MIGRATIONS_DIR=/app/migrations`.
- `migrations/0001_elo_sales.sql` (idempotente, 11 tabelas `elo_*`: `elo_agent_configs`, `elo_knowledge_documents`, `elo_leads`, `elo_conversations`, `elo_followups`, `elo_jobs`, `elo_tool_audit_logs`, `elo_ai_usage`, `elo_prospect_quotas`, `elo_cache`, `elo_suppression_list`) e `0002_elo_seed_knowledge.sql`.
- `src/`: `config.rs` (envs `ELO_*`, `GROQ_*`, `CLOUDFLARE_*`, `OPENAI_COMPAT_*`, `AI_DAILY_*`, `BIGQUERY_*`, `BRASILAPI_*`, `WHATSAPP_*`, `EMAIL_WEBHOOK_URL`, `WEBHOOK_SIGNING_SECRET`), `db.rs`, `error.rs`, `models.rs`, e módulos `ai/`, `comms/`, `prospecting/`, `tools/` (em evolução; ainda sem `main.rs` no momento da leitura).

Esse desenho já está alinhado à estratégia abaixo: o Elo Core é um serviço separado, com **namespace próprio de tabelas (`elo_*`)**, no mesmo PostgreSQL, sem tocar nas tabelas/rotas do upstream.

### 8.2 Topologia recomendada

```text
                     Internet (HTTPS via Traefik/Dokploy)
                       │                         │
             app.elo.example.com        (opcional) elo-core interno
                       │                         │
             ┌─────────▼─────────┐      ┌────────▼─────────┐
             │ AgentSDR (Next.js)│─────▶│ Elo Core (Rust)  │
             │ UI + CRM + Auth   │ HTTP │ axum :8080       │
             │ + API/MCP/webhooks│ HMAC │ workers SKIP LOCKED
             └─────────┬─────────┘      └────────┬─────────┘
                       │                         │
                       └──────────┬──────────────┘
                                  ▼
                     PostgreSQL 16+ (serviço único)
                     ├─ schema public (tabelas upstream)
                     └─ tabelas elo_* (Elo Core)
```

- **Um único PostgreSQL** (serviço Postgres do Dokploy ou externo), com **duas fronteiras de schema**: tabelas upstream (`people`, `crm_*`, `outreach_*`, `whatsapp_*`, `api_keys`, `organizations`, ...) e tabelas `elo_*` gerenciadas pelas migrações SQLx do Elo Core.
- **Dois containers independentes**: app Next.js (Dockerfile da raiz, porta 3000) e `elo-core` (Dockerfile em `services/elo-core`, porta 8080, **sem domínio público** — só rede interna do Dokploy/Docker; se precisar receber webhooks, expor via rota proxy no Next ou subdomínio com validação HMAC).
- **Elo Core não acessa credenciais criptografadas do app TS** (envelope encryption usa `INTEGRATION_CREDENTIALS_KEY` e formato do app). Ele usa secrets próprios por env (`GROQ_API_KEY`, `WHATSAPP_API_TOKEN`, `ELO_INTERNAL_SECRET`, etc.) ou recebe tokens efêmeros via contrato interno. Se no futuro compartilhar credenciais, implementar exatamente o mesmo esquema de criptografia em Rust ou mover o segredo para um cofre/serviço de credenciais.

### 8.3 Pontos de integração limpos (sem conflito com upstream)

1. **Contrato HTTP interno TS ⇄ Rust**
   - Adicionar no Next um módulo novo `src/lib/elo/client.ts` e rotas novas `src/app/api/elo/[...path]/route.ts` (proxy autenticado pela sessão/tenant, encaminhando para `ELO_CORE_URL` com `Authorization: Bearer/HMAC` e `x-organization-id`).
   - Alternativa sem tocar em `proxy.ts`: chamadas server-side (RSC/route handlers/server actions) direto ao `ELO_CORE_URL`; o browser nunca fala com o Elo Core.
   - Autenticação mútua simples e barata: HMAC-SHA256 (`ELO_INTERNAL_SECRET`) no header `x-elo-signature` com timestamp + nonce, ou JWT curto assinado; validar `organization_id` em todas as queries do Elo Core (equivalente ao `runInOrganization`, fail-closed).
2. **Fluxo assíncrono via banco (outbox/inbox)**
   - O upstream já usa Postgres como fila (`crm_jobs`, `grid_jobs`, `outreach_mailbox_queue`, `scheduled_job_runs`). O Elo Core usa `elo_jobs` com `FOR UPDATE SKIP LOCKED` (já declarado no `Cargo.toml`/arquitetura).
   - Para eventos do AgentSDR → Elo Core, criar tabela/outbox nova (ex.: `elo_integration_outbox` ou `elo_events`) alimentada por um worker fino novo no TS, ou chamar o endpoint interno do Elo Core após os commits relevantes (ex.: novo inbound de webhook, novo draft/classificação). **Não modificar** as tabelas `crm_jobs` nem o worker do CRM para “entender” o Elo Core.
3. **Webhooks de entrada**
   - Manter os handlers atuais do AgentSDR intactos. Para novos canais do Elo Core (ex.: WhatsApp Cloud API, email provider), o Elo Core recebe em rota própria internalizada/proxied; ou uma rota nova `/api/elo/webhooks/[provider]` no Next valida e repassa.
   - Se o Elo Core expuser rota pública, adicionar apenas um prefixo específico na allowlist do `proxy.ts` (ex.: `/api/elo-webhooks/`), nunca alargar `/api/webhooks/`.
4. **UI nova sem tocar nas existentes**
   - Criar `src/app/elo/...` (ou nova seção no menu via componente novo) e `src/components/elo/...`. Rotas existentes do CRM/leads continuam servindo de backoffice. Se quiser embutir dados `elo_*` nas telas existentes, fazê-lo por componentes novos e props opcionais, não editando lógica central do upstream.
   - Para API pública de terceiros, reutilizar o padrão `/api/v1` + `withApiKey()`/escopos e `api_keys`, e/ou expor novos endpoints `/api/v1/elo/*`.
5. **MCP e Public API como superfícies de agente**
   - `/api/mcp` e `src/lib/mcp/tools/*` já são um ponto de encaixe natural para ferramentas do Elo Sales (ex.: novos tools `elo_*` registrados em arquivo novo, reutilizando `tools/runtime.ts`).
6. **Banco compartilhado com baixo acoplamento**
   - Elo Core escreve apenas em `elo_*`. Se precisar ler dados do CRM/leads, fazer via **views/consultas read-only** ou endpoints internos do Next (evita acoplar ao schema upstream e quebrar em upgrades). Se for inevitável ler `people`/`crm_records`, isolar em um único módulo `src/db/repo` em Rust e documentar as colunas usadas.
   - Não adicionar tabelas `elo_*` ao `OWNED_TABLES` do `drizzle.config.ts`; assim `drizzle-kit push` nunca tenta gerenciá-las. Migrações do Elo Core rodam por `sqlx::migrate!`/`ELO_MIGRATIONS_DIR` em transação própria, com SQL idempotente e ordenação garantida (app TS inicializa `db/schema.sql` primeiro; em seguida Elo Core aplica suas migrações).
   - Foreign keys para `organizations(id)` são desejáveis em `elo_*` que guardam dados de tenant; confirmar que a migração `elo_*` já usa `organization_id` (presente em 22 ocorrências no arquivo, verificar cobertura por tabela).
7. **Compatibilidade com upstream**
   - Manter um **fork Git** com remote `upstream` apontando para `Kandid-ai/AgentSDR` e `origin` para o fork Elo Sales; rebase/merge periódico de `upstream/main`.
   - Concentrar mudanças em **arquivos/diretórios novos**: `services/elo-core/**`, `src/app/elo/**`, `src/app/api/elo/**`, `src/lib/elo/**`, `src/components/elo/**`, `docs/elo-sales/**`, `scripts/elo-*` (ou nada em `scripts/` upstream).
   - Evitar editar `src/lib/schema.ts`, `drizzle.config.ts`, `src/proxy.ts`, `docker-compose.yml` e `.env.example` quando possível; quando necessário, mudanças mínimas e claramente marcadas (`// ELO SALES:`), facilitando merges. Para a allowlist do `proxy.ts`, preferir proxy server-side (não precisa alterar).
   - Usar flags de ambiente (`ELO_CORE_ENABLED`, `ELO_CORE_URL`, `ELO_INTERNAL_SECRET`) para que o fork continue funcionando como AgentSDR puro quando o serviço Rust estiver ausente.

### 8.4 O que reaproveitar diretamente vs. deixar opcional

| Categoria | Itens |
|---|---|
| **Reaproveitar diretamente** | App Next.js/UI, layout/navegação, Better Auth + organizações/papéis/convites, tenancy fail-closed (`runInOrganization`, registry), schema `people`/`companies`/`entity_columns`, CRM (`crm_records`, pipelines, conversas, classificações, sequences, drafts, tasks, referrals, meetings), inbox, email outreach (schema/fluxo, se houver canal de email compatível), webhooks com validação por org, criptografia de credenciais, API pública `/api/v1`, MCP server, health de filas `SKIP LOCKED`, `scheduled_job_runs`/daily rollover, analytics e grid administrativo, `docker/entrypoint.sh` (setup inicial), padrão de migrations one-shot. |
| **Opcional / adaptar** | Unipile (LinkedIn/WhatsApp), Apollo, OpenRouter (trocar/combinar com LLM do Elo Core), Google Workspace/Gmail, Cloudflare R2, Langfuse, Cal.com, Fathom, GoLogin, ElevenLabs/Gemini, call-worker/extensão WhatsApp Web, 17 provedores de enriquecimento, qualification legada. |
| **Não depende de terceiros pagos para instalar** | PostgreSQL 16+, Next.js/Bun, Drizzle, Better Auth, SMTP/Resend opcional (logs sem chave), MCP, API pública. |

---

## 9. Riscos técnicos e recomendações para Oracle ARM64 + Dokploy

### 9.1 Build e arquitetura ARM64

| Risco | Detalhe | Recomendação |
|---|---|---|
| Imagens multi-arquitetura | `oven/bun:1-alpine`, `postgres:18-alpine`, `rust:1.86-alpine`, `alpine:3.21` precisam suportar `linux/arm64`. | Validar `docker buildx build --platform linux/arm64` no CI; fixar tags/digests; evitar imagens sem arm64. |
| Build Next.js pesado em RAM | `next build` + `bun run build` (inclui bundle da extensão) consome 2–4 GB+; instâncias Oracle A1 pequenas (1 OCPU/6 GB) podem sofrer OOM/kill. | Buildar no CI/GitHub Actions ou máquina com mais RAM e publicar imagem `ghcr.io`; no Dokploy usar “deploy from registry image”; adicionar swap se buildar local; monitorar `dmesg`. |
| Build Rust lento/pesado | `lto="thin"`, `codegen-units=1` e `rust:1.86-alpine` (musl) aumentam tempo/RAM; `ring`/`aws-lc-rs` (via rustls/tokio/sqlx) podem exigir `perl`, `make`, `gcc`, `cmake` no builder Alpine — o Dockerfile só instala `musl-dev pkgconfig`. | Testar o build em ARM64; adicionar pacotes necessários (`build-base`, `perl`, `cmake` se exigido) ou usar `rust:1.86-slim-bookworm` com `rustls`; commitar `Cargo.lock`; cachear camadas (`cargo-chef`/registry) para acelerar. |
| Imagem `elo-core` mínima | Não há `ca-certificates` para chamadas HTTPS? O runner instala `ca-certificates`; ok. `wget` presente para healthcheck. | Manter healthcheck `/health`, `USER elo`, read-only rootfs se possível, limites de CPU/memória no Dokploy. |
| Contexto Docker | `.dockerignore` da raiz ignora `docs`, `tests`, `scripts` (exceto alguns), mas inclui `services/` se o build usar contexto raiz. | No Dokploy, configurar o Elo Core com **Context Path `services/elo-core`** (e Dockerfile `Dockerfile`), evitando enviar o monorepo inteiro ao builder. |

### 9.2 Escala, filas e concorrência

- **Nunca rodar mais de 1 réplica do app Next.js** enquanto os loops de outreach/WhatsApp/AI calling não tiverem lock distribuído. Dokploy deve ficar com `replicas=1`; deploys rolantes podem sobrepor brevemente duas instâncias (o upstream alerta que isso pode duplicar envios de email/WhatsApp). Recomendação: ativar `stop-first`/deploy com downtime curto ou migrar esses ticks para um worker único/lock no Elo Core.
- O Elo Core com `FOR UPDATE SKIP LOCKED` pode rodar N réplicas com segurança **desde que** jobs tenham idempotência e claims com `locked_at`/`locked_by` e recuperação de stale lock (`ELO_STALE_LOCK_SECONDS`).
- `crm` e `grid` workers do AgentSDR são seguros para sobreposição (`SKIP LOCKED`); os jobs agendados usam `scheduled_job_runs` para deduplicar slots.
- O `services/call-worker` é Node (não Bun) por limitação de WebSocket do Bun com Playwright; orçamento de RAM alto (browsers). Se usado, alocar instância/limites separados; provavelmente despriorizar no Elo Sales.

### 9.3 Banco de dados e conexões

- **Pool:** Next.js `DB_POOL_MAX=8` + Elo Core `ELO_DB_MAX_CONNECTIONS=6` (default) + call-worker/admin + eventual conexão do Dokploy. Com `max_connections=100` (default Postgres) e deploy rolante (2 containers temporários), o orçamento pode estourar. Recomendação: dimensionar `DB_POOL_MAX` + `ELO_DB_MAX_CONNECTIONS` ≤ 30–40 em produção; usar PgBouncer (transaction pooling) se escalar serviços; monitorar `pg_stat_activity`.
- **TLS:** dentro da rede Docker do Dokploy usar `DATABASE_SSL=disable` (compose já faz); para Postgres gerenciado externo manter TLS ligado (`sqlx tls-rustls`, `postgres` com `ssl: require`). Nunca expor a porta 5432 publicamente.
- **Migrations em dois donos:** o entrypoint do AgentSDR só cria schema em banco vazio (`db:setup --if-empty`); migrações incrementais são one-shot em `scripts/`. O Elo Core roda migrações SQLx (`migrate`) — garantir que: (a) o app suba primeiro ou que as migrações `elo_*` não dependam de tabelas ainda não criadas além de `organizations`; (b) migrações sejam idempotentes (`IF NOT EXISTS`); (c) não haja `DROP`/`ALTER` em tabelas upstream; (d) `Cargo.lock` e checksum SQLx estejam versionados.
- **Backups:** backup do volume Postgres (`/var/lib/postgresql` no Postgres 18+) e guardar `INTEGRATION_CREDENTIALS_KEY` separadamente; sem essa chave as credenciais de integração e `jwks` ficam ilegíveis. Testar restore.
- **Extensão/`gen_random_uuid`:** Postgres 16+ nativo; não requer `uuid-ossp`/`pgcrypto` em versões modernas (confirmar em Oracle/versão escolhida).

### 9.4 Dokploy e rede

- **Serviços:** Postgres como serviço de banco do Dokploy (com volume persistente e backup S3); app Next como Application (Dockerfile raiz, porta 3000, domínio HTTPS Traefik); `elo-core` como Application separada (Dockerfile/context `services/elo-core`, porta 8080, **sem domínio público**).
- **Comunicação interna:** usar o hostname interno do serviço (ex.: `elo-core:8080`) na mesma rede Docker do projeto; `ELO_CORE_URL=http://elo-core:8080`. Firewall/security list da Oracle só abre 80/443 (e 22 restrito); não publicar 3000/8080/5432.
- **Webhooks:** Unipile, Cal.com, Fathom e Gmail Pub/Sub exigem HTTPS público com `BETTER_AUTH_URL` correto (sem barra final). Para webhooks do Elo Core (WhatsApp Cloud API etc.), criar rota proxy no Next ou subdomínio próprio atrás do Traefik com validação de assinatura.
- **Variáveis:** configurar no Dokploy somente o bloco mínimo (`DATABASE_URL`, `DATABASE_SSL`, `BETTER_AUTH_URL`, `BETTER_AUTH_SECRET`, `INTEGRATION_CREDENTIALS_KEY`, `UNSUBSCRIBE_SECRET`, `RESEND_API_KEY`, `AUTH_EMAIL_FROM`) + `ELO_*` para o Elo Core. Nunca commitar `.env`; `.dockerignore` já exclui `.env*`.
- **Healthchecks:** app Next não tem healthcheck nativo no Dockerfile (só o Elo Core); configurar healthcheck HTTP no Dokploy para `/` ou `/sign-in` e para o Elo Core `/health`; garantir `start_period` adequado ao boot.
- **Oracle ARM64 free tier:** shapes Ampere A1 são burstable/ compartilhados; builds e picos de browser podem sofrer throttling. Preferir A1 com 4 OCPUs/24 GB (quando disponível) ou instância dedicada paga; monitorar CPU credits, swap e disco. Oracle bloqueia porta 25 de saída por padrão (não afeta Gmail API/HTTPS, mas afeta SMTP direto se algum dia for usado). Atentar para reclaim de instâncias idle em free tier.
- **Observabilidade:** logs do Next no Dokploy; Elo Core usa `tracing` JSON (`RUST_LOG=info,elo_core=info`); não logar segredos/tokens; `LANGFUSE_TRACING=off` se não quiser dados sensíveis de leads/transcrições em Langfuse.

### 9.5 Riscos funcionais/segurança

- `src/app/api/debug-env` existe no legado: revisar/remover ou restringir a operadores antes de produção.
- `services/elo-core` está **não rastreado** no Git no momento da auditoria: garantir que será adicionado ao repositório/fork certo, com `Cargo.lock`, e que o `.gitignore` não o exclua.
- `elo-core` em modo default `ELO_SIMULATION_MODE=true` e `ELO_AUTO_SEND_ENABLED=false`: manter esses defaults seguros em produção até validação; revisar antes de ativar envio real.
- Rate limits e custos: 17 provedores de enriquecimento e OpenRouter podem gerar custo se chaves forem configuradas; limitar por org/feature flags. Elo Core já prevê `AI_DAILY_TOKEN_LIMIT`/`AI_DAILY_COST_LIMIT_USD`.
- Single-instance do outreach + rolling deploy: configurar Dokploy para não manter duas instâncias simultâneas (ou aceitar janela curta com `INTERNAL_SCHEDULER`/pause switches).

---

## 10. Conclusão e próximos passos sugeridos

1. **Manter o fork MIT** com `LICENSE` e adicionar `NOTICE`/documentação de derivação; preservar remote `upstream` para merges.
2. **Usar o AgentSDR como base do backoffice/CRM/auth multi-tenant/leads/Postgres** e como referência de padrões (tenancy fail-closed, filas `SKIP LOCKED`, criptografia de credenciais, webhooks assinados).
3. **Isolar o Elo Core** em `services/elo-core` (container separado, tabelas `elo_*`, porta interna 8080), comunicando com o Next via contrato HTTP interno autenticado e/ou outbox no Postgres — sem alterar tabelas/rotas/queries do upstream.
4. **Tornar Unipile/Apollo/OpenRouter/enriquecimento/GoLogin/Cal.com/Fathom/ElevenLabs opcionais por feature flag**, com o Elo Core assumindo progressivamente os canais e a IA (Groq/Cloudflare Workers AI/OpenAI-compat, WhatsApp Cloud API, prospecção própria) e o app Next mantendo UI/CRM/identidade.
5. **Endurecer o deploy Oracle ARM64 + Dokploy**: buildar imagens multi-arch fora da instância pequena (ou com swap), limitar pools de conexão, manter 1 réplica do Next, backup do Postgres + `INTEGRATION_CREDENTIALS_KEY`, validar build Alpine/musl do Rust (`Cargo.lock`, pacotes de compilação) e healthchecks.
