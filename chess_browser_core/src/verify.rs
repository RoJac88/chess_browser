//! Integrity verification of a database directory.
//!
//! Three levels, cheapest first:
//!
//! * **[`VerifyDepth::Structure`]** — headers of every binary file plus
//!   cross-file invariants of the games pair (entry CRCs, record offsets
//!   within `games.dat`). Cheap enough for `status` and the GUI properties
//!   tab.
//! * **[`VerifyDepth::Payloads`]** — additionally verifies sealed segment
//!   payload checksums (a full read of every index segment).
//! * **[`VerifyDepth::Records`]** — additionally decodes every game record
//!   `games.idx` points at, verifying its CRC against its game id (a full
//!   read of `games.dat`). This is what `--deep` means on the CLI.
//!
//! Verification never mutates the database.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use xxhash_rust::xxh3::{Xxh3, xxh3_64};

use crate::{
    ChessBrowserError, Result, format, position_index::IndexKind, position_index::PositionIndex,
};

/// How much verification work to perform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum VerifyDepth {
    /// Headers and cross-file structure only.
    Structure,
    /// Structure plus sealed segment payload checksums.
    Payloads,
    /// Payloads plus full decode of every game record.
    Records,
}

/// Outcome of checking one file.
#[derive(Debug, Clone, serde::Serialize)]
pub struct FileReport {
    /// Path relative to the database directory.
    pub path: String,
    pub ok: bool,
    /// Human-readable failure reason when `ok` is false.
    pub problem: Option<String>,
}

impl FileReport {
    fn ok(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            ok: true,
            problem: None,
        }
    }

    fn bad(path: impl Into<String>, problem: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            ok: false,
            problem: Some(problem.into()),
        }
    }
}

/// Full verification report.
#[derive(Debug, Clone, serde::Serialize)]
pub struct VerificationReport {
    pub files: Vec<FileReport>,
    /// Game records decoded during a deep pass (0 otherwise).
    pub records_checked: u64,
    /// Index entries inspected structurally.
    pub idx_entries_checked: u64,
}

impl VerificationReport {
    pub fn is_clean(&self) -> bool {
        self.files.iter().all(|f| f.ok)
    }

    /// Files that failed, as `(path, problem)` pairs.
    pub fn failures(&self) -> Vec<(&str, &str)> {
        self.files
            .iter()
            .filter(|f| !f.ok)
            .map(|f| (f.path.as_str(), f.problem.as_deref().unwrap_or("?")))
            .collect()
    }
}

/// Verifies the database at `db_path`.
///
/// Missing required components (`games.dat`, `games.idx`, `metadata.db`)
/// produce an error rather than a report; everything else is reported per
/// file so partial corruption stays visible.
pub fn verify(db_path: &Path, deep: bool) -> Result<VerificationReport> {
    let depth = if deep {
        VerifyDepth::Records
    } else {
        VerifyDepth::Payloads
    };
    verify_with(db_path, depth)
}

/// Verifies at an explicit depth (see [`VerifyDepth`]).
pub fn verify_with(db_path: &Path, depth: VerifyDepth) -> Result<VerificationReport> {
    verify_with_observer(db_path, depth, None, None)
}

