# kv-cache-engine — Master Specification

Project 11 of 14 · In-Memory Key-Value Cache Engine
React + Rust (Axum + Tokio) + In-Memory Engine (Turso used only for optional persistence snapshot)
FE 5111 · BE 8111 · DB: In-Memory (no external DB port) · Theme: high-tech terminal with JSON tree explorer

---

##### ARCHITECTURE.md

## 1. System Overview

kv-cache-engine is a production-grade, single-node in-memory key-value cache with TTL expiry, LRU eviction, CAS (compare-and-set) semantics, a live stats inspector, a JSON tree explorer UI, and optional Turso/LibSQL snapshot persistence. The backend is a Rust Axum service running on the Tokio async runtime; the frontend is a React SPA styled as a high-tech terminal. All shared data contracts live in a `packages/shared` DTO package consumed by both sides.

Runtime topology:

```
kv-cache-engine/                (Turborepo monorepo root)
├── turbo.json                  task graph: build/lint/test/dev
├── package.json                pnpm workspaces + turbo runner
├── pnpm-workspace.yaml         frontend, backend, packages/*
├── packages/
│   └── shared/                 TypeScript DTOs, ApiResponseEnvelope<T>, status enums, zod schemas (single source of truth)
├── frontend/                   React SPA served on :5111 (Vite dev / static in prod)
│   ├── src/
│   │   ├── app/                routing shell, providers, error boundaries
│   │   ├── features/
│   │   │   ├── cache-ops/      TerminalInput, KeyList, operation console (primary feature)
│   │   │   └── stats-inspector/ StatChip grid, JsonTree explorer, snapshot panel (secondary feature)
│   │   ├── components/ui/      atomic primitives (Button, StatChip, JsonTree, …)
│   │   ├── lib/api.ts          typed fetch client wrapping ApiResponseEnvelope<T>
│   │   └── styles/             Tailwind v4 entry + @theme tokens
│   └── vite.config.ts          dev server on 5111, proxy /api → 8111
├── backend/                    Rust crate, cargo build --release → single static binary
│   ├── src/
│   │   ├── main.rs             Tokio runtime bootstrap, router, listener on 0.0.0.0:8111
│   │   ├── state.rs            AppState: Arc<RwLock<CacheMap>> + metrics + config
│   │   ├── engine/             core cache: map, LRU list, TTL, CAS, capacity
│   │   ├── sweeper.rs          background TTL sweeper task (spawned on Tokio)
│   │   ├── api/                Axum handlers, extractors, Router assembly
│   │   ├── dto.rs              serde structs mirroring packages/shared
│   │   ├── error.rs            AppError → ApiResponseEnvelope error mapping
│   │   ├── snapshot/           optional Turso/LibSQL persistence client
│   │   └── middleware/         CORS, rate limit, admin token auth layers
│   └── Cargo.toml              axum, tokio, serde, tower, tower-http, dashmap or std sync, tracing
└── docker/
    ├── Dockerfile.frontend     multi-stage: node build → nginx (or caddy) static serve on 5111
    ├── Dockerfile.backend      multi-stage: rust:latest builder → scratch/distroless final image
    └── compose.yaml            two services, no database container (engine is in-memory; Turso is remote/optional)
```

## 2. Turborepo Monorepo Topology

