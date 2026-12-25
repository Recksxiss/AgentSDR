use crate::{
    config::Config,
    error::{AppError, AppResult},
    models::{EloLead, NewLeadInput},
};
use calamine::{open_workbook_from_rs, Reader, Xlsx};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::io::Cursor;

pub const PRIORITY_CNAES: [&str; 2] = ["6821801", "6821802"];

pub fn digits_only(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_digit()).collect()
}

pub fn is_priority_cnae(cnae: Option<&str>) -> bool {
    let Some(raw) = cnae else { return false };
    let clean = digits_only(raw);
    PRIORITY_CNAES.iter().any(|p| clean == *p)
}

pub fn hash_cpf(cpf: &str) -> String {
    let digits = digits_only(cpf);
    let mut hasher = Sha256::new();
    hasher.update(digits.as_bytes());
    hex::encode(hasher.finalize())
}

/// Deterministic deduplication key supporting both PJ (CNPJ) and PF (corretor autônomo / CRECI).
pub fn compute_dedup_key(input: &NewLeadInput, cpf_hash: Option<&str>) -> String {
    if let Some(cnpj) = input.cnpj.as_deref().map(digits_only).filter(|d| d.len() == 14) {
        return format!("cnpj:{cnpj}");
    }
    if let Some(creci) = input
        .creci
        .as_deref()
        .map(|s| s.trim().to_uppercase().replace(' ', ""))
        .filter(|s| !s.is_empty())
    {
        let uf = input
            .state
            .as_deref()
            .map(|s| s.trim().to_uppercase())
            .unwrap_or_default();
        return format!("creci:{uf}:{creci}");
    }
    if let Some(hash) = cpf_hash.filter(|s| !s.is_empty()) {
        return format!("cpf:{hash}");
    }
    if let Some(email) = input
        .email
        .as_deref()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| s.contains('@'))
    {
        return format!("email:{email}");
    }
    if let Some(phone) = input
        .whatsapp
        .as_deref()
        .or(input.phone.as_deref())
        .map(digits_only)
        .filter(|d| d.len() >= 10)
    {
        return format!("phone:{phone}");
    }

    let mut hasher = Sha256::new();
    hasher.update(input.full_name.as_deref().unwrap_or("").as_bytes());
    hasher.update(input.company_name.as_deref().unwrap_or("").as_bytes());
    hasher.update(input.city.as_deref().unwrap_or("").as_bytes());
    format!("name:{}", &hex::encode(hasher.finalize())[..24])
}

