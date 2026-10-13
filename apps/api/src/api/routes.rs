//! Cache operation handlers per specs/03 contracts.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use std::sync::Arc;
use serde_json::Value as JsonValue;

use crate::dto::{
    ApiResponseEnvelope, DeleteResult, EntryDto, ExistsResult, FlushResult, KeyInfoDto, KeyListDto,
    SetRequest, SetResult, TtlResult,
};
use crate::engine::model::Entry;
use crate::engine::now_ms;
use crate::error::AppError;
use crate::meta::request_meta;
use crate::state::SharedState;
use crate::dto::StatsDto;

type ApiEnvelope<T> = ApiResponseEnvelope<T>;

fn ok<T: serde::Serialize>(data: T) -> Response {
    (StatusCode::OK, Json(ApiEnvelope::ok(data, request_meta()))).into_response()
}

fn created<T: serde::Serialize>(data: T) -> Response {
    (StatusCode::CREATED, Json(ApiEnvelope::ok(data, request_meta()))).into_response()
}

/// Key hardening (specs/01 §5.6): 1–512 bytes UTF-8, no control characters.
fn validate_key(key: &str) -> Result<(), AppError> {
    let bytes = key.as_bytes();
    if bytes.is_empty() {
        return Err(AppError::BadRequest("key must not be empty".into()));
    }
    if bytes.len() > 512 {
        return Err(AppError::BadRequest(format!("key exceeds 512 bytes ({})", bytes.len())));
    }
    if key.chars().any(|c| c.is_control()) {
        return Err(AppError::BadRequest("key must not contain control characters".into()));
    }
    Ok(())
}

/// TTL semantics (specs/03 §1 SET): 0/omitted-with-no-default → immortal;
/// omitted-with-default → default; positive → now + ttl. Overflow → 400.
fn compute_expires_at(ttl_secs: Option<u64>, default_ttl_secs: u64, now: i64) -> Result<Option<i64>, AppError> {
    let secs = match ttl_secs {
        Some(0) => return Ok(None),
        Some(s) => s,
        None => default_ttl_secs,
    };
    if secs > 2_147_483_647 {
        return Err(AppError::BadRequest("ttl_secs exceeds 2^31 - 1 seconds".into()));
    }
    if secs == 0 {
        return Ok(None);
    }
    let ms = i64::try_from(secs)
        .ok()
        .and_then(|s| s.checked_mul(1000))
        .ok_or_else(|| AppError::BadRequest("ttl overflow".into()))?;
    Ok(Some(now + ms))
}