- **Package manager**: pnpm workspaces (latest) with Turborepo (latest) orchestrating `build`, `dev`, `lint`, `test` pipelines. The Rust crate is wired into the turbo pipeline via a `backend#build` task that shells to `cargo build --release`; `backend#test` runs `cargo test`. Pipeline outputs: `frontend/dist/**`, `backend/target/release/kv-cache-engine`.
- **frontend/**: React SPA (latest React, TypeScript strict). Vite dev server binds 5111 and proxies `/api/*` to `http://localhost:8111`. In production the built `dist/` is served by the container's static server on 5111; all API calls go to same-origin `/api/*` so no client CORS logic is needed in prod (CORS still configured server-side for local dev origin, see §6).
- **backend/**: one Rust binary crate. `cargo build --release` produces a statically deployable binary. All state is process-local; the binary is stateless with respect to disk (except optional snapshot persistence).
- **packages/shared/**: TypeScript-only package exporting DTO interfaces, `ApiResponseEnvelope<T>`, status enums, and zod schemas. The Rust `dto.rs` mirrors these exactly; a golden-fixture test (`backend/tests/dto_conformance.rs`) serializes canonical Rust values and compares against shared fixtures to catch drift.
- **docker/**: multi-stage builds only.
  - `Dockerfile.backend`: stage 1 `rust:latest` builds with `cargo build --release`; stage 2 copies the binary into `scratch` (or `gcr.io/distroless/cc` when the binary links against libc requiring a runtime) as non-root user, `EXPOSE 8111`, healthcheck hits `GET /api/health`.
  - `Dockerfile.frontend`: stage 1 `node:latest` runs `pnpm install && pnpm --filter frontend build`; stage 2 nginx-alpine serving `dist/` on 5111 with SPA fallback and `/api` proxy to the backend service.
  - `compose.yaml`: services `backend` (8111) and `frontend` (5111); **no database service exists** — the engine is in-memory and Turso, when configured, is a remote managed endpoint reached over HTTPS via env vars (`TURSO_DATABASE_URL`, `TURSO_AUTH_TOKEN`).

## 3. Assigned Ports & Data Layer

| Concern | Assignment |
|---|---|
| Frontend (dev server & prod static) | **5111** |
| Backend Axum API | **8111** |
| Database | **None.** The cache lives in-process. There is deliberately no external DB port. Turso/LibSQL is optional, remote (managed URL), and used solely for snapshot save/load. |

### 3.1 Global data layer

Primary shared state behind Axum `State<AppState>`:

```rust
pub struct AppState {
    pub cache: Arc<RwLock<CacheMap>>,   // std::sync::RwLock; lock windows are sub-microsecond
    pub metrics: Arc<Metrics>,           // atomic counters (hits, misses, evictions, sets, deletes)
    pub sweeper: SweeperHandle,          // Notify-based wakeup channel to the background sweeper
    pub config: Arc<EngineConfig>,       // capacity, default ttl, max value bytes, snapshot cfg
    pub snapshot: Option<SnapshotClient> // present only when Turso env vars are set
}

pub struct CacheMap {
    pub map: HashMap<String, Entry>,     // key → entry (or DashMap<String, Entry> for lock-free reads at very high concurrency; both are sanctioned — pick DashMap if benchmarked contention > 5%)
    pub lru: OrderedList,                // intrusive/vec-based recency list: head = MRU, tail = LRU
    pub expiry_index: BTreeMap<(i64 /*expires_at_ms*/, String), ()>, // O(log n) next-expiry lookup for sweeper
    pub bytes_used: u64,
}
```

Concurrency rules:

1. Handlers acquire `cache.read()` for GET/EXISTS/TTL/KEYS/STATS and `cache.write()` for SET/DELETE/CAS/FLUSH. Lock scopes never `.await` while holding a guard (Tokio-unsafe); all await points (snapshot I/O, metrics flush) happen after the guard is dropped.
2. Per-key logical serialization for CAS is achieved by the single write guard: CAS `compare`+`set` is atomic under the write lock — no separate key-level locks are needed.
3. Metrics use `AtomicU64` (fetch_add/fetch_sub) so reads never contend with the cache lock.

### 3.2 Tokio async runtime

- `#[tokio::main]` with multi-threaded runtime; worker threads = available parallelism.
- Background tasks spawned at startup:
  - **TTL sweeper** (`sweeper.rs`): sleeps until `expiry_index` head timestamp (with a max 1000 ms sleep floor), removes expired entries, increments `evictions{reason="ttl"}`, then re-arms. A `Notify` wakes it early on SET (so newly armed deadlines are observed) and on manual sweep trigger.
  - **Snapshot auto-persister** (optional): interval task that calls `snapshot::save` on a schedule when `SNAPSHOT_AUTO_INTERVAL_SECS` is set; serializes via `serde_json` under a short read guard, performs network I/O with the guard dropped.
- Graceful shutdown: `tokio::signal::ctrl_c()` + SIGTERM listener → stop accepting, drain sweeper, attempt a final snapshot if enabled, exit 0.

### 3.3 Unified response envelope

Every HTTP response — success or failure — is `ApiResponseEnvelope<T>` (exact contract mirrored in `packages/shared`):

```ts
interface ApiResponseEnvelope<T> {
  success: boolean;
  data: T | null;
  error: ApiError | null;
  meta: ResponseMeta;
}
interface ApiError {
  code: ErrorCode;        // see specs/01-core.md enumeration
  message: string;        // human-readable, safe to display
  details?: unknown;      // structured extra (e.g., conflicting value for 409)
}
interface ResponseMeta {
  request_id: string;     // uuid v4, also echoed in x-request-id header
  timestamp: string;      // ISO-8601 UTC
  duration_ms: number;    // handler wall time
}
```

Rust mapping: `type ApiResult<T> = Result<Json<ApiResponseEnvelope<T>>, AppError>`; `impl IntoResponse for AppError` wraps any error into the envelope with the correct HTTP status (400/404/409/413/429/500). Handler bodies never hand-construct error JSON.

## 4. Toolchain

- **Node**: latest LTS Node with pnpm (latest) as the workspace manager. TypeScript strict mode, `moduleResolution: bundler`.
- **Rust**: latest stable toolchain via rustup (`rustup update stable`); edition pinned to latest stable edition. Key crates (all at latest compatible stable versions): `axum`, `tokio` (full features), `serde`/`serde_json`, `tower`/`tower-http` (cors, trace, limit), `tracing` + `tracing-subscriber` (env-filter, JSON output), `uuid`, `dashmap` (optional), `reqwest` (JSON, rustls) for the Turso HTTP/API client, `thiserror`/`anyhow`.
- **Formatting/lint**: `cargo fmt` + `cargo clippy -- -D warnings`; ESLint (latest) + Prettier on the TS side. CI gate: `pnpm turbo lint test build`.

## 5. Security