pub async fn upsert_lead(
    pool: &PgPool,
    organization_id: &str,
    input: &NewLeadInput,
) -> AppResult<EloLead> {
    let cnpj = input
        .cnpj
        .as_deref()
        .map(digits_only)
        .filter(|d| !d.is_empty());
    let cpf_hash = input
        .cpf
        .as_deref()
        .map(digits_only)
        .filter(|d| d.len() == 11)
        .map(|d| hash_cpf(&d));
    let person_type = input
        .person_type
        .as_deref()
        .filter(|t| *t == "pj" || *t == "pf")
        .map(|t| t.to_string())
        .unwrap_or_else(|| {
            if cnpj.is_some() {
                "pj".to_string()
            } else {
                "pf".to_string()
            }
        });
    let cnae = input
        .cnae
        .as_deref()
        .map(digits_only)
        .filter(|d| !d.is_empty());
    let dedup_key = compute_dedup_key(input, cpf_hash.as_deref());
    let source = input.source.as_deref().unwrap_or("manual");
    let raw_metadata = input.raw_metadata.clone().unwrap_or_else(|| json!({}));

    let lead: EloLead = sqlx::query_as(
        r#"
        INSERT INTO elo_leads (
            organization_id, person_type, full_name, company_name, cnpj, cpf_hash,
            creci, cnae, city, state, neighborhood, email, phone, whatsapp,
            registration_status, source, dedup_key, raw_metadata
        )
        VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18)
        ON CONFLICT (organization_id, dedup_key) DO UPDATE SET
            full_name = COALESCE(NULLIF(EXCLUDED.full_name, ''), elo_leads.full_name),
            company_name = COALESCE(NULLIF(EXCLUDED.company_name, ''), elo_leads.company_name),
            creci = COALESCE(NULLIF(EXCLUDED.creci, ''), elo_leads.creci),
            cnae = COALESCE(NULLIF(EXCLUDED.cnae, ''), elo_leads.cnae),
            city = COALESCE(NULLIF(EXCLUDED.city, ''), elo_leads.city),
            state = COALESCE(NULLIF(EXCLUDED.state, ''), elo_leads.state),
            neighborhood = COALESCE(NULLIF(EXCLUDED.neighborhood, ''), elo_leads.neighborhood),
            email = COALESCE(NULLIF(EXCLUDED.email, ''), elo_leads.email),
            phone = COALESCE(NULLIF(EXCLUDED.phone, ''), elo_leads.phone),
            whatsapp = COALESCE(NULLIF(EXCLUDED.whatsapp, ''), elo_leads.whatsapp),
            registration_status = COALESCE(NULLIF(EXCLUDED.registration_status, ''), elo_leads.registration_status),
            raw_metadata = elo_leads.raw_metadata || EXCLUDED.raw_metadata,
            updated_at = NOW()
        RETURNING *
        "#,
    )
    .bind(organization_id)
    .bind(person_type)
    .bind(input.full_name.as_deref())
    .bind(input.company_name.as_deref())
    .bind(cnpj)
    .bind(cpf_hash)
    .bind(input.creci.as_deref())
    .bind(cnae)
    .bind(input.city.as_deref())
    .bind(input.state.as_deref().map(|s| s.trim().to_uppercase()))
    .bind(input.neighborhood.as_deref())
    .bind(input.email.as_deref().map(|s| s.trim().to_lowercase()))
    .bind(input.phone.as_deref().map(digits_only).filter(|d| !d.is_empty()))
    .bind(input.whatsapp.as_deref().map(digits_only).filter(|d| !d.is_empty()))
    .bind(input.registration_status.as_deref())
    .bind(source)
    .bind(dedup_key)
    .bind(raw_metadata)
    .fetch_one(pool)
    .await?;

    Ok(lead)
}

pub async fn track_quota(
    pool: &PgPool,
    organization_id: &str,
    source: &str,
    queries: i64,
    bytes_billed: i64,
) -> AppResult<(i64, i64)> {
    let today = Utc::now().date_naive();
    let row: (i64, i64) = sqlx::query_as(
        r#"
        INSERT INTO elo_prospect_quotas (organization_id, quota_date, source, queries_count, bytes_billed)
        VALUES ($1, $2, $3, $4, $5)
        ON CONFLICT (organization_id, quota_date, source) DO UPDATE SET
            queries_count = elo_prospect_quotas.queries_count + EXCLUDED.queries_count,
            bytes_billed = elo_prospect_quotas.bytes_billed + EXCLUDED.bytes_billed,
            updated_at = NOW()
        RETURNING queries_count, bytes_billed
        "#,
    )
    .bind(organization_id)
    .bind(today)
    .bind(source)
    .bind(queries)
    .bind(bytes_billed)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// BrasilAPI point lookup with Postgres TTL cache + quota accounting.
pub async fn lookup_brasilapi_cnpj(
    http: &reqwest::Client,
    config: &Config,
    pool: &PgPool,
    organization_id: &str,
    raw_cnpj: &str,
) -> AppResult<NewLeadInput> {
    let cnpj = digits_only(raw_cnpj);
    if cnpj.len() != 14 {
        return Err(AppError::BadRequest(
            "CNPJ inválido: informe 14 dígitos".to_string(),
        ));
    }

    let cache_key = format!("brasilapi:cnpj:{cnpj}");
    let cached: Option<(Value,)> = sqlx::query_as(
        "SELECT value_json FROM elo_cache WHERE cache_key = $1 AND expires_at > NOW()",
    )
    .bind(&cache_key)
    .fetch_optional(pool)
    .await?;

    let payload = if let Some((val,)) = cached {
        val
    } else {
        let url = format!(
            "{}/cnpj/v1/{cnpj}",
            config.brasilapi_base_url.trim_end_matches('/')
        );
        let resp = http.get(&url).send().await?;
        track_quota(pool, organization_id, "brasilapi", 1, 0).await?;
        if !resp.status().is_success() {
            return Err(AppError::NotFound(format!(
                "CNPJ {cnpj} não encontrado na BrasilAPI (HTTP {})",
                resp.status()
            )));
        }
        let val: Value = resp.json().await?;
        let _ = sqlx::query(
            r#"
            INSERT INTO elo_cache (cache_key, namespace, value_json, expires_at)
            VALUES ($1, 'brasilapi', $2, NOW() + interval '7 days')
            ON CONFLICT (cache_key) DO UPDATE SET value_json = EXCLUDED.value_json, expires_at = EXCLUDED.expires_at
            "#,
        )
        .bind(&cache_key)
        .bind(&val)
        .execute(pool)
        .await;
        val
    };

    Ok(NewLeadInput {
        person_type: Some("pj".to_string()),
        company_name: payload["razao_social"]
            .as_str()
            .or_else(|| payload["nome_fantasia"].as_str())
            .map(|s| s.to_string()),
        full_name: payload["qsa"]
            .as_array()
            .and_then(|arr| arr.first())
            .and_then(|s| s["nome_socio"].as_str())
            .map(|s| s.to_string()),
        cnpj: Some(cnpj),
        cpf: None,
        creci: None,
        cnae: payload["cnae_fiscal"]
            .as_i64()
            .map(|n| n.to_string())
            .or_else(|| payload["cnae_fiscal"].as_str().map(|s| s.to_string())),
        city: payload["municipio"].as_str().map(|s| s.to_string()),
        state: payload["uf"].as_str().map(|s| s.to_string()),
        neighborhood: payload["bairro"].as_str().map(|s| s.to_string()),
        email: payload["email"].as_str().map(|s| s.to_string()),
        phone: payload["ddd_telefone_1"].as_str().map(|s| s.to_string()),
        whatsapp: None,
        registration_status: payload["descricao_situacao_cadastral"]
            .as_str()
            .map(|s| s.to_string()),
        source: Some("brasilapi".to_string()),
        raw_metadata: Some(payload),
    })
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BigQuerySearchParams {
    pub state: Option<String>,
    pub city: Option<String>,
    #[serde(default)]
    pub cnaes: Vec<String>,
    #[serde(default = "default_limit")]
    pub limit: i64,
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default = "default_save_leads")]
    pub save_leads: bool,
}

