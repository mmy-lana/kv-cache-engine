# Architecture — kv-cache-engine

Frontend: react on port 5111. Backend: rust on port 8111. Database: in-memory. CORS allowlist: http://localhost:5111.

## Required topology
- `apps/web/` frontend with Tailwind v4 (`@import "tailwindcss"` and `@theme`).
- `apps/api/` native rust backend; its manifest and entrypoint are native to the runtime.
- `packages/shared/` versioned DTOs shared with the frontend.
- `docker/` deployment assets.

## Responsive contract
Cards must be verified at 360px, 390px, and 430px; controls reserve 44x44px minimum touch envelopes.

## Persistence and API
DDL/ORM migrations, DTOs, validation, pagination, and error envelopes are mandatory and must remain synchronized.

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
