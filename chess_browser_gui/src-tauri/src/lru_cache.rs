//! Shared LRU-bounded, path-keyed cache skeleton used by the entity memo
//! ([`crate::entity_cache`]) and the open-PGN session pool
//! ([`crate::pgn_session`]).
//!
//! Only the machinery every path cache shares lives here: the slot map plus
//! recency-order pair, least-recently-used eviction that never thrashes the
//! freshly stored path, subtree dropping for moved/renamed folders, and the
//! silent-on-poisoned-lock policy both caches rely on. Stamp validation,
//! payload types, and reopen/fill strategies stay with the callers.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

/// True when `key` is `root` itself or lives underneath it. Database paths
/// are normalized to forward slashes before they reach either cache; the
/// backslash variant tolerates unnormalized Windows-style input.
pub(crate) fn is_within(key: &str, root: &str) -> bool {
    key == root || key.starts_with(&format!("{root}/")) || key.starts_with(&format!("{root}\\"))
}

/// Slot storage plus recency bookkeeping for one [`LruPathCache`].
pub(crate) struct LruInner<Slot> {
    pub(crate) slots: HashMap<String, Slot>,
    /// Recency order for eviction; least recently used first.
    pub(crate) order: Vec<String>,
}

impl<Slot> Default for LruInner<Slot> {
    fn default() -> Self {
        Self {
            slots: HashMap::new(),
            order: Vec::new(),
        }
    }
}

impl<Slot> LruInner<Slot> {
    /// Moves `path` to the most recently used position.
    pub(crate) fn touch(&mut self, path: &str) {
        if let Some(position) = self.order.iter().position(|key| key == path) {
            self.order.remove(position);
        }
        self.order.push(path.to_string());
    }

    /// Enforces the `max` bound after an insertion, dropping
    /// least-recently-used entries. The victim can only be the freshly
    /// stored path when every other entry vanished already; removing it
    /// anyway would make the cache thrash, so it is kept in that case.
    pub(crate) fn evict_overflow(&mut self, fresh: &str, max: usize) {
        while self.slots.len() > max {
            let Some(victim) = self.order.first() else {
                break;
            };
            let victim = victim.clone();
            self.order.remove(0);
            if victim != fresh {
                self.slots.remove(&victim);
            }
        }
    }

    /// Drops entries for `roots` including anything nested underneath them
    /// (a moved or renamed folder changes every database path below it).
    pub(crate) fn drop_within(&mut self, roots: &[String]) {
        let stale: Vec<String> = self
            .slots
            .keys()
            .filter(|key| roots.iter().any(|root| is_within(key, root)))
            .cloned()
            .collect();
        for key in &stale {
            self.slots.remove(key);
        }
        self.order.retain(|key| !stale.contains(key));
    }
}

/// Bounded store of per-path slots with LRU eviction.
pub(crate) struct LruPathCache<Slot> {
    max: usize,
    pub(crate) inner: Mutex<LruInner<Slot>>,
}

impl<Slot> Default for LruPathCache<Slot> {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_ENTRIES)
    }
}

/// Bound used by `Default`; every real cache constructs its own via
/// [`LruPathCache::new`].
const DEFAULT_MAX_ENTRIES: usize = 8;

impl<Slot> LruPathCache<Slot> {
    pub(crate) fn new(max: usize) -> Self {
        Self {
            max,
            inner: Mutex::new(LruInner::default()),
        }
    }

    /// Locks the inner state, or `None` when the mutex was poisoned by a
    /// panicked writer. Callers treat this as a benign miss/error exactly as
    /// they did before the shared skeleton existed.
    pub(crate) fn lock(&self) -> Option<MutexGuard<'_, LruInner<Slot>>> {
        self.inner.lock().ok()
    }

    /// Drops every entry.
    pub(crate) fn clear(&self) {
        if let Some(mut inner) = self.lock() {
            inner.slots.clear();
            inner.order.clear();
        }
    }

    /// Drops entries for `roots` including anything nested underneath them.
    pub(crate) fn drop_paths(&self, roots: &[String]) {
        if let Some(mut inner) = self.lock() {
            inner.drop_within(roots);
        }
    }

    /// Inserts or replaces `slot` for `path`, refreshes its recency, and
    /// enforces the size bound.
    pub(crate) fn insert_fresh(&self, path: &str, slot: Slot) {
        let Some(mut inner) = self.lock() else {
            return;
        };
        inner.slots.insert(path.to_string(), slot);
        inner.touch(path);
        inner.evict_overflow(path, self.max);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled(max: usize) -> LruPathCache<u32> {
        let cache = LruPathCache::new(max);
        for i in 0..max as u32 {
            cache.insert_fresh(&format!("/db/{i}"), i);
        }
        cache
    }

    #[test]
    fn evicts_least_recently_used_but_never_the_fresh_path() {
        let cache = filled(3);
        cache.lock().unwrap().touch("/db/0");
        cache.insert_fresh("/db/new", 9);

        let inner = cache.lock().unwrap();
        assert!(inner.slots.contains_key("/db/0"), "touched entry survives");
        assert!(!inner.slots.contains_key("/db/1"), "LRU entry is the victim");
        assert_eq!(inner.slots.len(), 3);
    }

    #[test]
    fn fresh_path_survives_when_it_is_the_only_eviction_candidate() {
        let cache = LruPathCache::new(1);
        cache.insert_fresh("/only", 1);
        cache.insert_fresh("/only", 2);

        let inner = cache.lock().unwrap();
        assert_eq!(inner.slots.get("/only"), Some(&2));
        assert_eq!(inner.order, vec!["/only".to_string()]);
    }

    #[test]
    fn touch_moves_a_path_to_most_recently_used() {
        let cache = filled(3);
        cache.lock().unwrap().touch("/db/0");

        let inner = cache.lock().unwrap();
        assert_eq!(
            inner.order,
            vec![
                "/db/1".to_string(),
                "/db/2".to_string(),
                "/db/0".to_string()
            ]
        );
    }

    #[test]
    fn drop_paths_removes_roots_and_everything_underneath() {
        let cache = LruPathCache::new(8);
        for path in ["/data/a.cbdb", "/data/sub/b.cbdb", "/other/c.cbdb"] {
            cache.insert_fresh(path, 1);
        }
        cache.drop_paths(&["/data".to_string()]);

        let inner = cache.lock().unwrap();
        assert_eq!(inner.slots.len(), 1);
        assert!(inner.slots.contains_key("/other/c.cbdb"));
        assert_eq!(inner.order, vec!["/other/c.cbdb".to_string()]);
    }

    #[test]
    fn clear_drops_every_slot_and_the_recency_order() {
        let cache = filled(3);
        cache.clear();

        let inner = cache.lock().unwrap();
        assert!(inner.slots.is_empty());
        assert!(inner.order.is_empty());
    }
}
