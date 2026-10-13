//! Engine data model: entries, limits, metrics, config.

use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::Value as JsonValue;

/// Internal record — never serialized directly to clients.
#[derive(Debug, Clone)]
pub struct Entry {
    pub value: JsonValue,
    pub expires_at: Option<i64>, // epoch ms
    pub created_at: i64,         // epoch ms
    pub hit_count: u64,
    pub last_access_at: i64,
    pub size_bytes: u64,
}

/// Capacity limits enforced at insert time (see specs/01 §1.2).
#[derive(Debug, Clone, Copy)]
pub struct EngineLimits {
    pub capacity_entries: u64,
    pub capacity_bytes: u64,
    pub max_value_bytes: u64,
    pub default_ttl_secs: u64,
}

/// Atomic counters — reads never contend with the cache lock.
#[derive(Debug, Default)]
pub struct Metrics {
    pub hits: AtomicU64,
    pub misses: AtomicU64,
    pub sets: AtomicU64,
    pub deletes: AtomicU64,
    pub evictions_ttl: AtomicU64,
    pub evictions_lru: AtomicU64,
}

impl Metrics {
    pub fn snapshot(&self) -> (u64, u64, u64, u64, u64, u64) {
        (
            self.hits.load(Ordering::Relaxed),
            self.misses.load(Ordering::Relaxed),
            self.sets.load(Ordering::Relaxed),
            self.deletes.load(Ordering::Relaxed),
            self.evictions_ttl.load(Ordering::Relaxed),
            self.evictions_lru.load(Ordering::Relaxed),
        )
    }
}

/// Runtime configuration resolved from environment variables.
#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub capacity_entries: u64,
    pub capacity_bytes: u64,
    pub max_value_bytes: u64,
    pub default_ttl_secs: u64,
    pub admin_token: Option<String>,
    /// Dev-only escape hatch: when true, mutating routes stay open when
    /// ADMIN_TOKEN is unset. Default false (fail-closed).
    pub allow_unkeyed_admin: bool,
    pub cors_allowed_origin: String,
    pub seed_file: Option<String>,
    /// Snapshot store URL (TURSO_DATABASE_URL): `file:` → bundled LibSQL/SQLite,
    /// `https://` → Turso HTTP pipeline. None = persistence disabled.
    pub snapshot_url: Option<String>,
}

fn env_or(key: &str, default: u64) -> u64 {
    std::env::var(key).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

impl EngineConfig {
    pub fn from_env() -> Self {
        Self {
            capacity_entries: env_or("CACHE_CAPACITY", 100_000),
            capacity_bytes: env_or("CACHE_MAX_BYTES", 256 * 1024 * 1024),
            max_value_bytes: env_or("MAX_VALUE_BYTES", 1024 * 1024),
            default_ttl_secs: env_or("DEFAULT_TTL_SECS", 0),
            admin_token: std::env::var("ADMIN_TOKEN").ok().filter(|t| !t.is_empty()),
            allow_unkeyed_admin: std::env::var("ALLOW_UNKEYED_ADMIN")
                .map(|v| v == "true" || v == "1")
                .unwrap_or(false),
            cors_allowed_origin: std::env::var("CORS_ALLOWED_ORIGIN")
                .unwrap_or_else(|_| "http://localhost:5111".to_string()),
            seed_file: std::env::var("SEED_FILE").ok().filter(|s| !s.is_empty()),
            snapshot_url: std::env::var("TURSO_DATABASE_URL").ok().filter(|u| !u.is_empty()),
        }
    }

    pub fn limits(&self) -> EngineLimits {
        EngineLimits {
            capacity_entries: self.capacity_entries,
            capacity_bytes: self.capacity_bytes,
            max_value_bytes: self.max_value_bytes,
            default_ttl_secs: self.default_ttl_secs,
        }
    }
}
