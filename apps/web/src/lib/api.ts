/**
 * Typed fetch client wrapping ApiResponseEnvelope<T>.
 * Every call returns the unwrapped `data` on success and throws an
 * `ApiClientError` (carrying the envelope error) on failure — the UI never
 * sees raw fetch errors, only envelope-derived ones.
 */
import {
  envelopeSchema,
  z,
  type ApiResponseEnvelope,
  type JsonValue,
} from "@kv-cache-engine/shared";

export class ApiClientError extends Error {
  readonly code: string;
  readonly status: number;
  readonly details: unknown;
  readonly requestId: string;

  constructor(
    message: string,
    opts: { code: string; status: number; details?: unknown; requestId: string },
  ) {
    super(message);
    this.name = "ApiClientError";
    this.code = opts.code;
    this.status = opts.status;
    this.details = opts.details;
    this.requestId = opts.requestId;
  }
}

export class NetworkError extends Error {
  constructor(cause: unknown) {
    super("backend unreachable");
    this.name = "NetworkError";
    this.cause = cause;
  }
}

type ErrorCodes = { [code: string]: string };

/** Human-readable fallbacks keyed by envelope error code. */
const FRIENDLY: ErrorCodes = {
  bad_request: "The request was rejected — check the key or value.",
  unauthorized: "Admin token missing or invalid.",
  not_found: "No live entry for that key.",
  conflict: "Value mismatch — re-read and retry.",
  payload_too_large: "Value exceeds the configured size limit.",
  rate_limited: "Too many requests — slow down.",
  persistence_disabled: "Snapshot persistence is not configured.",
  persistence_error: "Snapshot store unreachable.",
  capacity_exceeded: "Value cannot fit the cache even after eviction.",
  internal_error: "Unexpected backend failure.",
};

async function request<T>(
  method: string,
  path: string,
  body?: JsonValue,
): Promise<{ data: T; meta: ApiResponseEnvelope<T>["meta"] }> {
  let res: Response;
  try {
    res = await fetch(path, {
      method,
      headers: body !== undefined ? { "content-type": "application/json" } : undefined,
      body: body !== undefined ? JSON.stringify(body) : undefined,
    });
  } catch (cause) {
    throw new NetworkError(cause);
  }

  let json: unknown;
  try {
    json = await res.json();
  } catch {
    throw new ApiClientError(`Malformed response (HTTP ${res.status})`, {
      code: "internal_error",
      status: res.status,
      requestId: res.headers.get("x-request-id") ?? "unknown",
    });
  }

  const parsed = envelopeSchema(z.unknown()).safeParse(json);
  if (!parsed.success) {
    throw new ApiClientError(`Response does not match the envelope contract (HTTP ${res.status})`, {
      code: "internal_error",
      status: res.status,
      requestId: res.headers.get("x-request-id") ?? "unknown",
    });
  }
  const envelope = parsed.data as unknown as ApiResponseEnvelope<T>;
  if (!envelope.success || envelope.error) {
    const err = envelope.error;
    throw new ApiClientError(
      err ? (FRIENDLY[err.code] ?? err.message) : `Request failed (HTTP ${res.status})`,
      {
        code: err?.code ?? "internal_error",
        status: res.status,
        details: err?.details,
        requestId: envelope.meta.request_id,
      },
    );
  }
  return { data: envelope.data as T, meta: envelope.meta };
}

export const api = {
  health: () => request<{ status: "ok"; uptime_ms: number; version: string; persistence_enabled: boolean }>("GET", "/api/health"),
  stats: () => request<import("@kv-cache-engine/shared").StatsDto>("GET", "/api/stats"),
  set: (req: import("@kv-cache-engine/shared").SetRequest) =>
    request<import("@kv-cache-engine/shared").SetResult>("POST", "/api/cache", req as unknown as JsonValue),
  get: (key: string) => request<import("@kv-cache-engine/shared").EntryDto>("GET", `/api/cache/${encodeURIComponent(key)}`),
  del: (key: string) => request<import("@kv-cache-engine/shared").DeleteResult>("DELETE", `/api/cache/${encodeURIComponent(key)}`),
  exists: (key: string) => request<import("@kv-cache-engine/shared").ExistsResult>("GET", `/api/cache/${encodeURIComponent(key)}/exists`),
  ttl: (key: string) => request<import("@kv-cache-engine/shared").TtlResult>("GET", `/api/cache/${encodeURIComponent(key)}/ttl`),
  keys: (pattern = "*") =>
    request<import("@kv-cache-engine/shared").KeyListDto>(
      "GET",
      `/api/cache/keys?pattern=${encodeURIComponent(pattern)}`,
    ),
  cas: (req: import("@kv-cache-engine/shared").CasRequest) =>
    request<import("@kv-cache-engine/shared").SetResult>("POST", "/api/cache/cas", req as unknown as JsonValue),
  flush: () => request<import("@kv-cache-engine/shared").FlushResult>("POST", "/api/cache/flush"),
  snapshotSave: (snapshotName?: string) =>
    request<import("@kv-cache-engine/shared").SnapshotSaveResult>(
      "POST",
      "/api/snapshot/save",
      (snapshotName ? { snapshot_name: snapshotName } : {}) as unknown as JsonValue,
    ),
  snapshotLoad: (snapshotName?: string) =>
    request<import("@kv-cache-engine/shared").SnapshotLoadResult>(
      "POST",
      "/api/snapshot/load",
      (snapshotName ? { snapshot_name: snapshotName } : {}) as unknown as JsonValue,
    ),
  snapshotList: () => request<import("@kv-cache-engine/shared").SnapshotSummary[]>("GET", "/api/snapshot/list"),
};
