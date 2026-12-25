use anyhow::{Context, Result};
use sqlx::{postgres::PgPoolOptions, PgPool};
use std::{fs, path::Path, time::Duration};

pub async fn connect_pool(database_url: &str, max_connections: u32) -> Result<PgPool> {
    let pool = PgPoolOptions::new()
        .max_connections(max_connections.max(1))
        .acquire_timeout(Duration::from_secs(10))
        .idle_timeout(Duration::from_secs(300))
        .connect(database_url)
        .await
        .context("falha ao conectar ao PostgreSQL")?;
    Ok(pool)
}

/// Executes idempotent `.sql` files in `migrations_dir` in lexical order,
/// recording applied filenames in `_elo_migrations`.
pub async fn run_migrations(pool: &PgPool, migrations_dir: &str) -> Result<usize> {
    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS _elo_migrations (
            filename TEXT PRIMARY KEY,
            applied_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        )
        "#,
    )
    .execute(pool)
    .await
    .context("falha ao criar tabela _elo_migrations")?;

    let dir = Path::new(migrations_dir);
    if !dir.exists() {
        tracing::warn!(migrations_dir, "diretório de migrações não encontrado");
        return Ok(0);
    }

    let mut entries: Vec<_> = fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("sql"))
        .collect();
    entries.sort();

    let mut applied = 0usize;
    for path in entries {
        let filename = match path.file_name().and_then(|n| n.to_str()) {
            Some(n) => n.to_string(),
            None => continue,
        };

        let exists: Option<(String,)> =
            sqlx::query_as("SELECT filename FROM _elo_migrations WHERE filename = $1")
                .bind(&filename)
                .fetch_optional(pool)
                .await?;

        if exists.is_some() {
            continue;
        }

        let sql = fs::read_to_string(&path)
            .with_context(|| format!("falha ao ler migração {}", path.display()))?;

        tracing::info!(filename = %filename, "aplicando migração Elo Core");
        sqlx::raw_sql(&sql)
            .execute(pool)
            .await
            .with_context(|| format!("falha ao aplicar migração {}", filename))?;

        sqlx::query("INSERT INTO _elo_migrations (filename) VALUES ($1) ON CONFLICT DO NOTHING")
            .bind(&filename)
            .execute(pool)
            .await?;

        applied += 1;
    }

    Ok(applied)
}
