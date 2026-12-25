#!/usr/bin/env bash
# ============================================================================
# Backup do PostgreSQL do Elo Sales para Cloudflare R2 (endpoint S3)
# ============================================================================
# - Faz pg_dump (SQL) comprimido com gzip
# - Calcula SHA-256 do arquivo .sql.gz
# - Envia o dump e o checksum para o R2 via AWS CLI (aws s3 cp --endpoint-url)
# - Aplica retenção configurável (R2_BACKUP_RETENTION_DAYS)
# - Suporta --dry-run (faz o dump local e mostra o que faria, sem chamar a AWS)
#
# Uso:
#   backup-postgres-r2.sh [--dry-run] [--help]
#
# Variáveis obrigatórias:
#   Banco (escolha uma forma):
#     DB_CONTAINER=<nome do container postgres> + POSTGRES_PASSWORD
#       (executa pg_dump dentro do container via docker exec)
#     OU pg_dump local + DATABASE_URL
#     OU pg_dump local + POSTGRES_PASSWORD (PGHOST/PGPORT/PGUSER/PG* opcionais)
#   Upload (obrigatórias fora do --dry-run):
#     R2_ACCOUNT_ID, R2_ACCESS_KEY_ID, R2_SECRET_ACCESS_KEY, R2_BUCKET
#   Opcionais:
#     R2_ENDPOINT (padrão: https://<R2_ACCOUNT_ID>.r2.cloudflarestorage.com)
#     R2_BACKUP_PREFIX (padrão: elo-sales/postgres)
#     R2_BACKUP_RETENTION_DAYS (padrão: 14, mínimo 1)
#     POSTGRES_DB (padrão: agentsdr), POSTGRES_USER (padrão: agentsdr)
#
# Exemplo (host Dokploy, chamado por um Server Schedule Job):
#   DB_CONTAINER=$(docker ps --format '{{.Names}}' | grep -m1 'db-1$')
#   ...
# ============================================================================
set -euo pipefail

DRY_RUN=false

usage() {
  cat <<'EOF'
Uso: backup-postgres-r2.sh [--dry-run]

Faz pg_dump comprimido (gzip) do PostgreSQL, gera checksum SHA-256,
envia os dois arquivos para o Cloudflare R2 via AWS CLI e aplica retenção.

  --dry-run   Executa apenas o dump local + checksum e imprime as ações que
              seriam feitas (upload e remoção). Não chama a AWS CLI.
  -h, --help  Mostra esta ajuda.

Principais variáveis de ambiente:
  DB_CONTAINER, POSTGRES_PASSWORD, POSTGRES_DB, POSTGRES_USER, DATABASE_URL
  R2_ACCOUNT_ID, R2_ACCESS_KEY_ID, R2_SECRET_ACCESS_KEY, R2_BUCKET
  R2_BACKUP_RETENTION_DAYS (padrão 14), R2_BACKUP_PREFIX (padrão elo-sales/postgres)
EOF
}

log() {
  printf '[%s] %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$*"
}

warn() {
  printf '[%s] AVISO: %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$*" >&2
}

die() {
  printf '[%s] ERRO: %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$*" >&2
  exit 1
}

for arg in "$@"; do
  case "$arg" in
    --dry-run) DRY_RUN=true ;;
    -h|--help) usage; exit 0 ;;
    *) usage >&2; die "Opção desconhecida: $arg" ;;
  esac
done

# ---------------------------------------------------------------------------
# Configuração
# ---------------------------------------------------------------------------
POSTGRES_DB="${POSTGRES_DB:-agentsdr}"
POSTGRES_USER="${POSTGRES_USER:-agentsdr}"
DB_CONTAINER="${DB_CONTAINER:-}"
DATABASE_URL="${DATABASE_URL:-}"

R2_ACCOUNT_ID="${R2_ACCOUNT_ID:-}"
R2_ACCESS_KEY_ID="${R2_ACCESS_KEY_ID:-}"
R2_SECRET_ACCESS_KEY="${R2_SECRET_ACCESS_KEY:-}"
R2_BUCKET="${R2_BUCKET:-}"
R2_BACKUP_RETENTION_DAYS="${R2_BACKUP_RETENTION_DAYS:-14}"
R2_BACKUP_PREFIX="${R2_BACKUP_PREFIX:-elo-sales/postgres}"
R2_ENDPOINT="${R2_ENDPOINT:-}"

