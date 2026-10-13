//! End-to-end API tests: the Task-3 exit-criterion round trip plus per-endpoint
//! contract checks, driven through the real router (specs/03).

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use kv_cache_engine::engine::model::EngineConfig;
use kv_cache_engine::state::AppState;
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt; // oneshot

fn test_config() -> EngineConfig {
    EngineConfig {
        capacity_entries: 100,
        capacity_bytes: 1024 * 1024,
        max_value_bytes: 64 * 1024,
        default_ttl_secs: 0,
        admin_token: None,
        allow_unkeyed_admin: true,
        cors_allowed_origin: "http://localhost:5111".into(),
        seed_file: None,
        snapshot_url: None,
    }
}

fn app() -> Router {
    kv_cache_engine::api::build_router(Arc::new(AppState::new(test_config())))
}

async fn call(router: Router, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json");
    let req = match body {
        Some(v) => req.body(Body::from(v.to_string())).unwrap(),
        None => req.body(Body::empty()).unwrap(),
    };
    let res = router.oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
    let v: Value = if bytes.is_empty() { Value::Null } else { serde_json::from_slice(&bytes).unwrap() };
    (status, v)
}

async fn set(router: &Router, key: &str, value: Value, ttl: Option<u64>) -> (StatusCode, Value) {
    let mut body = json!({ "key": key, "value": value });
    if let Some(t) = ttl {
        body["ttl_secs"] = json!(t);
    }
    call(router.clone(), "POST", "/api/cache", Some(body)).await
}

#[tokio::test]
async fn health_envelope_shape() {
    let (status, v) = call(app(), "GET", "/api/health", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v["success"], json!(true));
    assert_eq!(v["data"]["status"], json!("ok"));
    assert!(v["meta"]["request_id"].as_str().unwrap().len() >= 32);
    assert!(v["meta"]["timestamp"].as_str().unwrap().ends_with('Z'));
}

#[tokio::test]
async fn set_get_hit_count_and_ttl_lifecycle() {
    let router = app();
    // SET new → 201 created:true
    let (status, v) = set(&router, "user:1", json!({"id": 7}), None).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(v["data"]["created"], json!(true));

    // GET → hit_count 1
    let (status, v) = call(router.clone(), "GET", "/api/cache/user:1", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v["data"]["hit_count"], json!(1));
    assert_eq!(v["data"]["value"]["id"], json!(7));

    // GET again → hit_count 2
    let (_, v) = call(router.clone(), "GET", "/api/cache/user:1", None).await;
    assert_eq!(v["data"]["hit_count"], json!(2));

    // TTL → 200 with ttl_ms null (immortal)
    let (status, v) = call(router.clone(), "GET", "/api/cache/user:1/ttl", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v["data"]["ttl_ms"], json!(null));

    // EXISTS → true, does not bump hit_count
    let (_, v) = call(router.clone(), "GET", "/api/cache/user:1/exists", None).await;
    assert_eq!(v["data"]["exists"], json!(true));
    let (_, v) = call(router.clone(), "GET", "/api/cache/user:1", None).await;
    assert_eq!(v["data"]["hit_count"], json!(3));
}

