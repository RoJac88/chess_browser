//! `games.facts`: the per-game facts that aggregations read for millions of
//! games at a time (soft-delete flag, result, both Elos, year), as one
//! fixed-width row per game id. The opening explorer looks rows up by id
//! instead of querying SQLite for every game that reached a position.
//!
//! The file is derived from `metadata.db` and never authoritative: anything
//! wrong with it (missing, stale, unreadable) means "rebuild" or "ask SQLite
//! instead", never an error for the user.
//!
//! ```text
//! [32-byte v4 header]   component GAME_FACTS, unsealed (patched in place)
//! [generation u64]      the `facts.gen` value the rows reflect
//! [rows u64]            game ids covered: 0 .. rows
//! rows × 8 bytes        white Elo u16, black Elo u16, year u16 (0 = none),
//!                       result u8, flags u8
//! ```
//!
//! Validity: SQLite triggers (see `MetadataDb::migrate`) bump the
//! `facts.gen` setting whenever a row's id, deletion flag, result, Elos or
//! year changes, or a row is deleted. Rows are only ever appended above the
//! highest id, so inserts need no trigger: the file is current when its
//! generation equals the setting and it covers every id, and an outdated
//! row count is fixed by appending the missing rows.
//!
//! Writers (holding the exclusive database lock) patch the rows they
//! changed right after their SQLite commit, so routine edits never force a
//! rebuild; anything they do not patch is caught by the generation check.

use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use fs2::FileExt;
use memmap2::Mmap;

use crate::metadata_db::{BookGameMeta, MetadataDb};
use crate::types::GameResult;
use crate::{ChessBrowserError, Result, format};

pub(crate) const FILE_NAME: &str = "games.facts";
const LOCK_NAME: &str = "games.facts.lock";
const PREFIX: usize = format::HEADER_SIZE + 16;
const ROW: usize = 8;

const FLAG_PRESENT: u8 = 1;
const FLAG_DELETED: u8 = 2;

/// One game's facts as stored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Fact {
    /// 0 when unrated.
    pub white_elo: u16,
    pub black_elo: u16,
    /// 0 when unknown.
    pub year: u16,
    /// The `metadata.result` code: 1 white wins, 2 black wins, 3 draw;
    /// 0 when NULL, 4 for any other value.
    pub result: u8,
    flags: u8,
}

impl Fact {
    /// Builds a row from the raw SQLite columns.
    pub(crate) fn from_columns(
        deleted: bool,
        result: Option<i64>,
        white_elo: Option<i64>,
        black_elo: Option<i64>,
        year: Option<i64>,
    ) -> Self {
        let clamp =
            |value: Option<i64>| value.map_or(0, |v| v.clamp(0, i64::from(u16::MAX)) as u16);
        Self {
            white_elo: clamp(white_elo),
            black_elo: clamp(black_elo),
            year: clamp(year),
            result: match result {
                None => 0,
                Some(code @ 1..=3) => code as u8,
                Some(_) => 4,
            },
            flags: FLAG_PRESENT | if deleted { FLAG_DELETED } else { 0 },
        }
    }

    fn encode(self) -> [u8; ROW] {
        let mut out = [0u8; ROW];
        out[0..2].copy_from_slice(&self.white_elo.to_le_bytes());
        out[2..4].copy_from_slice(&self.black_elo.to_le_bytes());
        out[4..6].copy_from_slice(&self.year.to_le_bytes());
        out[6] = self.result;
        out[7] = self.flags;
        out
    }

    fn decode(raw: &[u8]) -> Self {
        Self {
            white_elo: u16::from_le_bytes([raw[0], raw[1]]),
            black_elo: u16::from_le_bytes([raw[2], raw[3]]),
            year: u16::from_le_bytes([raw[4], raw[5]]),
            result: raw[6],
            flags: raw[7],
        }
    }

    /// The book's view of the row; `None` for ids without a metadata row.
    pub(crate) fn book_meta(self) -> Option<BookGameMeta> {
        if self.flags & FLAG_PRESENT == 0 {
            return None;
        }
        let elo = |value: u16| (value != 0).then_some(value);
        Some(BookGameMeta {
            deleted: self.flags & FLAG_DELETED != 0,
            result: match self.result {
                0 => None,
                1 => Some(GameResult::WhiteWins),
                2 => Some(GameResult::BlackWins),
                3 => Some(GameResult::Draw),
                _ => Some(GameResult::Unknown),
            },
            white_elo: elo(self.white_elo),
            black_elo: elo(self.black_elo),
        })
    }
}

fn file_path(db_path: &Path) -> PathBuf {
    db_path.join(FILE_NAME)
}

/// A mapped, current facts file.
pub(crate) struct Facts {
    map: Mmap,
    rows: u64,
}

