/**
 * @kv-cache-engine/shared — single source of truth for DTO contracts.
 * Mirrored exactly by the Rust `dto.rs` in apps/api; drift is caught by
 * `apps/api/tests/dto_conformance.rs` against `fixtures/golden.json`.
 */

export type JsonValue =
  | null
  | boolean
  | number
  | string
  | JsonValue[]
  | { [k: string]: JsonValue };

export type ErrorCode =
  | 'bad_request'
  | 'unauthorized'
  | 'not_found'
  | 'conflict'
  | 'payload_too_large'
  | 'rate_limited'
  | 'persistence_disabled'
  | 'persistence_error'
  | 'capacity_exceeded'
  | 'internal_error';

export const ERROR_CODES: ErrorCode[] = [
  'bad_request',
  'unauthorized',
  'not_found',
  'conflict',
  'payload_too_large',
  'rate_limited',
  'persistence_disabled',
  'persistence_error',
  'capacity_exceeded',
  'internal_error',
];

export interface ApiError {
  code: ErrorCode;
  message: string;
  details?: unknown;
}

export interface ResponseMeta {
  /** uuid v4, also echoed in the x-request-id response header */
  request_id: string;
  /** ISO-8601 UTC */
  timestamp: string;
  /** handler wall time in ms */
  duration_ms: number;
}

export interface ApiResponseEnvelope<T> {
  success: boolean;
  data: T | null;
  error: ApiError | null;
  meta: ResponseMeta;
}

export interface EntryDto {
  key: string;
  value: JsonValue;
  expires_at?: number | null; // epoch ms
  created_at: number;
  hit_count: number;
  size_bytes: number;
}

export interface SetRequest {
  key: string;
  value: JsonValue;
  ttl_secs?: number;
  only_if_absent?: boolean;
}

export interface CasRequest {
  key: string;
  expected: JsonValue;
  new_value: JsonValue;
  ttl_secs?: number;
}

export type SetResult = { key: string; created: boolean; expires_at: number | null; evicted: number };
export type GetResult = EntryDto;
export type DeleteResult = { key: string; deleted: boolean };
export type ExistsResult = { key: string; exists: boolean; expires_at: number | null };
export type TtlResult = { key: string; ttl_ms: number | null };
export type FlushResult = { flushed: number; freed_bytes: number };

export interface KeyInfoDto {
  key: string;
  expires_at: number | null;
  created_at: number;
  size_bytes: number;
}

export interface KeyListDto {
  keys: KeyInfoDto[];
  total: number;
  returned: number;
}

export interface StatsDto {
  key_count: number;
  bytes_used: number;
  capacity_entries: number;
  capacity_bytes: number;
  hits: number;
  misses: number;
  sets: number;
  deletes: number;
  evictions_ttl: number;
  evictions_lru: number;
  hit_ratio: number;
  uptime_secs: number;
}

export type SnapshotSource = 'manual' | 'auto' | 'shutdown';

export interface SnapshotSummary {
  snapshot_name: string;
  entry_count: number;
  total_bytes: number;
  source: SnapshotSource;
  created_at: number;
}

export interface SnapshotSaveResult {
  snapshot_name: string;
  entries_saved: number;
  bytes_saved: number;
  created_at: number;
}

export interface SnapshotLoadResult {
  snapshot_name: string;
  restored: number;
  skipped_expired: number;
}

export type HealthResult = {
  status: 'ok';
  uptime_ms: number;
  version: string;
  persistence_enabled: boolean;
};

// ---------------------------------------------------------------------------
// zod schemas — runtime validation of every envelope the client unwraps
// ---------------------------------------------------------------------------

import { z } from 'zod';

export { z };

export const jsonValueSchema: z.ZodType<JsonValue> = z.lazy(() =>
  z.union([
    z.null(),
    z.boolean(),
    z.number(),
    z.string(),
    z.array(jsonValueSchema),
    z.record(z.string(), jsonValueSchema),
  ]),
);