fn default_limit() -> i64 {
    25
}

fn default_save_leads() -> bool {
    true
}

#[derive(Debug, Deserialize)]
struct ServiceAccountKey {
    client_email: String,
    private_key: String,
    #[serde(default = "default_token_uri")]
    token_uri: String,
    project_id: Option<String>,
}

fn default_token_uri() -> String {
    "https://oauth2.googleapis.com/token".to_string()
}

#[derive(Debug, Serialize)]
struct GoogleJwtClaims<'a> {
    iss: &'a str,
    scope: &'a str,
    aud: &'a str,
    iat: i64,
    exp: i64,
}

async fn resolve_bigquery_auth(
    http: &reqwest::Client,
    config: &Config,
) -> AppResult<(String, String)> {
    if let Some(ref sa_json) = config.bigquery_credentials_json {
        let sa: ServiceAccountKey = serde_json::from_str(sa_json)
            .map_err(|e| AppError::BadRequest(format!("BIGQUERY_CREDENTIALS_JSON inválido: {e}")))?;
        let project_id = config
            .bigquery_project_id
            .clone()
            .or(sa.project_id)
            .ok_or_else(|| AppError::BadRequest("BIGQUERY_PROJECT_ID não configurado".to_string()))?;

        let now = Utc::now().timestamp();
        let claims = GoogleJwtClaims {
            iss: &sa.client_email,
            scope: "https://www.googleapis.com/auth/bigquery.readonly",
            aud: &sa.token_uri,
            iat: now,
            exp: now + 3600,
        };
        let key = jsonwebtoken::EncodingKey::from_rsa_pem(sa.private_key.as_bytes())
            .map_err(|e| AppError::BadRequest(format!("chave privada RSA inválida: {e}")))?;
        let assertion = jsonwebtoken::encode(
            &jsonwebtoken::Header::new(jsonwebtoken::Algorithm::RS256),
            &claims,
            &key,
        )
        .map_err(|e| AppError::internal(format!("falha ao assinar JWT do Google: {e}")))?;

        let resp = http
            .post(&sa.token_uri)
            .form(&[
                ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
                ("assertion", assertion.as_str()),
            ])
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(AppError::internal(format!(
                "OAuth2 Google falhou (HTTP {status}): {text}"
            )));
        }
        let body: Value = resp.json().await?;
        let token = body["access_token"]
            .as_str()
            .ok_or_else(|| AppError::internal("resposta OAuth2 Google sem access_token"))?
            .to_string();
        return Ok((project_id, token));
    }

    let project_id = config
        .bigquery_project_id
        .clone()
        .ok_or_else(|| AppError::BadRequest("BIGQUERY_PROJECT_ID não configurado".to_string()))?;
    let token = config.bigquery_access_token.clone().ok_or_else(|| {
        AppError::BadRequest(
            "configure BIGQUERY_CREDENTIALS_JSON (recomendado) ou BIGQUERY_ACCESS_TOKEN"
                .to_string(),
        )
    })?;
    Ok((project_id, token))
}