1. **Optional admin token**: when `ADMIN_TOKEN` env var is set, all mutating endpoints (SET/DELETE/FLUSH/CAS/snapshot save-load) require `Authorization: Bearer <ADMIN_TOKEN>` (or `x-admin-token`); read endpoints stay open unless `ADMIN_REQUIRE_READ=1`. Mismatch → envelope 401 `{code:"unauthorized"}`. Token comparison is constant-time.
2. **CORS**: `tower-http::cors` explicitly allows origin `http://localhost:5111`, methods GET/POST/PUT/DELETE/OPTIONS, headers `content-type`, `authorization`, `x-admin-token`, `x-request-id`, max age 3600. In production, `CORS_ALLOWED_ORIGIN` env var replaces the localhost default; wildcard `*` is rejected at startup if any admin token is configured.
3. **Rate limiting**: `tower` middleware — a keyed in-memory limiter (per remote IP) with token-bucket: burst 60, refill 30 req/s; mutating endpoints get a tighter bucket (burst 30, refill 10 req/s). Exceeded → 429 envelope `{code:"rate_limited"}` with `Retry-After` header.
4. **Body limits**: `RequestBodyLimitLayer` caps request bodies at 1 MiB (configurable via `MAX_VALUE_BYTES`, hard ceiling 8 MiB) → 413 `{code:"payload_too_large"}`.
5. **Error boundaries → envelope**: Rust `AppError` enum (`thiserror`) covers validation, not-found, capacity, conflict, auth, rate, storage(snapshot), and internal; every variant maps to exactly one status + error code + envelope shape. Unknown panic recovery via `CatchPanicLayer` → 500 `{code:"internal_error"}` with `request_id` for tracing correlation.
6. **Input hardening**: keys ≤ 512 bytes, UTF-8, no control characters; values are any valid JSON ≤ max bytes. Snapshot restore is size-capped and schema-validated before entering the map.
7. Frontend React error boundaries wrap the app shell, the JsonTree, and the snapshot panel; API failures surface toast notifications derived from the envelope error, never raw fetch errors.

---

##### TASKS.md

## Task Checklist

Legend: `[ ]` open · `[x]` done. Tasks are sequential; each task ends with a verifiable exit criterion.

### Task 1 — Environment Baseline, Shared Contracts & DB (Engine) Init
- [ ] Scaffold Turborepo + pnpm workspaces: root `package.json`, `pnpm-workspace.yaml`, `turbo.json` with `build`/`dev`/`lint`/`test` pipelines (backend wired via cargo script tasks).
- [ ] Create `packages/shared` with DTOs: `ApiResponseEnvelope<T>`, `ApiError`, `ResponseMeta`, `ErrorCode`, `EntryDto`, `KeyListDto`, `SetRequest`, `CasRequest`, `StatsDto`, `SnapshotDto`, zod schemas + golden fixtures.
- [ ] Initialize Rust crate `backend/`: latest stable toolchain, `axum` + `tokio` + `serde` + `tower-http` + `tracing` dependencies, `main.rs` booting Tokio, tracing-subscriber JSON logs, Axum listener on **0.0.0.0:8111**, `GET /api/health` returning envelope with `{status:"ok", uptime_ms}`.
- [ ] Implement `state.rs`: `AppState` with `Arc<RwLock<CacheMap>>`, atomic metrics, `EngineConfig` from env (capacity, default TTL, max value bytes).
- [ ] Implement engine skeleton `engine/`: `Entry { key, value: serde_json::Value, expires_at: Option<i64>, created_at: i64, hit_count: u64 }`, `CacheMap { HashMap + LRU OrderedList + expiry BTreeMap index, bytes_used }`, insert/get/remove/peek primitives.
- [ ] Spawn TTL sweeper task with Notify wakeup and max-1000ms sleep; unit test: entry set with 50 ms TTL disappears after sweep and metrics increment.
- [ ] Wire middleware stack: request-id, trace, catch-panic, body limit, CORS (allow `http://localhost:5111`), rate limiter, optional admin-token layer; all errors funnel through `AppError → ApiResponseEnvelope`.
- [ ] Frontend baseline: Vite React SPA on **5111**, `lib/api.ts` typed client with envelope unwrapping, dark terminal base styles, smoke route rendering.
- [ ] **Exit criterion**: `pnpm turbo build test` green; `curl http://localhost:8111/api/health` and `curl http://localhost:5111` both succeed; envelope shape matches shared fixtures.

### Task 2 — Design System Primitives & Atomic UI
- [ ] Tailwind v4 `@theme` tokens: terminal dark palette, phosphor green/cyan accents, monospace stack, glow/scanline utilities (per specs/02).
- [ ] Atomic components with typed props + stories/tests: `Button`, `TerminalInput`, `KeyList`, `JsonTree`, `StatChip`, `Toast`, `Badge`, `Panel`, `Spinner`, `EmptyState`.
- [ ] JsonTree: recursive renderer for arbitrary JSON with expand/collapse, type-colored leaves, copy-path, keyboard navigation (arrows/enter/space), virtualization beyond 500 visible nodes.
- [ ] Touch/interaction audit: all interactive elements ≥ 44×44 px hit area; visible focus rings; reduced-motion support.
- [ ] **Exit criterion**: component test suite green; manual visual pass at 360/390/430/768/1024+ px widths; JsonTree renders a 3-level nested fixture with correct colors and collapse state.

### Task 3 — Feature Module 1 End-to-End: Cache Operations Console (Primary)
- [ ] Backend handlers: `GET/SET/DELETE/EXISTS/TTL/KEYS` + `POST /api/cache/cas` + `POST /api/cache/flush` per specs/03 contracts (envelope responses, status codes, error codes).
- [ ] LRU eviction: on insert past capacity, evict LRU (or expired-first) with metrics; unit + property tests for recency order.
- [ ] CAS: atomic compare-and-set under write guard; 409 on mismatch with current value in `error.details`.
- [ ] Frontend cache-ops feature: `TerminalInput` command bar (supports `SET k v [ttl]`, `GET k`, `DEL k`, `EXISTS k`, `TTL k`, `KEYS [pattern]`, `CAS k expected new`, `FLUSH`), command history (↑/↓), streaming-less request/response log pane.
- [ ] `KeyList` wired to KEYS with glob filtering, live TTL countdown badges, selection opens entry in JsonTree.
- [ ] **Exit criterion**: full round trip — SET via UI terminal → visible in KeyList → GET returns value with hit_count+1 → TTL countdown reaches 0 and entry vanishes → DELETE returns tombstone envelope; e2e test asserting the same via API.

