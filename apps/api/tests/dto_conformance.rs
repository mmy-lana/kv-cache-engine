//! DTO conformance golden-fixture test (ARCHITECTURE.md §packages/shared).
//!
//! Serializes canonical Rust values and asserts exact JSON equality against
//! `tests/fixtures/golden.json`, which is byte-identical to
//! `packages/shared/fixtures/golden.json` (single source of truth for both
//! sides of the contract). Any drift between `dto.rs` and the TypeScript
//! package fails this test.

use kv_cache_engine::dto::{
    ApiResponseEnvelope, CasRequest, DeleteResult, EntryDto, ExistsResult, FlushResult,
    HealthResult, KeyInfoDto, KeyListDto, SetRequest, SetResult, SnapshotLoadResult,
    SnapshotSaveResult, SnapshotSummary, StatsDto, TtlResult,
};
use serde_json::{json, Value};

fn fixtures() -> Value {
    let raw = include_str!("fixtures/golden.json");
    serde_json::from_str(raw).expect("golden fixtures parse")
}

fn assert_matches(fixture: Value, actual: Value, label: &str) {
    assert_eq!(
        actual,
        fixture,
        "DTO drift in `{label}`:\n  rust:     {actual}\n  fixture:  {fixture}"
    );
}

#[test]
fn entry_dto_matches_fixture() {
    let f = fixtures();
    let entry = EntryDto {
        key: "user:42".into(),
        value: json!({"id": 42, "tags": ["a","b"], "nested": {"ok": true, "ratio": null}}),
        expires_at: Some(1_735_689_600_000),
        created_at: 1_735_689_540_000,
        hit_count: 3,
        size_bytes: 11,
    };
    assert_matches(f["entry_dto"].clone(), serde_json::to_value(entry).unwrap(), "entry_dto");
}

#[test]
fn entry_dto_omits_absent_expiry() {
    let f = fixtures();
    let entry = EntryDto {
        key: "immortal".into(),
        value: json!("hello"),
        expires_at: None,
        created_at: 1_735_689_540_000,
        hit_count: 0,
        size_bytes: 7,
    };
    assert_matches(
        f["entry_dto_no_expiry"].clone(),
        serde_json::to_value(entry).unwrap(),
        "entry_dto_no_expiry",
    );
}

#[test]
fn key_list_dto_matches_fixture() {
    let f = fixtures();
    let list = KeyListDto {
        keys: vec![
            KeyInfoDto { key: "alpha".into(), expires_at: None, created_at: 1000, size_bytes: 2 },
            KeyInfoDto { key: "beta".into(), expires_at: Some(2000), created_at: 1500, size_bytes: 5 },
        ],
        total: 2,
        returned: 2,
    };
    assert_matches(f["key_list_dto"].clone(), serde_json::to_value(list).unwrap(), "key_list_dto");
}

#[test]
fn stats_dto_matches_fixture() {
    let f = fixtures();
    let stats = StatsDto {
        key_count: 12,
        bytes_used: 3456,
        capacity_entries: 100_000,
        capacity_bytes: 268_435_456,
        hits: 80,
        misses: 20,
        sets: 50,
        deletes: 5,
        evictions_ttl: 3,
        evictions_lru: 7,
        hit_ratio: 0.8,
        uptime_secs: 3600,
    };
    assert_matches(f["stats_dto"].clone(), serde_json::to_value(stats).unwrap(), "stats_dto");
}

#[test]
fn request_dtos_round_trip_through_fixture() {
    let f = fixtures();
    let set: SetRequest = serde_json::from_value(f["set_request"].clone()).expect("SetRequest parses");
    assert_eq!(set.key, "user:42");
    assert_eq!(set.ttl_secs, Some(30));
    assert!(set.only_if_absent);
    // Re-serialization is stable (camelCase, skip-none fields).
    let round: SetRequest =
        serde_json::from_value(serde_json::to_value(&set).unwrap()).unwrap();
    assert_eq!(serde_json::to_value(&round).unwrap(), f["set_request"]);

    let cas: CasRequest = serde_json::from_value(f["cas_request"].clone()).expect("CasRequest parses");
    assert_eq!(cas.expected, json!({"id": 41}));
    assert_eq!(serde_json::to_value(cas).unwrap(), f["cas_request"]);
}