/// Converts BigQuery REST `schema.fields` + `rows[].f[].v` into normalized `NewLeadInput` items.
pub fn parse_bigquery_rows(data: &Value) -> Vec<NewLeadInput> {
    let Some(fields) = data["schema"]["fields"].as_array() else {
        return Vec::new();
    };
    let Some(rows) = data["rows"].as_array() else {
        return Vec::new();
    };

    let names: Vec<String> = fields
        .iter()
        .map(|f| f["name"].as_str().unwrap_or("").to_lowercase())
        .collect();

    rows.iter()
        .filter_map(|row| {
            let cells = row["f"].as_array()?;
            let get = |col: &str| -> Option<String> {
                let idx = names.iter().position(|n| n == col)?;
                let v = cells.get(idx)?.get("v")?;
                match v {
                    Value::String(s) => {
                        let t = s.trim();
                        if t.is_empty() { None } else { Some(t.to_string()) }
                    }
                    Value::Number(n) => Some(n.to_string()),
                    _ => None,
                }
            };

            let cnpj = get("cnpj")?;
            let razao = get("razao_social");
            let fantasia = get("nome_fantasia");
            let status_code = get("situacao_cadastral");
            let registration_status = status_code.as_deref().map(|s| match s {
                "2" | "02" => "ATIVA".to_string(),
                other => other.to_string(),
            });

            Some(NewLeadInput {
                person_type: Some("pj".to_string()),
                full_name: None,
                company_name: fantasia.or(razao),
                cnpj: Some(cnpj),
                cpf: None,
                creci: None,
                cnae: get("cnae_fiscal_principal"),
                city: get("id_municipio"),
                state: get("sigla_uf"),
                neighborhood: None,
                email: get("email"),
                phone: get("telefone_1"),
                whatsapp: None,
                registration_status,
                source: Some("bigquery".to_string()),
                raw_metadata: None,
            })
        })
        .collect()
}