### Task 4 — Feature Module 2 End-to-End: Stats Inspector, JSON Explorer & Snapshots (Secondary)
- [ ] Backend `GET /api/stats`: key count, bytes_used, capacity utilization, hits/misses/sets/deletes, hit ratio, evictions split ttl/lru, uptime; per specs/04 contract.
- [ ] Frontend stats inspector: StatChip grid with hit-ratio sparkline (rolling window), refresh interval selector (1s/5s/off), manual refresh.
- [ ] JSON tree explorer view for a selected key: full JsonTree with metadata header (created_at, expires_at, hit_count, size bytes) and value diff highlight between refreshes.
- [ ] Snapshot workflow: optional Turso client (`snapshot/`), `POST /api/snapshot/save`, `POST /api/snapshot/load`, `GET /api/snapshot/list`; UI panel showing last-snapshot time, save/load buttons, auto-interval toggle; graceful degraded mode when Turso is unconfigured (panel shows "persistence disabled", endpoints return 503 `{code:"persistence_disabled"}`).
- [ ] **Exit criterion**: stats reflect a scripted traffic run exactly (verified against counter assertions); snapshot round trip against a local LibSQL file URL restores an equal map (deep-compare test).

### Task 5 — Routing Shell, State Management & Responsive Verification
- [ ] Router: `/` (console + keylist), `/explore` (full-page JsonTree explorer), `/stats`, `/snapshots`, 404 route; layout with persistent header showing connection status chip.
- [ ] State: React Query (latest) for server state (cache ops, stats polling, snapshots), URL state for selected key; no global client store needed beyond query cache.
- [ ] Error boundaries per route; toast system consuming envelope errors; offline/backend-down banner with retry.
- [ ] Responsive verification matrix: 360 / 390 / 430 / 768 / 1024 / 1440 px — single-column mobile terminal, split-pane at ≥ 768 px; safe-area insets on notch devices; no horizontal overflow anywhere.
- [ ] **Exit criterion**: axe accessibility pass (no critical violations), keyboard-only walkthrough completes all flows, screenshot matrix reviewed.

### Task 6 — Production Docker Orchestration & Build Verification
- [ ] `docker/Dockerfile.backend`: multi-stage rust build (`cargo build --release`), final stage `scratch`/distroless with non-root USER, `EXPOSE 8111`, HEALTHCHECK on `/api/health`.
- [ ] `docker/Dockerfile.frontend`: node build stage → nginx static on 5111 with `/api` proxy; compose.yaml wiring both services with healthcheck-ordered startup.
- [ ] Env/config documentation: `ADMIN_TOKEN`, `CORS_ALLOWED_ORIGIN`, `CACHE_CAPACITY`, `DEFAULT_TTL_SECS`, `MAX_VALUE_BYTES`, `TURSO_DATABASE_URL`, `TURSO_AUTH_TOKEN`, `SNAPSHOT_AUTO_INTERVAL_SECS`.
- [ ] Production verification: `docker compose up --build` → health green, full Task-3/4 e2e suite passes against containers, restart of backend confirms memory-loss semantics (empty map) and snapshot load restores data when configured.
- [ ] **Exit criterion**: image sizes recorded (backend target < 30 MB), no root processes, compose healthchecks pass, `pnpm turbo lint test build` fully green in CI.

---

##### specs/01-core.md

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

##### specs/02-ui-primitives.md

## 1. Design Tokens — High-Tech Terminal Aesthetic

Monospace everywhere, phosphor accents on near-black, CRT scanlines and subtle glow. Mobile-first.

```css
/* frontend/src/styles/theme.css — Tailwind v4 @theme mapping */
@import "tailwindcss";

@theme {
  /* Surfaces — deep terminal darks */
  --color-bg: #05070a;            /* app background */
  --color-surface: #0a0f14;       /* panels */
  --color-surface-raised: #10161d;/* modals, focused panels */
  --color-border: #1b2733;
  --color-border-bright: #2a3b4d;

  /* Phosphor accents */
  --color-phosphor: #00ff9c;      /* primary green — values, success, live indicators */
  --color-phosphor-dim: #0d8a58;
  --color-cyan: #38e1ff;          /* secondary — keys, links, focus */
  --color-cyan-dim: #1a7a94;
  --color-amber: #ffc857;         /* warnings, TTL nearing expiry */
  --color-red: #ff4f5e;           /* errors, deletes, CAS conflicts */
  --color-violet: #b18cff;        /* JSON null/bool leaf type */

  /* Text */
  --color-text: #c8e6dd;
  --color-text-muted: #5f7a72;

  /* Typography — monospace everywhere */
  --font-mono: "JetBrains Mono", "IBM Plex Mono", ui-monospace, SFMono-Regular, Menlo, monospace;
  --font-sans: var(--font-mono);  /* intentionally aliased: the entire UI is monospace */

  --text-micro: 0.6875rem;  /* 11px — meta/labels */
  --text-terminal: 0.8125rem; /* 13px — default terminal text */
  --text-body: 0.9375rem;   /* 15px — JsonTree leaves */

  /* Glow / scanline support */
  --glow-phosphor: 0 0 8px rgb(0 255 156 / 0.45);
  --glow-cyan: 0 0 8px rgb(56 225 255 / 0.45);
  --glow-red: 0 0 8px rgb(255 79 94 / 0.5);
  --scanline-opacity: 0.06;
  --radius-terminal: 2px;         /* sharp, CRT-ish corners */

  --animate-blink: blink 1.06s step-end infinite;
  --animate-sweep: sweep 6s linear infinite;
}

@keyframes blink { 50% { opacity: 0; } }
@keyframes sweep { from { transform: translateY(-100%); } to { transform: translateY(100vh); } }
```

