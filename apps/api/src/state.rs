//! Shared application state: cache behind std RwLock, atomic metrics,
//! sweeper wakeup handle, and immutable engine config.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Instant;

use tokio::sync::Notify;

use crate::engine::model::{EngineConfig, Metrics};
use crate::snapshot::SnapshotHandle;
use crate::engine::CacheMap;
use crate::meta::now_ms;

pub struct AppState {
    pub cache: Arc<RwLock<CacheMap>>,
    pub metrics: Arc<Metrics>,
    /// Notify-based wakeup channel to the background TTL sweeper.
    pub sweeper: Arc<Notify>,
    pub config: Arc<EngineConfig>,
    pub started_at: Instant,
    /// Present only when TURSO_DATABASE_URL is set (specs/01 §3.1).
    pub snapshot: Option<Arc<SnapshotHandle>>,
    /// Flipped by SET/DELETE/CAS/FLUSH; the auto-persister skips clean cycles.
    pub dirty: AtomicBool,
}

pub type SharedState = Arc<AppState>;

impl AppState {
    pub fn new(config: EngineConfig) -> Self {
        let snapshot = config.snapshot_url.as_deref().and_then(SnapshotHandle::from_url).map(Arc::new);
        Self {
            cache: Arc::new(RwLock::new(CacheMap::new())),
            metrics: Arc::new(Metrics::default()),
            sweeper: Arc::new(Notify::new()),
            config: Arc::new(config),
            started_at: Instant::now(),
            snapshot,
            dirty: AtomicBool::new(false),
        }
    }

    pub fn mark_dirty(&self) {
        self.dirty.store(true, Ordering::Relaxed);
    }

    pub fn persistence_enabled(&self) -> bool {
        self.snapshot.is_some()
    }

    /// Wake the sweeper early (e.g. after a SET that arms a new earliest deadline).
    pub fn wake_sweeper(&self) {
        self.sweeper.notify_one();
    }

    pub fn uptime_ms(&self) -> u64 {
        self.started_at.elapsed().as_millis() as u64
    }
}

/// Aggregate eviction counters into metrics after an insert.
pub fn record_evictions(
    metrics: &Metrics,
    evicted_ttl: u64,
    evicted_lru: u64,
) {
    if evicted_ttl > 0 {
        metrics.evictions_ttl.fetch_add(evicted_ttl, Ordering::Relaxed);
    }
    if evicted_lru > 0 {
        metrics.evictions_lru.fetch_add(evicted_lru, Ordering::Relaxed);
    }
}

/// Load seed records from `SEED_FILE` (JSON array of {key, value, ttl_secs?}).
/// Fail-fast on invalid seeds; conflicting keys take the last record.
pub fn load_seed(state: &AppState) -> Result<usize, String> {
    let Some(path) = state.config.seed_file.clone() else {
        return Ok(0);
    };
    let raw = std::fs::read_to_string(&path).map_err(|e| format!("seed file unreadable: {e}"))?;
    let records: Vec<serde_json::Value> =
        serde_json::from_str(&raw).map_err(|e| format!("seed file invalid JSON: {e}"))?;
    let mut loaded = 0usize;
    let now = now_ms();
    for rec in records {
        let key = rec
            .get("key")
            .and_then(|k| k.as_str())
            .ok_or_else(|| "seed record missing key".to_string())?
            .to_string();
        let value = rec.get("value").cloned().ok_or_else(|| "seed record missing value".to_string())?;
        let ttl: Option<u64> = rec.get("ttl_secs").and_then(|t| t.as_u64());
        let expires_at = ttl.map(|t| now + (t as i64) * 1000);
        let limits = state.config.limits();
        let mut cache = state.cache.write().unwrap();
        cache
            .insert(&key, value, expires_at, now, &limits)
            .map_err(|_| format!("seed value for key {key} exceeds limits"))?;
        loaded += 1;
    }
    Ok(loaded)
}

/// Compile-time assertion helpers used by main.rs bootstrap.
pub type CacheSnapshot = HashMap<String, crate::engine::model::Entry>;
