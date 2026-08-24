//! Incremental position/mask index maintenance.
//!
//! A mainline edit cannot update the affected game's postings in place
//! (segments are immutable), but it does not need a full rebuild either:
//!
//! * the edited game id is appended to **`index_dirty_ids`** and to
//!   **`index_tombstones`**;
//! * queries drop tombstoned postings while streaming results, so stale
//!   positions disappear immediately;
//! * the next board search replays **only the dirty games** and appends
//!   their fresh postings as a new delta segment, then clears the dirty
//!   list;
//! * the next successful segment **compaction** physically removes
//!   tombstoned postings and clears the tombstone file.
//!
//! When the pending list grows past `max(10_000, games/10)` the incremental
//! path defers to a classic full rebuild, which is cheaper than unbounded
//! tombstone filtering over millions of games.

use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use crate::position_index::{read_varint, write_varint};

pub(crate) const DIRTY_IDS_FILE: &str = "index_dirty_ids";
pub(crate) const TOMBSTONES_FILE: &str = "index_tombstones";

/// Minimum pending-edit count before falling back to a full rebuild.
const MIN_FULL_REBUILD_THRESHOLD: u64 = 10_000;

fn path_for(db_path: &Path, name: &str) -> PathBuf {
    db_path.join(name)
}

/// Reads an ascending, delta-varint encoded id list. Missing file = empty.
pub(crate) fn read_list(db_path: &Path, name: &str) -> crate::Result<Vec<u32>> {
    let path = path_for(db_path, name);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let mut file = BufReader::new(File::open(&path)?);
    let mut out = Vec::new();
    let mut prev: Option<u32> = None;
    loop {
        match read_varint(&mut file) {
            Ok(delta) => {
                let id = prev.map_or(delta, |p| p.wrapping_add(delta));
                prev = Some(id);
                out.push(id);
            }
            Err(crate::ChessBrowserError::Io(e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

/// Writes an id list (sorted ascending, delta-varint encoded).
pub(crate) fn write_list(db_path: &Path, name: &str, ids: &[u32]) -> crate::Result<()> {
    let tmp = path_for(db_path, name).with_extension("tmp");
    let mut file = BufWriter::new(File::create(&tmp)?);
    let mut prev: Option<u32> = None;
    for &id in ids {
        let written = match prev {
            None => write_varint(&mut file, id)?,
            Some(p) => write_varint(&mut file, id - p)?,
        };
        let _ = written;
        prev = Some(id);
    }
    file.flush()?;
    file.get_ref().sync_data()?;
    drop(file);
    std::fs::rename(&tmp, path_for(db_path, name))?;
    Ok(())
}

pub(crate) fn remove_list(db_path: &Path, name: &str) {
    let _ = std::fs::remove_file(path_for(db_path, name));
}

/// Adds ids to a list, keeping it sorted and unique, atomically.
pub(crate) fn add_to_list(db_path: &Path, name: &str, new_ids: &[u32]) -> crate::Result<()> {
    if new_ids.is_empty() {
        return Ok(());
    }
    let mut all = read_list(db_path, name)?;
    all.extend_from_slice(new_ids);
    all.sort_unstable();
    all.dedup();
    write_list(db_path, name, &all)
}

/// True when at least one game awaits incremental re-indexing.
pub(crate) fn has_pending(db_path: &Path) -> bool {
    path_for(db_path, DIRTY_IDS_FILE).exists()
}

/// Full-rebuild threshold for the given total game count.
pub(crate) fn exceeds_threshold(pending: usize, games_total: u64) -> bool {
    let threshold = MIN_FULL_REBUILD_THRESHOLD.max(games_total / 10);
    pending as u64 > threshold
}

/// Sentinel "valid from no existing segment" — a freshly edited game is
/// hidden everywhere until its delta postings land in a known segment.
pub(crate) const VALID_FROM_NONE: u32 = u32::MAX;

/// The tombstone map for query-time filtering (`game_id -> first segment
/// whose postings are authoritative`), or `None` when nothing is
/// tombstoned (the overwhelmingly common case — zero overhead).
pub(crate) fn tombstone_map(
    db_path: &Path,
) -> crate::Result<Option<std::collections::HashMap<u32, u32>>> {
    if !path_for(db_path, TOMBSTONES_FILE).exists() {
        return Ok(None);
    }
    let entries = read_tombstones(db_path)?;
    Ok(Some(entries.into_iter().collect()))
}

/// Tombstone entries as `(game_id, valid_from_segment)` pairs, ascending.
pub(crate) fn read_tombstones(db_path: &Path) -> crate::Result<Vec<(u32, u32)>> {
    let path = path_for(db_path, TOMBSTONES_FILE);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let mut file = BufReader::new(File::open(&path)?);
    let mut out = Vec::new();
    let mut prev: Option<u32> = None;
    loop {
        let raw = match read_varint(&mut file) {
            Ok(v) => v,
            Err(crate::ChessBrowserError::Io(e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(e) => return Err(e),
        };
        let id = prev.map_or(raw, |p| p.wrapping_add(raw));
        prev = Some(id);
        let valid_from = match read_varint(&mut file) {
            Ok(v) => v,
            Err(crate::ChessBrowserError::Io(e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break; // torn tail: ignore the dangling id
            }
            Err(e) => return Err(e),
        };
        out.push((id, valid_from));
    }
    Ok(out)
}

/// Writes the full tombstone list back.
pub(crate) fn write_tombstones(db_path: &Path, entries: &[(u32, u32)]) -> crate::Result<()> {
    let tmp = path_for(db_path, TOMBSTONES_FILE).with_extension("tmp");
    let mut file = BufWriter::new(File::create(&tmp)?);
    let mut prev: Option<u32> = None;
    for &(id, valid_from) in entries {
        let _ = match prev {
            None => write_varint(&mut file, id),
            Some(p) => write_varint(&mut file, id - p),
        }?;
        write_varint(&mut file, valid_from)?;
        prev = Some(id);
    }
    file.flush()?;
    file.get_ref().sync_data()?;
    drop(file);
    std::fs::rename(&tmp, path_for(db_path, TOMBSTONES_FILE))?;
    Ok(())
}

/// Records `ids` as fully invalid (no segment may serve them yet).
pub(crate) fn tombstone_ids(db_path: &Path, ids: &[u32]) -> crate::Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let mut entries = read_tombstones(db_path)?;
    for &id in ids {
        match entries.binary_search_by_key(&id, |&(e, _)| e) {
            Ok(pos) => entries[pos].1 = VALID_FROM_NONE,
            Err(pos) => entries.insert(pos, (id, VALID_FROM_NONE)),
        }
    }
    write_tombstones(db_path, &entries)
}

/// After delta appends: entries for `updates` move from "invalid
/// everywhere" to "authoritative starting at `new_segment`".
pub(crate) fn promote_tombstones(
    db_path: &Path,
    updates: &[(u32, u32)], // (game_id, new_segment)
) -> crate::Result<()> {
    if updates.is_empty() {
        return Ok(());
    }
    let mut entries = read_tombstones(db_path)?;
    for &(id, seg) in updates {
        match entries.binary_search_by_key(&id, |&(e, _)| e) {
            Ok(pos) => {
                if entries[pos].1 == VALID_FROM_NONE || entries[pos].1 < seg {
                    entries[pos].1 = seg;
                }
            }
            Err(_) => { /* not tombstoned; nothing to do */ }
        }
    }
    write_tombstones(db_path, &entries)
}

/// Iterator adapter dropping tombstoned postings from a result stream.
pub(crate) struct FilteredPostings<
    I: Iterator<Item = crate::Result<crate::position_index::PositionPosting>>,
> {
    inner: I,
    skip: Option<std::collections::HashMap<u32, u32>>,
}

impl<I> FilteredPostings<I>
where
    I: Iterator<Item = crate::Result<crate::position_index::PositionPosting>>,
{
    pub(crate) fn new(inner: I, skip: Option<std::collections::HashMap<u32, u32>>) -> Self {
        Self { inner, skip }
    }
}

impl<I> Iterator for FilteredPostings<I>
where
    I: Iterator<Item = crate::Result<crate::position_index::PositionPosting>>,
{
    type Item = crate::Result<crate::position_index::PositionPosting>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            match self.inner.next()? {
                Ok(posting) => {
                    let keep = self.skip.as_ref().is_none_or(|map| {
                        map.get(&posting.game_id.0)
                            .is_none_or(|&valid_from| posting.segment >= valid_from)
                    });
                    if keep {
                        return Some(Ok(posting));
                    }
                }
                Err(e) => return Some(Err(e)),
            }
        }
    }
}

/// Iterator adapter dropping tombstoned game ids from a mask id stream.
/// Items are `(segment_id, game_id)`; an entry `game_id -> valid_from`
/// in the tombstone map drops ids read from segments older than
/// `valid_from`, so delta-segment postings survive their own tombstone.
pub(crate) struct FilteredIds<I: Iterator<Item = crate::Result<(u32, u32)>>> {
    inner: I,
    skip: Option<std::collections::HashMap<u32, u32>>,
}

impl<I> FilteredIds<I>
where
    I: Iterator<Item = crate::Result<(u32, u32)>>,
{
    pub(crate) fn new(inner: I, skip: Option<std::collections::HashMap<u32, u32>>) -> Self {
        Self { inner, skip }
    }
}

impl<I> Iterator for FilteredIds<I>
where
    I: Iterator<Item = crate::Result<(u32, u32)>>,
{
    type Item = crate::Result<(u32, u32)>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            match self.inner.next()? {
                Ok((segment, id)) => {
                    let keep = self.skip.as_ref().is_none_or(|map| {
                        map.get(&id).is_none_or(|&valid_from| segment >= valid_from)
                    });
                    if keep {
                        return Some(Ok((segment, id)));
                    }
                }
                Err(e) => return Some(Err(e)),
            }
        }
    }
}

/// Removes both maintenance lists (used after full rebuilds that make them
/// meaningless).
pub(crate) fn clear_all(db_path: &Path) {
    remove_list(db_path, DIRTY_IDS_FILE);
    remove_list(db_path, TOMBSTONES_FILE);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> PathBuf {
        static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join("chess_browser_idx_maint_test");
        std::fs::create_dir_all(&dir).unwrap();
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let path = dir.join(format!("d_{n}"));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn lists_roundtrip_and_dedup_across_appends() {
        let dir = temp_dir();
        assert!(read_list(&dir, DIRTY_IDS_FILE).unwrap().is_empty());

        add_to_list(&dir, DIRTY_IDS_FILE, &[7, 3, 100_000]).unwrap();
        add_to_list(&dir, DIRTY_IDS_FILE, &[3, 42]).unwrap();

        assert_eq!(
            read_list(&dir, DIRTY_IDS_FILE).unwrap(),
            vec![3, 7, 42, 100_000]
        );

        remove_list(&dir, DIRTY_IDS_FILE);
        assert!(read_list(&dir, DIRTY_IDS_FILE).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tombstone_generations_roundtrip() {
        let dir = temp_dir();
        assert!(tombstone_map(&dir).unwrap().is_none());

        tombstone_ids(&dir, &[9, 4]).unwrap();
        let map = tombstone_map(&dir).unwrap().unwrap();
        assert_eq!(map.get(&9), Some(&VALID_FROM_NONE));
        assert_eq!(map.get(&4), Some(&VALID_FROM_NONE));

        promote_tombstones(&dir, &[(9, 7)]).unwrap();
        let map = tombstone_map(&dir).unwrap().unwrap();
        assert_eq!(map.get(&9), Some(&7));
        assert_eq!(map.get(&4), Some(&VALID_FROM_NONE));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn thresholds_scale_with_database_size() {
        assert!(!exceeds_threshold(10_000, 0));
        assert!(exceeds_threshold(10_001, 0));
        assert!(!exceeds_threshold(50_000, 1_000_000)); // 10% = 100k
        assert!(exceeds_threshold(100_001, 1_000_000));
    }
}
