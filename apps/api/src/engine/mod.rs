//! Core in-memory cache engine: map + LRU ordered list + expiry index.
pub mod model;

use std::collections::{BTreeMap, HashMap};

use model::{EngineLimits, Entry};

/// Doubly-linked recency list keyed by cache key. head = MRU, tail = LRU.
/// All operations are O(1).
#[derive(Debug, Default)]
pub struct OrderedList {
    nodes: HashMap<String, (Option<String>, Option<String>)>,
    head: Option<String>,
    tail: Option<String>,
}

impl OrderedList {
    pub fn len(&self) -> usize {
        self.nodes.len()
    }
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
    pub fn contains(&self, key: &str) -> bool {
        self.nodes.contains_key(key)
    }
    /// LRU tail key.
    pub fn tail(&self) -> Option<&String> {
        self.tail.as_ref()
    }
    pub fn push_front(&mut self, key: &str) {
        debug_assert!(!self.nodes.contains_key(key));
        let old_head = self.head.take();
        self.nodes.insert(key.to_string(), (None, old_head.clone()));
        if let Some(h) = &old_head {
            self.nodes.get_mut(h).unwrap().0 = Some(key.to_string());
        } else {
            self.tail = Some(key.to_string());
        }
        self.head = Some(key.to_string());
    }
    pub fn remove(&mut self, key: &str) {
        if let Some((prev, next)) = self.nodes.remove(key) {
            match prev.clone() {
                Some(p) => {
                    self.nodes.get_mut(&p).unwrap().1 = next.clone();
                }
                None => self.head = next.clone(),
            }
            if let Some(n) = next {
                self.nodes.get_mut(&n).unwrap().0 = prev;
            } else {
                self.tail = prev;
            }
        }
    }
    /// Move an existing node to the head (MRU position).
    pub fn touch(&mut self, key: &str) {
        if self.head.as_deref() == Some(key) {
            return;
        }
        self.remove(key);
        self.push_front(key);
    }
    /// Iterate keys from MRU to LRU.
    pub fn iter_mru(&self) -> impl Iterator<Item = String> + use<'_> {
        let mut cur = self.head.clone();
        std::iter::from_fn(move || {
            let k = cur.clone()?;
            cur = self.nodes.get(&k).unwrap().1.clone();
            Some(k)
        })
    }
}

/// Insert outcome reported to handlers/metrics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InsertOutcome {
    pub created: bool,
    pub evicted: u64,
    /// How many of the evicted victims were already expired (reason=ttl) vs LRU.
    pub evicted_ttl: u64,
    pub evicted_lru: u64,
}

#[derive(Debug, Default)]
pub struct CacheMap {
    pub map: HashMap<String, Entry>,
    pub lru: OrderedList,
    /// (expires_at_ms, key) → () — O(log n) next-expiry lookup for the sweeper.
    pub expiry_index: BTreeMap<(i64, String), ()>,
    pub bytes_used: u64,
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

impl CacheMap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_expired(entry: &Entry, now: i64) -> bool {
        matches!(entry.expires_at, Some(exp) if now >= exp)
    }