Effect utilities (defined once, reused via `@utility` or component classes):

- `.scanlines`: fixed overlay, `repeating-linear-gradient(0deg, transparent 0 2px, rgb(255 255 255 / var(--scanline-opacity)) 2px 3px)`, `pointer-events: none`, behind content, hidden under `prefers-reduced-motion`.
- `.glow-green` / `.glow-cyan` / `.glow-red`: `box-shadow: var(--glow-*)` plus a 1px text-shadow of the same color at 40% alpha for text elements.
- `.crt-flicker`: 120 ms opacity micro-flicker on boot splash only; disabled for reduced motion.
- Focus ring: 2px solid `--color-cyan` + `--glow-cyan`, never removed.

## 2. Responsive Behavior (mobile-first breakpoints)

| Width | Layout rules |
|---|---|
| **360 px** | Single column. TerminalInput full-width sticky bottom (mobile command bar); KeyList and JsonTree stack vertically with tab switcher (Keys / Value / Stats). Base font 13 px. |
| **390 px** | Same as 360; StatChip grid moves 2-up. Safe-area insets respected (`env(safe-area-inset-*)`). |
| **430 px** | StatChip grid 3-up where labels fit; tab switcher gains inline TTL countdown badges. |
| **768 px** | Split-pane: KeyList (left, 280 px) + JsonTree detail (right); TerminalInput docks top. Touch targets still ≥ 44 px (tablet touch). |
| **1024 px+** | Three-zone: KeyList (280 px) + explorer (flex) + Stats inspector rail (320 px, collapsible); max content width 1600 px centered. |

Cross-cutting: no horizontal overflow at any width; `overflow-x-auto` allowed only inside code/value panes; hit areas ≥ **44×44 px** (padding extends visual size if needed); `aria-*` on all icon-only buttons; live regions announce cache-op results for screen readers.

## 3. Atomic Component Signatures

All components are typed React function components in `frontend/src/components/ui/`; props are the contract.

```tsx
// Button — variants map to terminal glow language
type ButtonProps = {
  variant?: 'primary' | 'ghost' | 'danger' | 'cyan';   // primary=phosphor, danger=red glow
  size?: 'sm' | 'md';                                   // md guarantees 44px min height
  loading?: boolean;
  disabled?: boolean;
  type?: 'button' | 'submit';
  onClick?: (e: React.MouseEvent<HTMLButtonElement>) => void;
  children: React.ReactNode;
  'aria-label'?: string;
} & Omit<React.ButtonHTMLAttributes<HTMLButtonElement>, 'type' | 'onClick'>;

// TerminalInput — command bar with prompt char, history, autocomplete hints
type TerminalInputProps = {
  value: string;
  onChange: (v: string) => void;
  onSubmit: (command: string) => void;             // enter key; trims, never empty-submits
  history: string[];                                // ↑/↓ cycles; component keeps its cursor index internally
  prompt?: string;                                  // default 'kv>'
  placeholder?: string;                             // default "SET key <json> [ttl] | GET key | …"
  busy?: boolean;                                   // shows blinking block cursor as spinner
  errorShake?: boolean;                             // red flash on rejected command
  autoFocus?: boolean;
};

// KeyList — live key index with TTL countdowns and glob filter input
type KeyListProps = {
  keys: KeyInfoDto[];
  selectedKey: string | null;
  onSelect: (key: string) => void;
  onDelete?: (key: string) => void;                 // renders inline 44px delete affordance when provided
  nowMs: number;                                    // drives TTL countdown rendering (from a shared clock)
  filter: string;                                   // glob string applied client-side to backend result
  onFilterChange: (f: string) => void;
  loading?: boolean;
  emptyState?: React.ReactNode;                     // default EmptyState with hint text
};

// JsonTree — recursive JSON explorer (core of the explorer feature)
type JsonTreeProps = {
  data: JsonValue;
  rootKey?: string;                                 // label for root node; omit hides root row
  defaultExpandDepth?: number;                      // default 2
  highlightPath?: string | null;                    // dotted path (e.g. "user.tags.0") ring-highlighted
  onCopyPath?: (path: string) => void;              // renders copy affordance per node when provided
  prevData?: JsonValue | null;                      // when present, changed leaves get amber flash diff
  maxRenderNodes?: number;                          // default 500; beyond → virtualized window
  className?: string;
};

// StatChip — single metric tile with optional trend
type StatChipProps = {
  label: string;                                    // e.g. 'HIT RATIO'
  value: string | number;                           // pre-formatted
  unit?: string;                                    // e.g. '%', 'MB', 'keys'
  trend?: number | null;                            // delta vs previous sample; colors sign
  accent?: 'phosphor' | 'cyan' | 'amber' | 'red';   // glow + border color
  sparkline?: number[];                             // rolling window, inline SVG, phosphor stroke
  loading?: boolean;                                // shimmer placeholder
  onClick?: () => void;                             // makes chip a 44px+ actionable tile
};

// Panel — bordered surface with terminal title bar
type PanelProps = {
  title: string;
  right?: React.ReactNode;                          // header actions
  scrollable?: boolean;                             // body gets overflow-y-auto
  tone?: 'default' | 'focused';                     // focused adds border-bright + cyan glow
  children: React.ReactNode;
};

// Toast — envelope-error/success surface
type ToastProps = { id: string; tone: 'ok' | 'error' | 'warn'; message: string; detail?: string; onDismiss: (id: string) => void };

// Badge / Spinner / EmptyState — minimal supporting atoms
type BadgeProps = { tone: 'green' | 'cyan' | 'amber' | 'red' | 'muted'; children: React.ReactNode };
type SpinnerProps = { label?: string };                          // blinking block cursor ▍ + label
type EmptyStateProps = { icon?: string; title: string; hint?: string; action?: React.ReactNode };
```