/// Executes a parameterized Google BigQuery REST query with hard `maximumBytesBilled`
/// and daily query quota protection.
pub async fn search_bigquery(
    http: &reqwest::Client,
    config: &Config,
    pool: &PgPool,
    organization_id: &str,
    params: &BigQuerySearchParams,
) -> AppResult<Value> {
    let (project_id, token) = resolve_bigquery_auth(http, config).await?;

    let today = Utc::now().date_naive();
    let current_queries: i64 = sqlx::query_scalar(
        "SELECT COALESCE(queries_count, 0) FROM elo_prospect_quotas WHERE organization_id = $1 AND quota_date = $2 AND source = 'bigquery'",
    )
    .bind(organization_id)
    .bind(today)
    .fetch_optional(pool)
    .await?
    .unwrap_or(0);

    if current_queries >= config.bigquery_daily_query_limit {
        return Err(AppError::QuotaExceeded(format!(
            "cota diária do BigQuery excedida ({current_queries}/{})",
            config.bigquery_daily_query_limit
        )));
    }

    let cnaes: Vec<String> = if params.cnaes.is_empty() {
        PRIORITY_CNAES.iter().map(|s| s.to_string()).collect()
    } else {
        params.cnaes.iter().map(|c| digits_only(c)).collect()
    };
    let limit = params.limit.clamp(1, 100);

    let sql = r#"
        SELECT cnpj, razao_social, nome_fantasia, cnae_fiscal_principal,
               sigla_uf, id_municipio, situacao_cadastral, email, telefone_1
        FROM `basedosdados.br_me_cnpj.estabelecimentos`
        WHERE cnae_fiscal_principal IN UNNEST(@cnaes)
          AND situacao_cadastral = '2'
          AND (@state = '' OR sigla_uf = @state)
        LIMIT @limit
    "#;

    let body = json!({
        "query": sql,
        "useLegacySql": false,
        "dryRun": params.dry_run,
        "maximumBytesBilled": config.bigquery_max_bytes_billed.to_string(),
        "parameterMode": "NAMED",
        "queryParameters": [
            {
                "name": "cnaes",
                "parameterType": { "type": "ARRAY", "arrayType": { "type": "STRING" } },
                "parameterValue": { "arrayValues": cnaes.iter().map(|c| json!({"value": c})).collect::<Vec<_>>() }
            },
            {
                "name": "state",
                "parameterType": { "type": "STRING" },
                "parameterValue": { "value": params.state.clone().unwrap_or_default().to_uppercase() }
            },
            {
                "name": "limit",
                "parameterType": { "type": "INT64" },
                "parameterValue": { "value": limit.to_string() }
            }
        ]
    });

    let url = format!("https://bigquery.googleapis.com/bigquery/v2/projects/{project_id}/queries");
    let resp = http.post(&url).bearer_auth(&token).json(&body).send().await?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(AppError::internal(format!(
            "BigQuery retornou HTTP {status}: {text}"
        )));
    }

    let data: Value = resp.json().await?;
    let bytes_billed = data["totalBytesBilled"]
        .as_str()
        .and_then(|s| s.parse::<i64>().ok())
        .or_else(|| {
            data["totalBytesProcessed"]
                .as_str()
                .and_then(|s| s.parse::<i64>().ok())
        })
        .unwrap_or(0);

    track_quota(
        pool,
        organization_id,
        "bigquery",
        if params.dry_run { 0 } else { 1 },
        if params.dry_run { 0 } else { bytes_billed },
    )
    .await?;

    let parsed = if params.dry_run {
        Vec::new()
    } else {
        parse_bigquery_rows(&data)
    };
    let found = parsed.len();
    let mut imported = 0usize;
    let mut skipped = 0usize;
    let mut saved_leads = Vec::new();

    if !params.dry_run && params.save_leads {
        for item in &parsed {
            match upsert_lead(pool, organization_id, item).await {
                Ok(lead) => {
                    imported += 1;
                    saved_leads.push(lead);
                }
                Err(_) => skipped += 1,
            }
        }
    }

    Ok(json!({
        "dry_run": params.dry_run,
        "bytes_billed": bytes_billed,
        "found": found,
        "imported": imported,
        "skipped": skipped,
        "leads": saved_leads,
        "raw_total_rows": data["totalRows"],
    }))
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportSummary {
    pub total_rows: usize,
    pub imported: usize,
    pub skipped: usize,
    pub errors: Vec<String>,
}

/// Parses CSV bytes (supporting PJ CNPJ and PF autonomous broker columns).
pub fn parse_csv_leads(bytes: &[u8]) -> AppResult<Vec<NewLeadInput>> {
    let mut rdr = csv::ReaderBuilder::new()
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(bytes);
    let headers: Vec<String> = rdr
        .headers()
        .map_err(|e| AppError::BadRequest(format!("cabeçalho CSV inválido: {e}")))?
        .iter()
        .map(|h| h.trim().to_lowercase())
        .collect();

    let mut out = Vec::new();
    for result in rdr.records() {
        let rec = match result {
            Ok(r) => r,
            Err(_) => continue,
        };
        let get = |names: &[&str]| -> Option<String> {
            headers.iter().position(|h| names.contains(&h.as_str())).and_then(|i| {
                rec.get(i)
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty())
            })
        };

        out.push(NewLeadInput {
            person_type: get(&["person_type", "tipo", "tipo_pessoa"]),
            full_name: get(&["full_name", "nome", "corretor", "socio"]),
            company_name: get(&["company_name", "empresa", "razao_social", "imobiliaria"]),
            cnpj: get(&["cnpj"]),
            cpf: get(&["cpf"]),
            creci: get(&["creci"]),
            cnae: get(&["cnae", "cnae_fiscal"]),
            city: get(&["city", "cidade", "municipio"]),
            state: get(&["state", "uf", "estado"]),
            neighborhood: get(&["neighborhood", "bairro"]),
            email: get(&["email", "e-mail"]),
            phone: get(&["phone", "telefone", "fone"]),
            whatsapp: get(&["whatsapp", "celular"]),
            registration_status: get(&["registration_status", "situacao", "situacao_cadastral"]),
            source: Some("csv".to_string()),
            raw_metadata: None,
        });
    }
    Ok(out)
}

