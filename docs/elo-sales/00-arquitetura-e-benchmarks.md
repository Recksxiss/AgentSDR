# Elo Sales — Arquitetura, MVP e Plano de Benchmarks

> Base: fork de [`Kandid-ai/AgentSDR`](https://github.com/Kandid-ai/AgentSDR) (Licença **MIT**, © 2026 Kandid) em `Recksxiss/AgentSDR`.
> Nenhum arquivo central do upstream foi modificado — toda a extensão do Elo Sales é **estritamente aditiva**.

## 1. Visão geral da arquitetura híbrida

```text
Internet / Dokploy (Traefik TLS)
          │
          ▼
┌──────────────────────────────┐      HTTP interno + X-Elo-Internal-Secret
│  app (Next.js 16 / Bun)      │──────────────────────────────────────────┐
│  • Frontend/CRM AgentSDR     │                                          ▼
│  • Auth Better Auth + Orgs   │                            ┌───────────────────────────┐
│  • Proxy /api/elo/[...path]  │                            │  elo-core (Rust / Axum)   │
│  • Painel /elo               │                            │  • Prospecção modular     │
└──────────────┬───────────────┘                            │  • IA Groq/CF/OpenAI-comp │
               │                                            │  • 13 ferramentas audit.  │
               │ PostgreSQL 18 (único banco)                │  • Worker SKIP LOCKED     │
               ▼                                            │  • Cache & cotas          │
┌───────────────────────────────────────────────────────┐   └─────────────┬─────────────┘
│  db (postgres:18-alpine)                              │◄────────────────┘
│  • Tabelas upstream (allowlist drizzle-kit)           │
│  • Tabelas elo_* (migrações SQLx independentes)       │
└───────────────────────────────────────────────────────┘
```

- **Sem Redis, sem Kubernetes e sem microserviços desnecessários.** Apenas 3 containers no [docker-compose.elo.yml](file:///D:/Projetos%20rick/dwello%20ia/docker-compose.elo.yml).
- **Multi-tenancy preservado:** `X-Elo-Organization-Id` extraído da sessão Better Auth pelo proxy `/api/elo/[...path]`.
- **Segurança por padrão:** `ELO_SIMULATION_MODE=true` e `ELO_AUTO_SEND_ENABLED=false` em todos os ambientes iniciais.

## 2. Mapa de entregáveis

| Frente | Arquivos principais |
|---|---|
| Auditoria upstream | [01-auditoria-agentsdr.md](file:///D:/Projetos%20rick/dwello%20ia/docs/elo-sales/01-auditoria-agentsdr.md) |
| Modelo de dados (`elo_*`) | [0001_elo_sales.sql](file:///D:/Projetos%20rick/dwello%20ia/services/elo-core/migrations/0001_elo_sales.sql), [0002_elo_seed_knowledge.sql](file:///D:/Projetos%20rick/dwello%20ia/services/elo-core/migrations/0002_elo_seed_knowledge.sql), [03-modelo-dados-elo.md](file:///D:/Projetos%20rick/dwello%20ia/docs/elo-sales/03-modelo-dados-elo.md) |
| Elo Core (Rust) | [Cargo.toml](file:///D:/Projetos%20rick/dwello%20ia/services/elo-core/Cargo.toml), [Dockerfile](file:///D:/Projetos%20rick/dwello%20ia/services/elo-core/Dockerfile), `services/elo-core/src/{main,config,db,error,models}.rs`, `src/{ai,prospecting,tools,comms,api}/mod.rs` |
| Infra & Deploy Dokploy | [docker-compose.elo.yml](file:///D:/Projetos%20rick/dwello%20ia/docker-compose.elo.yml), [.env.elo.example](file:///D:/Projetos%20rick/dwello%20ia/.env.elo.example), [backup-postgres-r2.sh](file:///D:/Projetos%20rick/dwello%20ia/scripts/elo/backup-postgres-r2.sh), [02-deploy-dokploy-arm64.md](file:///D:/Projetos%20rick/dwello%20ia/docs/elo-sales/02-deploy-dokploy-arm64.md) |
| Integração Next.js | `src/lib/elo/client.ts`, `src/app/api/elo/[...path]/route.ts`, `src/app/elo/page.tsx` |

## 3. Ferramentas reais do agente (13/13)

1. `search_leads` — filtros por UF, cidade, estágio e tipo (`pj`/`pf`).
2. `enrich_lead` — BrasilAPI com cache TTL em PostgreSQL (7 dias).
3. `qualify_opportunity` — score determinístico 0–100 (economiza tokens de IA).
4. `get_conversation_history` — histórico persistente por lead.
5. `search_elo_knowledge` — somente documentos `verified = true` (anti-alucinação).
6. `draft_message` — natural, curta (≤180 chars por padrão), máximo 1 pergunta.
7. `send_authorized_message` — respeita modo `manual`/`semi_auto`/`auto`, simulação, idempotência e opt-out LGPD.
8. `schedule_followup` — agendamento idempotente na fila PostgreSQL.
9. `update_crm` — estágio, intenção e memória persistente (`agent_memory`).
10. `detect_commercial_intent` — classificação determinística rápida (evita chamadas desnecessárias à IA).
11. `escalate_hot_lead` — encaminhamento humano imediato.
12. `record_optout` — bloqueio definitivo + lista de supressão global (`elo_suppression_list`) + cancelamento de follow-ups pendentes.
13. `get_metrics` — métricas de funil, envios, tokens, custo e cache hits.

Todas as execuções são registradas em `elo_tool_audit_logs` com entrada, saída, status (`ok`/`denied`/`error`), ator e duração em ms.

## 4. Compatibilidade com upstream (`Kandid-ai/AgentSDR`)

```sh
git fetch upstream
git merge upstream/main
```

Como `drizzle.config.ts` usa allowlist (`OWNED_TABLES`), as tabelas `elo_*` nunca são removidas em migrações do upstream. O único cuidado no `.gitignore` é que `.env.elo.example` requer `git add -f .env.elo.example` caso queira versioná-lo.

## 5. Benchmarks — status honesto

> **Nenhum número de desempenho foi inventado.**

Nesta estação Windows:
- `rustc 1.101.0` e `cargo` foram instalados e o `Cargo.lock` resolveu **283 crates** sem conflito.
- O linker C/MSVC (`link.exe`) e o `docker` não estão instalados localmente, então a compilação binária/release do Rust e a execução de `cargo test` **não foram executadas aqui**.
- As **47 instruções SQL** das migrações `elo_*` foram validadas com o parser real do PostgreSQL (`pglast`/`libpg_query`), e todos os structs `sqlx::FromRow` foram conferidos coluna a coluna.
- O script `scripts/elo/backup-postgres-r2.sh` foi validado com `bash -n`, `--help` e `--dry-run`.

### Como executar os benchmarks reais no Oracle ARM64 / Docker

```sh
# 1. Build multi-stage e testes Rust
docker build -t elo-core:bench ./services/elo-core
docker run --rm -v "$PWD/services/elo-core:/app" -w /app rust:1.86-alpine \
  sh -c "apk add --no-cache musl-dev build-base perl pkgconfig && cargo test"

# 2. Subir stack enxuta (modo simulação)
docker compose -f docker-compose.elo.yml --env-file .env.elo up -d --build

# 3. Medir RAM/CPU ocioso e sob carga
docker stats --no-stream

# 4. Métricas Prometheus e saúde
curl -s http://127.0.0.1:8080/health | jq .
curl -s http://127.0.0.1:8080/metrics
```
