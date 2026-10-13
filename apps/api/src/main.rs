//! Tokio runtime bootstrap, router, listener on 0.0.0.0:8111.

use std::net::SocketAddr;

use kv_cache_engine::{api, meta, state, sweeper};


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

    let router = api::build_router(app.clone());
    let result = api::serve(router, addr).await;

    // Graceful drain: stop the sweeper task.
    sweeper_handle.abort();
    if let Err(e) = &result {
        tracing::error!(error = %e, "server terminated with error");
    }
    result
}