/// Parses first worksheet of an XLSX file in pure Rust (`calamine`).
pub fn parse_xlsx_leads(bytes: &[u8]) -> AppResult<Vec<NewLeadInput>> {
    let cursor = Cursor::new(bytes);
    let mut wb: Xlsx<_> = open_workbook_from_rs(cursor)
        .map_err(|e| AppError::BadRequest(format!("arquivo XLSX inválido: {e}")))?;
    let first_sheet = wb
        .sheet_names()
        .first()
        .cloned()
        .ok_or_else(|| AppError::BadRequest("planilha XLSX vazia".to_string()))?;
    let range = wb
        .worksheet_range(&first_sheet)
        .map_err(|e| AppError::BadRequest(format!("erro ao ler aba {first_sheet}: {e}")))?;

    let mut rows = range.rows();
    let headers: Vec<String> = match rows.next() {
        Some(h) => h.iter().map(|c| c.to_string().trim().to_lowercase()).collect(),
        None => return Ok(Vec::new()),
    };

    let mut out = Vec::new();
    for row in rows {
        let get = |names: &[&str]| -> Option<String> {
            headers.iter().position(|h| names.contains(&h.as_str())).and_then(|i| {
                row.get(i)
                    .map(|c| c.to_string().trim().to_string())
                    .filter(|v| !v.is_empty())
            })
        };
        out.push(NewLeadInput {
            person_type: get(&["person_type", "tipo", "tipo_pessoa"]),
            full_name: get(&["full_name", "nome", "corretor", "socio"]),
            company_name: get(&["company_name", "empresa", "razao_social", "imobiliaria"]),
            cnpj: get(&["cnpj"]),
            cpf: get(&["cpf"]),
            creci: get(&["creci"]),
            cnae: get(&["cnae", "cnae_fiscal"]),
            city: get(&["city", "cidade", "municipio"]),
            state: get(&["state", "uf", "estado"]),
            neighborhood: get(&["neighborhood", "bairro"]),
            email: get(&["email", "e-mail"]),
            phone: get(&["phone", "telefone", "fone"]),
            whatsapp: get(&["whatsapp", "celular"]),
            registration_status: get(&["registration_status", "situacao", "situacao_cadastral"]),
            source: Some("xlsx".to_string()),
            raw_metadata: None,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dedup_prefers_cnpj_then_creci_then_email() {
        let l1 = NewLeadInput {
            cnpj: Some("12.345.678/0001-90".into()),
            email: Some("a@b.com".into()),
            ..Default::default()
        };
        assert_eq!(compute_dedup_key(&l1, None), "cnpj:12345678000190");

        let l2 = NewLeadInput {
            creci: Some("12345 F".into()),
            state: Some("sp".into()),
            email: Some("a@b.com".into()),
            ..Default::default()
        };
        assert_eq!(compute_dedup_key(&l2, None), "creci:SP:12345F");
    }

    #[test]
    fn recognizes_priority_real_estate_cnaes() {
        assert!(is_priority_cnae(Some("6821-8/01")));
        assert!(is_priority_cnae(Some("6821802")));
        assert!(!is_priority_cnae(Some("6201501")));
    }

    #[test]
    fn parses_csv_with_pj_and_pf() {
        let data = b"nome,empresa,cnpj,creci,uf,cnae,email\nMaria Silva,, ,12345F,SP,6821801,maria@elo.test\nJoao,Imob Sol,12345678000190,,RJ,6821802,joao@sol.test\n";
        let rows = parse_csv_leads(data).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].creci.as_deref(), Some("12345F"));
        assert_eq!(rows[1].cnpj.as_deref(), Some("12345678000190"));
    }
}
