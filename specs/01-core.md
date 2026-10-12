## 1. In-Memory Data Model

### 1.1 Entry model

| Field | Type | Description |
|---|---|---|
| `key` | `String` | 1–512 bytes UTF-8, no control chars; unique per map; the map's primary key. |
| `value` | `serde_json::Value` / `JsonValue` | Arbitrary valid JSON (object, array, string, number, bool, null), ≤ `MAX_VALUE_BYTES` when serialized compact. |
| `expires_at` | `Option<i64>` | Unix epoch **milliseconds** of expiry; `None` = immortal entry. |
| `created_at` | `i64` | Unix epoch milliseconds of insertion. |
| `hit_count` | `u64` | Incremented on every successful read of a live (non-expired) entry. |

Internal (non-serialized) bookkeeping: `last_access_at: i64` (drives LRU order), `size_bytes: u64` (precomputed compact JSON length, kept to make capacity checks O(1)).

### 1.2 Eviction policy — LRU + TTL

1. **TTL expiry is passive-first, active-second**: reads ignore/tombstone expired entries immediately; the background sweeper actively removes expired entries from the map, LRU list, and expiry index, counting them as `evictions{reason:"ttl"}`.
2. **LRU eviction** triggers when an insert would push `map.len() > capacity` **or** `bytes_used + entry_size > max_bytes`. The victim is the least-recently-*used* entry (get/set/EXISTS-success all refresh recency; TTL lookup does not). Evicted-first preference: any entry already expired at eviction time is removed before touching the LRU tail. Each LRU eviction counts as `evictions{reason:"lru"}`.
3. **Capacity limits** (env-configurable, enforced at insert time): `CACHE_CAPACITY` default 100 000 entries; `CACHE_MAX_BYTES` default 256 MiB aggregate value bytes; `MAX_VALUE_BYTES` default 1 MiB per value. Inserts that cannot evict enough (single value larger than total budget) fail with `capacity_exceeded`.

### 1.3 Rust struct definitions (serde)

```rust
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

/// Public API DTO — mirrors packages/shared EntryDto exactly.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryDto {
    pub key: String,
    pub value: JsonValue,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,   // epoch ms
    pub created_at: i64,           // epoch ms
    pub hit_count: u64,
    pub size_bytes: u64,
}

/// Internal record — never serialized directly to clients.
#[derive(Debug, Clone)]
pub struct Entry {
    pub value: JsonValue,
    pub expires_at: Option<i64>,
    pub created_at: i64,
    pub hit_count: u64,
    pub last_access_at: i64,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvictionReason { Ttl, Lru }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetRequest {
    pub key: String,
    pub value: JsonValue,
    /// Optional TTL in seconds; overrides DEFAULT_TTL_SECS; omit/None = no expiry unless default configured.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ttl_secs: Option<u64>,
    /// If true: only set when key absent (set-if-absent). Defaults false.
    #[serde(default)]
    pub only_if_absent: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CasRequest {
    pub key: String,
    /// Expected current value (deep JSON equality). Null compares against JSON null / absent key.
    pub expected: JsonValue,
    /// Replacement value.
    pub new_value: JsonValue,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ttl_secs: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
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
    pub hit_ratio: f64,        // hits / (hits + misses), 0.0 when no reads yet, rounded to 4 dp
    pub uptime_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyListDto {
    pub keys: Vec<KeyInfoDto>,
    pub total: u64,        // total live keys pre-filter
    pub returned: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyInfoDto {
    pub key: String,
    pub expires_at: Option<i64>,
    pub created_at: i64,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    BadRequest,           // 400 — validation, malformed JSON, bad glob
    Unauthorized,         // 401 — missing/wrong admin token
    NotFound,             // 404 — unknown key
    Conflict,             // 409 — CAS mismatch, key_exists on only_if_absent
    PayloadTooLarge,      // 413
    RateLimited,          // 429
    PersistenceDisabled,  // 503 — snapshot requested but Turso not configured
    PersistenceError,     // 502 — Turso unreachable/write failed
    CapacityExceeded,     // 507 — cannot admit value even after eviction
    InternalError,        // 500
}
```

### 1.4 Optional Turso snapshot tables (DDL)

The engine is authoritative in memory; Turso/LibSQL holds only named snapshots. Two tables, applied by the backend at first snapshot (idempotent `CREATE TABLE IF NOT EXISTS`):

```sql
CREATE TABLE IF NOT EXISTS kv_persist (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,      -- row identity for restore ordering
  snapshot_name TEXT    NOT NULL,                       -- logical snapshot label (unique per snapshot+key)
  key           TEXT    NOT NULL,                       -- cache key, 1..512 bytes
  value_json    TEXT    NOT NULL,                       -- compact JSON-serialized value
  expires_at    INTEGER,                                -- epoch ms, NULL = immortal
  created_at    INTEGER NOT NULL,                       -- original entry creation, epoch ms
  size_bytes    INTEGER NOT NULL,
  saved_at      INTEGER NOT NULL                        -- snapshot write timestamp, epoch ms
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_kv_persist_name_key ON kv_persist (snapshot_name, key);
CREATE INDEX IF NOT EXISTS idx_kv_persist_name_saved ON kv_persist (snapshot_name, saved_at);
CREATE INDEX IF NOT EXISTS idx_kv_persist_expires ON kv_persist (snapshot_name, expires_at);

CREATE TABLE IF NOT EXISTS snapshots (
  snapshot_name TEXT PRIMARY KEY,                       -- unique snapshot label
  entry_count   INTEGER NOT NULL,                       -- rows in kv_persist for this snapshot
  total_bytes   INTEGER NOT NULL,                       -- sum(size_bytes)
  source        TEXT    NOT NULL DEFAULT 'manual',      -- 'manual' | 'auto' | 'shutdown'
  engine_uptime INTEGER NOT NULL,                       -- uptime at save time (ms)
  created_at    INTEGER NOT NULL                        -- epoch ms
);
```

