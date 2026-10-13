//! AppError → ApiResponseEnvelope error mapping (specs/01 §3, §5).

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

use crate::dto::{ApiError, ApiResponseEnvelope, ErrorCode};
use crate::meta::request_meta;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    BadRequest(String),
    #[error("unauthorized")]
    Unauthorized,
    #[error("key not found")]
    NotFound,
    #[error("{message}")]
    Conflict { message: String, details: serde_json::Value },
    #[error("payload too large")]
    PayloadTooLarge,
    #[error("rate limited")]
    RateLimited { retry_after_secs: u64 },
    #[error("persistence disabled")]
    PersistenceDisabled,
    #[error("persistence error: {0}")]
    PersistenceError(String),
    #[error("capacity exceeded")]
    CapacityExceeded,
    #[error("internal error")]
    Internal(String),
}

impl AppError {
    pub fn status(&self) -> StatusCode {
        match self {
            AppError::BadRequest(_) => StatusCode::BAD_REQUEST,
            AppError::Unauthorized => StatusCode::UNAUTHORIZED,
            AppError::NotFound => StatusCode::NOT_FOUND,
            AppError::Conflict { .. } => StatusCode::CONFLICT,
            AppError::PayloadTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            AppError::RateLimited { .. } => StatusCode::TOO_MANY_REQUESTS,
            AppError::PersistenceDisabled => StatusCode::SERVICE_UNAVAILABLE,
            AppError::PersistenceError(_) => StatusCode::BAD_GATEWAY,
            AppError::CapacityExceeded => StatusCode::INSUFFICIENT_STORAGE,
            AppError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn code(&self) -> ErrorCode {
        match self {
            AppError::BadRequest(_) => ErrorCode::BadRequest,
            AppError::Unauthorized => ErrorCode::Unauthorized,
            AppError::NotFound => ErrorCode::NotFound,
            AppError::Conflict { .. } => ErrorCode::Conflict,
            AppError::PayloadTooLarge => ErrorCode::PayloadTooLarge,
            AppError::RateLimited { .. } => ErrorCode::RateLimited,
            AppError::PersistenceDisabled => ErrorCode::PersistenceDisabled,
            AppError::PersistenceError(_) => ErrorCode::PersistenceError,
            AppError::CapacityExceeded => ErrorCode::CapacityExceeded,
            AppError::Internal(_) => ErrorCode::InternalError,
        }
    }

    pub fn details(&self) -> Option<serde_json::Value> {
        match self {
            AppError::Conflict { details, .. } => Some(details.clone()),
            _ => None,
        }
    }

    pub fn to_envelope(&self) -> ApiResponseEnvelope<serde_json::Value> {
        let meta = request_meta();
        let mut api_error = ApiError {
            code: self.code(),
            message: match self {
                // 409 message contract per specs/03 §1 CAS: "value mismatch"
                AppError::Conflict { message, .. } => message.clone(),
                other => other.to_string(),
            },
            details: None,
        };
        if let Some(d) = self.details() {
            api_error.details = Some(d);
        }
        ApiResponseEnvelope::err(api_error, meta)
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = self.status();
        let mut response = (status, Json(self.to_envelope())).into_response();
        if let AppError::RateLimited { retry_after_secs } = &self {
            if let Ok(v) = retry_after_secs.to_string().parse() {
                response.headers_mut().insert("retry-after", v);
            }
        }
        response
    }
}

/// Helper used by handlers to build error results carrying structured details.
pub fn conflict(message: &str, details: serde_json::Value) -> AppError {
    AppError::Conflict { message: message.to_string(), details }
}

/// Placeholder panic-recovery message builder used by CatchPanicLayer.
pub fn panic_envelope() -> ApiResponseEnvelope<serde_json::Value> {
    ApiResponseEnvelope::err(
        ApiError {
            code: ErrorCode::InternalError,
            message: "internal error".to_string(),
            details: Some(json!({ "recovered": "panic" })),
        },
        request_meta(),
    )
}
