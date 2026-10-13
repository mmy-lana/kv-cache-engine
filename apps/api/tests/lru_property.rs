//! Property tests for LRU recency order and eviction (specs/03 §3).

use kv_cache_engine::engine::model::EngineLimits;
use kv_cache_engine::engine::{now_ms, CacheMap};
use serde_json::json;

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
}

fn limits(entries: u64) -> EngineLimits {
    EngineLimits {
        capacity_entries: entries,
        capacity_bytes: 1 << 20,
        max_value_bytes: 64 * 1024,
        default_ttl_secs: 0,
    }
}

/// Invariant: after any op sequence, the live set is exactly the capacity-most-
/// recently-touched keys, and LRU tail is the least recently touched survivor.
#[test]
fn property_lru_recency_matches_touch_order() {
    let mut rng = Lcg(0xC0FFEE);
    let capacity = 16;
    let mut cm = CacheMap::new();
    let lim = limits(capacity);
    let mut last_touch: Vec<(String, u64)> = Vec::new(); // (key, touch_seq)
    let mut seq = 0u64;
    let mut get_pool: Vec<String> = Vec::new();

    for op in 0..4000 {
        let key = format!("k{}", rng.next() % 64);
        match rng.next() % 3 {
            0 | 1 => {
                cm.insert(&key, json!(op), None, now_ms(), &lim).unwrap();
                seq += 1;
                last_touch.retain(|(k, _)| k != &key);
                last_touch.push((key.clone(), seq));
                get_pool.push(key);
            }
            _ => {
                if cm.probe(&key, now_ms()) {
                    seq += 1;
                    last_touch.retain(|(k, _)| k != &key);
                    last_touch.push((key.clone(), seq));
                    get_pool.push(key);
                }
            }
        }
        // invariant: map size never exceeds capacity
        assert!(cm.len() as u64 <= capacity, "size {} at op {}", cm.len(), op);

        // every 200 ops, verify recency invariants against the touch history
        if op % 200 == 0 {
            // expected live set = the `capacity` most recent distinct touches
            let mut expected_order: Vec<String> = Vec::new();
            for (k, _) in last_touch.iter().rev() {
                if !expected_order.contains(k) {
                    expected_order.push(k.clone());
                    if expected_order.len() == capacity as usize {
                        break;
                    }
                }
            }
            let expected_set: std::collections::HashSet<&String> = expected_order.iter().collect();
            let actual_set: std::collections::HashSet<String> =
                cm.live_keys_sorted(now_ms()).into_iter().collect();
            let actual_refs: std::collections::HashSet<&String> = actual_set.iter().collect();
            assert_eq!(expected_set, actual_refs, "live set mismatch at op {op}");
            // LRU tail is the last (oldest) of the most-recent distinct touches
            let tail = cm.lru.tail().unwrap().clone();
            let expected_tail = expected_order.last().unwrap().clone();
            assert_eq!(tail, expected_tail, "LRU tail at op {op}");
        }
    }
}

/// Expired-first preference holds under random workloads.
#[test]
fn property_expired_first_eviction() {
    let mut rng = Lcg(0x5EED);
    let mut cm = CacheMap::new();
    let lim = limits(8);
    let now = now_ms();
    // fill with a mix of expiring and immortal entries
    for i in 0..8 {
        let ttl = if i % 2 == 0 { Some(now + 10) } else { None };
        cm.insert(&format!("e{i}"), json!(i), ttl, now, &lim).unwrap();
    }
    // advance past expiry, insert 8 more; all 4 expired must be evicted first
    let later = now + 100;
    let mut evicted_ttl_total = 0;
    for i in 0..8 {
        let out = cm.insert(&format!("n{i}"), json!(i), None, later, &lim).unwrap();
        evicted_ttl_total += out.evicted_ttl;
    }
    assert_eq!(evicted_ttl_total, 4, "expired victims reclaimed before LRU victims");
    for i in 0..8 {
        assert!(cm.peek(&format!("n{i}"), later).is_some());
    }
}