fn entry_to_dto(key: &str, e: &Entry) -> EntryDto {
    EntryDto {
        key: key.to_string(),
        value: e.value.clone(),
        expires_at: e.expires_at,
        created_at: e.created_at,
        hit_count: e.hit_count,
        size_bytes: e.size_bytes,
    }
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

/// GET /api/cache/{key}
pub async fn get_key(
    State(state): State<SharedState>,
    Path(key): Path<String>,
) -> Result<Response, AppError> {
    validate_key(&key)?;
    let now = now_ms();
    let mut cache = state.cache.write().unwrap();
    match cache.get(&key, now) {
        Some(e) => {
            state.metrics.hits.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Ok(ok(entry_to_dto(&key, e)))
        }
        None => {
            state.metrics.misses.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Err(AppError::NotFound)
        }
    }
}

/// POST /api/cache — SET
pub async fn set_key(
    State(state): State<SharedState>,
    Json(req): Json<SetRequest>,
) -> Result<Response, AppError> {
    validate_key(&req.key)?;
    let now = now_ms();
    let value_bytes = serde_json::to_string(&req.value).map(|s| s.len() as u64).unwrap_or(0);
    if value_bytes > state.config.max_value_bytes {
        return Err(AppError::BadRequest(format!(
            "value is {} bytes; MAX_VALUE_BYTES is {}",
            value_bytes, state.config.max_value_bytes
        )));
    }
    let expires_at = compute_expires_at(req.ttl_secs, state.config.default_ttl_secs, now)?;

    let mut cache = state.cache.write().unwrap();
    // only_if_absent on a live key → 409 with current value in details
    if req.only_if_absent && cache.peek(&req.key, now).is_some() {
        let current = cache.peek(&req.key, now).map(|e| e.value.clone()).unwrap_or(JsonValue::Null);
        return Err(AppError::Conflict {
            message: format!("key {} already exists", req.key),
            details: current,
        });
    }
    let limits = state.config.limits();
    match cache.insert(&req.key, req.value, expires_at, now, &limits) {
        Ok(outcome) => {
            state.metrics.sets.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            crate::state::record_evictions(
                &state.metrics,
                outcome.evicted_ttl,
                outcome.evicted_lru,
            );
            drop(cache);
            state.mark_dirty();
            state.wake_sweeper();
            let result = SetResult {
                key: req.key,
                created: outcome.created,
                expires_at,
                evicted: outcome.evicted,
            };
            if outcome.created {
                Ok(created(result))
            } else {
                Ok(ok(result))
            }
        }
        Err(()) => Err(AppError::CapacityExceeded),
    }
}

/// DELETE /api/cache/{key} — idempotent tombstone envelope, never 404.
pub async fn delete_key(
    State(state): State<SharedState>,
    Path(key): Path<String>,
) -> Result<Response, AppError> {
    validate_key(&key)?;
    let now = now_ms();
    let mut cache = state.cache.write().unwrap();
    let expired = cache
        .map
        .get(&key)
        .map(|e| crate::engine::CacheMap::is_expired(e, now))
        .unwrap_or(false);
    let deleted = cache.remove(&key).is_some() && !expired;
    if deleted {
        state.metrics.deletes.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        state.mark_dirty();
    }
    Ok(ok(DeleteResult { key, deleted }))
}

/// GET /api/cache/{key}/exists
pub async fn exists_key(
    State(state): State<SharedState>,
    Path(key): Path<String>,
) -> Result<Response, AppError> {
    validate_key(&key)?;
    let now = now_ms();
    let mut cache = state.cache.write().unwrap();
    let exists = cache.probe(&key, now);
    let expires_at = if exists {
        cache.peek(&key, now).and_then(|e| e.expires_at)
    } else {
        None
    };
    Ok(ok(ExistsResult { key, exists, expires_at }))
}

/// GET /api/cache/{key}/ttl
pub async fn ttl_key(
    State(state): State<SharedState>,
    Path(key): Path<String>,
) -> Result<Response, AppError> {
    validate_key(&key)?;
    let now = now_ms();
    let cache = state.cache.read().unwrap();
    match cache.peek(&key, now) {
        None => Err(AppError::NotFound),
        Some(e) => {
            let ttl_ms = e.expires_at.map(|exp| exp - now);
            Ok(ok(TtlResult { key, ttl_ms }))
        }
    }
}

#[derive(Deserialize)]
pub struct KeysQuery {
    #[serde(default)]
    pub pattern: Option<String>,
    pub limit: Option<usize>,
    pub cursor: Option<String>,
}

/// Rust glob matcher: `*` any run, `?` single char, `[abc]` class.
pub fn glob_match(pattern: &str, candidate: &str) -> Result<bool, AppError> {
    // validate classes
    let mut depth = 0usize;
    for c in pattern.chars() {
        if c == '[' {
            depth += 1;
        }
        if c == ']' && depth > 0 {
            depth -= 1;
        }
    }
    if depth != 0 {
        return Err(AppError::BadRequest("invalid glob: unterminated character class".into()));
    }

    fn rec(p: &[u8], s: &[u8]) -> bool {
        if p.is_empty() {
            return s.is_empty();
        }
        match p[0] {
            b'*' => {
                for i in 0..=s.len() {
                    if rec(&p[1..], &s[i..]) {
                        return true;
                    }
                }
                false
            }
            b'?' => !s.is_empty() && rec(&p[1..], &s[1..]),
            b'[' => {
                if s.is_empty() {
                    return false;
                }
                let mut i = 1;
                let negate = p.get(1) == Some(&b'^');
                if negate {
                    i = 2;
                }
                let mut matched = false;
                while i < p.len() && p[i] != b']' {
                    if p[i] == s[0] {
                        matched = true;
                    }
                    i += 1;
                }
                if i >= p.len() {
                    return false; // unbalanced (already rejected, defensive)
                }
                (matched != negate) && rec(&p[i + 1..], &s[1..])
            }
            c => !s.is_empty() && s[0] == c && rec(&p[1..], &s[1..]),
        }
    }
    Ok(rec(pattern.as_bytes(), candidate.as_bytes()))
}

/// GET /api/cache/keys?pattern&limit&cursor
pub async fn keys(
    State(state): State<SharedState>,
    Query(q): Query<KeysQuery>,
) -> Result<Response, AppError> {
    let pattern = q.pattern.unwrap_or_else(|| "*".to_string());
    let limit = q.limit.unwrap_or(200).min(1000);
    let now = now_ms();
    let cache = state.cache.read().unwrap();
    let all = cache.live_keys_sorted(now);
    let total = all.len() as u64;
    let start = match &q.cursor {
        Some(c) => all.partition_point(|k| k.as_str() <= c.as_str()),
        None => 0,
    };
    let mut keys_out = Vec::new();
    for k in &all[start..] {
        if keys_out.len() >= limit {
            break;
        }
        if !glob_match(&pattern, k)? {
            continue;
        }
        if let Some(e) = cache.peek(k, now) {
            keys_out.push(KeyInfoDto {
                key: k.clone(),
                expires_at: e.expires_at,
                created_at: e.created_at,
                size_bytes: e.size_bytes,
            });
        }
    }
    let returned = keys_out.len() as u64;
    Ok(ok(KeyListDto { keys: keys_out, total, returned }))
}

/// POST /api/cache/cas — atomic compare-and-set under one write guard.
pub async fn cas(
    State(state): State<SharedState>,
    Json(req): Json<crate::dto::CasRequest>,
) -> Result<Response, AppError> {
    validate_key(&req.key)?;
    let now = now_ms();
    let value_bytes = serde_json::to_string(&req.new_value).map(|s| s.len() as u64).unwrap_or(0);
    if value_bytes > state.config.max_value_bytes {
        return Err(AppError::BadRequest(format!(
            "value is {} bytes; MAX_VALUE_BYTES is {}",
            value_bytes, state.config.max_value_bytes
        )));
    }
    let expires_at = compute_expires_at(req.ttl_secs, state.config.default_ttl_secs, now)?;

    let mut cache = state.cache.write().unwrap();
    let current = match cache.peek(&req.key, now) {
        Some(e) => e.value.clone(),
        None => {
            state.metrics.misses.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return Err(AppError::NotFound);
        }
    };
    if current != req.expected {
        return Err(AppError::Conflict {
            message: format!("value mismatch for key {}", req.key),
            details: current,
        });
    }
    // Replace atomically: preserve hit_count, refresh recency.
    let limits = state.config.limits();
    let hit_count = cache.map.get(&req.key).map(|e| e.hit_count).unwrap_or(0);
    let outcome = cache
        .insert(&req.key, req.new_value, expires_at, now, &limits)
        .map_err(|_| AppError::CapacityExceeded)?;
    // insert() resets hit_count; restore the preserved value.
    if let Some(e) = cache.map.get_mut(&req.key) {
        e.hit_count = hit_count;
    }
    crate::state::record_evictions(&state.metrics, outcome.evicted_ttl, outcome.evicted_lru);
    drop(cache);
    state.mark_dirty();
    state.wake_sweeper();
    Ok(ok(SetResult {
        key: req.key,
        created: outcome.created,
        expires_at,
        evicted: outcome.evicted,
    }))
}

/// POST /api/cache/flush
pub async fn flush(State(state): State<SharedState>) -> Result<Response, AppError> {
    let mut cache = state.cache.write().unwrap();
    let flushed = cache.len() as u64;
    let freed_bytes = cache.bytes_used;
    *cache = crate::engine::CacheMap::new();
    drop(cache);
    state.mark_dirty();
    state.wake_sweeper();
    Ok(ok(FlushResult { flushed, freed_bytes }))
}

pub fn cache_router() -> axum::Router<SharedState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/", post(set_key))
        .route("/keys", get(keys))
        .route("/cas", post(cas))
        .route("/flush", post(flush))
        .route("/{key}", get(get_key).delete(delete_key))
        .route("/{key}/exists", get(exists_key))
        .route("/{key}/ttl", get(ttl_key))
}


