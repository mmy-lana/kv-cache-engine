//! Per-request context (request id + start time) via task-local, plus
//! envelope meta construction and wall-clock helpers.

use std::future::Future;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::task_local;
use uuid::Uuid;

use crate::dto::ResponseMeta;

/// JSON structured logging with env-filter (RUST_LOG, default info).
pub fn init_tracing() {
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_target(false)
        .init();
}

task_local! {
    static REQ_CTX: (String, std::time::Instant);
}

/// Run `f` with a fresh request context (uuid v4 + start instant).
pub async fn with_request_ctx<F, Fut, R>(f: F) -> R
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = R>,
{
    let ctx = (Uuid::new_v4().to_string(), std::time::Instant::now());
    REQ_CTX.scope(ctx, f()).await
}

pub fn request_id() -> String {
    REQ_CTX.try_with(|(id, _)| id.clone()).unwrap_or_else(|_| Uuid::new_v4().to_string())
}

pub fn start_instant() -> std::time::Instant {
    REQ_CTX.try_with(|(_, t)| *t).unwrap_or_else(|_| std::time::Instant::now())
}

pub fn request_meta() -> ResponseMeta {
    let dur = start_instant().elapsed().as_secs_f64() * 1000.0;
    ResponseMeta {
        request_id: request_id(),
        timestamp: iso8601_now(),
        duration_ms: (dur * 100.0).round() / 100.0,
    }
}

/// Convert a unix-ms timestamp to ISO-8601 UTC (no chrono dependency).
pub fn iso8601(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000);
    let days = secs.div_euclid(86_400);
    let secs_of_day = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        y,
        m,
        d,
        secs_of_day / 3600,
        (secs_of_day % 3600) / 60,
        secs_of_day % 60,
        millis
    )
}

pub fn iso8601_now() -> String {
    iso8601(now_ms())
}

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Howard Hinnant's days-from-civil inverse algorithm.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub fn duration_ms_since(t: std::time::Instant) -> u64 {
    t.elapsed().as_millis() as u64
}

#[allow(dead_code)]
pub fn dur(d: Duration) -> u64 {
    d.as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso8601_known_values() {
        assert_eq!(iso8601(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso8601(1_735_689_600_000), "2025-01-01T00:00:00.000Z");
        assert_eq!(iso8601(951_782_400_000), "2000-02-29T00:00:00.000Z");
    }
}