/// Like [`verify_with`] but supports cooperative cancellation between work
/// units and reports [`OperationProgress`] updates as files are checked.
pub fn verify_with_observer(
    db_path: &Path,
    depth: VerifyDepth,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    mut progress: Option<&mut dyn FnMut(crate::OperationProgress)>,
) -> Result<VerificationReport> {
    use std::sync::atomic::Ordering;

    if !db_path.is_dir() {
        return Err(ChessBrowserError::Other(format!(
            "Database does not exist: {}",
            db_path.display()
        )));
    }

    let cancelled = || cancel.is_some_and(|flag| flag.load(Ordering::Relaxed));

    let mut files = Vec::new();
    let mut records_checked = 0u64;
    let mut idx_entries_checked = 0u64;

    // ---- games pair ------------------------------------------------------
    if cancelled() {
        return Err(ChessBrowserError::Other("Operation cancelled".into()));
    }
    if let Some(progress) = progress.as_deref_mut() {
        progress(
            crate::OperationProgress::new("verify", "Checking games.dat")
                .with_counts(files.len() as u64, None),
        );
    }
    let dat_path = db_path.join("games.dat");

    let mut dat_file = File::open(&dat_path)?;
    files.push(match format::peek_header(&mut dat_file)? {
        format::RawHeader::Current(header)
            if header.component_id == format::component::STORAGE_DATA =>
        {
            match header.ensure_current() {
                Ok(()) => FileReport::ok("games.dat"),
                Err(e) => FileReport::bad("games.dat", version_problem(e)),
            }
        }
        format::RawHeader::Current(_) => FileReport::bad("games.dat", "unexpected component id"),
        format::RawHeader::Legacy { version } => FileReport::bad(
            "games.dat",
            format!("legacy format v{version}; run `migrate` first"),
        ),
    });

    // Records mode decodes every record; lower modes stop at index-entry
    // checksums and bounds.
    if cancelled() {
        return Err(ChessBrowserError::Other("Operation cancelled".into()));
    }
    if let Some(progress) = progress.as_deref_mut() {
        progress(
            crate::OperationProgress::new("verify", "Checking games.idx")
                .with_counts(files.len() as u64, None),
        );
    }
    match verify_games_index(db_path, &mut idx_entries_checked) {
        Ok(()) => files.push(FileReport::ok("games.idx")),
        Err(e) => files.push(FileReport::bad("games.idx", e.to_string())),
    }

    if depth == VerifyDepth::Records {
        if cancelled() {
            return Err(ChessBrowserError::Other("Operation cancelled".into()));
        }
        if let Some(progress) = progress.as_deref_mut() {
            progress(
                crate::OperationProgress::new("records", "Decoding game records")
                    .with_counts(0, Some(idx_entries_checked)),
            );
        }
        let outcome = verify_game_records(db_path, idx_entries_checked, cancel, &mut progress);
        match outcome {
            Ok(count) => records_checked += count,
            Err(e) => files.push(FileReport::bad("games.dat", e.to_string())),
        }
    }

    // ---- sealed games-pair checkpoint ------------------------------------
    if cancelled() {
        return Err(ChessBrowserError::Other("Operation cancelled".into()));
    }
    if crate::games_checkpoint::path(db_path).exists() {
        if let Some(progress) = progress.as_deref_mut() {
            progress(
                crate::OperationProgress::new("verify", "Checking games.ckp")
                    .with_counts(files.len() as u64, None),
            );
        }
        files.push(
            match crate::games_checkpoint::check(db_path, depth != VerifyDepth::Structure) {
                Ok(()) => FileReport::ok("games.ckp"),
                Err(e) => FileReport::bad("games.ckp", e.to_string()),
            },
        );
    }

    // ---- segment directories --------------------------------------------
    for (dir, kind, label) in [
        ("positions", IndexKind::Exact, "positions"),
        ("mask", IndexKind::Mask, "mask"),
    ] {
        if cancelled() {
            return Err(ChessBrowserError::Other("Operation cancelled".into()));
        }
        let subdir = db_path.join(dir);
        if !subdir.is_dir() {
            continue;
        }
        let index = match PositionIndex::open_existing(db_path, dir, kind) {
            Ok(index) => index,
            Err(e) => {
                files.push(FileReport::bad(dir, e.to_string()));
                continue;
            }
        };
        drop(index);

        // Collect segment paths upfront so per-file progress can be reported.
        let mut segments: Vec<std::path::PathBuf> = std::fs::read_dir(&subdir)?
            .filter_map(std::result::Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                let ext = path.extension().and_then(|e| e.to_str());
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                name.starts_with("seg_") && matches!(ext, Some("dat") | Some("idx"))
            })
            .collect();
        segments.sort();
        let segment_total = segments.len() as u64;
        for (seen, path) in segments.iter().enumerate() {
            if cancelled() {
                return Err(ChessBrowserError::Other("Operation cancelled".into()));
            }
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let rel = format!("{label}/{name}");
            if let Some(progress) = progress.as_deref_mut() {
                progress(
                    crate::OperationProgress::new("verify", format!("Checking {rel}"))
                        .with_counts(seen as u64, Some(segment_total)),
                );
            }
            files.push(
                match check_segment(path, kind, depth != VerifyDepth::Structure) {
                    Ok(()) => FileReport::ok(rel),
                    Err(e) => FileReport::bad(rel, e.to_string()),
                },
            );
        }
    }

    Ok(VerificationReport {
        files,
        records_checked,
        idx_entries_checked,
    })
}

