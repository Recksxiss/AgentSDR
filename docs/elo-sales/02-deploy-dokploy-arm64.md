# Elo Sales — instalação local e deploy no Dokploy (Oracle ARM64)

Guia objetivo para rodar a stack enxuta do Elo Sales (`db` + `elo-core` + `app`)
em desenvolvimento local e em uma VPS Oracle Cloud ARM64 com Dokploy.

Arquivos da stack (todos aditivos em relação ao upstream):

| Arquivo | Função |
|---|---|
| `docker-compose.elo.yml` | 3 containers: `db` (Postgres 18), `elo-core` (Rust) e `app` (AgentSDR/Next.js) |
| `.env.elo.example` | Modelo documentado de variáveis de ambiente |
| `scripts/elo/backup-postgres-r2.sh` | Backup `pg_dump` + `gzip` + SHA-256 + upload R2 + retenção |
| `services/elo-core/` | Núcleo Elo em Rust (build multi-arquitetura ARM64/AMD64) |

Princípios da stack:

- **Sem Redis, Kubernetes ou containers extras.** A fila do `elo-core` usa o
  próprio PostgreSQL (`FOR UPDATE SKIP LOCKED`).
- **Banco não exposto:** `db` e `elo-core` não publicam portas no host; só o
  `app` publica `${PORT:-3000}` e é acessado via proxy/HTTPS.
- **Seguro por padrão:** `ELO_SIMULATION_MODE=true` e
  `ELO_AUTO_SEND_ENABLED=false`. Nada é enviado externamente até você mudar
  conscientemente esses valores.
- **Compatível com ARM64 e AMD64:** imagens oficiais multi-arquitetura
  (`postgres:18-alpine`, `rust:1.86-alpine`, `oven/bun:1-alpine`), build nativo
  na arquitetura da VPS.

---

## 1. Instalação local

Pré-requisitos: Docker Desktop/Engine com Docker Compose v2 e `openssl`.

```bash
# na raiz do repositório
cp .env.elo.example .env.elo

# gere os segredos obrigatórios e cole no .env.elo
openssl rand -hex 32   # POSTGRES_PASSWORD (ou apenas letras/números)
openssl rand -hex 32   # BETTER_AUTH_SECRET
openssl rand -hex 32   # INTEGRATION_CREDENTIALS_KEY
openssl rand -hex 32   # UNSUBSCRIBE_SECRET
openssl rand -hex 32   # ELO_INTERNAL_SECRET
```

Edite `.env.elo` e preencha no mínimo:

```dotenv
APP_URL=http://localhost:3000
POSTGRES_PASSWORD=...
BETTER_AUTH_SECRET=...
INTEGRATION_CREDENTIALS_KEY=...
UNSUBSCRIBE_SECRET=...
ELO_INTERNAL_SECRET=...
ELO_SIMULATION_MODE=true
ELO_AUTO_SEND_ENABLED=false
```

Suba a stack (o primeiro build do Next.js e do Rust pode levar vários minutos):

```bash
docker compose -f docker-compose.elo.yml --env-file .env.elo up -d --build
docker compose -f docker-compose.elo.yml --env-file .env.elo ps
```

Verificações rápidas:

```bash
# app responde
curl -I http://localhost:3000

# elo-core saudável (porta interna, não publicada)
docker compose -f docker-compose.elo.yml --env-file .env.elo \
  exec elo-core wget -qO- http://127.0.0.1:8080/health

# logs
docker compose -f docker-compose.elo.yml --env-file .env.elo logs -f app elo-core
```

Primeiro acesso:

1. Abra `http://localhost:3000` — será redirecionado para `/setup`.
2. Crie o usuário admin e a organização.
3. O `app` cria o schema no primeiro start (banco vazio) e o `elo-core` aplica
   suas migrações (`_elo_migrations`) automaticamente.

Comandos úteis:

```bash
# parar preservando o volume elo-db-data
docker compose -f docker-compose.elo.yml --env-file .env.elo down

# ATENÇÃO: apaga o banco
docker compose -f docker-compose.elo.yml --env-file .env.elo down -v
```

> O arquivo `.env.elo` real não deve ir para o Git. O `.gitignore` do upstream
> ignora `.env*`; ao versionar o modelo `.env.elo.example`, use
> `git add -f .env.elo.example`.

---

## 2. Provisionar a VPS Oracle ARM64

