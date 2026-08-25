//! Process-wide memo for the whole-table aggregations behind the Players and
//! Events tabs (`list_players` / `list_events`): each query scans the entire
//! metadata table and sorts every distinct name, which dominates large
//! database open times and repeats on every tab activation because no
//! database handle outlives a command.
//!
//! Entries are additionally stamped with the mtime of the database's
//! `metadata.db` so external writers (e.g. the CLI) invalidate naturally;
//! in-app mutations clear everything via [`crate::AppState::bump_generation`].
//! Slots for deleted, renamed, or moved paths are dropped by the filesystem
//! commands. The cache is bounded: at most [`MAX_CACHED_DATABASES`] paths
//! retain entity lists (least recently used are evicted).

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use chess_browser_core::{EventEntry, PlayerEntry};

/// How many database paths may retain memoized entity lists.
const MAX_CACHED_DATABASES: usize = 8;

/// What is currently memoized for one database path. `estimated_bytes` is a
/// heap approximation (string bytes plus a per-entry allowance for headers,
/// counts, and allocator overhead), surfaced with a "~" in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntityCacheInfo {
    pub players_cached: bool,
    pub events_cached: bool,
    pub player_entries: usize,
    pub event_entries: usize,
    pub estimated_bytes: u64,
}

const PLAYER_ENTRY_BYTES: u64 = 32;
const EVENT_ENTRY_BYTES: u64 = 40;

fn players_bytes(entries: &[PlayerEntry]) -> u64 {
    entries
        .iter()
        .map(|entry| entry.name.len() as u64 + PLAYER_ENTRY_BYTES)
        .sum()
}

fn events_bytes(entries: &[EventEntry]) -> u64 {
    entries
        .iter()
        .map(|entry| entry.name.len() as u64 + EVENT_ENTRY_BYTES)
        .sum()
}

#[derive(Clone, Default)]
struct EntityCacheSlot {
    metadata_mtime: Option<SystemTime>,
    players: Option<Arc<Vec<PlayerEntry>>>,
    events: Option<Arc<Vec<EventEntry>>>,
}

#[derive(Default)]
struct Inner {
    slots: HashMap<String, EntityCacheSlot>,
    /// Recency order for eviction; least recently used first.
    order: Vec<String>,
}

/// Shared, LRU-bounded store of per-database player/event lists.
#[derive(Default)]
pub struct EntityCache {
    inner: Mutex<Inner>,
}

fn metadata_mtime(path: &str) -> Option<SystemTime> {
    std::fs::metadata(Path::new(path).join("metadata.db"))
        .and_then(|metadata| metadata.modified())
        .ok()
}

/// True when `key` is `root` itself or lives underneath it. Database paths
/// are normalized to forward slashes before they reach this cache.
fn is_within(key: &str, root: &str) -> bool {
    key == root
        || key.starts_with(&format!("{root}/"))
        || key.starts_with(&format!("{root}\\"))
}

