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