Recomendação mínima: instância Ampere A1 (ARM64), Ubuntu 22.04/24.04,
4 OCPU e 16–24 GB de RAM (a camada Always Free da Oracle oferece até 4 OCPU /
24 GB). Para instâncias menores, adicione swap antes do build.

1. **Rede/NSG da Oracle:** libere apenas TCP 22 (SSH, idealmente restrito ao
   seu IP), 80 e 443. **Não** libere 3000, 5432 nem 8080.
2. **Swap (recomendado para o build em VPS):**

   ```bash
   sudo fallocate -l 4G /swapfile
   sudo chmod 600 /swapfile
   sudo mkswap /swapfile
   sudo swapon /swapfile
   echo '/swapfile none swap sw 0 0' | sudo tee -a /etc/fstab
   ```

3. **Dokploy:** instale seguindo a documentação oficial
   (<https://docs.dokploy.com/docs/core/installation>), por exemplo:

   ```bash
   curl -sSL https://dokploy.com/install.sh | sudo sh
   ```

   Acesse o painel em `http://IP_DA_VPS:3000` (conclua o setup inicial e
   troque a senha). A porta 3000 do Dokploy é do painel, não do Elo Sales.

4. **DNS:** crie um registro `A` (ou `AAAA`, se usar IPv6) de
   `elo.seudominio.com.br` apontando para o IP público da VPS.

---

## 3. Deploy no Dokploy (Docker Compose)

No Dokploy, crie um projeto e adicione um serviço do tipo **Compose**.

1. **Source:** conecte o GitHub e selecione o fork
   (`Recksxiss/AgentSDR` ou o fork da sua organização) e a branch de deploy
   (ex.: `main`).
2. **Compose Path:** `docker-compose.elo.yml`.
3. **Environment:** cole o conteúdo do `.env.elo` preenchido (o Dokploy grava
   um `.env` ao lado do compose e o `--env-file`/Compose o lê). Ajuste para
   produção:

   ```dotenv
   APP_URL=https://elo.seudominio.com.br
   BETTER_AUTH_URL=https://elo.seudominio.com.br
   NEXT_PUBLIC_APP_URL=https://elo.seudominio.com.br
   POSTGRES_PASSWORD=<senha forte, só letras/números>
   BETTER_AUTH_SECRET=<openssl rand -hex 32>
   INTEGRATION_CREDENTIALS_KEY=<openssl rand -hex 32>
   UNSUBSCRIBE_SECRET=<openssl rand -hex 32>
   ELO_INTERNAL_SECRET=<openssl rand -hex 32>
   ELO_SIMULATION_MODE=true
   ELO_AUTO_SEND_ENABLED=false
   ```

   Não altere `COMPOSE_PROJECT_NAME` (o Dokploy usa essa variável para
   identificar o projeto). Guarde uma cópia de `INTEGRATION_CREDENTIALS_KEY`
   fora do servidor: sem ela, as credenciais de integrações salvas no banco
   ficam ilegíveis.

4. **Build na VPS:** o compose usa `build:` para `elo-core` e `app`. O Dokploy
   clona o repositório no servidor e compila nativamente em ARM64. O build do
   Next.js consome bastante RAM; se for interrompido por falta de memória,
   aumente a swap ou faça build em CI e publique a imagem em registry.
5. **Domínio:** na aba **Domains** do serviço Compose, adicione:
   - **Host:** `elo.seudominio.com.br`
   - **Service:** `app`
   - **Container Port:** `3000`
   - **HTTPS:** ativado, certificado Let's Encrypt

   O Dokploy/Traefik cuida do TLS e do redirecionamento; não publique a porta
   3000 no firewall.
6. **Deploy:** clique em **Deploy** e acompanhe **Logs** e **Deployments**.
   O primeiro start cria o schema do Postgres (banco vazio) e aplica as
   migrações do `elo-core`.
7. **Validação:** abra `https://elo.seudominio.com.br`, crie o admin em
   `/setup` e confira os logs de `elo-core` (`migrações aplicadas`, saúde OK).

> A stack sobe com 3 containers: `db` (healthcheck `pg_isready`), `elo-core`
> (healthcheck `GET /health` na porta 8080 interna) e `app` (depende dos dois
> saudáveis). Os limites de memória/CPU (`db` 512 MB/1 CPU, `elo-core`
> 384 MB/0,75 CPU, `app` 1 GB/1,5 CPU) podem ser ajustados no
> `docker-compose.elo.yml` conforme o tamanho da VPS.

---

## 4. Backup do PostgreSQL para Cloudflare R2

O script `scripts/elo/backup-postgres-r2.sh`:

- executa `pg_dump` (SQL) comprimido com `gzip`;
- calcula o SHA-256 do dump (arquivo `.sha256` no formato do `sha256sum -c`);
- envia dump e checksum para o R2 via AWS CLI (`aws s3 cp --endpoint-url`);
- remove backups mais antigos que `R2_BACKUP_RETENTION_DAYS` (padrão 14);
- aceita `--dry-run` (faz dump + checksum local, sem chamar a AWS).

### 4.1 Preparar o Cloudflare R2

1. No painel da Cloudflare, crie um bucket (ex.: `elo-sales-backups`).
2. Crie um **API Token do R2** com permissão **Object Read & Write**
   restrita a esse bucket. Anote:
   - `R2_ACCOUNT_ID` (ID da conta Cloudflare)
   - `R2_ACCESS_KEY_ID` e `R2_SECRET_ACCESS_KEY` (credenciais S3 do token)
3. Endpoint S3: `https://<R2_ACCOUNT_ID>.r2.cloudflarestorage.com`.

### 4.2 Preparar o host da VPS

O backup roda no **host** (Server Job do Dokploy), usando `docker exec` no
container do banco e o AWS CLI instalado na VPS. Os containers continuam
enxutos (sem AWS CLI nem cliente Postgres extras nas imagens).

```bash
# AWS CLI v2 (Linux ARM64)
curl -fsSL "https://awscli.amazonaws.com/awscli-exe-linux-aarch64.zip" -o /tmp/awscliv2.zip
unzip -q /tmp/awscliv2.zip -d /tmp
sudo /tmp/aws/install
aws --version

# Copie o script do repositório para uma pasta estável
sudo mkdir -p /opt/elo-sales/scripts
sudo cp scripts/elo/backup-postgres-r2.sh /opt/elo-sales/scripts/
sudo chmod 755 /opt/elo-sales/scripts/backup-postgres-r2.sh

# Variáveis do backup (somente root; nunca commite este arquivo)
sudo mkdir -p /etc/elo-sales
sudo tee /etc/elo-sales/backup.env >/dev/null <<'EOF'
R2_ACCOUNT_ID=<account_id>
R2_ACCESS_KEY_ID=<access_key_id>
R2_SECRET_ACCESS_KEY=<secret_access_key>
R2_BUCKET=elo-sales-backups
R2_BACKUP_RETENTION_DAYS=14
POSTGRES_DB=agentsdr
POSTGRES_USER=agentsdr
POSTGRES_PASSWORD=<mesma senha do banco>
DB_CONTAINER=<nome do container db; veja abaixo>
EOF
sudo chmod 600 /etc/elo-sales/backup.env
```

Descubra o nome do container do banco (varia com o nome do projeto no
Dokploy):

```bash
docker ps --format '{{.Names}}' | grep -E 'db-1$'
# exemplo: elo-sales-db-1  ou  <projeto>-db-1
```

Teste manualmente em dry-run e depois de verdade:

```bash
sudo bash -c 'set -a; . /etc/elo-sales/backup.env; set +a; \
  /opt/elo-sales/scripts/backup-postgres-r2.sh --dry-run'

sudo bash -c 'set -a; . /etc/elo-sales/backup.env; set +a; \
  /opt/elo-sales/scripts/backup-postgres-r2.sh'
```

(O script também funciona sem `DB_CONTAINER`, usando `pg_dump` local e
`DATABASE_URL`/variáveis `PG*`, desde que `postgresql-client` esteja instalado
na VPS.)

### 4.3 Agendar como Server Schedule Job no Dokploy

Como os containers da stack não incluem AWS CLI nem `pg_dump`, use um
**Server Job** do Dokploy (executa no host), e não um Compose Job.

1. No Dokploy, abra **Infrastructure → <sua VPS> → Schedules**.
2. Clique em **Add schedule**:
   - **Name:** `elo-postgres-backup-r2`
   - **Schedule:** `0 3 * * *` (diário às 03:00)
   - **Timezone:** `America/Sao_Paulo` (ou `UTC`)
   - **Enabled:** ligado
3. No editor de **Script**, informe:

   ```bash
   #!/usr/bin/env bash
   set -euo pipefail
   set -a
   . /etc/elo-sales/backup.env
   set +a
   /opt/elo-sales/scripts/backup-postgres-r2.sh
   ```

4. Salve e clique em **Run now** para validar; confira a saída em **Runs**.
   O log mostra o nome do arquivo, tamanho, checksum e objetos removidos.

> Sempre que atualizar `scripts/elo/backup-postgres-r2.sh` no repositório,
> copie a nova versão para `/opt/elo-sales/scripts/` na VPS.

### 4.4 Restaurar um backup

```bash
# baixar dump + checksum
aws s3 cp s3://elo-sales-backups/elo-sales/postgres/elo-sales-AAAAMMDDTHHMMSSZ.sql.gz . \
  --endpoint-url "https://<R2_ACCOUNT_ID>.r2.cloudflarestorage.com"
aws s3 cp s3://elo-sales-backups/elo-sales/postgres/elo-sales-AAAAMMDDTHHMMSSZ.sql.gz.sha256 . \
  --endpoint-url "https://<R2_ACCOUNT_ID>.r2.cloudflarestorage.com"

# validar integridade
sha256sum -c elo-sales-AAAAMMDDTHHMMSSZ.sql.gz.sha256

# restaurar no container db (o dump usa --clean --if-exists)
gunzip -c elo-sales-AAAAMMDDTHHMMSSZ.sql.gz | \
  docker exec -i <container-db> psql -U agentsdr -d agentsdr -v ON_ERROR_STOP=1
```

Guarde também `INTEGRATION_CREDENTIALS_KEY`: um banco restaurado sem a chave
original não consegue descriptografar as credenciais de integrações.

---

## 5. Health checks e operação

```bash
# estado e saúde dos 3 containers
docker compose -f docker-compose.elo.yml ps

# elo-core (porta interna 8080)
docker compose -f docker-compose.elo.yml exec elo-core \
  wget -qO- http://127.0.0.1:8080/health

# banco
docker compose -f docker-compose.elo.yml exec db \
  pg_isready -U agentsdr -d agentsdr

# app (via proxy local/Traefik em produção)
curl -fsS -o /dev/null -w '%{http_code}\n' http://127.0.0.1:3000/sign-in

# logs recentes
docker compose -f docker-compose.elo.yml logs --tail=200 app elo-core db
```

O que observar:

- `db`: healthcheck `pg_isready` deve ficar `healthy`; o volume `elo-db-data`
  precisa existir (`docker volume inspect elo-db-data`).
- `elo-core`: healthcheck em `/health`; logs de migração `_elo_migrations` e
  ausência de erros de conexão com o banco.
- `app`: só inicia depois de `db` e `elo-core` saudáveis; em produção o
  domínio deve responder HTTPS com certificado válido e `/sign-in` deve abrir.
- Recursos: `docker stats` para confirmar que os limites definidos no compose
  estão adequados à VPS.
- Kill switches: confirme `ELO_SIMULATION_MODE=true` e
  `ELO_AUTO_SEND_ENABLED=false` nos logs/config até decidir liberar envios.
  Ao liberar, faça em etapas: primeiro `ELO_AUTO_SEND_ENABLED=true` com
  simulação ligada (se aplicável), valide, e só então desligue a simulação.

Se o build ou o `app` falhar por memória na VPS, verifique `dmesg`/logs do
Dokploy, aumente a swap ou construa a imagem em CI.

---

## 6. Rotação de credenciais

Boas práticas: nunca rotacione sem backup recente e sem confirmar que o novo
valor está salvo fora do servidor. Após mudar o ambiente no Dokploy, faça um
novo deploy/redeploy para recriar os containers.

| Credencial | Como rotacionar | Impacto |
|---|---|---|
| `BETTER_AUTH_SECRET` | Gere novo valor, atualize no ambiente e redeploy do `app` | Todos os usuários são deslogados |
| `UNSUBSCRIBE_SECRET` | Gere novo valor, atualize e redeploy do `app` | Links de unsubscribe em e-mails já enviados deixam de validar |
| `ELO_INTERNAL_SECRET` | Gere novo valor e atualize **nos dois lados** (`app` e `elo-core`) no mesmo deploy | Chamadas internas falham enquanto os valores estiverem diferentes |
| `POSTGRES_PASSWORD` | `ALTER USER agentsdr WITH PASSWORD '<nova>';` no container `db`, atualize `POSTGRES_PASSWORD` no ambiente e redeploy de `app` e `elo-core` | Conexões existentes seguem até o restart; depois só a nova senha funciona |
| `INTEGRATION_CREDENTIALS_KEY` | Siga `docs/configuration.md` (seção “rotating the encryption key”): backup, nova chave em `INTEGRATION_CREDENTIALS_KEY`, antiga em `LEGACY_INTEGRATION_CREDENTIALS_KEYS`, `bun run rotate:integration-credentials` (dry-run) e depois `-- --apply`; atualize o ambiente e redeploy | Sem o procedimento, as integrações salvas ficam ilegíveis |
| Credenciais R2 (backup) | Crie um novo API Token no R2, atualize `/etc/elo-sales/backup.env`, rode o backup e então revogue o token antigo | Nenhum impacto na aplicação |
| `GROQ_API_KEY`, `CLOUDFLARE_AI_API_TOKEN`, `OPENAI_COMPAT_API_KEY`, `WHATSAPP_*`, `EMAIL_SMTP_*`, `WEBHOOK_SIGNING_SECRET`, credenciais BigQuery | Rotacione no provedor, atualize o ambiente e redeploy | Depende do serviço; mantenha simulação/auto-send desligados durante a troca |

Exemplo de troca de senha do Postgres:

```bash
docker compose -f docker-compose.elo.yml exec db \
  psql -U agentsdr -d agentsdr -c "ALTER USER agentsdr WITH PASSWORD 'NovaSenha123';"
# atualize POSTGRES_PASSWORD no .env/Dokploy e faça redeploy de app e elo-core
```

---

## 7. Estratégia de atualização preservando compatibilidade com o upstream

O repositório é um fork de `Kandid-ai/AgentSDR`. Regra de ouro: **o Elo Sales
só adiciona arquivos novos; nenhum arquivo do upstream é editado.** Isso mantém
o merge com `upstream/main` livre de conflitos.

Arquivos/ pastas do Elo (não tocar em arquivos existentes do upstream):

- `docker-compose.elo.yml`
- `.env.elo.example`
- `scripts/elo/backup-postgres-r2.sh`
- `docs/elo-sales/`
- `services/elo-core/`

### 7.1 Atualizar a partir do upstream

```bash
# remotes esperados
git remote -v   # origin = seu fork; upstream = https://github.com/Kandid-ai/AgentSDR.git

# 1) Backup antes de qualquer atualização
sudo bash -c 'set -a; . /etc/elo-sales/backup.env; set +a; \
  /opt/elo-sales/scripts/backup-postgres-r2.sh'

# 2) Atualizar referências e revisar o changelog/migrações do upstream
git fetch origin
git fetch upstream
git log --oneline HEAD..upstream/main

# 3) Criar uma branch/tag de segurança do estado atual
git tag elo-pre-update-$(date -u +%Y%m%d%H%M%S)

# 4) Trazer o upstream
git checkout main
git pull --ff-only origin main
git merge --no-edit upstream/main
```

Se houver conflito:

- Em arquivos do upstream, prefira a versão do upstream e reaplique apenas o
  que for estritamente necessário em **arquivos novos** do Elo.
- Nunca edite `Dockerfile`, `docker-compose.yml`, `.env.example`, `package.json`
  ou código em `src/` para acomodar o Elo: use `docker-compose.elo.yml` e
  variáveis de ambiente.

### 7.2 Aplicar a atualização no Dokploy

1. Leia o `CHANGELOG.md` do upstream e execute migrações manuais indicadas
   **antes** de subir a nova imagem (o app só cria schema em banco vazio).
2. Faça push da branch atualizada no fork e dispare o deploy no Dokploy
   (ou aguarde o Auto Deploy).
3. O compose reconstruirá `app` e `elo-core`. O volume `elo-db-data` é
   preservado; as migrações do `elo-core` são idempotentes e registradas em
   `_elo_migrations`.
4. Valide com a seção de health checks: `docker compose ps`, `/health` do
   `elo-core`, `/sign-in` do app e logs sem erros.

### 7.3 Rollback

```bash
# no repositório: voltar para a tag anterior e fazer push (ou apontar o
# Dokploy para a tag/commit anterior)
git checkout elo-pre-update-AAAAMMDDTHHMMSSZ
git push --force-with-lease origin HEAD:main   # apenas se necessário e combinado
```

No Dokploy, faça deploy do commit/tag anterior. O volume do banco permanece;
se a atualização tiver rodado migrações incompatíveis, restaure o dump feito
no passo 1 antes de subir a versão anterior.