impl EntityCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Drops every entry; called whenever any mutating command bumps the app
    /// generation. Mutations are rare relative to reads, so clearing all
    /// paths keeps invalidation simple and airtight.
    pub fn clear(&self) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.slots.clear();
            inner.order.clear();
        }
    }

    /// Reports what is stored for `path`. Stale slots (mtime mismatch) are
    /// included: they still occupy memory until refilled or dropped.
    pub fn info(&self, path: &str) -> Option<EntityCacheInfo> {
        let inner = self.inner.lock().ok()?;
        let slot = inner.slots.get(path)?;
        let player_entries = slot.players.as_ref().map_or(0, |v| v.len());
        let event_entries = slot.events.as_ref().map_or(0, |v| v.len());
        Some(EntityCacheInfo {
            players_cached: slot.players.is_some(),
            events_cached: slot.events.is_some(),
            player_entries,
            event_entries,
            estimated_bytes: slot
                .players
                .as_ref()
                .map_or(0, |entries| players_bytes(entries))
                + slot
                    .events
                    .as_ref()
                    .map_or(0, |entries| events_bytes(entries)),
        })
    }

    /// Drops entries for `roots` including anything nested underneath them
    /// (a moved or renamed folder changes every database path below it).
    pub fn drop_paths(&self, roots: &[String]) {
        let Ok(mut inner) = self.inner.lock() else {
            return;
        };
        let stale: Vec<String> = inner
            .slots
            .keys()
            .filter(|key| roots.iter().any(|root| is_within(key, root)))
            .cloned()
            .collect();
        for key in &stale {
            inner.slots.remove(key);
        }
        inner.order.retain(|key| !stale.contains(key));
    }

    pub fn cached_players(&self, path: &str) -> Option<Arc<Vec<PlayerEntry>>> {
        self.lookup(path)?.players.clone()
    }

    pub fn cached_events(&self, path: &str) -> Option<Arc<Vec<EventEntry>>> {
        self.lookup(path)?.events.clone()
    }

    pub fn store_players(&self, path: &str, entries: Arc<Vec<PlayerEntry>>) {
        self.store(path, |slot| slot.players = Some(entries));
    }

    pub fn store_events(&self, path: &str, entries: Arc<Vec<EventEntry>>) {
        self.store(path, |slot| slot.events = Some(entries));
    }

    /// Returns the slot for `path` when its `metadata.db` mtime still matches
    /// what was recorded at fill time, refreshing recency on the way out.
    fn lookup(&self, path: &str) -> Option<EntityCacheSlot> {
        let mut inner = self.inner.lock().ok()?;
        // Clone before the recency bookkeeping below so the slots map is not
        // borrowed across the `order` mutation.
        let slot = inner.slots.get(path)?.clone();
        if slot.metadata_mtime != metadata_mtime(path) {
            return None;
        }
        if let Some(position) = inner.order.iter().position(|key| key == path) {
            inner.order.remove(position);
        }
        inner.order.push(path.to_string());
        Some(slot)
    }

    fn store(&self, path: &str, fill: impl FnOnce(&mut EntityCacheSlot)) {
        let Ok(mut inner) = self.inner.lock() else {
            return;
        };
        let path = path.to_string();
        let slot = inner.slots.entry(path.clone()).or_default();
        fill(slot);
        slot.metadata_mtime = metadata_mtime(&path);
        if let Some(position) = inner.order.iter().position(|key| key == &path) {
            inner.order.remove(position);
        }
        inner.order.push(path.clone());
        while inner.slots.len() > MAX_CACHED_DATABASES {
            let Some(victim) = inner.order.first() else {
                break;
            };
            let victim = victim.clone();
            inner.order.remove(0);
            // The victim can only be the freshly stored path when every
            // other entry vanished already; removing it anyway would make
            // the cache thrash, so keep it in that case.
            if victim != path {
                inner.slots.remove(&victim);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str) -> PlayerEntry {
        PlayerEntry {
            name: name.to_string(),
            games: 1,
        }
    }

    #[test]
    fn stores_and_drops_by_path_subtree() {
        let cache = EntityCache::new();
        cache.store_players(
            "/data/openings.cbdb",
            Arc::new(vec![entry("Alice")]),
        );
        assert!(cache.cached_players("/data/openings.cbdb").is_some());

        // Dropping a parent folder also drops databases underneath it.
        cache.drop_paths(&["/data".to_string()]);
        assert!(cache.cached_players("/data/openings.cbdb").is_none());
    }

    #[test]
    fn evicts_least_recently_used_paths() {
        let cache = EntityCache::new();
        for index in 0..MAX_CACHED_DATABASES {
            cache.store_players(
                &format!("/db/{index}.cbdb"),
                Arc::new(vec![entry("A")]),
            );
        }
        // Touch the oldest entry so the newest becomes the victim.
        assert!(cache.cached_players("/db/0.cbdb").is_some());
        cache.store_players("/db/new.cbdb", Arc::new(vec![entry("B")]));

        assert!(cache.cached_players("/db/0.cbdb").is_some());
        assert!(cache.cached_players("/db/1.cbdb").is_none());
        assert_eq!(
            cache.inner.lock().unwrap().slots.len(),
            MAX_CACHED_DATABASES
        );
    }

    #[test]
    fn missing_metadata_file_never_serves_stale_entries() {
        let cache = EntityCache::new();
        let path = std::env::temp_dir().join("chess-browser-entity-cache-missing");
        let path = path.to_string_lossy().into_owned();
        cache.store_players(&path, Arc::new(vec![entry("Alice")]));
        // The directory does not exist, so the recorded mtime is None and the
        // lookup records None too — but any real database has a metadata.db,
        // whose appearance must invalidate the None-stamped entry.
        assert!(cache.cached_players(&path).is_some());
        let dir = std::path::PathBuf::from(&path);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("metadata.db"), b"x").unwrap();
        assert!(cache.cached_players(&path).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn clear_removes_everything() {
        let cache = EntityCache::new();
        cache.store_players("/a.cbdb", Arc::new(vec![entry("A")]));
        cache.store_events(
            "/b.cbdb",
            Arc::new(vec![EventEntry {
                name: "Zürich".into(),
                games: 2,
                year_from: None,
                year_to: None,
            }]),
        );
        cache.clear();
        assert!(cache.cached_players("/a.cbdb").is_none());
        assert!(cache.cached_events("/b.cbdb").is_none());
    }

    #[test]
    fn info_reports_counts_bytes_and_flags() {
        let cache = EntityCache::new();
        assert_eq!(cache.info("/missing.cbdb"), None);

        cache.store_players(
            "/db/info.cbdb",
            Arc::new(vec![entry("Kasparov"), entry("Karpov")]),
        );
        let info = cache.info("/db/info.cbdb").expect("info after players");
        assert!(info.players_cached);
        assert!(!info.events_cached);
        assert_eq!(info.player_entries, 2);
        assert_eq!(info.event_entries, 0);
        assert_eq!(
            info.estimated_bytes,
            ("Kasparov".len() + "Karpov".len()) as u64 + 2 * PLAYER_ENTRY_BYTES
        );

        cache.drop_paths(&["/db/info.cbdb".to_string()]);
        assert_eq!(cache.info("/db/info.cbdb"), None);
    }
}
