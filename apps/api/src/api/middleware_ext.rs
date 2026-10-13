//! Custom middleware: request context, CORS, per-IP token-bucket rate limiting,
//! optional constant-time admin-token auth for mutating routes.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::extract::{ConnectInfo, Request};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use tower_http::cors::CorsLayer;

use crate::error::AppError;
use crate::meta::{request_id, with_request_ctx};
use crate::state::SharedState;

/// Sets the x-request-id response header; request id + start time are provided
/// to handlers through the task-local request context.
pub async fn request_context_mw(req: Request, next: Next) -> Response {
    let rid = request_id();
    let mut res = with_request_ctx(|| next.run(req)).await;
    if let Ok(v) = HeaderValue::from_str(&rid) {
        res.headers_mut().insert("x-request-id", v);
    }
    res
}

pub fn cors_layer(allowed_origin: &str) -> CorsLayer {
    CorsLayer::new()
        .allow_origin(
            allowed_origin
                .parse::<HeaderValue>()
                .unwrap_or(HeaderValue::from_static("http://localhost:5111")),
        )
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            header::CONTENT_TYPE,
            header::AUTHORIZATION,
            header::HeaderName::from_static("x-admin-token"),
            header::HeaderName::from_static("x-request-id"),
        ])
        .max_age(Duration::from_secs(3600))
}

// ---------------------------------------------------------------------------
// Rate limiting: per-IP token buckets (general + tighter mutating bucket)
// ---------------------------------------------------------------------------

struct Bucket {
    tokens: f64,
    last: Instant,
}

struct Limiters {
    general: Mutex<HashMap<String, Bucket>>,
    mutating: Mutex<HashMap<String, Bucket>>,
}

const GENERAL_BURST: f64 = 60.0;
const GENERAL_REFILL: f64 = 30.0; // tokens per second
const MUT_BURST: f64 = 30.0;
const MUT_REFILL: f64 = 10.0;

fn take(
    buckets: &mut HashMap<String, Bucket>,
    key: &str,
    capacity: f64,
    refill: f64,
) -> Option<Duration> {
    let now = Instant::now();
    let b = buckets.entry(key.to_string()).or_insert(Bucket { tokens: capacity, last: now });
    let elapsed = now.duration_since(b.last).as_secs_f64();
    b.tokens = (b.tokens + elapsed * refill).min(capacity);
    b.last = now;
    if b.tokens >= 1.0 {
        b.tokens -= 1.0;
        None
    } else {
        Some(Duration::from_secs_f64(((1.0 - b.tokens) / refill).max(0.01)))
    }
}

static LIMITERS: std::sync::OnceLock<Limiters> = std::sync::OnceLock::new();

fn limiters() -> &'static Limiters {
    LIMITERS.get_or_init(|| Limiters {
        general: Mutex::new(HashMap::new()),
        mutating: Mutex::new(HashMap::new()),
    })
}

/// Per-IP token bucket limiter. Mutating /api/* calls draw from the tighter bucket.
pub async fn rate_limit_mw(req: Request, next: Next) -> Response {
    let ip = req
        .extensions()
        .get::<ConnectInfo<std::net::SocketAddr>>()
        .map(|c| c.0.ip().to_string())
        .or_else(|| {
            req.headers()
                .get("x-forwarded-for")
                .and_then(|v| v.to_str().ok())
                .map(|s| s.split(',').next().unwrap_or("unknown").trim().to_string())
        })
        .unwrap_or_else(|| "unknown".to_string());
    let mutating = is_mutating_method(req.method())
        && req.uri().path().starts_with("/api/");

    let l = limiters();
    let retry = if mutating {
        take(&mut l.mutating.lock().unwrap(), &ip, MUT_BURST, MUT_REFILL)
    } else {
        take(&mut l.general.lock().unwrap(), &ip, GENERAL_BURST, GENERAL_REFILL)
    };

    match retry {
        None => next.run(req).await,
        Some(d) => {
            let mut res = AppError::RateLimited { retry_after_secs: d.as_secs().max(1) }.into_response();
            if let Ok(v) = d.as_secs().max(1).to_string().parse() {
                res.headers_mut().insert("retry-after", v);
            }
            res
        }
    }
}

// ---------------------------------------------------------------------------
// Optional admin token: constant-time compare, mutating routes only
// ---------------------------------------------------------------------------

/// Constant-time byte equality (no early exit on mismatch).
fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b.iter()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// http::Method is not a matchable enum; compare by value.
fn is_mutating_method(method: &Method) -> bool {
    method == Method::POST
        || method == Method::PUT
        || method == Method::DELETE
        || method == Method::PATCH
}

const MUTATING_PREFIXES: &[&str] = &[
    "/api/cache/cas",
    "/api/cache/flush",
    "/api/snapshot/save",
    "/api/snapshot/load",
];

fn requires_admin(method: &Method, path: &str) -> bool {
    if *method == Method::POST {
        MUTATING_PREFIXES.iter().any(|p| path.starts_with(p)) || path == "/api/cache"
    } else {
        *method == Method::DELETE && path.starts_with("/api/cache/")
    }
}

/// Fail-closed admin auth: when `ADMIN_TOKEN` is set, mutating endpoints
/// require `Authorization: Bearer <token>` or `x-admin-token` (constant-time
/// compare). When it is unset, mutating endpoints are rejected with 401
/// unless the operator explicitly opted in with `ALLOW_UNKEYED_ADMIN=true`
/// (local development only). Reads always pass.
pub async fn admin_auth_mw(
    axum::extract::State(state): axum::extract::State<SharedState>,
    req: Request,
    next: Next,
) -> Response {
    if !requires_admin(req.method(), req.uri().path()) {
        return next.run(req).await;
    }
    let Some(token) = state.config.admin_token.clone() else {
        if state.config.allow_unkeyed_admin {
            return next.run(req).await;
        }
        return AppError::Unauthorized.into_response();
    };
    let provided = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .map(|s| s.to_string())
        .or_else(|| {
            req.headers()
                .get("x-admin-token")
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string())
        });
    match provided {
        Some(p) if ct_eq(p.as_bytes(), token.as_bytes()) => next.run(req).await,
        _ => AppError::Unauthorized.into_response(),
    }
}

/// Unused-status guard so the import stays meaningful if handlers evolve.
#[allow(dead_code)]
fn _status_marker() -> StatusCode {
    StatusCode::OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_time_eq() {
        assert!(ct_eq(b"secret", b"secret"));
        assert!(!ct_eq(b"secret", b"secreT"));
        assert!(!ct_eq(b"secret", b"secret1"));
    }

    #[test]
    fn mutating_route_detection() {
        assert!(requires_admin(&Method::POST, "/api/cache"));
        assert!(requires_admin(&Method::POST, "/api/cache/flush"));
        assert!(requires_admin(&Method::DELETE, "/api/cache/foo"));
        assert!(requires_admin(&Method::GET, "/api/cache/foo") == false);
        assert!(requires_admin(&Method::POST, "/api/snapshot/save"));
        assert!(!requires_admin(&Method::POST, "/api/stats"));
    }

    #[tokio::test]
    async fn token_bucket_refills_and_trips() {
        let mut buckets = HashMap::new();
        for _ in 0..10 {
            assert!(take(&mut buckets, "ip1", 10.0, 10.0).is_none());
        }
        // bucket empty now
        assert!(take(&mut buckets, "ip1", 10.0, 10.0).is_some());
        // other ip unaffected
        assert!(take(&mut buckets, "ip2", 10.0, 10.0).is_none());
    }
}