Interaction rules: JsonTree rows are 32 px tall on desktop, 44 px on < 768 px; every expand/collapse toggle is a button with `aria-expanded`; copy-path uses the Clipboard API with a toast confirmation; TTL countdowns tick via one shared `requestAnimationFrame`-throttled clock, not per-row timers.

---

##### specs/03-cache-operations.md

## 1. Operation Semantics

All routes are prefixed `/api/cache`. Time source: single monotonic wall-clock ms captured per request. "Live" means the entry exists and `expires_at` is null or in the future.

### GET — read a value
- `GET /api/cache/{key}`
- Success **200** envelope `data: GetResult (EntryDto)` — increments `hit_count`, refreshes LRU recency, metrics `hits += 1`.
- Key absent or expired: **404** `{code:"not_found"}`; expired entries are lazily tombstoned (removed + counted `evictions_ttl`) and `misses += 1`.
- Errors: 400 bad key, 429.

### SET — write a value
- `POST /api/cache` body `SetRequest { key, value, ttl_secs?, only_if_absent? }`
- Success: **201** `data: SetResult{ key, created: true, expires_at, evicted }` for a new key; **200** with `created: false` when overwriting. `evicted` = number of LRU victims reclaimed by this insert.
- `only_if_absent: true` on an existing live key → **409** `{code:"conflict", details: current_value}`; on an expired/dead key → proceeds as create.
- `ttl_secs` semantics: `0` or omitted-with-no-default → no expiry; omitted-with-default → `DEFAULT_TTL_SECS`; present-and-positive → now + ttl. Server computes `expires_at` (client never sends absolute expiry). Entries overwriting an existing key replace `created_at`, reset `hit_count` to 0, and get fresh recency.
- Validation: key 1–512 bytes UTF-8, no control chars; value ≤ `MAX_VALUE_BYTES` compact-serialized; `ttl_secs ≤ 2_147_483_647`. Violations → 400; oversize → 413; unadmittable → 507.

### DELETE — remove a key
- `DELETE /api/cache/{key}` → **200** `data: DeleteResult{ key, deleted: true }`; absent/expired → **200** `deleted: false` (idempotent; never 404). Frees bytes, removes from LRU + expiry index, `deletes += 1`.

### EXISTS — presence probe
- `GET /api/cache/{key}/exists` → **200** `data: ExistsResult{ key, exists, expires_at }`. Never 404. A live probe refreshes LRU recency but does **not** increment `hit_count` (that is reserved for value reads).

### TTL — remaining lifetime
- `GET /api/cache/{key}/ttl` → **200** `data: TtlResult{ key, ttl_ms }` where `ttl_ms` = remaining milliseconds (≥ 0, rounded up to the next whole ms) or `null` for no expiry. Expired/absent key → **404**. Does not refresh recency or hit_count.

### KEYS — enumerate
- `GET /api/cache/keys?pattern={glob}&limit={n}&cursor={c}`
- `pattern`: glob — `*` any run, `?` single char, `[abc]` class; everything else literal; default `*`. Invalid glob → 400.
- Returns **200** `data: KeyListDto` ordered lexicographically; `limit` default 200, max 1000; `cursor` = last key of previous page for stable pagination. Live keys only — expired entries are pruned from results (and tombstoned) during enumeration.

### CAS — compare-and-set
- `POST /api/cache/cas` body `CasRequest { key, expected, new_value, ttl_secs? }`
- Under one write-lock window: if key absent/expired → **404**; if `current_value` deep-equals `expected` → replace atomically (**200**, `data: SetResult`, hit_count preserved, recency refreshed) → **409** `{code:"conflict", message:"value mismatch", details: current_value}` otherwise. No retry loop exists server-side; clients re-read and retry. `expected` supports JSON null.

### FLUSH — clear all
- `POST /api/cache/flush` (admin-token protected when configured) → **200** `data: FlushResult{ flushed, freed_bytes }`.

## 2. TTL Algorithm

1. **On SET**: `expires_at = now_ms + ttl_secs * 1000` (checked multiply to avoid overflow; reject overflow with 400). Insert `(expires_at, key)` into the expiry `BTreeMap` index.
2. **On GET/EXISTS/TTL/KEYS** (lazy path): if `now_ms >= expires_at`, treat as absent; remove immediately if the operation already holds a write guard, otherwise mark for the sweeper (reads hold read guards — they return 404/miss and leave removal to the sweeper).
3. **Background sweeper** (active path): sleeps `min(head(expiry_index) - now, 1000 ms)`; on wake, pops all index heads with `expires_at <= now`, removes each entry (map, LRU list, index), `evictions_ttl += 1`, `bytes_used -= size`. Re-arms. `Notify` wakes it early after any SET that creates a new earliest deadline.
4. **Guarantees**: an expired entry is never returned as live; visibility of expiry is bounded by max(sleep floor 1 s, sweeper processing time) for *removal*, but *correctness* (reads) is immediate since the read path checks the timestamp.

## 3. LRU Eviction Algorithm