#[test]
fn result_dtos_match_fixtures() {
    let f = fixtures();
    let set_result = SetResult {
        key: "user:42".into(),
        created: true,
        expires_at: Some(1_735_689_600_000),
        evicted: 0,
    };
    assert_matches(f["set_result"].clone(), serde_json::to_value(set_result).unwrap(), "set_result");

    let ttl: TtlResult = serde_json::from_value(f["ttl_result"].clone()).unwrap();
    assert_eq!(ttl.ttl_ms, Some(59_999));
    assert_matches(f["ttl_result"].clone(), serde_json::to_value(ttl).unwrap(), "ttl_result");

    let del: DeleteResult = serde_json::from_value(f["delete_result"].clone()).unwrap();
    assert_matches(f["delete_result"].clone(), serde_json::to_value(del).unwrap(), "delete_result");

    let exists: ExistsResult = serde_json::from_value(f["exists_result"].clone()).unwrap();
    assert_matches(f["exists_result"].clone(), serde_json::to_value(exists).unwrap(), "exists_result");

    let flush: FlushResult = serde_json::from_value(f["flush_result"].clone()).unwrap();
    assert_matches(f["flush_result"].clone(), serde_json::to_value(flush).unwrap(), "flush_result");
}

#[test]
fn health_result_matches_fixture() {
    let f = fixtures();
    let health = HealthResult {
        status: "ok".into(),
        uptime_ms: 1000,
        version: "0.1.0".into(),
        persistence_enabled: false,
    };
    assert_matches(f["health_result"].clone(), serde_json::to_value(health).unwrap(), "health_result");
}

#[test]
fn snapshot_dtos_match_fixtures() {
    let f = fixtures();
    let summary: SnapshotSummary = serde_json::from_value(f["snapshot_summary"].clone()).unwrap();
    assert_matches(
        f["snapshot_summary"].clone(),
        serde_json::to_value(summary).unwrap(),
        "snapshot_summary",
    );
    let save: SnapshotSaveResult = serde_json::from_value(f["snapshot_save_result"].clone()).unwrap();
    assert_matches(
        f["snapshot_save_result"].clone(),
        serde_json::to_value(save).unwrap(),
        "snapshot_save_result",
    );
    let load: SnapshotLoadResult = serde_json::from_value(f["snapshot_load_result"].clone()).unwrap();
    assert_matches(
        f["snapshot_load_result"].clone(),
        serde_json::to_value(load).unwrap(),
        "snapshot_load_result",
    );
}

#[test]
fn error_codes_serialize_snake_case() {
    let f = fixtures();
    use kv_cache_engine::dto::ErrorCode::*;
    for (variant, expected) in [
        (BadRequest, "bad_request"),
        (Unauthorized, "unauthorized"),
        (NotFound, "not_found"),
        (Conflict, "conflict"),
        (PayloadTooLarge, "payload_too_large"),
        (RateLimited, "rate_limited"),
        (PersistenceDisabled, "persistence_disabled"),
        (PersistenceError, "persistence_error"),
        (CapacityExceeded, "capacity_exceeded"),
        (InternalError, "internal_error"),
    ] {
        let v = serde_json::to_value(variant).unwrap();
        assert_eq!(v, json!(expected));
    }
    assert_eq!(f["error_codes"], json!([
        "bad_request","unauthorized","not_found","conflict","payload_too_large",
        "rate_limited","persistence_disabled","persistence_error","capacity_exceeded","internal_error"
    ]));
}

#[test]
fn envelope_shape_matches_fixtures() {
    let f = fixtures();
    let ok = ApiResponseEnvelope {
        success: true,
        data: Some(serde_json::json!({ "key": "user:42", "deleted": true })),
        error: None,
        meta: kv_cache_engine::dto::ResponseMeta {
            request_id: "00000000-0000-4000-8000-000000000001".into(),
            timestamp: "2026-01-01T00:00:00Z".into(),
            duration_ms: 1.25,
        },
    };
    assert_matches(f["envelope_success"].clone(), serde_json::to_value(ok).unwrap(), "envelope_success");

    let err = ApiResponseEnvelope {
        success: false,
        data: None::<serde_json::Value>,
        error: Some(kv_cache_engine::dto::ApiError {
            code: kv_cache_engine::dto::ErrorCode::NotFound,
            message: "key not found".into(),
            details: None,
        }),
        meta: kv_cache_engine::dto::ResponseMeta {
            request_id: "00000000-0000-4000-8000-000000000002".into(),
            timestamp: "2026-01-01T00:00:01Z".into(),
            duration_ms: 2.5,
        },
    };
    assert_matches(f["envelope_error"].clone(), serde_json::to_value(err).unwrap(), "envelope_error");

    let conflict_fixture = &f["error_conflict"];
    let api_error: kv_cache_engine::dto::ApiError =
        serde_json::from_value(conflict_fixture.clone()).unwrap();
    assert_matches(
        conflict_fixture.clone(),
        serde_json::to_value(api_error).unwrap(),
        "error_conflict",
    );
    let nf: kv_cache_engine::dto::ApiError = serde_json::from_value(f["error_not_found"].clone()).unwrap();
    assert!(nf.details.is_none());
    assert_matches(f["error_not_found"].clone(), serde_json::to_value(nf).unwrap(), "error_not_found");
}