# Normaliza prefixo e endpoint.
R2_BACKUP_PREFIX="${R2_BACKUP_PREFIX#/}"
R2_BACKUP_PREFIX="${R2_BACKUP_PREFIX%/}"
R2_ENDPOINT="${R2_ENDPOINT%/}"
if [ -z "$R2_ENDPOINT" ] && [ -n "$R2_ACCOUNT_ID" ]; then
  R2_ENDPOINT="https://${R2_ACCOUNT_ID}.r2.cloudflarestorage.com"
fi

# ---------------------------------------------------------------------------
# Validações de entrada
# ---------------------------------------------------------------------------
case "$R2_BACKUP_RETENTION_DAYS" in
  ''|*[!0-9]*) die "R2_BACKUP_RETENTION_DAYS deve ser um inteiro >= 1 (atual: '$R2_BACKUP_RETENTION_DAYS')" ;;
esac
if [ "$R2_BACKUP_RETENTION_DAYS" -lt 1 ]; then
  die "R2_BACKUP_RETENTION_DAYS deve ser >= 1 (atual: $R2_BACKUP_RETENTION_DAYS)"
fi

for cmd in gzip awk date mktemp; do
  command -v "$cmd" >/dev/null 2>&1 || die "Comando obrigatório não encontrado: $cmd"
done

if [ -n "$DB_CONTAINER" ]; then
  command -v docker >/dev/null 2>&1 || die "DB_CONTAINER foi definido, mas o comando 'docker' não existe."
  running="$(docker inspect -f '{{.State.Running}}' "$DB_CONTAINER" 2>/dev/null || true)"
  [ "$running" = "true" ] || die "Container do banco '$DB_CONTAINER' não está em execução."
  if [ -z "${PGPASSWORD:-${POSTGRES_PASSWORD:-}}" ]; then
    die "Defina POSTGRES_PASSWORD (ou PGPASSWORD) para o pg_dump via docker exec."
  fi
else
  command -v pg_dump >/dev/null 2>&1 || die "pg_dump não encontrado. Instale postgresql-client ou defina DB_CONTAINER."
  if [ -z "$DATABASE_URL" ] && [ -z "${PGPASSWORD:-${POSTGRES_PASSWORD:-}}" ]; then
    die "Defina DATABASE_URL ou POSTGRES_PASSWORD (ou PGPASSWORD) para o pg_dump local."
  fi
fi

if [ "$DRY_RUN" = false ]; then
  command -v aws >/dev/null 2>&1 || die "AWS CLI ('aws') não encontrado. Instale o AWS CLI v2 para enviar ao R2."
  [ -n "$R2_BUCKET" ] || die "Defina R2_BUCKET."
  [ -n "$R2_ENDPOINT" ] || die "Defina R2_ACCOUNT_ID (ou R2_ENDPOINT)."
  if [ -z "${AWS_ACCESS_KEY_ID:-}" ] && [ -z "${R2_ACCESS_KEY_ID:-}" ]; then
    die "Defina R2_ACCESS_KEY_ID (ou AWS_ACCESS_KEY_ID) com as credenciais do token S3 do R2."
  fi
  if [ -z "${AWS_SECRET_ACCESS_KEY:-}" ] && [ -z "${R2_SECRET_ACCESS_KEY:-}" ]; then
    die "Defina R2_SECRET_ACCESS_KEY (ou AWS_SECRET_ACCESS_KEY) com as credenciais do token S3 do R2."
  fi
fi

# Credenciais e região esperadas pela AWS CLI para o R2.
if [ -n "$R2_ACCESS_KEY_ID" ] && [ -z "${AWS_ACCESS_KEY_ID:-}" ]; then
  export AWS_ACCESS_KEY_ID="$R2_ACCESS_KEY_ID"