1. Recency list is a doubly-linked order: head = MRU, tail = LRU. Touch on: successful GET (value path), EXISTS success, SET (create or overwrite), CAS success.
2. On insert needing room: loop { if within capacity (entries + bytes) break; victim = first expired entry in expiry index if any, else LRU tail; remove victim; `evictions_{ttl|lru} += 1`; collect count }. The insert then proceeds; the total removed is returned as `evicted`.
3. If the new entry alone exceeds `CACHE_MAX_BYTES` (or capacity is 0) → **507** `capacity_exceeded`, nothing evicted.
4. Complexity: O(1) per victim amortized; expiry-index scan for expired-first is O(k log n) for k expired entries reclaimed.

## 4. REST Endpoint Contracts

Base: `http://localhost:8111`. All responses are `ApiResponseEnvelope<T>`. Auth header where noted: `Authorization: Bearer $ADMIN_TOKEN`.

| Method | Path | Request | Success data (T) | Status | Notable errors |
|---|---|---|---|---|---|
| GET | `/api/health` | — | `HealthResult` | 200 | — |
| GET | `/api/cache/{key}` | — | `EntryDto` (GetResult) | 200 | 400, 404, 429 |
| POST | `/api/cache` | `SetRequest` | `SetResult` | 200/201 | 400, 401, 409*, 413, 429, 507 |
| DELETE | `/api/cache/{key}` | — | `DeleteResult` | 200 | 401, 429 |
| GET | `/api/cache/{key}/exists` | — | `ExistsResult` | 200 | 400, 429 |
| GET | `/api/cache/{key}/ttl` | — | `TtlResult` | 200 | 400, 404, 429 |
| GET | `/api/cache/keys` | `?pattern&limit&cursor` | `KeyListDto` | 200 | 400, 429 |
| POST | `/api/cache/cas` | `CasRequest` | `SetResult` | 200 | 400, 401, 404, 409**, 413, 507 |
| POST | `/api/cache/flush` | — | `FlushResult` | 200 | 401, 429 |
| GET | `/api/stats` | — | `StatsDto` | 200 | 429 |
| POST | `/api/snapshot/save` | `{snapshot_name?, source?}` | `SnapshotSaveResult` | 200 | 401, 429, 502, 503 |
| POST | `/api/snapshot/load` | `{snapshot_name?}` | `SnapshotLoadResult` | 200 | 401, 404, 502, 503 |
| GET | `/api/snapshot/list` | — | `SnapshotSummary[]` | 200 | 502, 503 |

\* 409 only with `only_if_absent` on live key. ** 409 on CAS mismatch with current value in `details`.

Envelope examples:

```json
{ "success": true,  "data": { "key": "user:42", "value": {"id":42}, "expires_at": 1735689600000, "created_at": 1735689540000, "hit_count": 3, "size_bytes": 11 }, "error": null, "meta": { "request_id": "…", "timestamp": "2026-01-01T00:00:00Z", "duration_ms": 0.42 } }
{ "success": false, "data": null, "error": { "code": "conflict", "message": "value mismatch for key user:42", "details": {"id":41} }, "meta": { "request_id": "…", "timestamp": "2026-01-01T00:00:01Z", "duration_ms": 0.31 } }
```

## 5. Edge Cases

- **Expired reads**: always 404/miss, never stale data; expired hits do not count toward `hits`; they may lazily trigger tombstone count only under a write path.
- **Oversized values**: request body limit (413) fires before handler; a value over `MAX_VALUE_BYTES` but under the body limit → 400 with explicit size report; aggregate over `CACHE_MAX_BYTES` after eviction → 507.
- **Key collision semantics**: SET overwrites unconditionally (created:false) unless `only_if_absent`; CAS is the guarded variant; keys are case-sensitive byte strings; `""` and keys with `/` (path-encoding) must be percent-encoded in URL routes; a key equal to a reserved literal (`keys`, `flush` via single-segment path) is still valid because POST /api/cache carries keys in the body — document this in UI hints.
- **Concurrent writes**: the single write guard serializes mutations; last-committer-wins for plain SET; CAS either sees `expected` exactly or conflicts — no torn updates, no lost `hit_count` increments (counters mutate under the same guard or atomically).
- **Concurrent GET during eviction**: readers on read guard see a consistent pre- or post-eviction snapshot; never a partial entry (entries are immutable once inserted — replacement creates a new Entry value).
- **TTL=0 vs absent**: explicit `ttl_secs: 0` means immortal; absence means default-or-immortal per config — UI labels both distinctly.
- **Clock**: expiry uses wall clock; NTP steps can shorten/lengthen TTLs — accepted single-node tradeoff, documented in stats meta.
- **KEYS on huge maps**: pagination mandatory beyond `limit`; enumeration prunes expired lazily but never blocks the sweeper (read guard).

---

##### specs/04-stats-inspector-and-persistence.md

## 1. Stats Endpoint — `GET /api/stats`

Returns `StatsDto` (see specs/01 §1.3/1.6) computed from atomic counters + a short read-guard snapshot of map size/bytes:

- **Hit ratio** = `hits / (hits + misses)`, `0.0` when no reads yet, rounded to 4 decimal places. `hits` counts value reads of live keys; `misses` counts 404/expired reads. EXISTS does not affect ratio.
- **Memory estimate** = `bytes_used`: sum of compact-JSON value sizes (excludes map overhead — documented as an estimate; UI shows "~" prefix). A supplementary `heap_estimate_mb` (approximate, from entry-count × constant) may be included in `meta.details` for the inspector's gauge.
- **Key count**: live entries only (expired-not-yet-swept are excluded by a timestamp-filtered count over the expiry index).
- **Evictions**: split `evictions_ttl` vs `evictions_lru`; inspector renders both plus a combined rate (per minute, rolling 60 s window computed client-side from poll deltas).
- Cost: O(log n) index probe for the live count, O(1) counters — safe to poll at 1 s.

