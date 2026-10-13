//! Background TTL sweeper: sleeps until the next expiry deadline (max 1000 ms
//! floor), removes expired entries, counts them as evictions{reason="ttl"},
//! re-arms. A `Notify` wakes it early on SET / manual sweep trigger.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use crate::meta::now_ms;
use crate::state::AppState;

const MAX_SLEEP_MS: u64 = 1000;

pub fn spawn(state: Arc<AppState>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            let now = now_ms();
            let next = {
                let cache = state.cache.read().unwrap();
                cache.next_expiry()
            };
            let sleep_ms = match next {
                Some(deadline) => {
                    let delta = (deadline - now).max(0) as u64;
                    delta.min(MAX_SLEEP_MS)
                }
                None => MAX_SLEEP_MS,
            };

            // Register the notified future BEFORE sleeping so an early wakeup
            // that lands during sleep is never lost.
            let notified = state.sweeper.notified();
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(sleep_ms.max(1))) => {}
                _ = notified => {}
            }

            let removed = {
                let mut cache = state.cache.write().unwrap();
                cache.prune_expired(now_ms())
            };
            if removed > 0 {
                state.metrics.evictions_ttl.fetch_add(removed, Ordering::Relaxed);
                tracing::debug!(removed, "ttl sweeper removed expired entries");
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::model::EngineConfig;
    use crate::state::AppState;
    use serde_json::json;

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

    #[tokio::test]
    async fn sweeper_removes_expired_entry_and_counts_metric() {
        let state = Arc::new(AppState::new(test_config()));
        let handle = spawn(state.clone());

        let now = now_ms();
        {
            let mut cache = state.cache.write().unwrap();
            cache
                .insert(
                    "shortlived",
                    json!("gone soon"),
                    Some(now + 50),
                    now,
                    &state.config.limits(),
                )
                .unwrap();
            cache.insert("durable", json!("stays"), None, now, &state.config.limits()).unwrap();
        }
        state.wake_sweeper();

        // Entry is logically dead immediately (read path checks timestamps)…
        {
            let cache = state.cache.read().unwrap();
            assert!(cache.peek("shortlived", now + 60).is_none());
        }
        // …and physically removed by the sweeper shortly after.
        tokio::time::sleep(Duration::from_millis(250)).await;
        {
            let cache = state.cache.read().unwrap();
            assert!(cache.map.get("shortlived").is_none(), "sweeper must remove expired entry");
            assert!(cache.map.get("durable").is_some(), "immortal entry survives");
        }
        assert_eq!(state.metrics.evictions_ttl.load(Ordering::Relaxed), 1);

        handle.abort();
    }
}
