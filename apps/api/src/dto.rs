//! Public DTOs — byte-exact mirrors of `packages/shared/src/index.ts`.
//! Conformance is enforced by `tests/dto_conformance.rs` against the golden fixtures.
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    BadRequest,
    Unauthorized,
    NotFound,
    Conflict,
    PayloadTooLarge,
    RateLimited,
    PersistenceDisabled,
    PersistenceError,
    CapacityExceeded,
    InternalError,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiError {
    pub code: ErrorCode,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<JsonValue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResponseMeta {
    pub request_id: String,
    pub timestamp: String,
    pub duration_ms: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiResponseEnvelope<T> {
    pub success: bool,
    pub data: Option<T>,
    pub error: Option<ApiError>,
    pub meta: ResponseMeta,
}

impl<T> ApiResponseEnvelope<T> {
    pub fn ok(data: T, meta: ResponseMeta) -> Self {
        Self { success: true, data: Some(data), error: None, meta }
    }
    pub fn err(error: ApiError, meta: ResponseMeta) -> Self {
        Self { success: false, data: None, error: Some(error), meta }
    }
}

/// Public API DTO — mirrors packages/shared EntryDto exactly.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntryDto {
    pub key: String,
    pub value: JsonValue,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
    pub created_at: i64,
    pub hit_count: u64,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetRequest {
    pub key: String,
    pub value: JsonValue,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ttl_secs: Option<u64>,
    #[serde(default)]
    pub only_if_absent: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CasRequest {
    pub key: String,
    pub expected: JsonValue,
    pub new_value: JsonValue,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ttl_secs: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetResult {
    pub key: String,
    pub created: bool,
    pub expires_at: Option<i64>,
    pub evicted: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeleteResult {
    pub key: String,
    pub deleted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExistsResult {
    pub key: String,
    pub exists: bool,
    pub expires_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TtlResult {
    pub key: String,
    pub ttl_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlushResult {
    pub flushed: u64,
    pub freed_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyInfoDto {
    pub key: String,
    pub expires_at: Option<i64>,
    pub created_at: i64,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyListDto {
    pub keys: Vec<KeyInfoDto>,
    pub total: u64,
    pub returned: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StatsDto {
    pub key_count: u64,
    pub bytes_used: u64,
    pub capacity_entries: u64,
    pub capacity_bytes: u64,
    pub hits: u64,
    pub misses: u64,
    pub sets: u64,
    pub deletes: u64,
    pub evictions_ttl: u64,
    pub evictions_lru: u64,
    pub hit_ratio: f64,
    pub uptime_secs: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvictionReason {
    Ttl,
    Lru,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotSummary {
    pub snapshot_name: String,
    pub entry_count: u64,
    pub total_bytes: u64,
    pub source: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotSaveResult {
    pub snapshot_name: String,
    pub entries_saved: u64,
    pub bytes_saved: u64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotLoadResult {
    pub snapshot_name: String,
    pub restored: u64,
    pub skipped_expired: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthResult {
    pub status: String,
    pub uptime_ms: u64,
    pub version: String,
    pub persistence_enabled: bool,
}
