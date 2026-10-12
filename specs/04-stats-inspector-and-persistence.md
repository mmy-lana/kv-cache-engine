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