// ---------------------------------------------------------------------------
// Stats (specs/04 §1)
// ---------------------------------------------------------------------------

/// GET /api/stats — counters + short read-guard snapshot.
pub async fn stats(State(state): State<SharedState>) -> Result<Response, AppError> {
    let now = now_ms();
    let (hits, misses, sets, deletes, evictions_ttl, evictions_lru) = state.metrics.snapshot();
    let (key_count, bytes_used) = {
        let cache = state.cache.read().unwrap();
        // live count excludes expired-not-yet-swept entries via the index
        let expired = cache
            .expiry_index
            .range(..(now + 1, String::new()))
            .count() as u64;
        (cache.map.len() as u64 - expired, cache.bytes_used)
    };
    let reads = hits + misses;
    let hit_ratio = if reads == 0 {
        0.0
    } else {
        (hits as f64 / reads as f64 * 10_000.0).round() / 10_000.0
    };
    Ok(ok(StatsDto {
        key_count,
        bytes_used,
        capacity_entries: state.config.capacity_entries,
        capacity_bytes: state.config.capacity_bytes,
        hits,
        misses,
        sets,
        deletes,
        evictions_ttl,
        evictions_lru,
        hit_ratio,
        uptime_secs: state.started_at.elapsed().as_secs(),
    }))
}

// ---------------------------------------------------------------------------
// Snapshots (specs/04 §3)
// ---------------------------------------------------------------------------