impl Facts {
    /// The facts of game `id`; `None` past the covered ids.
    pub(crate) fn get(&self, id: u32) -> Option<Fact> {
        if u64::from(id) >= self.rows {
            return None;
        }
        let at = PREFIX + id as usize * ROW;
        Some(Fact::decode(&self.map[at..at + ROW]))
    }
}

/// `(generation, rows)` from a facts file's prefix, after checking its
/// header; `None` for anything this build cannot trust (missing, short,
/// other component or version, a length that disagrees with the rows).
fn read_prefix(file: &mut File) -> Option<(u64, u64)> {
    let len = file.metadata().ok()?.len();
    let mut prefix = [0u8; PREFIX];
    file.seek(SeekFrom::Start(0)).ok()?;
    file.read_exact(&mut prefix).ok()?;
    let header = format::Header::decode(prefix[..format::HEADER_SIZE].try_into().unwrap()).ok()?;
    if header.component_id != format::component::GAME_FACTS || header.ensure_current().is_err() {
        return None;
    }
    let generation = u64::from_le_bytes(prefix[32..40].try_into().unwrap());
    let rows = u64::from_le_bytes(prefix[40..48].try_into().unwrap());
    let needed = rows.checked_mul(ROW as u64)?.checked_add(PREFIX as u64)?;
    (len >= needed).then_some((generation, rows))
}

fn write_prefix(file: &mut File, generation: u64, rows: u64) -> Result<()> {
    let mut prefix = [0u8; PREFIX];
    prefix[..format::HEADER_SIZE]
        .copy_from_slice(&format::Header::new(format::component::GAME_FACTS).encode());
    prefix[32..40].copy_from_slice(&generation.to_le_bytes());
    prefix[40..48].copy_from_slice(&rows.to_le_bytes());
    file.seek(SeekFrom::Start(0))?;
    file.write_all(&prefix)?;
    Ok(())
}

/// The generation the facts file reflects, when it matches the live one;
/// writers capture it before a change so [`patch`] knows the rows they did
/// not touch are still right.
pub(crate) fn current_generation(db_path: &Path, metadata: &MetadataDb) -> Option<u64> {
    let live = metadata.facts_generation().ok()??;
    let mut file = File::open(file_path(db_path)).ok()?;
    let (generation, _) = read_prefix(&mut file)?;
    (generation == live).then_some(generation)
}

/// Opens the facts for reading, first rebuilding them when stale or
/// appending rows for games added since they were written. Serialized
/// across processes by a lock file; concurrent readers wait for one
/// builder instead of duplicating the work.
pub(crate) fn open(db_path: &Path, metadata: &MetadataDb) -> Result<Facts> {
    if let Some(facts) = open_if_current(db_path, metadata)? {
        return Ok(facts);
    }
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(db_path.join(LOCK_NAME))?;
    lock.lock_exclusive()?;
    // Another process may have finished the work while we waited.
    if let Some(facts) = open_if_current(db_path, metadata)? {
        return Ok(facts);
    }
    let live = metadata
        .facts_generation()?
        .ok_or_else(|| ChessBrowserError::Other("facts generation is not recorded".into()))?;
    let stored = File::open(file_path(db_path))
        .ok()
        .and_then(|mut file| read_prefix(&mut file));
    match stored {
        Some((generation, rows)) if generation == live => extend(db_path, metadata, rows)?,
        _ => rebuild(db_path, metadata)?,
    }
    drop(lock);
    open_if_current(db_path, metadata)?
        .ok_or_else(|| ChessBrowserError::Other("facts changed while they were rebuilt".into()))
}

fn open_if_current(db_path: &Path, metadata: &MetadataDb) -> Result<Option<Facts>> {
    let Some(live) = metadata.facts_generation()? else {
        return Ok(None);
    };
    let next_id = metadata.next_game_id()?;
    let Ok(mut file) = File::open(file_path(db_path)) else {
        return Ok(None);
    };
    let Some((generation, rows)) = read_prefix(&mut file) else {
        return Ok(None);
    };
    if generation != live || rows < next_id {
        return Ok(None);
    }
    // Safety: the file changes only by appends past `rows`, in-place
    // patches by writers (who hold the exclusive database lock, so no
    // reader is mapping it) and atomic replacement by rename.
    let map = unsafe { Mmap::map(&file) }?;
    if (map.len() as u64) < PREFIX as u64 + rows * ROW as u64 {
        return Ok(None);
    }
    Ok(Some(Facts { map, rows }))
}