    /// Peek without touching recency or hit_count. Expired → None.
    pub fn peek(&self, key: &str, now: i64) -> Option<&Entry> {
        self.map.get(key).filter(|e| !Self::is_expired(e, now))
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Internal removal that keeps every index coherent.
    fn detach(&mut self, key: &str, entry: &Entry) {
        self.map.remove(key);
        self.lru.remove(key);
        if let Some(exp) = entry.expires_at {
            self.expiry_index.remove(&(exp, key.to_string()));
        }
        self.bytes_used = self.bytes_used.saturating_sub(entry.size_bytes);
    }

    /// Remove a key regardless of liveness. Returns the removed entry.
    pub fn remove(&mut self, key: &str) -> Option<Entry> {
        let entry = self.map.get(key).cloned()?;
        self.detach(key, &entry);
        Some(entry)
    }

    /// Value read: refreshes recency + hit_count. Expired/absent → None.
    pub fn get(&mut self, key: &str, now: i64) -> Option<&Entry> {
        if self.map.get(key).map_or(false, |e| Self::is_expired(e, now)) {
            return None;
        }
        let entry = self.map.get_mut(key)?;
        entry.hit_count += 1;
        entry.last_access_at = now;
        self.lru.touch(key);
        Some(entry)
    }

    /// Presence probe: refreshes recency only (no hit_count). Expired → false.
    pub fn probe(&mut self, key: &str, now: i64) -> bool {
        if self.map.get(key).map_or(false, |e| Self::is_expired(e, now)) {
            return false;
        }
        if self.map.contains_key(key) {
            if let Some(e) = self.map.get_mut(key) {
                e.last_access_at = now;
            }
            self.lru.touch(key);
            true
        } else {
            false
        }
    }

    /// Insert with LRU/expired-first eviction until limits are satisfied.
    /// `per_value_max_bytes` / aggregate limits come from `limits`.
    /// Returns Err(()) when the value alone can never be admitted (→ 507).
    pub fn insert(
        &mut self,
        key: &str,
        value: serde_json::Value,
        expires_at: Option<i64>,
        now: i64,
        limits: &EngineLimits,
    ) -> Result<InsertOutcome, ()> {
        let size_bytes = serde_json::to_string(&value).map(|s| s.len() as u64).unwrap_or(0);
        if size_bytes > limits.max_value_bytes
            || limits.capacity_bytes == 0
            || limits.capacity_entries == 0
            || size_bytes > limits.capacity_bytes
        {
            return Err(());
        }

        let created = !self.map.contains_key(key);
        // An overwrite never adds an entry; its byte budget excludes the victim
        // it replaces (specs/03 §3: eviction only when the insert would push
        // len > capacity or bytes over budget).
        let replacing_old_size = if created { 0 } else { self.map.get(key).map(|e| e.size_bytes).unwrap_or(0) };
        let mut evicted_ttl: u64 = 0;
        let mut evicted_lru: u64 = 0;

        // Expired-first preference: reclaim already-expired entries before touching LRU.
        loop {
            let effective_len = self.map.len() - if created { 0 } else { 1 };
            let effective_bytes = self.bytes_used.saturating_sub(replacing_old_size);
            if effective_len < limits.capacity_entries as usize
                && (effective_bytes + size_bytes) <= limits.capacity_bytes
            {
                break;
            }
            let victim_expired = self
                .expiry_index
                .keys()
                .next()
                .filter(|(exp, _)| *exp <= now)
                .map(|(_, k)| k.clone());
            if let Some(victim) = victim_expired {
                if victim == key {
                    // overwriting self; treat as replace below
                    break;
                }
                if let Some(entry) = self.remove(&victim) {
                    let _ = entry;
                    evicted_ttl += 1;
                }
            } else {
                // LRU tail victim, never evict the key being inserted
                let tail = self.lru.tail().cloned();
                match tail {
                    Some(v) if v != key => {
                        if let Some(entry) = self.remove(&v) {
                            let _ = entry;
                            evicted_lru += 1;
                        }
                    }
                    _ => break,
                }
            }
        }

        if let Some(old) = self.map.get(key) {
            let old = old.clone();
            self.detach(key, &old);
        }

        let entry = Entry {
            value,
            expires_at,
            created_at: now,
            hit_count: 0,
            last_access_at: now,
            size_bytes,
        };
        if let Some(exp) = expires_at {
            self.expiry_index.insert((exp, key.to_string()), ());
        }
        self.map.insert(key.to_string(), entry);
        self.lru.push_front(key);
        self.bytes_used += size_bytes;

        Ok(InsertOutcome {
            created,
            evicted: evicted_ttl + evicted_lru,
            evicted_ttl,
            evicted_lru,
        })
    }

    /// Remove all expired entries; returns the number removed (sweeper path).
    pub fn prune_expired(&mut self, now: i64) -> u64 {
        let mut removed = 0u64;
        loop {
            let next = self.expiry_index.keys().next().map(|(k, _)| *k);
            match next {
                Some(exp) if exp <= now => {
                    let keys: Vec<String> = self
                        .expiry_index
                        .range((exp, String::new())..)
                        .take_while(|((e, _), _)| *e == exp)
                        .map(|((_, k), _)| k.clone())
                        .collect();
                    for k in keys {
                        if self.remove(&k).is_some() {
                            removed += 1;
                        }
                    }
                }
                _ => break,
            }
        }
        removed
    }

    /// Next expiry timestamp (head of the index), if any.
    pub fn next_expiry(&self) -> Option<i64> {
        self.expiry_index.keys().next().map(|(k, _)| *k)
    }

    /// Live keys sorted lexicographically.
    pub fn live_keys_sorted(&self, now: i64) -> Vec<String> {
        let mut keys: Vec<String> = self
            .map
            .iter()
            .filter(|(_, e)| !Self::is_expired(e, now))
            .map(|(k, _)| k.clone())
            .collect();
        keys.sort();
        keys
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn limits() -> EngineLimits {
        EngineLimits {
            capacity_entries: 3,
            capacity_bytes: 1024,
            max_value_bytes: 512,
            default_ttl_secs: 0,
        }
    }

    #[test]
    fn insert_get_and_hit_count() {
        let mut cm = CacheMap::new();
        let out = cm.insert("a", json!(1), None, 100, &limits()).unwrap();
        assert!(out.created);
        let e = cm.get("a", 110).unwrap();
        assert_eq!(e.hit_count, 1);
        let e = cm.get("a", 120).unwrap();
        assert_eq!(e.hit_count, 2);
    }

    #[test]
    fn expired_entries_never_served() {
        let mut cm = CacheMap::new();
        cm.insert("t", json!("x"), Some(1000), 900, &limits()).unwrap();
        assert!(cm.peek("t", 999).is_some());
        assert!(cm.peek("t", 1000).is_none());
        assert!(cm.get("t", 1001).is_none());
    }

    #[test]
    fn lru_eviction_order() {
        let mut cm = CacheMap::new();
        cm.insert("k1", json!(1), None, 0, &limits()).unwrap();
        cm.insert("k2", json!(2), None, 0, &limits()).unwrap();
        cm.insert("k3", json!(3), None, 0, &limits()).unwrap();
        // touch k1 → k2 becomes LRU
        cm.get("k1", 10);
        let out = cm.insert("k4", json!(4), None, 20, &limits()).unwrap();
        assert_eq!(out.evicted_lru, 1);
        assert!(cm.peek("k2", 20).is_none(), "k2 (LRU) evicted");
        assert!(cm.peek("k1", 20).is_some(), "touched k1 survives");
        assert!(cm.peek("k3", 20).is_some());
        assert!(cm.peek("k4", 20).is_some());
    }

    #[test]
    fn expired_first_eviction() {
        let mut limits = limits();
        limits.capacity_entries = 4;
        let mut cm = CacheMap::new();
        cm.insert("dead", json!(1), Some(50), 0, &limits).unwrap();
        cm.insert("k1", json!(1), None, 0, &limits).unwrap();
        cm.insert("k2", json!(2), None, 0, &limits).unwrap();
        cm.insert("k3", json!(3), None, 0, &limits).unwrap();
        // map is full; inserting one more must evict "dead" (expired) first, not LRU
        let out = cm.insert("k4", json!(4), None, 100, &limits).unwrap();
        assert_eq!(out.evicted_ttl, 1);
        assert!(cm.peek("dead", 100).is_none());
        assert!(cm.peek("k1", 100).is_some(), "LRU tail untouched when expired victim exists");
    }

    #[test]
    fn unadmittable_value_rejected() {
        let mut cm = CacheMap::new();
        let big = json!("x".repeat(2000));
        assert!(cm.insert("big", big, None, 0, &limits()).is_err());
        assert_eq!(cm.len(), 0);
    }

    #[test]
    fn prune_expired_removes_all() {
        let mut cm = CacheMap::new();
        cm.insert("a", json!(1), Some(100), 0, &limits()).unwrap();
        cm.insert("b", json!(2), Some(150), 0, &limits()).unwrap();
        cm.insert("c", json!(3), None, 0, &limits()).unwrap();
        let n = cm.prune_expired(200);
        assert_eq!(n, 2);
        assert!(cm.peek("c", 200).is_some());
        assert_eq!(cm.expiry_index.len(), 0);
    }

    #[test]
    fn overwrite_resets_hit_count_and_created_at() {
        let mut cm = CacheMap::new();
        cm.insert("k", json!(1), None, 100, &limits()).unwrap();
        cm.get("k", 110);
        cm.insert("k", json!(2), None, 500, &limits()).unwrap();
        let e = cm.peek("k", 501).unwrap();
        assert_eq!(e.hit_count, 0);
        assert_eq!(e.created_at, 500);
    }
}