Frontend **Stats Inspector** (route `/stats`, rail on 1024+): StatChip grid — KEY COUNT, MEMORY (MB), HIT RATIO (% with sparkline), SETS, DELETES, EVICTIONS (TTL/LRU split badge), UPTIME. Poll selector: off / 1 s / 5 s (default 5 s, React Query `refetchInterval`); manual refresh button; delta coloring via `trend`.

## 2. JSON Tree Explorer — Data Contract

Explorer (route `/explore`) inspects one selected key. Data sources:

1. `GET /api/cache/keys?pattern&limit` → KeyListDto for the left key index (client-side glob re-filter as you type; server filter used for large sets).
2. `GET /api/cache/{key}` → full EntryDto. The explorer renders:
   - **Metadata header**: key, `created_at` (relative + absolute tooltip), `expires_at` countdown or "immortal", `hit_count`, `size_bytes`.
   - **JsonTree body**: `data = entry.value`, `prevData` = previous poll's value when polling enabled → changed leaves flash amber; structural removals flash red.
   - Node contract (dotted paths, arrays indexed numerically: `user.tags.0`): copy-path button per node; leaf color coding — string `phosphor`, number `cyan`, bool/null `violet`, key labels `text-muted`; object/array row shows child count when collapsed.
3. Empty/deleted mid-view: envelope 404 → explorer shows EmptyState "key no longer exists" with a link back to KeyList; no stale tree remains rendered.
4. Virtualization: beyond `maxRenderNodes` (500) the tree window-renders; keyboard nav (↑/↓ move, → expand, ← collapse, Enter copy path) is preserved under virtualization.

## 3. Snapshot Workflow (Optional Turso Persistence)

Activation: persistence is enabled iff `TURSO_DATABASE_URL` is set (auth token via `TURSO_AUTH_TOKEN`). When disabled, all snapshot endpoints return 503 `persistence_disabled`, and the UI panel reads "PERSISTENCE: DISABLED" (muted badge, no crash).

**Manual save**: `POST /api/snapshot/save` body `{snapshot_name?: string, source?: 'manual'|'auto'|'shutdown'}`. Algorithm: read-guard clone of live entries → build rows → batch insert into `kv_persist` + one row in `snapshots` → return SnapshotSaveResult. Name default: `snap-<unix_ms>`; duplicate name → 409 `conflict` (names are immutable; re-saving requires a new name or explicit delete of the old — delete endpoint optional stretch).

**Manual load**: `POST /api/snapshot/load` body `{snapshot_name?: string}` (default: newest by `created_at`). Unknown name → 404. Algorithm: fetch rows → validate schema/size caps → acquire single write lock → replace map wholesale, dropping expired rows → reset metrics hit/miss/eviction? No: counters persist (they describe engine lifetime); only `bytes_used`/counts recompute. Return SnapshotLoadResult.

**Auto snapshot**: when `SNAPSHOT_AUTO_INTERVAL_SECS` is set, a Tokio interval task performs saves with `source:'auto'`, skipping a cycle if the previous one is still in flight or if nothing changed (dirty flag flipped by SET/DELETE/CAS/FLUSH). On graceful shutdown, a final `source:'shutdown'` save is attempted (best-effort, errors logged not fatal).

**UI panel** (`/snapshots`): last snapshot card (name, entries, bytes, relative time, source badge), Save-now and Load-latest buttons with confirm modal before load (destructive: replaces map), snapshot list table, auto-interval toggle writing only to the local UI state (server config is env-driven; toggle documents this), and error toasts for 502/503.

**Failure handling**: Turso unreachable → 502 `persistence_error` with request_id; partial batch writes are rolled back logically by naming — a snapshot row in `snapshots` is only committed after all `kv_persist` rows succeed; orphan rows from a failed run are cleaned by retry with the same generated name.

## 4. Filtering & Telemetry

- **Filtering**: KeyList filter accepts globs (same grammar as KEYS) applied server-side via `?pattern`; the explorer's metadata header has a free-text path filter that highlights matching tree nodes; stats rail filter selects which chips display.
- **Telemetry**: `tracing` spans per request (`request_id`, method, path, status, duration_ms) in JSON to stdout; engine events (set/evict/expire/snapshot) at `debug`/`info`; frontend sends no telemetry to third parties. Health endpoint exposes `persistence_enabled` for orchestration dashboards.
- **Error handling**: all snapshot/stats paths flow through `AppError → ApiResponseEnvelope`; the UI never renders raw errors — toast + inline panel copy derived from `code`, with `request_id` shown for support correlation; React Query retries 5xx twice with backoff, never retries 4xx.


## Audit hardening (verified)
- Runtime ports are immutable: frontend `5111`, backend `8111`, database `in-memory`; CORS allows `http://localhost:5111` only.
- Tailwind CSS v4 is mandatory: use `@import "tailwindcss";` and an inline `@theme` block; no `tailwind.config.js` or legacy directives.
- Mobile-first acceptance is explicit at 360px, 390px, and 430px card layouts; every interactive control has a minimum 44x44px touch envelope.
- API contracts include versioned DTOs, validation/error envelopes, pagination, and matching persistence DDL/ORM migrations with no placeholders.