Restore contract: `load` reads `snapshots` (latest by `created_at` or a named snapshot), replaces the in-memory map atomically under one write guard, drops already-expired rows at load time, reports `{restored: n, skipped_expired: m}`. Immortal entries restore with their `expires_at` preserved (may be in the past → dropped).

### 1.5 Seed & snapshot-restore requirements

- **Seed**: on boot, if `SEED_FILE` env var points to a JSON array of `{key, value, ttl_secs?}` records, the engine loads them before accepting traffic (fail-fast on invalid seeds); absent file = empty map.
- **Restore**: never on boot automatically — restore is explicit via `POST /api/snapshot/load` (deterministic; avoids clobbering a live cache unexpectedly). Auto mode only re-arms the sweeper and metrics as usual post-restore.
- **Determinism**: seed/restore are idempotent — re-running with the same input yields an identical map; conflicting keys during seed take the last record.
- Snapshot serialization happens under a single read guard into a `Vec<(String, Entry)>` clone of live (non-expired) entries; network write occurs after the guard is dropped.

### 1.6 TypeScript DTOs (packages/shared — authoritative client contracts)

```ts
export type JsonValue = null | boolean | number | string | JsonValue[] | { [k: string]: JsonValue };

export type ErrorCode =
  | 'bad_request' | 'unauthorized' | 'not_found' | 'conflict' | 'payload_too_large'
  | 'rate_limited' | 'persistence_disabled' | 'persistence_error' | 'capacity_exceeded'
  | 'internal_error';

export interface ApiError { code: ErrorCode; message: string; details?: unknown; }
export interface ResponseMeta { request_id: string; timestamp: string; duration_ms: number; }
export interface ApiResponseEnvelope<T> { success: boolean; data: T | null; error: ApiError | null; meta: ResponseMeta; }

export interface EntryDto {
  key: string; value: JsonValue;
  expires_at?: number | null;   // epoch ms
  created_at: number; hit_count: number; size_bytes: number;
}
export interface SetRequest { key: string; value: JsonValue; ttl_secs?: number; only_if_absent?: boolean; }
export interface CasRequest { key: string; expected: JsonValue; new_value: JsonValue; ttl_secs?: number; }

export type SetResult = { key: string; created: boolean; expires_at: number | null; evicted: number };
export type GetResult = EntryDto;
export type DeleteResult = { key: string; deleted: boolean };
export type ExistsResult = { key: string; exists: boolean; expires_at: number | null };
export type TtlResult = { key: string; ttl_ms: number | null };   // null = no expiry; -1 handled as expired on next read
export type FlushResult = { flushed: number; freed_bytes: number };

export interface KeyInfoDto { key: string; expires_at: number | null; created_at: number; size_bytes: number; }
export interface KeyListDto { keys: KeyInfoDto[]; total: number; returned: number; }

export interface StatsDto {
  key_count: number; bytes_used: number; capacity_entries: number; capacity_bytes: number;
  hits: number; misses: number; sets: number; deletes: number;
  evictions_ttl: number; evictions_lru: number; hit_ratio: number; uptime_secs: number;
}

export interface SnapshotSummary { snapshot_name: string; entry_count: number; total_bytes: number; source: 'manual' | 'auto' | 'shutdown'; created_at: number; }
export interface SnapshotSaveResult { snapshot_name: string; entries_saved: number; bytes_saved: number; created_at: number; }
export interface SnapshotLoadResult { snapshot_name: string; restored: number; skipped_expired: number; }
export type HealthResult = { status: 'ok'; uptime_ms: number; version: string; persistence_enabled: boolean };
```

## 2. Status Enumerations

| HTTP | ErrorCode | Meaning |
|---|---|---|
| 200 | — | Success (GET/EXISTS/TTL/KEYS/STATS/CAS-success/DELETE/FLUSH) |
| 201 | — | Created (SET of a new key) |
| 400 | `bad_request` | Validation failure: bad key, malformed value, TTL > 2^31 s, bad glob |
| 401 | `unauthorized` | Admin token missing/invalid on protected route |
| 404 | `not_found` | Key does not exist (or already expired) |
| 409 | `conflict` | CAS mismatch (details = current value), or `only_if_absent` hit existing key |
| 413 | `payload_too_large` | Body or value exceeds `MAX_VALUE_BYTES` |
| 429 | `rate_limited` | Rate limiter tripped (Retry-After present) |
| 500 | `internal_error` | Unexpected failure / panic recovery |
| 502 | `persistence_error` | Turso unreachable or write/read failed |
| 503 | `persistence_disabled` | Snapshot endpoint called without Turso configuration |
| 507 | `capacity_exceeded` | Value cannot be admitted even after eviction |

---
