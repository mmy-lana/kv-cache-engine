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
