# kv-cache-engine

Single-node in-memory key-value cache: TTL expiry, LRU eviction, CAS semantics,
live stats inspector, JSON tree explorer UI, and optional Turso/LibSQL snapshot
persistence. Rust (Axum) backend + React/TypeScript frontend in a pnpm/Turborepo
workspace. **No external database** — the engine is in-process; Turso is a
remote, optional snapshot store.

| Concern | Assignment |
|---|---|
| Frontend (dev server & prod static) | **5111** |
| Backend Axum API | **8111** |
| Database | **None** (in-process; Turso optional for snapshots only) |

## Layout

- `apps/api` — Rust crate (`cargo build --release`); DTO conformance is enforced
  by `tests/dto_conformance.rs` against `packages/shared/fixtures/golden.json`.
- `apps/web` — Vite + React SPA, Tailwind v4 `@theme` tokens, terminal aesthetic.
- `packages/shared` — authoritative DTO contracts (TypeScript + zod + fixtures).

## Environment variables

| Variable | Default | Meaning |
|---|---|---|
| `PORT` | `8111` | Backend listen port |
| `ADMIN_TOKEN` | unset | When set, mutating endpoints require `Authorization: Bearer <token>` or `x-admin-token` (constant-time compare). **When unset, mutating endpoints are rejected with `401`** — see the auth note below |
| `ALLOW_UNKEYED_ADMIN` | unset | **Local development only.** `true` allows mutating endpoints without a token when `ADMIN_TOKEN` is unset |
| `CORS_ALLOWED_ORIGIN` | `http://localhost:5111` | Allowed browser origin |
| `CACHE_CAPACITY` | `100000` | Max live entries (LRU eviction beyond) |
| `CACHE_MAX_BYTES` | `268435456` (256 MiB) | Aggregate value-byte budget |
| `MAX_VALUE_BYTES` | `1048576` (1 MiB) | Per-value cap (hard ceiling 8 MiB) |
| `DEFAULT_TTL_SECS` | `0` (immortal) | TTL applied when SET omits `ttl_secs` |
| `SEED_FILE` | unset | JSON array of `{key, value, ttl_secs?}` loaded at boot (fail-fast) |
| `TURSO_DATABASE_URL` | unset | Enables snapshot persistence (`file:` → local LibSQL/SQLite, `libsql://`/`https://` → Turso HTTP) |
| `TURSO_AUTH_TOKEN` | unset | Bearer token for the Turso HTTP API |
| `SNAPSHOT_AUTO_INTERVAL_SECS` | unset | Auto-snapshot interval; saves only when the cache changed since last save |

## Authentication (fail-closed)

Reads (`GET`) are always allowed. **Every mutating route** (`POST`, `PUT`, `PATCH`, `DELETE`) is
gated — `middleware_ext.rs::admin_auth_mw`:

| `ADMIN_TOKEN` | `ALLOW_UNKEYED_ADMIN` | Mutating request |
|---|---|---|
| set | *(any)* | requires `Authorization: Bearer <token>` or `x-admin-token`; otherwise **401** |
| unset | unset | **401 `{"code":"unauthorized"}`** — the gate is fail-closed |
| unset | `true` | allowed (local development only) |

So a fresh instance with no environment configured will answer `GET /api/health` and
`GET /api/stats`, but **`POST /api/cache` returns 401** until you export `ADMIN_TOKEN`:

```bash
ADMIN_TOKEN=dev-token pnpm --filter @kv-cache-engine/backend dev
curl -X POST http://127.0.0.1:8111/api/cache \
  -H 'content-type: application/json' -H 'Authorization: Bearer dev-token' \
  -d '{"key":"k1","value":"v1","ttl_secs":60}'
```

Routes live under `/api`: `/api/health`, `/api/stats`, `/api/snapshot/{save,load,list}`, and
`/api/cache/{,keys,cas,flush,{key},{key}/exists,{key}/ttl}`.

## Local development

```bash
pnpm install --store-dir .pnpm-store
pnpm --filter @kv-cache-engine/backend build   # cargo via Docker if no host toolchain
pnpm --filter @kv-cache-engine/backend test
pnpm --filter @kv-cache-engine/web dev         # 5111, proxies /api → 8111
```

## Production

```bash
docker compose -f docker/compose.yaml up -d --build
```

- `backend`: multi-stage musl static build → alpine, non-root `kv` user,
  HEALTHCHECK on `GET /api/health` (target image < 30 MB).
- `frontend`: node build stage → nginx on **5111**, SPA fallback, `/api/*`
  proxied to `backend:8111`; starts after backend is healthy.

## License

MIT — see [LICENSE](LICENSE).