export const errorCodeSchema = z.enum([
  'bad_request',
  'unauthorized',
  'not_found',
  'conflict',
  'payload_too_large',
  'rate_limited',
  'persistence_disabled',
  'persistence_error',
  'capacity_exceeded',
  'internal_error',
] as const);

export const apiErrorSchema = z.object({
  code: errorCodeSchema,
  message: z.string(),
  details: z.unknown().optional(),
});

export const responseMetaSchema = z.object({
  request_id: z.string().min(1),
  timestamp: z.string().min(1),
  duration_ms: z.number().nonnegative(),
});

export function envelopeSchema<T extends z.ZodTypeAny>(data: T) {
  return z.object({
    success: z.boolean(),
    data: data.nullable(),
    error: apiErrorSchema.nullable(),
    meta: responseMetaSchema,
  });
}

export const entryDtoSchema = z.object({
  key: z.string(),
  value: jsonValueSchema,
  expires_at: z.number().nullable().optional(),
  created_at: z.number(),
  hit_count: z.number().nonnegative(),
  size_bytes: z.number().nonnegative(),
});

export const setRequestSchema = z.object({
  key: z.string().min(1).max(512),
  value: jsonValueSchema,
  ttl_secs: z.number().int().nonnegative().max(2_147_483_647).optional(),
  only_if_absent: z.boolean().optional(),
});

export const casRequestSchema = z.object({
  key: z.string().min(1).max(512),
  expected: jsonValueSchema,
  new_value: jsonValueSchema,
  ttl_secs: z.number().int().nonnegative().max(2_147_483_647).optional(),
});

export const setResultSchema = z.object({
  key: z.string(),
  created: z.boolean(),
  expires_at: z.number().nullable(),
  evicted: z.number().nonnegative(),
});

export const deleteResultSchema = z.object({ key: z.string(), deleted: z.boolean() });
export const existsResultSchema = z.object({
  key: z.string(),
  exists: z.boolean(),
  expires_at: z.number().nullable(),
});
export const ttlResultSchema = z.object({ key: z.string(), ttl_ms: z.number().nullable() });
export const flushResultSchema = z.object({ flushed: z.number(), freed_bytes: z.number() });

export const keyInfoDtoSchema = z.object({
  key: z.string(),
  expires_at: z.number().nullable(),
  created_at: z.number(),
  size_bytes: z.number().nonnegative(),
});

export const keyListDtoSchema = z.object({
  keys: z.array(keyInfoDtoSchema),
  total: z.number().nonnegative(),
  returned: z.number().nonnegative(),
});

export const statsDtoSchema = z.object({
  key_count: z.number().nonnegative(),
  bytes_used: z.number().nonnegative(),
  capacity_entries: z.number().nonnegative(),
  capacity_bytes: z.number().nonnegative(),
  hits: z.number().nonnegative(),
  misses: z.number().nonnegative(),
  sets: z.number().nonnegative(),
  deletes: z.number().nonnegative(),
  evictions_ttl: z.number().nonnegative(),
  evictions_lru: z.number().nonnegative(),
  hit_ratio: z.number(),
  uptime_secs: z.number().nonnegative(),
});

export const snapshotSummarySchema = z.object({
  snapshot_name: z.string(),
  entry_count: z.number().nonnegative(),
  total_bytes: z.number().nonnegative(),
  source: z.enum(['manual', 'auto', 'shutdown']),
  created_at: z.number(),
});

export const snapshotSaveResultSchema = z.object({
  snapshot_name: z.string(),
  entries_saved: z.number().nonnegative(),
  bytes_saved: z.number().nonnegative(),
  created_at: z.number(),
});

export const snapshotLoadResultSchema = z.object({
  snapshot_name: z.string(),
  restored: z.number().nonnegative(),
  skipped_expired: z.number().nonnegative(),
});

export const healthResultSchema = z.object({
  status: z.literal('ok'),
  uptime_ms: z.number().nonnegative(),
  version: z.string(),
  persistence_enabled: z.boolean(),
});