#[tokio::test]
async fn ttl_expiry_round_trip() {
    let router = app();
    let (_, v) = set(&router, "temp", json!("x"), Some(1)).await;
    let expires_at = v["data"]["expires_at"].as_i64().unwrap();
    assert!(expires_at > 0);
    // ttl_ms small and positive
    let (_, v) = call(router.clone(), "GET", "/api/cache/temp/ttl", None).await;
    let ttl_ms = v["data"]["ttl_ms"].as_i64().unwrap();
    assert!(ttl_ms > 0 && ttl_ms <= 1000, "ttl_ms {ttl_ms}");
    // wait out the TTL (1s)
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    // read path: expired → 404 immediately
    let (status, v) = call(router.clone(), "GET", "/api/cache/temp", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(v["error"]["code"], json!("not_found"));
    // TTL probe on expired key → 404
    let (status, _) = call(router.clone(), "GET", "/api/cache/temp/ttl", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // KEYS no longer lists it
    let (_, v) = call(router.clone(), "GET", "/api/cache/keys", None).await;
    assert_eq!(v["data"]["total"], json!(0));
}

#[tokio::test]
async fn delete_tombstone_is_idempotent() {
    let router = app();
    set(&router, "gone", json!(1), None).await;
    let (status, v) = call(router.clone(), "DELETE", "/api/cache/gone", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v["data"]["deleted"], json!(true));
    // second DELETE → 200 deleted:false (never 404)
    let (status, v) = call(router.clone(), "DELETE", "/api/cache/gone", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v["data"]["deleted"], json!(false));
}

#[tokio::test]
async fn only_if_absent_conflict_carries_current_value() {
    let router = app();
    set(&router, "u", json!({"id": 41}), None).await;
    let (status, v) = call(
        router,
        "POST",
        "/api/cache",
        Some(json!({"key": "u", "value": {"id": 99}, "only_if_absent": true})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(v["error"]["code"], json!("conflict"));
    assert_eq!(v["error"]["details"], json!({"id": 41}));
}

#[tokio::test]
async fn cas_success_preserves_hit_count_and_conflict_reports_value() {
    let router = app();
    set(&router, "c", json!({"v": 1}), None).await;
    call(router.clone(), "GET", "/api/cache/c", None).await; // hit_count = 1

    // mismatch → 409 with current value in details
    let (status, v) = call(
        router.clone(),
        "POST",
        "/api/cache/cas",
        Some(json!({"key": "c", "expected": {"v": 2}, "new_value": {"v": 3}})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(v["error"]["code"], json!("conflict"));
    assert_eq!(v["error"]["details"], json!({"v": 1}));
    assert!(v["error"]["message"].as_str().unwrap().contains("value mismatch"));

    // match → 200, hit_count preserved
    let (status, v) = call(
        router.clone(),
        "POST",
        "/api/cache/cas",
        Some(json!({"key": "c", "expected": {"v": 1}, "new_value": {"v": 2}})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v["data"]["created"], json!(false));
    // final GET shows pre-CAS count + this read only — CAS itself did not bump it
    let (_, v) = call(router, "GET", "/api/cache/c", None).await;
    assert_eq!(v["data"]["hit_count"], json!(2), "CAS must preserve hit_count");
}

#[tokio::test]
async fn keys_glob_limit_cursor() {
    let router = app();
    for k in ["alpha", "beta", "betz", "gamma"] {
        set(&router, k, json!(1), None).await;
    }
    let (_, v) = call(router.clone(), "GET", "/api/cache/keys?pattern=bet*", None).await;
    assert_eq!(v["data"]["total"], json!(4));
    assert_eq!(v["data"]["returned"], json!(2));
    let names: Vec<&str> = v["data"]["keys"].as_array().unwrap().iter().map(|k| k["key"].as_str().unwrap()).collect();
    assert_eq!(names, vec!["beta", "betz"]); // lexicographic

    // cursor pagination over all keys
    let (_, v) = call(router.clone(), "GET", "/api/cache/keys?limit=2", None).await;
    let page1: Vec<String> = v["data"]["keys"].as_array().unwrap().iter().map(|k| k["key"].as_str().unwrap().into()).collect();
    assert_eq!(page1, vec!["alpha", "beta"]);
    let (_, v) = call(router.clone(), "GET", "/api/cache/keys?limit=2&cursor=beta", None).await;
    let page2: Vec<String> = v["data"]["keys"].as_array().unwrap().iter().map(|k| k["key"].as_str().unwrap().into()).collect();
    assert_eq!(page2, vec!["betz", "gamma"]);

    // invalid glob → 400
    let (status, v) = call(router, "GET", "/api/cache/keys?pattern=%5Babc", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(v["error"]["code"], json!("bad_request"));
}

#[tokio::test]
async fn flush_clears_everything() {
    let router = app();
    set(&router, "a", json!([1, 2, 3]), None).await;
    set(&router, "b", json!("xyz"), None).await;
    let (status, v) = call(router.clone(), "POST", "/api/cache/flush", Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v["data"]["flushed"], json!(2));
    assert!(v["data"]["freed_bytes"].as_u64().unwrap() > 0);
    let (_, v) = call(router, "GET", "/api/cache/keys", None).await;
    assert_eq!(v["data"]["total"], json!(0));
}

#[tokio::test]
async fn lru_eviction_returns_evicted_count() {
    let mut cfg = test_config();
    cfg.capacity_entries = 2;
    let router = kv_cache_engine::api::build_router(Arc::new(AppState::new(cfg)));
    set(&router, "k1", json!(1), None).await;
    set(&router, "k2", json!(2), None).await;
    call(router.clone(), "GET", "/api/cache/k1", None).await; // touch k1 → k2 is LRU
    let (status, v) = set(&router, "k3", json!(3), None).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(v["data"]["evicted"], json!(1));
    let (status, _) = call(router, "GET", "/api/cache/k2", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn validation_and_oversize_errors() {
    let router = app();
    // space key passes validation (1 byte, no control chars) → 404 not 400
    let (status, v) = call(router.clone(), "GET", "/api/cache/%20", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(v["error"]["code"], json!("not_found"));
    // control character key
    let (status, v) = call(router.clone(), "GET", "/api/cache/a%00b", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(v["error"]["code"], json!("bad_request"));
    // oversize value → 400 with explicit size report (body under limit)
    let big = "x".repeat(70_000);
    let (status, v) = call(
        router.clone(),
        "POST",
        "/api/cache",
        Some(json!({"key": "big", "value": big})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(v["error"]["message"].as_str().unwrap().contains("MAX_VALUE_BYTES"));
    // ttl overflow
    let (status, v) = call(
        router,
        "POST",
        "/api/cache",
        Some(json!({"key": "t", "value": 1, "ttl_secs": 2147483648u64})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(v["error"]["code"], json!("bad_request"));
}

/// The Task-3 exit criterion, end to end via the API:
/// SET → visible in KEYS → GET bumps hit_count → TTL expiry vanishes →
/// DELETE tombstone.
#[tokio::test]
async fn exit_criterion_full_round_trip() {
    let router = app();
    // 1. SET
    let (status, v) = set(&router, "session:abc", json!({"user": "ada", "n": 1}), Some(1)).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(v["data"]["created"], json!(true));
    // 2. visible in KEYS
    let (_, v) = call(router.clone(), "GET", "/api/cache/keys?pattern=session:*", None).await;
    assert_eq!(v["data"]["returned"], json!(1));
    // 3. GET returns value with hit_count+1
    let (_, v) = call(router.clone(), "GET", "/api/cache/session:abc", None).await;
    assert_eq!(v["data"]["hit_count"], json!(1));
    assert_eq!(v["data"]["value"]["user"], json!("ada"));
    // 4. TTL countdown reaches 0 and the entry vanishes
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let (status, _) = call(router.clone(), "GET", "/api/cache/session:abc", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // 5. DELETE returns tombstone envelope
    set(&router, "session:abc", json!(1), None).await;
    let (status, v) = call(router.clone(), "DELETE", "/api/cache/session:abc", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v["data"]["deleted"], json!(true));
    assert_eq!(v["success"], json!(true));
    assert_eq!(v["error"], json!(null));
}

#[tokio::test]
async fn admin_token_gates_mutations() {
    let mut cfg = test_config();
    cfg.admin_token = Some("sekrit".into());
    let router = kv_cache_engine::api::build_router(Arc::new(AppState::new(cfg)));
    // read stays open
    let (status, _) = call(router.clone(), "GET", "/api/cache/keys", None).await;
    assert_eq!(status, StatusCode::OK);
    // write without token → 401 envelope
    let (status, v) = call(router.clone(), "POST", "/api/cache/flush", Some(json!({}))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(v["error"]["code"], json!("unauthorized"));
    // write with token → 200
    let req = Request::builder()
        .method("POST")
        .uri("/api/cache/flush")
        .header("authorization", "Bearer sekrit")
        .header("content-type", "application/json")
        .body(Body::from("{}"))
        .unwrap();
    let res = router.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}