fi
if [ -n "$R2_SECRET_ACCESS_KEY" ] && [ -z "${AWS_SECRET_ACCESS_KEY:-}" ]; then
  export AWS_SECRET_ACCESS_KEY="$R2_SECRET_ACCESS_KEY"
fi
export AWS_DEFAULT_REGION="${AWS_DEFAULT_REGION:-auto}"

if [ "$DRY_RUN" = true ] && { [ -z "$R2_BUCKET" ] || [ -z "$R2_ENDPOINT" ]; }; then
  warn "R2_BUCKET/R2_ACCOUNT_ID ausentes; no --dry-run os destinos serão exibidos como placeholders."
fi

# ---------------------------------------------------------------------------
# Preparação do diretório temporário seguro
# ---------------------------------------------------------------------------
umask 077
WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/elo-backup.XXXXXX")"
cleanup() {
  rm -rf "$WORK_DIR"
}
trap cleanup EXIT

TIMESTAMP="$(date -u +%Y%m%dT%H%M%SZ)"
FILENAME="elo-sales-${TIMESTAMP}.sql.gz"
DUMP_FILE="$WORK_DIR/$FILENAME"
CHECKSUM_FILE="$WORK_DIR/${FILENAME}.sha256"

# ---------------------------------------------------------------------------
# Dump + compressão
# ---------------------------------------------------------------------------
log "Iniciando pg_dump do banco '$POSTGRES_DB' (usuário '$POSTGRES_USER')..."

dump_args=(--no-owner --no-privileges --clean --if-exists)

if [ -n "$DB_CONTAINER" ]; then
  export PGPASSWORD="${PGPASSWORD:-${POSTGRES_PASSWORD:-}}"
  docker exec -e PGPASSWORD "$DB_CONTAINER" \
    pg_dump -U "$POSTGRES_USER" -d "$POSTGRES_DB" "${dump_args[@]}" \
    | gzip -9 > "$DUMP_FILE"
else
  if [ -n "$DATABASE_URL" ]; then
    pg_dump "$DATABASE_URL" "${dump_args[@]}" | gzip -9 > "$DUMP_FILE"
  else
    export PGPASSWORD="${PGPASSWORD:-${POSTGRES_PASSWORD:-}}"
    pg_dump -U "$POSTGRES_USER" -d "$POSTGRES_DB" "${dump_args[@]}" \
      | gzip -9 > "$DUMP_FILE"
  fi
fi

[ -s "$DUMP_FILE" ] || die "Dump gerado está vazio; abortando."
gzip -t "$DUMP_FILE" || die "Arquivo gzip corrompido; abortando."

# ---------------------------------------------------------------------------
# Checksum SHA-256
# ---------------------------------------------------------------------------
if command -v sha256sum >/dev/null 2>&1; then
  SHA256="$(sha256sum "$DUMP_FILE" | awk '{print $1}')"
elif command -v shasum >/dev/null 2>&1; then
  SHA256="$(shasum -a 256 "$DUMP_FILE" | awk '{print $1}')"
else
  die "Nem sha256sum nem shasum estão disponíveis para calcular o checksum."
fi
[ -n "$SHA256" ] || die "Falha ao calcular SHA-256."

# Formato compatível com `sha256sum -c`.
printf '%s  %s\n' "$SHA256" "$FILENAME" > "$CHECKSUM_FILE"

DUMP_BYTES="$(wc -c < "$DUMP_FILE" | tr -d ' ')"
log "Dump concluído: ${FILENAME} (${DUMP_BYTES} bytes, sha256=${SHA256})"

PREFIX_DISPLAY="${R2_BACKUP_PREFIX:-}"
BUCKET_DISPLAY="${R2_BUCKET:-<R2_BUCKET>}"
if [ -n "$PREFIX_DISPLAY" ]; then
  DEST_DISPLAY="s3://${BUCKET_DISPLAY}/${PREFIX_DISPLAY}"
else
  DEST_DISPLAY="s3://${BUCKET_DISPLAY}"
fi

