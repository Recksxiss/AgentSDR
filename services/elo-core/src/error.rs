use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("não autorizado: {0}")]
    Unauthorized(String),
    #[error("requisição inválida: {0}")]
    BadRequest(String),
    #[error("não encontrado: {0}")]
    NotFound(String),
    #[error("bloqueado: {0}")]
    Forbidden(String),
    #[error("limite de cota excedido: {0}")]
    QuotaExceeded(String),
    #[error("erro de banco de dados: {0}")]
    Database(#[from] sqlx::Error),
    #[error("erro HTTP externo: {0}")]
    Http(#[from] reqwest::Error),
    #[error("erro interno: {0}")]
    Internal(String),
}

impl AppError {
    pub fn internal(msg: impl Into<String>) -> Self {
        Self::Internal(msg.into())
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code) = match &self {
            AppError::Unauthorized(_) => (StatusCode::UNAUTHORIZED, "unauthorized"),
            AppError::BadRequest(_) => (StatusCode::BAD_REQUEST, "bad_request"),
            AppError::NotFound(_) => (StatusCode::NOT_FOUND, "not_found"),
            AppError::Forbidden(_) => (StatusCode::FORBIDDEN, "forbidden"),
            AppError::QuotaExceeded(_) => (StatusCode::TOO_MANY_REQUESTS, "quota_exceeded"),
            AppError::Database(_) => (StatusCode::INTERNAL_SERVER_ERROR, "database_error"),
            AppError::Http(_) => (StatusCode::BAD_GATEWAY, "upstream_http_error"),
            AppError::Internal(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal_error"),
        };

        if status.is_server_error() {
            tracing::error!(error = %self, code, "elo-core request failed");
        }

        let body = Json(json!({
            "ok": false,
            "error": {
                "code": code,
                "message": self.to_string(),
            }
        }));

        (status, body).into_response()
    }
}

pub type AppResult<T> = Result<T, AppError>;