fn require_persistence(state: &SharedState) -> Result<Arc<crate::snapshot::SnapshotHandle>, AppError> {
    state.snapshot.clone().ok_or(AppError::PersistenceDisabled)
}

#[derive(Deserialize)]
pub struct SaveBody {
    #[serde(default)]
    pub snapshot_name: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
}

/// POST /api/snapshot/save — read-guard clone, network write after drop.
pub async fn snapshot_save(
    State(state): State<SharedState>,
    body: String,
) -> Result<Response, AppError> {
    let handle = require_persistence(&state)?;
    let body: SaveBody = if body.trim().is_empty() {
        SaveBody { snapshot_name: None, source: None }
    } else {
        serde_json::from_str(&body)
            .map_err(|e| AppError::BadRequest(format!("invalid snapshot/save body: {e}")))?
    };
    let name = body
        .snapshot_name
        .unwrap_or_else(|| format!("snap-{}", now_ms()));
    if name.is_empty() || name.len() > 128 {
        return Err(AppError::BadRequest("snapshot_name must be 1..128 chars".into()));
    }
    let source = match body.source.as_deref() {
        Some("auto") => crate::snapshot::SnapshotSource::Auto,
        Some("shutdown") => crate::snapshot::SnapshotSource::Shutdown,
        _ => crate::snapshot::SnapshotSource::Manual,
    };
    let now = now_ms();
    // Serialize under a single read guard; I/O happens after the guard is dropped.
    let rows: Vec<crate::snapshot::SnapshotRow> = {
        let cache = state.cache.read().unwrap();
        cache
            .live_keys_sorted(now)
            .iter()
            .filter_map(|k| {
                cache.peek(k, now).map(|e| crate::snapshot::SnapshotRow {
                    key: k.clone(),
                    value_json: serde_json::to_string(&e.value).unwrap_or_default(),
                    expires_at: e.expires_at,
                    created_at: e.created_at,
                    size_bytes: e.size_bytes,
                })
            })
            .collect()
    };
    let entries_saved = rows.len() as u64;
    let bytes_saved: u64 = rows.iter().map(|r| r.size_bytes).sum();
    handle.save(&name, source, state.uptime_ms(), &rows, now).await?;
    Ok(ok(crate::dto::SnapshotSaveResult {
        snapshot_name: name,
        entries_saved,
        bytes_saved,
        created_at: now,
    }))
}

#[derive(Deserialize)]
pub struct LoadBody {
    #[serde(default)]
    pub snapshot_name: Option<String>,
}

/// POST /api/snapshot/load — replace the map wholesale under one write guard.
pub async fn snapshot_load(
    State(state): State<SharedState>,
    body: String,
) -> Result<Response, AppError> {
    let handle = require_persistence(&state)?;
    let body: LoadBody = if body.trim().is_empty() {
        LoadBody { snapshot_name: None }
    } else {
        serde_json::from_str(&body)
            .map_err(|e| AppError::BadRequest(format!("invalid snapshot/load body: {e}")))?
    };
    let name = match body.snapshot_name {
        Some(n) => n,
        None => handle
            .latest_name()
            .await?
            .ok_or(AppError::NotFound)?,
    };
    let rows = handle.load(&name).await?;
    if rows.is_empty() {
        // either truly empty or unknown name — distinguish via list
        let known = handle
            .list()
            .await?
            .iter()
            .any(|s| s.snapshot_name == name);
        if !known {
            return Err(AppError::NotFound);
        }
    }
    let now = now_ms();
    let mut restored = 0u64;
    let mut skipped_expired = 0i64;
    {
        let mut cache = state.cache.write().unwrap();
        let mut fresh = crate::engine::CacheMap::new();
        let limits = state.config.limits();
        for r in rows {
            let value: JsonValue = match serde_json::from_str(&r.value_json) {
                Ok(v) => v,
                Err(_) => continue, // schema-validate before entering the map
            };
            if r.value_json.len() as u64 > limits.max_value_bytes {
                continue;
            }
            if matches!(r.expires_at, Some(exp) if now >= exp) {
                skipped_expired += 1;
                continue;
            }
            if fresh
                .insert(&r.key, value, r.expires_at, now, &limits)
                .is_ok()
            {
                restored += 1;
            }
        }
        // wholesale replace; lifetime counters persist
        *cache = fresh;
    }
    state.mark_dirty();
    Ok(ok(crate::dto::SnapshotLoadResult {
        snapshot_name: name,
        restored,
        skipped_expired,
    }))
}

/// GET /api/snapshot/list
pub async fn snapshot_list(State(state): State<SharedState>) -> Result<Response, AppError> {
    let handle = require_persistence(&state)?;
    let summaries = handle.list().await?;
    Ok(ok(summaries))
}