/// Structural validation of `games.idx`: entry CRCs, record offsets inside
/// `games.dat`, size invariants. Offsets may come in any order: an edited
/// game's record sits wherever it was appended.
fn verify_games_index(db_path: &Path, idx_entries_checked: &mut u64) -> Result<()> {
    use crate::storage::IDX_ENTRY_SIZE;

    let idx_path = db_path.join("games.idx");
    let mut idx_file = File::open(&idx_path)?;
    let idx_header_len = match format::peek_header(&mut idx_file)? {
        format::RawHeader::Current(header) => {
            if header.component_id != format::component::STORAGE_INDEX {
                return Err(ChessBrowserError::InvalidFormat(
                    "unexpected component id".into(),
                ));
            }
            header.ensure_current().map_err(|e| ChessBrowserError::Other(version_problem(e)))?;
            format::HEADER_SIZE as u64
        }
        format::RawHeader::Legacy { version } => {
            return Err(ChessBrowserError::Other(format!(
                "legacy bare-entry index (format v{version}); run `migrate` first"
            )));
        }
    };

    let idx_len = std::fs::metadata(&idx_path)?.len();
    let payload = idx_len - idx_header_len;
    if payload % IDX_ENTRY_SIZE != 0 {
        return Err(ChessBrowserError::DatabaseCorrupt(format!(
            "index payload size {payload} is not a multiple of {IDX_ENTRY_SIZE}"
        )));
    }
    *idx_entries_checked += payload / IDX_ENTRY_SIZE;

    let mut reader = BufReader::new(File::open(&idx_path)?);
    reader.seek(SeekFrom::Start(idx_header_len))?;

    let dat_len = std::fs::metadata(db_path.join("games.dat"))?.len();
    let mut slot = 0u64;
    let mut entry = vec![0u8; IDX_ENTRY_SIZE as usize];
    loop {
        match reader.read_exact(&mut entry) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e.into()),
        }

        let stored_crc = u64::from_le_bytes(entry[16..24].try_into().unwrap());
        if xxh3_64(&entry[..16]) != stored_crc {
            return Err(ChessBrowserError::DatabaseCorrupt(format!(
                "entry {slot} failed its checksum"
            )));
        }
        let offset = u64::from_le_bytes(entry[0..8].try_into().unwrap());
        if offset < format::HEADER_SIZE as u64 || offset >= dat_len {
            return Err(ChessBrowserError::DatabaseCorrupt(format!(
                "entry {slot} points at offset {offset}, outside games.dat ({dat_len} bytes)"
            )));
        }
        slot += 1;
    }
    Ok(())
}

/// Report text for a component version this build cannot read.
fn version_problem(error: ChessBrowserError) -> String {
    match error {
        ChessBrowserError::IncompatibleVersion { found, supported } if found < supported => {
            format!("older format (v{found}, this build reads v{supported}); run `migrate` first")
        }
        ChessBrowserError::IncompatibleVersion { found, supported } => format!(
            "written by a newer build (v{found}, this build reads v{supported})"
        ),
        other => other.to_string(),
    }
}

/// Deep pass over `games.dat`: every record `games.idx` points at is read
/// and decoded, which verifies its CRC against its game id. Also checks
/// that the records fit in the file without overlapping in total. Returns
/// the record count. `records_total` (from the games.idx entry count)
/// calibrates progress; cancellation is checked between records.
fn verify_game_records(
    db_path: &Path,
    records_total: u64,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    progress: &mut Option<&mut dyn FnMut(crate::OperationProgress)>,
) -> Result<u64> {
    use std::sync::atomic::Ordering;

    let storage = crate::storage::Storage::open_existing(db_path)?;
    let mut records = storage.records(
        crate::types::CbdbGameId(0),
        crate::types::CbdbGameId(u32::MAX),
    )?;
    let mut count = 0u64;
    let mut record_bytes = 0u64;
    while let Some(record) = records.next() {
        record?;
        record_bytes += records.last_extent().1;
        count += 1;
        if count.is_multiple_of(1024) {
            if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                return Err(ChessBrowserError::Other("Operation cancelled".into()));
            }
            if let Some(progress) = progress.as_deref_mut() {
                progress(
                    crate::OperationProgress::new("records", "Decoding game records")
                        .with_counts(count, Some(records_total)),
                );
            }
        }
    }
    let payload = std::fs::metadata(db_path.join("games.dat"))?
        .len()
        .saturating_sub(format::HEADER_SIZE as u64);
    if record_bytes > payload {
        return Err(ChessBrowserError::DatabaseCorrupt(format!(
            "game records take {record_bytes} bytes but games.dat holds {payload}: \
             index entries share records"
        )));
    }
    Ok(count)
}

/// Validates one segment file: current header, and for sealed payloads a
/// full-stream checksum comparison.
fn check_segment(path: &Path, kind: IndexKind, hash_payload: bool) -> Result<()> {
    let mut file = File::open(path)?;
    let expected_component = kind.component();
    match format::peek_header(&mut file)? {
        format::RawHeader::Current(header) => {
            if header.component_id != expected_component {
                return Err(ChessBrowserError::InvalidFormat(format!(
                    "{} carries component id {}",
                    path.display(),
                    header.component_id
                )));
            }
            header.ensure_current()?;
            if header.is_sealed() && hash_payload {
                let mut hasher = Xxh3::new();
                let mut buf = [0u8; 64 * 1024];
                loop {
                    let n = file.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    hasher.update(&buf[..n]);
                }
                if hasher.digest() != header.payload_checksum {
                    return Err(ChessBrowserError::DatabaseCorrupt(format!(
                        "{} failed its sealed payload checksum",
                        path.display()
                    )));
                }
            }
            Ok(())
        }
        format::RawHeader::Legacy { version } => Err(ChessBrowserError::Other(format!(
            "{} uses legacy format v{}; run `migrate` first",
            path.display(),
            version
        ))),
    }
}