# ---------------------------------------------------------------------------
# Modo --dry-run: não chama a AWS CLI
# ---------------------------------------------------------------------------
if [ "$DRY_RUN" = true ]; then
  log "[dry-run] Nenhum upload/remoção será executado."
  log "[dry-run] Destino do dump:     ${DEST_DISPLAY}/${FILENAME}"
  log "[dry-run] Destino do checksum: ${DEST_DISPLAY}/${FILENAME}.sha256"
  log "[dry-run] Endpoint S3:         ${R2_ENDPOINT:-<R2_ENDPOINT>}"
  log "[dry-run] Retenção:            removeria objetos em ${DEST_DISPLAY}/ com mais de ${R2_BACKUP_RETENTION_DAYS} dia(s)."
  log "[dry-run] OK"
  exit 0
fi

# ---------------------------------------------------------------------------
# Upload para o R2 (S3 compatível)
# ---------------------------------------------------------------------------
log "Enviando dump para ${DEST_DISPLAY}/${FILENAME} ..."
aws s3 cp "$DUMP_FILE" "${DEST_DISPLAY}/${FILENAME}" \
  --endpoint-url "$R2_ENDPOINT" \
  --only-show-errors

log "Enviando checksum para ${DEST_DISPLAY}/${FILENAME}.sha256 ..."
aws s3 cp "$CHECKSUM_FILE" "${DEST_DISPLAY}/${FILENAME}.sha256" \
  --endpoint-url "$R2_ENDPOINT" \
  --only-show-errors

log "Upload concluído."

# ---------------------------------------------------------------------------
# Retenção (remove backups mais antigos que R2_BACKUP_RETENTION_DAYS)
# ---------------------------------------------------------------------------
iso_to_epoch() {
  local ts="$1"
  # GNU date (Linux)
  if date -u -d "$ts" +%s >/dev/null 2>&1; then
    date -u -d "$ts" +%s
    return 0
  fi
  # BSD date (macOS)
  local trimmed="${ts%%.*}"
  trimmed="${trimmed%Z}"
  trimmed="${trimmed%+00:00}"
  if date -u -j -f "%Y-%m-%dT%H:%M:%S" "$trimmed" +%s >/dev/null 2>&1; then
    date -u -j -f "%Y-%m-%dT%H:%M:%S" "$trimmed" +%s
    return 0
  fi
  return 1
}

NOW_EPOCH="$(date -u +%s)"
CUTOFF_EPOCH=$(( NOW_EPOCH - R2_BACKUP_RETENTION_DAYS * 86400 ))

LIST_PREFIX="${R2_BACKUP_PREFIX:+${R2_BACKUP_PREFIX}/}"
if ! LISTING="$(aws s3api list-objects-v2 \
    --bucket "$R2_BUCKET" \
    --prefix "$LIST_PREFIX" \
    --query 'Contents[].[Key,LastModified]' \
    --output text \
    --endpoint-url "$R2_ENDPOINT" 2>/dev/null)"; then
  warn "Não foi possível listar objetos para aplicar a retenção; backups antigos não foram removidos."
  LISTING=""
fi

REMOVED=0
if [ -n "$LISTING" ]; then
  while IFS=$'\t' read -r key modified; do
    [ -n "${key:-}" ] || continue
    base="${key##*/}"
    # Só toca em objetos criados por este script.
    case "$base" in
      elo-sales-*.sql.gz|elo-sales-*.sql.gz.sha256) ;;
      *) continue ;;
    esac
    [ "$key" = "${LIST_PREFIX}${FILENAME}" ] && continue
    [ "$key" = "${LIST_PREFIX}${FILENAME}.sha256" ] && continue

    if ! obj_epoch="$(iso_to_epoch "$modified")"; then
      warn "Data inválida para '$key' ('$modified'); mantendo o objeto."
      continue
    fi
    if [ "$obj_epoch" -lt "$CUTOFF_EPOCH" ]; then
      aws s3 rm "s3://${R2_BUCKET}/${key}" \
        --endpoint-url "$R2_ENDPOINT" \
        --only-show-errors
      REMOVED=$((REMOVED + 1))
      log "Removido (retenção ${R2_BACKUP_RETENTION_DAYS}d): $key"
    fi
  done <<< "$LISTING"
fi

log "Backup finalizado com sucesso. Objetos removidos pela retenção: ${REMOVED}."
