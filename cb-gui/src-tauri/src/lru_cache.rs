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