/// Cheap structure-only pass returning `(file, problem)` pairs; used by the
/// maintenance report and `status`. Missing required components are reported
/// as problems instead of hard errors.
pub(crate) fn structural_problems(db_path: &Path) -> Vec<(String, String)> {
    match verify_with(db_path, VerifyDepth::Structure) {
        Ok(report) => report
            .failures()
            .into_iter()
            .map(|(f, m)| (f.to_string(), m.to_string()))
            .collect(),
        Err(e) => vec![("<database>".to_string(), e.to_string())],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::path::PathBuf;

    fn build_db() -> PathBuf {
        static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join("chess_browser_verify_test");
        std::fs::create_dir_all(&dir).unwrap();
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let db_path = dir.join(format!("db_{n}"));
        let _ = std::fs::remove_dir_all(&db_path);

        let mut db = crate::Database::open(db_path.clone()).unwrap();
        let pgn = db_path.join("in.pgn");
        std::fs::write(
            &pgn,
            "[Event \"T\"]\n[White \"A\"]\n[Black \"B\"]\n[Result \"1-0\"]\n\n1. e4 e5 1-0\n",
        )
        .unwrap();
        db.ingest_pgn(&pgn).unwrap();
        db.close().unwrap();
        db_path
    }

    #[test]
    fn clean_database_verifies_at_both_levels() {
        let db_path = build_db();
        let report = verify(&db_path, false).unwrap();
        assert!(report.is_clean(), "{:?}", report.failures());
        assert_eq!(report.idx_entries_checked, 1);

        let deep = verify(&db_path, true).unwrap();
        assert!(deep.is_clean(), "{:?}", deep.failures());
        assert_eq!(deep.records_checked, 1);

        let _ = std::fs::remove_dir_all(&db_path);
    }

    /// Verifying a database whose index segments predate this build drops
    /// them like any open does, and must leave the index flagged for a
    /// rebuild rather than empty and "up to date" (searches would then
    /// silently find nothing).
    #[test]
    fn verify_flags_dropped_stale_segments_for_rebuild() {
        use crate::position_index::IndexKind;
        let db_path = build_db();
        assert!(!crate::Database::index_is_dirty(&db_path, IndexKind::Mask));
        let segment = std::fs::read_dir(db_path.join("mask"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| path.extension().is_some_and(|ext| ext == "idx"))
            .unwrap();
        let mut bytes = std::fs::read(&segment).unwrap();
        let head: &[u8; format::HEADER_SIZE] = bytes[..format::HEADER_SIZE].try_into().unwrap();
        let mut header = format::Header::decode(head).unwrap();
        header.component_version -= 1;
        bytes[..format::HEADER_SIZE].copy_from_slice(&header.encode());
        std::fs::write(&segment, bytes).unwrap();

        let report = verify(&db_path, false).unwrap();
        assert!(report.is_clean(), "{:?}", report.failures());
        assert!(!segment.exists());
        assert!(crate::Database::index_is_dirty(&db_path, IndexKind::Mask));
        assert!(!crate::Database::index_is_dirty(&db_path, IndexKind::Exact));

        // The next writer rebuilds it and searches find the game again.
        let mut db = crate::Database::open_writer(db_path.clone()).unwrap();
        let e4 = crate::types::MaskConstraint {
            piece: crate::types::PieceType::Pawn,
            color: crate::types::Color::White,
            square: crate::types::parse_square("e4").unwrap(),
        };
        assert!(!db.search_by_mask(&[e4]).unwrap().is_empty());
        drop(db);
        assert!(!crate::Database::index_is_dirty(&db_path, IndexKind::Mask));

        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn deep_verify_catches_flipped_record_byte() {
        let db_path = build_db();
        let dat = db_path.join("games.dat");
        let mut bytes = std::fs::read(&dat).unwrap();
        let mid = format::HEADER_SIZE + (bytes.len() - format::HEADER_SIZE) / 2;
        // Skip the record header fields so the payload itself flips.
        bytes[mid] ^= 0xFF;
        {
            let mut f = std::fs::OpenOptions::new().write(true).open(&dat).unwrap();
            f.seek(SeekFrom::Start(mid as u64)).unwrap();
            f.write_all(&bytes[mid..=mid]).unwrap();
        }

        // Structural level may pass; the deep level must fail.
        let deep = verify(&db_path, true).unwrap();
        assert!(!deep.is_clean());
        let failures = deep.failures();
        assert_eq!(failures[0].0, "games.dat");
        assert!(failures[0].1.contains("checksum"), "{}", failures[0].1);

        let _ = std::fs::remove_dir_all(&db_path);
    }
}
