//! Tokio runtime bootstrap, router, listener on 0.0.0.0:8111.

use std::net::SocketAddr;

use kv_cache_engine::{api, meta, snapshot, state, sweeper};


fn main() -> std::io::Result<()> {
    // Multi-threaded Tokio runtime; workers = available parallelism.
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    runtime.block_on(run())
}

async fn run() -> std::io::Result<()> {
    meta::init_tracing();

    let config = kv_cache_engine::engine::model::EngineConfig::from_env();
    let port: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8111);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));

    let app = std::sync::Arc::new(state::AppState::new(config));

    match state::load_seed(&app) {
        Ok(0) => tracing::info!("no seed file configured; starting with an empty map"),
        Ok(n) => tracing::info!(seeded = n, "seed file loaded"),
        Err(e) => {
            tracing::error!(error = %e, "seed load failed; refusing to start");
            return Err(std::io::Error::other(e));
        }
    }

    let sweeper_handle = sweeper::spawn(app.clone());

    // Optional auto-persister: interval saves with source 'auto', skipping
    // clean cycles and in-flight saves (specs/04 §3).
    let auto_interval: Option<u64> = std::env::var("SNAPSHOT_AUTO_INTERVAL_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|v| *v > 0);
    if let (Some(secs), Some(snapshot)) = (auto_interval, app.snapshot.clone()) {
        let app = app.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(std::time::Duration::from_secs(secs));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tick.tick().await;
                if !app.dirty.swap(false, std::sync::atomic::Ordering::Relaxed) {
                    continue; // nothing changed
                }
                let name = format!("auto-{}", kv_cache_engine::meta::now_ms());
                let rows: Vec<snapshot::SnapshotRow> = {
                    let now = kv_cache_engine::meta::now_ms();
                    let cache = app.cache.read().unwrap();
                    cache
                        .live_keys_sorted(now)
                        .iter()
                        .filter_map(|k| {
                            cache.peek(k, now).map(|e| snapshot::SnapshotRow {
                                key: k.clone(),
                                value_json: serde_json::to_string(&e.value).unwrap_or_default(),
                                expires_at: e.expires_at,
                                created_at: e.created_at,
                                size_bytes: e.size_bytes,
                            })
                        })
                        .collect()
                };
                if let Err(e) = snapshot
                    .save(&name, snapshot::SnapshotSource::Auto, app.uptime_ms(), &rows, kv_cache_engine::meta::now_ms())
                    .await
                {
                    tracing::warn!(error = %e, "auto snapshot failed");
                }
            }
        });
    }

    let router = api::build_router(app.clone());
    let result = api::serve(router, addr).await;

    // Graceful drain: stop the sweeper task; best-effort shutdown snapshot.
    sweeper_handle.abort();
    if let Some(snapshot) = &app.snapshot {
        let now = kv_cache_engine::meta::now_ms();
        let rows: Vec<snapshot::SnapshotRow> = {
            let cache = app.cache.read().unwrap();
            cache
                .live_keys_sorted(now)
                .iter()
                .filter_map(|k| {
                    cache.peek(k, now).map(|e| snapshot::SnapshotRow {
                        key: k.clone(),
                        value_json: serde_json::to_string(&e.value).unwrap_or_default(),
                        expires_at: e.expires_at,
                        created_at: e.created_at,
                        size_bytes: e.size_bytes,
                    })
                })
                .collect()
        };
        let name = format!("shutdown-{}", now);
        if let Err(e) = snapshot
            .save(&name, snapshot::SnapshotSource::Shutdown, app.uptime_ms(), &rows, now)
            .await
        {
            tracing::warn!(error = %e, "shutdown snapshot failed (best-effort)");
        }
    }
    if let Err(e) = &result {
        tracing::error!(error = %e, "server terminated with error");
    }
    result
}
