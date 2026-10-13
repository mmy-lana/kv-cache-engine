//! Axum router assembly, middleware stack, and API handlers.
//!
//! Task 1 ships `/api/health` plus the full middleware stack; cache operation
//! handlers are added by the feature tasks.

pub mod middleware_ext;
pub mod routes;

use axum::routing::{get, post};
use axum::Router;
use tower_http::catch_panic::CatchPanicLayer;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::trace::TraceLayer;

use crate::dto::HealthResult;
use crate::error::AppError;
use crate::meta::request_meta;
use crate::state::SharedState;

pub async fn health(
    axum::extract::State(state): axum::extract::State<SharedState>,
) -> Result<axum::Json<crate::dto::ApiResponseEnvelope<HealthResult>>, AppError> {
    let data = HealthResult {
        status: "ok".to_string(),
        uptime_ms: state.uptime_ms(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        persistence_enabled: state.persistence_enabled(),
    };
    Ok(axum::Json(crate::dto::ApiResponseEnvelope::ok(data, request_meta())))
}

pub fn build_router(state: SharedState) -> Router {
    // Body cap stays comfortably above the per-value cap so value-oversize
    // requests reach the handler and get the explicit 400 size report
    // (specs/03 §5), while still catching runaway bodies → 413.
    let body_limit = state.config.max_value_bytes.clamp(512 * 1024, 8 * 1024 * 1024) as usize;
    Router::new()
        .route("/api/health", get(health))
        .nest("/api/cache", routes::cache_router())
        .route("/api/stats", get(routes::stats))
        .route("/api/snapshot/save", post(routes::snapshot_save))
        .route("/api/snapshot/load", post(routes::snapshot_load))
        .route("/api/snapshot/list", get(routes::snapshot_list))
        .layer(RequestBodyLimitLayer::new(body_limit))
        .layer(axum::middleware::from_fn_with_state(state.clone(), middleware_ext::admin_auth_mw))
        .layer(axum::middleware::from_fn(middleware_ext::rate_limit_mw))
        .layer(middleware_ext::cors_layer(&state.config.cors_allowed_origin))
        .layer(TraceLayer::new_for_http())
        .layer(CatchPanicLayer::custom(|_| {
            let envelope = crate::error::panic_envelope();
            axum::response::Response::builder()
                .status(500)
                .header("content-type", "application/json")
                .body(axum::body::Body::from(serde_json::to_string(&envelope).unwrap()))
                .unwrap()
        }))
        .layer(axum::middleware::from_fn(middleware_ext::request_context_mw))
        .with_state(state)
}

/// Serve helper binding the router to `addr`.
pub async fn serve(router: Router, addr: std::net::SocketAddr) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!(%addr, "kv-cache-engine listening");
    axum::serve(listener, router).await
}