/// Rewrites the whole file from `metadata.db` (temp file and rename).
pub(crate) fn rebuild(db_path: &Path, metadata: &MetadataDb) -> Result<()> {
    let tmp = db_path.join(format!("{FILE_NAME}.tmp"));
    let result = (|| {
        let mut out = BufWriter::new(File::create(&tmp)?);
        out.write_all(&[0u8; PREFIX])?;
        let mut next = 0u32;
        let generation = metadata.facts_rows_from(0, |id, fact| {
            while next < id {
                out.write_all(&Fact::default().encode())?;
                next += 1;
            }
            out.write_all(&fact.encode())?;
            next = id + 1;
            Ok(())
        })?;
        let generation = generation
            .ok_or_else(|| ChessBrowserError::Other("facts generation is not recorded".into()))?;
        let mut file = out
            .into_inner()
            .map_err(|e| ChessBrowserError::Io(e.into_error()))?;
        write_prefix(&mut file, generation, u64::from(next))?;
        file.sync_data()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
        return result;
    }
    fs::rename(&tmp, file_path(db_path))?;
    Ok(())
}

/// Appends rows for the ids from `rows` up, when the generation still
/// matches. A crash before the prefix update leaves extra bytes past the
/// recorded rows, which the next append overwrites.
fn extend(db_path: &Path, metadata: &MetadataDb, rows: u64) -> Result<()> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(file_path(db_path))?;
    let from = u32::try_from(rows)
        .map_err(|_| ChessBrowserError::Other("facts file is too long".into()))?;
    file.set_len(PREFIX as u64 + rows * ROW as u64)?;
    file.seek(SeekFrom::End(0))?;
    let mut out = BufWriter::new(file);
    let mut next = from;
    let generation = metadata.facts_rows_from(from, |id, fact| {
        while next < id {
            out.write_all(&Fact::default().encode())?;
            next += 1;
        }
        out.write_all(&fact.encode())?;
        next = id + 1;
        Ok(())
    })?;
    let mut file = out
        .into_inner()
        .map_err(|e| ChessBrowserError::Io(e.into_error()))?;
    file.sync_data()?;
    match generation {
        // A change landed between the checks: leave the rows unclaimed
        // and let the next open rebuild.
        Some(live) if read_prefix(&mut file).is_some_and(|(stored, _)| stored == live) => {
            write_prefix(&mut file, live, u64::from(next))?;
            file.sync_data()?;
        }
        _ => {}
    }
    Ok(())
}

/// Brings the rows of `ids` up to date after a writer changed them, then
/// stamps the file with the new generation. `before` is the generation
/// [`current_generation`] returned before the change; when the file was
/// not current then, or anything fails, the file is left for a lazy
/// rebuild. Ids past the file's rows are left to [`extend`]. Callers hold
/// the exclusive database lock.
pub(crate) fn patch(db_path: &Path, metadata: &MetadataDb, before: Option<u64>, ids: &[u32]) {
    let Some(before) = before else {
        return;
    };
    let _ = (|| -> Result<()> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(file_path(db_path))?;
        let Some((generation, rows)) = read_prefix(&mut file) else {
            return Ok(());
        };
        let Some(live) = metadata.facts_generation()? else {
            return Ok(());
        };
        if generation != before {
            return Ok(());
        }
        let wanted: Vec<u32> = ids
            .iter()
            .copied()
            .filter(|&id| u64::from(id) < rows)
            .collect();
        let mut fresh = metadata.facts_rows_for(&wanted)?;
        for &id in &wanted {
            // An id without a metadata row reads as absent.
            let fact = fresh.remove(&id).unwrap_or_default();
            file.seek(SeekFrom::Start(PREFIX as u64 + u64::from(id) * ROW as u64))?;
            file.write_all(&fact.encode())?;
        }
        file.sync_data()?;
        write_prefix(&mut file, live, rows)?;
        file.sync_data()?;
        Ok(())
    })();
}

/// Removes the facts file (purge and similar rewrites make every row
/// stale; the next reader rebuilds it).
pub(crate) fn remove(db_path: &Path) {
    let _ = fs::remove_file(file_path(db_path));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fact_rows_roundtrip_and_map_to_book_meta() {
        let fact = Fact::from_columns(true, Some(3), Some(2810), None, Some(1999));
        assert_eq!(Fact::decode(&fact.encode()), fact);
        let meta = fact.book_meta().unwrap();
        assert!(meta.deleted);
        assert_eq!(meta.result, Some(GameResult::Draw));
        assert_eq!(meta.white_elo, Some(2810));
        assert_eq!(meta.black_elo, None);

        let odd = Fact::from_columns(false, Some(9), Some(-5), Some(100_000), None);
        let meta = odd.book_meta().unwrap();
        assert!(!meta.deleted);
        assert_eq!(meta.result, Some(GameResult::Unknown));
        assert_eq!(meta.white_elo, None);
        assert_eq!(meta.black_elo, Some(u16::MAX));
        assert_eq!(
            Fact::from_columns(false, None, None, None, None)
                .book_meta()
                .unwrap()
                .result,
            None
        );

        assert!(Fact::default().book_meta().is_none());
    }
}
