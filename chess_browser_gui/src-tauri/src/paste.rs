use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use tauri_specta::Event;
use chess_browser_core::{
	CbdbGameId, ChessbaseDb, Database, ImportPhase, ImportProgress, PgnDatabase,
	is_chessbase_path,
};
use tauri::Manager;

use crate::dto::{
    CopyGamesPgnDto, GamesChangedDto, IngestReportDto, PasteOutcomeDto, PasteResolveDto,
    PasteSourceDto, PasteSourcesDto, TransferInspectionDto, TransferSourceDto,
};
use crate::error::{cmd_error, paste_error, task_panicked, CommandError};
use crate::tasks::GameTransferParams;

pub(crate) fn phase_work(phase: ImportPhase, completed: u64, file_games: u64) -> u64 {
    chess_browser_core::import_pipeline::transfer_units(phase, completed, file_games)
}

/// Outcome of CBH→PGN extraction: converted texts plus per-game skips as
/// `(record id, reason)`. Whole-database transfers must not abort on a
/// single undecodable/annotated game (skip-and-report); the caller merges
/// `skipped` into the ingest report.
pub(crate) struct CbhExtractOutcome {
    pub texts: Vec<String>,
    pub skipped: Vec<(usize, String)>,
    pub skipped_total: usize,
}

/// Cap on reported per-game CBH extraction errors per call so a badly
/// decoded database cannot blow up task DTOs / IPC payloads.
/// `skipped_total` still carries the exact count.
const MAX_CBH_EXTRACT_ERRORS: usize = 100;

fn chessbase_game_pgn_text(db: &ChessbaseDb, id: u32) -> Result<String, CommandError> {
    // Conversion (replay + Variant/FEN/SetUp tags) lives in the core so it
    // is testable without the Tauri crate.
    db.game_pgn_text(id).map_err(cmd_error)
}

fn chessbase_games_pgn_texts_outcome(
    db: &ChessbaseDb,
    ids: &[u32],
) -> Result<CbhExtractOutcome, CommandError> {
    let mut texts = Vec::with_capacity(ids.len());
    let mut skipped = Vec::new();
    let mut skipped_total = 0usize;
    for &id in ids {
        match chessbase_game_pgn_text(db, id) {
            Ok(pgn) => texts.push(pgn),
            Err(e) => {
                skipped_total += 1;
                if skipped.len() < MAX_CBH_EXTRACT_ERRORS {
                    skipped.push((id as usize, e.to_string()));
                }
            }
        }
    }
    Ok(CbhExtractOutcome {
        texts,
        skipped,
        skipped_total,
    })
}

fn chessbase_games_pgn_texts(path: &str, ids: &[u32]) -> Result<Vec<String>, CommandError> {
    // Best-effort wrapper for flows without a report channel (streaming
    // clipboard copies count successes via `for_each_game_text`). Flows
    // with an ingest report must use `chessbase_games_pgn_texts_outcome`
    // so skips are reported instead of silently dropped.
    let db = ChessbaseDb::open(Path::new(path)).map_err(cmd_error)?;
    chessbase_games_pgn_texts_outcome(&db, ids).map(|o| o.texts)
}

fn resolve_chessbase_ids(
    path: &str,
    selector: &crate::dto::GameSelectorDto,
) -> Result<Vec<u32>, CommandError> {
    use chess_browser_core::ListParams;
    let db = ChessbaseDb::open(Path::new(path)).map_err(cmd_error)?;
    match selector {
        crate::dto::GameSelectorDto::Ids { ids } => Ok(ids.clone()),
        crate::dto::GameSelectorDto::AllMatching { filter, exclude_ids } => {
            let empty_filter = crate::dto::FilterDto {
                player: None,
                white: None,
                black: None,
                ignore_colors: false,
                white_min_elo: None,
                white_max_elo: None,
                black_min_elo: None,
                black_max_elo: None,
                min_rating_diff: None,
                max_rating_diff: None,
                event: None,
                site: None,
                round: None,
                results: None,
                date_from: None,
                date_to: None,
                min_moves: None,
                max_moves: None,
                board_mode: None,
                board_fen: None,
                board_pieces: None,
            };
            let metadata = crate::dto::filter_to_metadata_query(
                filter.as_deref().unwrap_or(&empty_filter),
            );
            // Collect matching ids via paginated page_games
            let mut all_ids = Vec::new();
            let mut offset: u64 = 0;
            const LIMIT: u32 = 500;
            loop {
                let params = ListParams {
                    sort: "id",
                    descending: false,
                    offset,
                    limit: LIMIT,
                    include_total: true,
                };
                let (total, games) = match &db {
                    ChessbaseDb::Classic(c) => c.page_games(&metadata, params),
                };
                for g in games {
                    all_ids.push(g.id.0);
                }
                offset += LIMIT as u64;
                if offset >= total || (total == 0) {
                    break;
                }
                if all_ids.len() >= total as usize {
                    break;
                }
            }
            if !exclude_ids.is_empty() {
                let exclude: std::collections::HashSet<u32> = exclude_ids.iter().copied().collect();
                all_ids.retain(|id| !exclude.contains(id));
            }
            Ok(all_ids)
        }
    }
}

fn extract_game_texts(path: &str, format: &str, ids: &[u32]) -> Result<Vec<String>, CommandError> {
    if format == "pgn" {
        let db = PgnDatabase::open_existing(Path::new(path)).map_err(cmd_error)?;
        Ok(db.raw_games_text(ids))
    } else if format == "chessbase" {
        chessbase_games_pgn_texts(path, ids)
    } else {
        let db = Database::open_reader(Path::new(path).to_path_buf()).map_err(cmd_error)?;
        let game_ids = ids.iter().copied().map(CbdbGameId).collect::<Vec<_>>();
        Ok(db
            .game_pgn_texts(&game_ids)
            .map_err(cmd_error)?
            .into_iter()
            .map(|text| text.trim_end().to_string())
            .collect())
    }
}

/// Above this game count copies skip the system clipboard entirely and stream
/// straight into the app clipboard file (~8 MB of PGN at typical game sizes).
const COPY_SYSTEM_CLIPBOARD_MAX_GAMES: usize = 8000;
/// Games extracted per batch while streaming; bounds peak memory per step.
const EXPORT_BATCH_SIZE: usize = 256;

/// Streams each selected game's PGN text through `sink` in bounded batches,
/// returning the number of games emitted. Never materializes the full text.
fn for_each_game_text<F>(
    path: &str,
    format: &str,
    ids: &[u32],
    mut sink: F,
) -> Result<usize, CommandError>
where
    F: FnMut(&str) -> Result<(), CommandError>,
{
    if format == "pgn" {
        let db = PgnDatabase::open_existing(Path::new(path)).map_err(cmd_error)?;
        let mut count = 0usize;
        for chunk in ids.chunks(EXPORT_BATCH_SIZE) {
            for text in db.raw_games_text(chunk) {
                sink(text.trim_end())?;
                count += 1;
            }
        }
        Ok(count)
    } else if format == "chessbase" {
        let mut count = 0usize;
        for chunk in ids.chunks(EXPORT_BATCH_SIZE) {
            for text in chessbase_games_pgn_texts(path, chunk)? {
                sink(text.trim_end())?;
                count += 1;
            }
        }
        Ok(count)
    } else {
        let db = Database::open_reader(Path::new(path).to_path_buf()).map_err(cmd_error)?;
        let mut count = 0usize;
        for chunk in ids.chunks(EXPORT_BATCH_SIZE) {
            let game_ids = chunk.iter().copied().map(CbdbGameId).collect::<Vec<_>>();
            for text in db.game_pgn_texts(&game_ids).map_err(cmd_error)? {
                sink(text.trim_end())?;
                count += 1;
            }
        }
        Ok(count)
    }
}

fn extract_transfer_texts(
    source_kind: &str,
    source_path: &str,
    source_pane: Option<&str>,
    ids: &[u32],
) -> Result<Vec<String>, CommandError> {
    match source_kind {
        "clipboard" => {
            if source_pane == Some(crate::clipboard::PANE_APP) {
                let db = crate::clipboard::open_app_clipboard()?;
                return Ok(db.raw_games_text(ids));
            }
            let text = crate::clipboard::read_os_clipboard_blocking();
            // Read-only extraction: parse the clipboard text in memory, no
            // snapshot file.
            let db = PgnDatabase::from_text(&text).map_err(cmd_error)?;
            Ok(db.raw_games_text(ids))
        }
        "chessbase" => chessbase_games_pgn_texts(source_path, ids),
        "pgn" | "chess_browser" => extract_game_texts(source_path, source_kind, ids),
        _ => Err(CommandError::new(
            "invalid_transfer",
            "Unsupported game transfer source",
        )),
    }
}

fn resolve_transfer_ids(
    source: &TransferSourceDto,
) -> Result<Vec<u32>, CommandError> {
    if !source.all_games && source.selector.is_none() {
        return Ok(source.source_ids.clone());
    }
    match source.source_kind.as_str() {
        "chess_browser" => {
            let mut db = Database::open_reader(Path::new(&source.source_path).to_path_buf())
                .map_err(cmd_error)?;
            if let Some(selector) = &source.selector {
                let ids = selector.to_core().resolve_ids(&mut db).map_err(cmd_error)?;
                return Ok(ids.into_iter().map(|id| id.0).collect());
            }
            Ok(db
                .list_games()
                .map_err(cmd_error)?
                .into_iter()
                .filter(|g| !g.deleted)
                .map(|g| g.id.0)
                .collect())
        }
        "pgn" => {
            match (&source.selector, source.all_games) {
                (Some(selector), _) => {
                    let db = PgnDatabase::open_existing(Path::new(&source.source_path))
                        .map_err(cmd_error)?;
                    crate::pgn::resolve_pgn_selector(&db, selector).map_err(cmd_error)
                }
                (None, true) => {
                    // 1C cheap estimate: fast SectionScanner count (64 KiB chunks, no board parse)
                    // General improvement, not CIFS-specific; 0.3s vs 8s for 500 MB PGN.
                    let file = std::fs::File::open(&source.source_path).map_err(|e| {
                        crate::error::CommandError::new(
                            "io_error",
                            format!("Could not open {}: {e}", source.source_path),
                        )
                    })?;
                    let count = chess_browser_core::count_game_sections_reader(file)
                        .map_err(cmd_error)?;
                    Ok((0..count as u32).collect())
                }
                (None, false) => Ok(source.source_ids.clone()),
            }
        }
        "clipboard" => {
            if source.source_pane.as_deref() == Some(crate::clipboard::PANE_APP) {
                Ok(crate::clipboard::open_app_clipboard()?
                    .list_games()
                    .into_iter()
                    .map(|g| g.id.0)
                    .collect())
            } else {
                let text = crate::clipboard::read_os_clipboard_blocking();
                // Read-only listing: parse the clipboard text in memory, no
                // snapshot file.
                let db = PgnDatabase::from_text(&text).map_err(cmd_error)?;
                Ok(db.list_games().into_iter().map(|g| g.id.0).collect())
            }
        }
        "chessbase" => {
            // Whole-database transfer: record ids (which skip guiding-text
            // and deleted records), never dense `0..num_games`. The selector
            // is deliberately ignored here — dragging the database (or
            // Convert) always means the whole DB plus file registration;
            // filtered copies go through explicit row selection (`source_ids`)
            // or the clipboard `resolve_chessbase_ids` path.
            let db = ChessbaseDb::open(Path::new(&source.source_path)).map_err(cmd_error)?;
            Ok(db.all_game_ids())
        }
        _ => Err(CommandError::new(
            "invalid_transfer",
            "Unsupported game transfer source",
        )),
    }
}

type PgnSourceCache = HashMap<String, PgnDatabase>;
/// Per-job cache for CBDB readers: keeps one `Database` handle per source path
/// so phase-1 (`resolve`) and phase-2 (`extract`) share the same `open_reader`
/// without a second `stat`/`open`/`SQLite` cycle. Bounded to the job lifetime.
type CbdbSourceCache = HashMap<String, Database>;
/// Per-job cache for ChessBase readers: `ClassicDb::open` reads and parses
/// the whole CBH record table (~205 MB for Mega 2010) plus the CBP/CBT
/// indexes, so re-opening per 512-game extraction chunk re-read hundreds of
/// megabytes thousands of times. One handle per source path is held for the
/// job lifetime instead.
type CbhSourceCache = HashMap<String, ChessbaseDb>;
/// Per-job cache for source file hashes (xxh3 of file bytes) to avoid a second
/// `File::open` + streaming `xxh3` (500 MB read) when `ingest_pgn_text` needs
/// the hash for ledger attribution. Populated in phase-1 cheap `hash_and_count`.
type FileHashCache = HashMap<String, u64>;

fn resolve_transfer_ids_cached(
    source: &TransferSourceDto,
    pgn_cache: &mut PgnSourceCache,
    cbdb_cache: &mut CbdbSourceCache,
    file_hash_cache: &mut FileHashCache,
) -> Result<Vec<u32>, CommandError> {
    // General dedup: if the frontend already resolved ids (inspect), reuse them.
    // This eliminates the D1 double-resolve for every drop (allGames/selector).
    if !source.source_ids.is_empty() {
        // Ensure file hash is cached for later ingest ledger (P2) without extra open later.
        if source.source_kind == "pgn" && !file_hash_cache.contains_key(&source.source_path) {
            if let Ok(mut file) = File::open(&source.source_path) {
                if let Ok((hash, _)) =
                    chess_browser_core::hash_and_count_reader(BufReader::new(&mut file))
                {
                    file_hash_cache.insert(source.source_path.clone(), hash);
                }
            }
        }
        // A cbdb source's registry key is its identity-set digest, which only
        // a games.idx pass can compute; hashing the source path itself would
        // hash a directory. Only whole-database transfers ever need it.
        if source.source_kind == "chess_browser"
            && source.all_games
            && !file_hash_cache.contains_key(&source.source_path)
        {
            if let Ok(hash) =
                chess_browser_core::source_digest_from_path(Path::new(&source.source_path))
            {
                file_hash_cache.insert(source.source_path.clone(), hash);
            }
        }
        return Ok(source.source_ids.clone());
    }
    if !source.all_games && source.selector.is_none() {
        return Ok(source.source_ids.clone());
    }
    match source.source_kind.as_str() {
        "chess_browser" => {
            // Whole-database transfers later attribute to the source's ledger
            // and check it against the ingested-files registry; both need the
            // identity-set digest, computed once here (games.idx read only).
            if source.all_games && !file_hash_cache.contains_key(&source.source_path) {
                if let Ok(hash) =
                    chess_browser_core::source_digest_from_path(Path::new(&source.source_path))
                {
                    file_hash_cache.insert(source.source_path.clone(), hash);
                }
            }
            if let Some(cached) = cbdb_cache.get_mut(&source.source_path) {
                if let Some(selector) = &source.selector {
                    let ids = selector.to_core().resolve_ids(cached).map_err(cmd_error)?;
                    return Ok(ids.into_iter().map(|id| id.0).collect());
                }
                return Ok(cached
                    .list_games()
                    .map_err(cmd_error)?
                    .into_iter()
                    .filter(|g| !g.deleted)
                    .map(|g| g.id.0)
                    .collect());
            }
            let mut db = Database::open_reader(Path::new(&source.source_path).to_path_buf())
                .map_err(cmd_error)?;
            let ids = if let Some(selector) = &source.selector {
                selector
                    .to_core()
                    .resolve_ids(&mut db)
                    .map_err(cmd_error)?
                    .into_iter()
                    .map(|id| id.0)
                    .collect()
            } else {
                db.list_games()
                    .map_err(cmd_error)?
                    .into_iter()
                    .filter(|g| !g.deleted)
                    .map(|g| g.id.0)
                    .collect()
            };
            cbdb_cache.insert(source.source_path.clone(), db);
            Ok(ids)
        }
        "pgn" => {
            match (&source.selector, source.all_games) {
                (Some(selector), _) => {
                    let db = PgnDatabase::open_existing(Path::new(&source.source_path))
                        .map_err(cmd_error)?;
                    let ids =
                        crate::pgn::resolve_pgn_selector(&db, selector).map_err(cmd_error)?;
                    let h = db.file_hash();
                    file_hash_cache.insert(source.source_path.clone(), h);
                    pgn_cache.insert(source.source_path.clone(), db);
                    Ok(ids)
                }
                (None, true) => {
                    // P3: cheap count+hash (0.3s/500 MB) vs heavy PgnDatabase open 8s; heavy
                    // deferred to extract phase where FileBytes is actually needed.
                    let mut file = File::open(&source.source_path).map_err(|e| {
                        CommandError::new(
                            "io_error",
                            format!("Could not open {}: {e}", source.source_path),
                        )
                    })?;
                    let (hash, count) =
                        chess_browser_core::hash_and_count_reader(BufReader::new(&mut file))
                            .map_err(cmd_error)?;
                    file_hash_cache.insert(source.source_path.clone(), hash);
                    Ok((0..count as u32).collect())
                }
                (None, false) => Ok(source.source_ids.clone()),
            }
        }
        "clipboard" => {
            if source.source_pane.as_deref() == Some(crate::clipboard::PANE_APP) {
                Ok(crate::clipboard::open_app_clipboard()?
                    .list_games()
                    .into_iter()
                    .map(|g| g.id.0)
                    .collect())
            } else {
                let text = crate::clipboard::read_os_clipboard_blocking();
                // Read-only listing: parse the clipboard text in memory, no
                // snapshot file.
                let db = PgnDatabase::from_text(&text).map_err(cmd_error)?;
                Ok(db.list_games().into_iter().map(|g| g.id.0).collect())
            }
        }
        "chessbase" => {
            // Same whole-database contract as `resolve_transfer_ids`:
            // record ids via `all_game_ids`, selector ignored (see above).
            // The `.cbh` hash precompute is kept so chunked phase-2 ingests
            // can reuse it instead of re-streaming the file per chunk; the
            // count from `hash_and_count_reader` is meaningless on binary
            // CBH data and intentionally discarded.
            if source.all_games && !file_hash_cache.contains_key(&source.source_path) {
                if let Ok(mut file) = File::open(&source.source_path) {
                    if let Ok((hash, _)) =
                        chess_browser_core::hash_and_count_reader(BufReader::new(&mut file))
                    {
                        file_hash_cache.insert(source.source_path.clone(), hash);
                    }
                }
            }
            let db = ChessbaseDb::open(Path::new(&source.source_path)).map_err(cmd_error)?;
            Ok(db.all_game_ids())
        }
        _ => Err(CommandError::new(
            "invalid_transfer",
            "Unsupported game transfer source",
        )),
    }
}

/// Extracted transfer texts plus extraction skips as `(game index, reason)`.
/// Only the chessbase arm can skip today (CBH decode/replay failures);
/// pgn/cbdb/clipboard arms always return empty `skipped`.
struct ExtractedTransferTexts {
    texts: Vec<String>,
    skipped: Vec<(usize, String)>,
    skipped_total: usize,
}

impl ExtractedTransferTexts {
    fn complete(texts: Vec<String>) -> Self {
        Self {
            texts,
            skipped: Vec::new(),
            skipped_total: 0,
        }
    }
}

/// Returns the job-cached ChessBase reader for `source_path`, opening it
/// once (the CBH/CBP/CBT parse is far too expensive to repeat per chunk).
fn cached_cbh<'a>(
    cache: &'a mut CbhSourceCache,
    source_path: &str,
) -> Result<&'a mut ChessbaseDb, CommandError> {
    if !cache.contains_key(source_path) {
        let db = ChessbaseDb::open(Path::new(source_path)).map_err(cmd_error)?;
        cache.insert(source_path.to_string(), db);
    }
    Ok(cache.get_mut(source_path).expect("just inserted"))
}

fn extract_transfer_texts_cached(
    source_kind: &str,
    source_path: &str,
    source_pane: Option<&str>,
    ids: &[u32],
    pgn_cache: &PgnSourceCache,
    cbdb_cache: &mut CbdbSourceCache,
    cbh_cache: &mut CbhSourceCache,
) -> Result<ExtractedTransferTexts, CommandError> {
    match source_kind {
        "pgn" => {
            if let Some(db) = pgn_cache.get(source_path) {
                Ok(ExtractedTransferTexts::complete(db.raw_games_text(ids)))
            } else {
                Ok(ExtractedTransferTexts::complete(extract_game_texts(
                    source_path,
                    source_kind,
                    ids,
                )?))
            }
        }
        "chess_browser" => {
            // Pre-resolved (inspect) id lists return from resolve before any
            // source is opened; open the reader once and cache it here, or
            // chunked extraction would re-open the database per chunk.
            if !cbdb_cache.contains_key(source_path) {
                if let Ok(db) = Database::open_reader(Path::new(source_path).to_path_buf()) {
                    cbdb_cache.insert(source_path.to_string(), db);
                }
            }
            if let Some(db) = cbdb_cache.get_mut(source_path) {
                let game_ids = ids.iter().copied().map(CbdbGameId).collect::<Vec<_>>();
                return Ok(ExtractedTransferTexts::complete(
                    db.game_pgn_texts(&game_ids)
                        .map_err(cmd_error)?
                        .into_iter()
                        .map(|t| t.trim_end().to_string())
                        .collect(),
                ));
            }
            Ok(ExtractedTransferTexts::complete(extract_game_texts(
                source_path,
                source_kind,
                ids,
            )?))
        }
        "chessbase" => {
            let outcome = chessbase_games_pgn_texts_outcome(cached_cbh(cbh_cache, source_path)?, ids)?;
            Ok(ExtractedTransferTexts {
                texts: outcome.texts,
                skipped: outcome.skipped,
                skipped_total: outcome.skipped_total,
            })
        }
        "clipboard" => Ok(ExtractedTransferTexts::complete(extract_transfer_texts(
            source_kind,
            source_path,
            source_pane,
            ids,
        )?)),
        _ => Err(CommandError::new(
            "invalid_transfer",
            "Unsupported game transfer source",
        )),
    }
}

pub fn ingest_pgn_blocking(
    path: &str,
    format: &str,
    pgn: &str,
) -> Result<IngestReportDto, CommandError> {
    ingest_pgn_blocking_with_progress(path, format, pgn, |_| Ok(()))
}

/// Identity hashes of the games a whole-source transfer would move, derived
/// per source kind. Each collector is cheaper than a real transfer — no PGN
/// serialization, no per-game ingest — but yields exactly the identity
/// hashes the ingest would compute, so `registered_source_is_complete` can
/// decide the "already ingested" fast path. PGN streams the file once with a
/// hashes-only visitor; CBH decodes CBG blobs without serializing PGN; cbdb
/// maps the resolved game ids through one `games.idx` pass.
fn transfer_source_identity_hashes(
    source: &TransferSourceDto,
    ids: &[u32],
) -> Result<HashSet<u64>, CommandError> {
    match source.source_kind.as_str() {
        "pgn" => {
            chess_browser_core::pgn_file_identity_hashes(Path::new(&source.source_path))
                .map_err(cmd_error)
        }
        "chessbase" => {
            let db = ChessbaseDb::open(Path::new(&source.source_path)).map_err(cmd_error)?;
            let (hashes, _skipped) = db.identity_hashes(ids);
            Ok(hashes)
        }
        "chess_browser" => chess_browser_core::identity_hashes_for_ids(
            Path::new(&source.source_path),
            ids,
        )
        .map_err(cmd_error),
        _ => Ok(HashSet::new()),
    }
}

/// Whole-source "already ingested" fast path — the transfer counterpart of
/// the direct PGN import's registry check. Returns `Some(report)` when the
/// whole source was transferred into this database before and every game it
/// would now transfer is still live: the transfer would be pure work, so it
/// is skipped entirely. Any missing game (soft-deleted, purged, or edited to
/// a new identity) returns `None` so the transfer runs and restores it.
/// Partial/selector transfers (`all_games == false`) never skip: presence
/// semantics belong to whole-file sources, mirroring the registration gate.
pub fn transfer_already_ingested(
    db: &mut Database,
    source: &TransferSourceDto,
    ids: &[u32],
    source_hash: Option<u64>,
) -> Result<Option<IngestReportDto>, CommandError> {
    let Some(source_hash) = source_hash.filter(|_| source.all_games && !ids.is_empty()) else {
        return Ok(None);
    };
    if !db.imported_files().contains_key(&source_hash) {
        return Ok(None);
    }
    let hashes = transfer_source_identity_hashes(source, ids)?;
    if !db
        .registered_source_is_complete(source_hash, &hashes)
        .map_err(cmd_error)?
    {
        return Ok(None);
    }
    Ok(Some(IngestReportDto {
        file: source.source_name.clone(),
        games_added: 0,
        games_restored: 0,
        games_skipped: ids.len() as u32,
        errors: vec![(0, "File already ingested".to_string())],
        error: None,
    }))
}

pub fn ingest_pgn_blocking_with_progress<F>(
    path: &str,
    format: &str,
    pgn: &str,
    mut on_progress: F,
) -> Result<IngestReportDto, CommandError>
where
    F: FnMut(ImportProgress) -> Result<(), CommandError>,
{
    if format == "pgn" {
        on_progress(ImportProgress {
            file: PathBuf::from(path),
            phase: ImportPhase::Opening,
            completed: 0,
            total: None,
            games_added: 0,
            games_restored: 0,
            games_skipped: 0,
            errors: 0,
        })?;
        let mut db = PgnDatabase::open(Path::new(path)).map_err(cmd_error)?;
        let (added, errors) = db.append_pgn_text(pgn).map_err(cmd_error)?;
        on_progress(ImportProgress {
            file: PathBuf::from(path),
            phase: ImportPhase::Completed,
            completed: 1,
            total: Some(1),
            games_added: added,
            games_restored: 0,
            games_skipped: 0,
            errors: errors.len(),
        })?;
        Ok(IngestReportDto {
            file: path.to_string(),
            games_added: added,
            games_restored: 0,
            games_skipped: 0,
            errors,
            error: None,
        })
    } else {
        let mut db = Database::open_writer(Path::new(path).to_path_buf()).map_err(cmd_error)?;
        let report = db
            .ingest_pgn_text_with_progress(pgn, PathBuf::from("Clipboard"), None, |progress| {
                on_progress(progress).map_err(|_| {
                    chess_browser_core::ChessBrowserError::Other(
                        "Import progress channel closed".into(),
                    )
                })
            })
            .map_err(cmd_error)?;
        Ok(IngestReportDto {
            file: report.file.to_string_lossy().to_string(),
            games_added: report.games_added,
            games_restored: report.games_restored,
            games_skipped: report.games_skipped,
            errors: report.errors,
            error: None,
        })
    }
}

pub fn finalize_ingest(
    _state: &tauri::State<'_, crate::AppState>,
    app: &tauri::AppHandle,
    path: &str,
    dto: IngestReportDto,
) -> IngestReportDto {
    let _ = crate::events::GamesChanged(GamesChangedDto {
        path: path.to_string(),
    })
    .emit(app);
    dto
}

#[tauri::command]
#[specta::specta]
pub async fn copy_game_pgn(
    path: String,
    format: String,
    new_game: bool,
    req: crate::dto::CopyGameRequest,
) -> Result<String, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        // The viewer's custom (non-standard) headers travel in the request:
        // loaded database values plus viewer edits such as an auto-added
        // `Variant "Chess960"` from a fresh set-up position. They are used
        // for every source so copied PGN text matches the viewer state, just
        // like the moves and standard tags already do.
        let _ = (path, format, new_game);
        let raw_tags: Vec<(String, String)> = req.tags.custom_tags.clone();
        let tags = req.tags.into_tags();
        let initial_comment = req.initial_comment.clone();
        let annotations = crate::dto::assemble_annotations(
            initial_comment.clone(),
            req.initial_tags,
            req.annotations,
        );
        chess_browser_core::serialize_buffer_to_pgn(
            &raw_tags,
            &tags,
            &req.initial_fen,
            initial_comment.as_deref(),
            &annotations,
        )
        .map_err(cmd_error)
    })
    .await
    .map_err(task_panicked)?
}

#[tauri::command]
#[specta::specta]
pub async fn apply_paste_game(
    state: tauri::State<'_, crate::AppState>,
    req: crate::dto::PasteGameRequest,
) -> Result<PasteOutcomeDto, CommandError> {
    state.bump_generation();
    tauri::async_runtime::spawn_blocking(move || {
        let buffer = crate::dto::assemble_annotations(
            req.initial_comment,
            req.initial_tags,
            req.annotations,
        );
        let buffer_custom_tags = req.tags.custom_tags.clone();
        let tags = req.tags.into_tags();
        let pasted = chess_browser_core::parse_pgn_text(&req.pgn).map_err(paste_error)?;
        let outcome = chess_browser_core::apply_paste(chess_browser_core::PasteRequest {
            game_id: req.game_id,
            buffer_annotations: &buffer,
            buffer_tags: &tags,
            buffer_custom_tags: &buffer_custom_tags,
            buffer_initial_fen: &req.initial_fen,
            pasted,
            mode: chess_browser_core::PasteMode::from_opt(req.mode.as_deref()),
        })
        .map_err(cmd_error)?;
        Ok(match outcome {
            chess_browser_core::PasteOutcome::Applied { data } => PasteOutcomeDto::Applied { data },
            chess_browser_core::PasteOutcome::Conflict {
                ply,
                buffer_san,
                pasted_san,
                can_insert_variation,
            } => PasteOutcomeDto::Conflict {
                ply,
                buffer_san,
                pasted_san,
                can_insert_variation,
            },
        })
    })
    .await
    .map_err(task_panicked)?
}

#[tauri::command]
#[specta::specta]
pub async fn copy_games_pgn(
    path: String,
    format: String,
    selector: crate::dto::GameSelectorDto,
    state: tauri::State<'_, crate::AppState>,
) -> Result<CopyGamesPgnDto, CommandError> {
    let resolve_path = path.clone();
    let resolve_sessions = state.pgn_sessions.clone();
    let ids = tauri::async_runtime::spawn_blocking(move || {
        if is_chessbase_path(Path::new(&resolve_path)) {
            return resolve_chessbase_ids(&resolve_path, &selector);
        }
        if crate::pgn::is_pgn_path(&resolve_path) {
            return resolve_sessions
                .with(&resolve_path, |db| {
                    crate::pgn::resolve_pgn_selector(db, &selector)
                })
                .map_err(cmd_error);
        }
        let mut db =
            Database::open_reader(Path::new(&resolve_path).to_path_buf()).map_err(cmd_error)?;
        selector
            .to_core()
            .resolve_ids(&mut db)
            .map(|list| list.into_iter().map(|id| id.0).collect::<Vec<u32>>())
            .map_err(cmd_error)
    })
    .await
    .map_err(task_panicked)??;

    if ids.is_empty() {
        return Ok(CopyGamesPgnDto {
            bytes: 0,
            count: 0,
            destination: "app".to_string(),
        });
    }

    // Small selections keep the verified system-clipboard flow; large ones
    // stream straight into the app clipboard so memory stays bounded.
    if ids.len() <= COPY_SYSTEM_CLIPBOARD_MAX_GAMES {
        let extract_path = path.clone();
        let text = tauri::async_runtime::spawn_blocking(move || {
            let mut joined = String::new();
            for_each_game_text(&extract_path, &format, &ids, |part| {
                if !joined.is_empty() {
                    joined.push_str("\n\n");
                }
                joined.push_str(part);
                Ok(())
            })
            .map(|count| (joined, count))
        })
        .await
        .map_err(task_panicked)??;

        let (text, count) = text;
        if count == 0 {
            return Ok(CopyGamesPgnDto {
                bytes: 0,
                count: 0,
                destination: "app".to_string(),
            });
        }

        let verify_text = text.clone();
        let verified_fut = tauri::async_runtime::spawn_blocking(move || {
            crate::clipboard::system_clipboard_write_verified(&verify_text)
        });
        let verified =
            match tokio::time::timeout(std::time::Duration::from_secs(3), verified_fut).await {
                Ok(Ok(v)) => v,
                _ => false,
            };
        if verified {
            crate::clipboard::clear_app_clipboard(&state);
            return Ok(CopyGamesPgnDto {
                bytes: text.len(),
                count,
                destination: "system".to_string(),
            });
        }

        let app_clipboard_path = crate::clipboard::app_clipboard_file_path();
        if let Some(parent) = app_clipboard_path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                CommandError::new("io_error", format!("Failed to create app data dir: {e}"))
            })?;
        }
        fs::write(&app_clipboard_path, &text).map_err(|e| {
            CommandError::new("io_error", format!("Failed to write app clipboard: {e}"))
        })?;
        *state.pgn_clipboard.lock().unwrap() =
            Some(crate::clipboard::PgnClipboardSlot { path: app_clipboard_path });
        return Ok(CopyGamesPgnDto {
            bytes: text.len(),
            count,
            destination: "app".to_string(),
        });
    }

    // Streaming path: write batches to the app clipboard file.
    let stream_path = path.clone();
    let result =
        tauri::async_runtime::spawn_blocking(move || -> Result<CopyGamesPgnDto, CommandError> {
            let mut bytes = 0usize;
            let mut first = true;
            let app_clipboard_path = crate::clipboard::app_clipboard_file_path();
            if let Some(parent) = app_clipboard_path.parent() {
                fs::create_dir_all(parent).map_err(|e| {
                    CommandError::new("io_error", format!("Failed to create app data dir: {e}"))
                })?;
            }
            use std::io::Write;
            let file = fs::File::create(&app_clipboard_path).map_err(|e| {
                CommandError::new("io_error", format!("Failed to open app clipboard: {e}"))
            })?;
            let mut writer = std::io::BufWriter::with_capacity(1 << 20, file);
            let count = for_each_game_text(&stream_path, &format, &ids, |text| {
                if !first {
                    writer
                        .write_all(b"\n\n")
                        .map_err(|e| CommandError::new("io_error", e.to_string()))?;
                }
                first = false;
                writer
                    .write_all(text.as_bytes())
                    .map_err(|e| CommandError::new("io_error", e.to_string()))?;
                bytes += text.len();
                Ok(())
            })?;
            writer
                .flush()
                .map_err(|e| CommandError::new("io_error", e.to_string()))?;
            Ok(CopyGamesPgnDto {
                bytes,
                count,
                destination: "app".to_string(),
            })
        })
        .await
        .map_err(task_panicked)??;

    let app_clipboard_slot_path = crate::clipboard::app_clipboard_file_path();
    *state.pgn_clipboard.lock().unwrap() = Some(crate::clipboard::PgnClipboardSlot {
        path: app_clipboard_slot_path,
    });
    Ok(result)
}

#[tauri::command]
#[specta::specta]
pub async fn paste_from_clipboard(
    _path: String,
    _format: String,
    os_text: String,
    state: tauri::State<'_, crate::AppState>,
    _app: tauri::AppHandle,
) -> Result<PasteResolveDto, CommandError> {
    state.bump_generation();
    let app_clipboard_text = crate::clipboard::read_app_clipboard(&state);

    let os_hashes = chess_browser_core::pgn_identity_hashes(&os_text).unwrap_or_default();
    let app_clipboard_hashes = match &app_clipboard_text {
        Some(text) => chess_browser_core::pgn_identity_hashes(text).unwrap_or_default(),
        None => Vec::new(),
    };

    let os_valid = !os_hashes.is_empty();
    let app_valid = !app_clipboard_hashes.is_empty();

    if !os_valid && !app_valid {
        return Ok(PasteResolveDto {
            status: "empty".to_string(),
            report: None,
            sources: None,
        });
    }

    let same = os_valid && app_valid && {
        let mut a = os_hashes.clone();
        a.sort_unstable();
        let mut b = app_clipboard_hashes.clone();
        b.sort_unstable();
        a == b
    };

    if os_valid && (!app_valid || same) {
        return Ok(PasteResolveDto {
            status: "conflict".to_string(),
            report: None,
            sources: Some(PasteSourcesDto {
                system: PasteSourceDto {
                    count: os_hashes.len(),
                },
                app: PasteSourceDto { count: 0 },
            }),
        });
    }

    if app_valid && !os_valid {
        return Ok(PasteResolveDto {
            status: "conflict".to_string(),
            report: None,
            sources: Some(PasteSourcesDto {
                system: PasteSourceDto { count: 0 },
                app: PasteSourceDto {
                    count: app_clipboard_hashes.len(),
                },
            }),
        });
    }

    Ok(PasteResolveDto {
        status: "conflict".to_string(),
        report: None,
        sources: Some(PasteSourcesDto {
            system: PasteSourceDto {
                count: os_hashes.len(),
            },
            app: PasteSourceDto {
                count: app_clipboard_hashes.len(),
            },
        }),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn paste_games_app_clipboard(
    path: String,
    format: String,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<IngestReportDto, CommandError> {
    state.bump_generation();
    let pgn = crate::clipboard::read_app_clipboard(&state)
        .ok_or_else(|| CommandError::new("clipboard_empty", "The app clipboard is empty"))?;
    let paste_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        ingest_pgn_blocking(&paste_path, &format, &pgn)
    })
    .await
    .map_err(task_panicked)??;
    Ok(finalize_ingest(&state, &app, &path, result))
}

#[tauri::command]
#[specta::specta]
pub async fn paste_games_both(
    path: String,
    format: String,
    os_text: String,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<IngestReportDto, CommandError> {
    state.bump_generation();
    let mut combined = os_text;
    if let Some(app_text) = crate::clipboard::read_app_clipboard(&state) {
        if !app_text.trim().is_empty() {
            if !combined.trim().is_empty() {
                combined.push_str("\n\n");
            }
            combined.push_str(&app_text);
        }
    }
    if combined.trim().is_empty() {
        return Err(CommandError::new("invalid_pgn", "Nothing to paste"));
    }
    let paste_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        ingest_pgn_blocking(&paste_path, &format, &combined)
    })
    .await
    .map_err(task_panicked)??;
    Ok(finalize_ingest(&state, &app, &path, result))
}

#[tauri::command]
#[specta::specta]
pub async fn paste_games(
    path: String,
    format: String,
    pgn: String,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<IngestReportDto, CommandError> {
    state.bump_generation();
    if pgn.trim().is_empty() {
        return Err(CommandError::new("invalid_pgn", "Clipboard is empty"));
    }
    let paste_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        ingest_pgn_blocking(&paste_path, &format, &pgn)
    })
    .await
    .map_err(task_panicked)??;
    Ok(finalize_ingest(&state, &app, &path, result))
}

#[tauri::command]
#[specta::specta]
pub async fn append_games_to_app_clipboard(
    path: String,
    format: String,
    selector: crate::dto::GameSelectorDto,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<u32, CommandError> {
    state.bump_generation();
    let resolve_path = path.clone();
    let resolve_sessions = state.pgn_sessions.clone();
    let ids = tauri::async_runtime::spawn_blocking(move || {
        if is_chessbase_path(Path::new(&resolve_path)) {
            return resolve_chessbase_ids(&resolve_path, &selector);
        }
        if crate::pgn::is_pgn_path(&resolve_path) {
            return resolve_sessions
                .with(&resolve_path, |db| {
                    crate::pgn::resolve_pgn_selector(db, &selector)
                })
                .map_err(cmd_error);
        }
        let mut db =
            Database::open_reader(Path::new(&resolve_path).to_path_buf()).map_err(cmd_error)?;
        selector
            .to_core()
            .resolve_ids(&mut db)
            .map(|list| list.into_iter().map(|id| id.0).collect::<Vec<u32>>())
            .map_err(cmd_error)
    })
    .await
    .map_err(task_panicked)??;

    if ids.is_empty() {
        return Ok(0);
    }

    // Register the slot up front (cheap), then stream batches into the
    // app clipboard file without ever building the joined text.
    let app_clipboard_path = crate::clipboard::ensure_app_clipboard_path()?;
    *state.pgn_clipboard.lock().unwrap() = Some(crate::clipboard::PgnClipboardSlot {
        path: app_clipboard_path.clone(),
    });

    let append_path = path.clone();
    let count = tauri::async_runtime::spawn_blocking(move || {
        let mut appender = crate::clipboard::AppClipboardAppender::open(app_clipboard_path);
        for_each_game_text(&append_path, &format, &ids, |text| appender.append(text))
    })
    .await
    .map_err(task_panicked)??;

    if count > 0 {
        crate::clipboard::emit_clipboard_changed(&app, crate::clipboard::PANE_APP);
        let _ = crate::events::GamesChanged(GamesChangedDto {
            path: crate::clipboard::app_clipboard_path_str(),
        })
        .emit(&app);
    }
    // Game counts cannot approach the u32 range; narrows the core usize for
    // the `number`-typed IPC contract (same `as u32` style as the transfer
    // inspection count below).
    Ok(count as u32)
}

#[tauri::command]
#[specta::specta]
pub async fn inspect_game_transfer(
    sources: Vec<TransferSourceDto>,
) -> Result<Vec<TransferInspectionDto>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        sources
            .iter()
            .map(|source| {
                let ids = resolve_transfer_ids(source)?;
                Ok(TransferInspectionDto {
                    count: ids.len() as u32,
                    source_ids: ids,
                })
            })
            .collect()
    })
    .await
    .map_err(task_panicked)?
}

/// Appends one extracted game batch to a PGN destination and builds the
/// ingest report for it. PGN destinations use plain append (no dedup),
/// mirroring the clipboard-paste behavior for PGN panes.
fn append_pgn_batch(
    db: &mut PgnDatabase,
    source_name: &str,
    pgn: &str,
) -> Result<IngestReportDto, CommandError> {
    let (added, errors) = db.append_pgn_text(pgn).map_err(cmd_error)?;
    Ok(IngestReportDto {
        file: source_name.to_string(),
        games_added: added,
        games_restored: 0,
        games_skipped: 0,
        errors,
        error: None,
    })
}

/// Games extracted + ingested per chunk while streaming a transfer source.
/// Bounds peak memory (CBH whole-database transfers over CIFS can be
/// millions of games) and gives the cancel flag + progress reporting a
/// chance to fire between chunks.
const TRANSFER_INGEST_CHUNK: usize = 512;

/// Cap on extraction-skip entries merged into a single transfer report, so a
/// badly decoded source cannot blow up task DTOs / IPC payloads. The exact
/// skip count is still carried by `games_skipped`.
const MAX_TRANSFER_SKIP_ERRORS: usize = 100;

/// Ids of one transfer scope: either the whole source's resolved id list
/// (whole-file sources and subset transfers) or a provenance group
/// partitioned out of it (whole-database cbdb sources).
enum ScopeIds {
    All,
    Group(Vec<u32>),
}

/// One attribution scope of a source's transfer. Whole-database cbdb
/// sources run one provenance scope per original source (plus their own
/// games, if any); whole-file sources run a single scope registered as
/// themselves; subset transfers run without any attribution scope.
enum TransferScope {
    /// Run the ids through the session without attribution or
    /// registration: games land with no source, exactly like the
    /// historical subset-transfer behavior.
    Unattributed { ids: ScopeIds },
    /// Attribute the ids to `file_hash` and register `path` per
    /// `register` when the scope ends. `partial_in_source` propagates the
    /// forwarding database's own ledger flag, so a source that was only
    /// partially imported there reads partial here too.
    Provenance {
        file_hash: u64,
        path: PathBuf,
        partial_in_source: bool,
        register: chess_browser_core::ScopeRegistration,
        ids: ScopeIds,
    },
}

impl TransferScope {
    /// `(file_hash, partial_in_source, register)` when the scope carries
    /// attribution (`None` for unattributed runs).
    fn attribution(
        &self,
    ) -> Option<(u64, bool, chess_browser_core::ScopeRegistration)> {
        match self {
            TransferScope::Unattributed { .. } => None,
            TransferScope::Provenance {
                file_hash,
                partial_in_source,
                register,
                ..
            } => Some((*file_hash, *partial_in_source, *register)),
        }
    }

    fn ids(&self) -> &ScopeIds {
        match self {
            TransferScope::Unattributed { ids }
            | TransferScope::Provenance { ids, .. } => ids,
        }
    }

    fn path(&self) -> &Path {
        match self {
            TransferScope::Unattributed { .. } => Path::new(""),
            TransferScope::Provenance { path, .. } => path,
        }
    }
}

fn scope_id_slice<'a>(ids: &'a ScopeIds, all: &'a [u32]) -> &'a [u32] {
    match ids {
        ScopeIds::All => all,
        ScopeIds::Group(ids) => ids,
    }
}

/// Registry key for whole-source transfers and the re-transfer fast path:
/// the file byte hash for PGN/CBH sources, the identity-set digest for
/// cbdb sources; `None` when the source is not a whole-source candidate.
/// Populated by the resolve phase's cheap hash pass.
fn whole_source_file_hash(
    source: &TransferSourceDto,
    file_hash_cache: &FileHashCache,
    pgn_cache: &PgnSourceCache,
) -> Option<u64> {
    (source.all_games
        && (source.source_kind == "pgn"
            || source.source_kind == "chessbase"
            || source.source_kind == "chess_browser"))
    .then(|| {
        file_hash_cache
            .get(source.source_path.as_str())
            .copied()
            .or_else(|| pgn_cache.get(source.source_path.as_str()).map(|db| db.file_hash()))
    })
    .flatten()
}

/// Running per-source ingest totals, aggregated across chunks and
/// attribution scopes.
#[derive(Default)]
struct TransferTotals {
    games_added: u32,
    games_restored: u32,
    ingest_skipped: u32,
    extract_skipped_total: usize,
    texts_done: usize,
    errors: Vec<(usize, String)>,
}

/// Partitions a whole-database cbdb transfer into provenance scopes: the
/// source's games are grouped by the registered source they were imported
/// from, so the destination lists those original sources (with the paths
/// recorded in the forwarding database's registry) instead of — or
/// alongside — the forwarding database itself. Games with no attribution
/// (pasted in the forwarding database) or an unknown one (attribution
/// whose ledger row is empty or whose registry entry was lost) form the
/// forwarding database's own group, placed last so duplicate games
/// attribute to their known origin.
fn plan_cbdb_groups(
    source_db: &Database,
    source_path: &Path,
    own_digest: u64,
    ids: &[u32],
) -> Result<Vec<TransferScope>, CommandError> {
    let hashes = source_db.game_source_hashes(ids).map_err(cmd_error)?;
    let ledger: HashMap<u64, (u64, bool)> = source_db
        .source_ledger()
        .map_err(cmd_error)?
        .into_iter()
        .map(|entry| (entry.file_hash, (entry.expected, entry.partial)))
        .collect();
    let registry = source_db.imported_files();

    let mut grouped: HashMap<u64, Vec<u32>> = HashMap::new();
    let mut own: Vec<u32> = Vec::new();
    for (&id, hash) in ids.iter().zip(&hashes) {
        match hash {
            // Only sources that own games in the forwarding database are
            // propagated; empty husks (expected == 0) contributed nothing
            // and are not forwarded.
            Some(h) if ledger.get(h).is_some_and(|&(expected, _)| expected > 0) => {
                grouped.entry(*h).or_default().push(id);
            }
            _ => own.push(id),
        }
    }

    let mut scopes: Vec<TransferScope> = grouped
        .into_iter()
        .map(|(file_hash, ids)| {
            // A hash without a registry path has nothing to display; its
            // games still attribute to the original source.
            let (path, register) = match registry.get(&file_hash) {
                Some(Some(path)) => (
                    path.clone(),
                    chess_browser_core::ScopeRegistration::Always,
                ),
                _ => (
                    source_path.to_path_buf(),
                    chess_browser_core::ScopeRegistration::AttributeOnly,
                ),
            };
            TransferScope::Provenance {
                file_hash,
                path,
                partial_in_source: ledger[&file_hash].1,
                register,
                ids: ScopeIds::Group(ids),
            }
        })
        .collect();
    scopes.sort_by_key(|scope| match scope {
        TransferScope::Provenance { file_hash, .. } => *file_hash,
        TransferScope::Unattributed { .. } => u64::MAX,
    });
    if !own.is_empty() {
        scopes.push(TransferScope::Provenance {
            file_hash: own_digest,
            path: source_path.to_path_buf(),
            partial_in_source: false,
            register: chess_browser_core::ScopeRegistration::IfContributed,
            ids: ScopeIds::Group(own),
        });
    }
    Ok(scopes)
}

/// Builds the attribution scopes for one source: one provenance scope per
/// original source for whole-database cbdb transfers (see
/// `plan_cbdb_groups`), a single whole-file scope for PGN/CBH transfers
/// (registered as the file itself, as before), and one unattributed scope
/// for subset transfers.
fn build_transfer_scopes(
    source: &TransferSourceDto,
    source_file_hash: Option<u64>,
    file_hash_cache: &FileHashCache,
    cbdb_cache: &mut CbdbSourceCache,
    ids: &[u32],
) -> Result<Vec<TransferScope>, CommandError> {
    if source.source_kind == "chess_browser" && source.all_games {
        // Registry key: the identity-set digest. Resolve precomputes it, but
        // the pre-resolved (inspect) path only fills the cache best-effort; a
        // miss is recomputed here rather than losing provenance.
        let own_digest = match file_hash_cache.get(&source.source_path).copied() {
            Some(digest) => Some(digest),
            None => {
                chess_browser_core::source_digest_from_path(Path::new(&source.source_path)).ok()
            }
        };
        // The reader: pre-resolved id lists return from resolve before any
        // source is opened, so scope planning must open it here. Missing this
        // used to degrade every GUI drop (ids always pre-resolved by the
        // inspect phase) to the unattributed fallback, leaving the
        // destination without any registered import source.
        let reader = match cbdb_cache.get_mut(&source.source_path) {
            Some(reader) => Some(reader),
            None => match Database::open_reader(Path::new(&source.source_path).to_path_buf()) {
                Ok(db) => {
                    cbdb_cache.insert(source.source_path.clone(), db);
                    cbdb_cache.get_mut(&source.source_path)
                }
                // Unopenable source: transfer without provenance, like
                // pre-propagation; per-chunk extraction surfaces the error.
                Err(_) => None,
            },
        };
        let planned = match (own_digest, reader) {
            (Some(own_digest), Some(reader)) => {
                plan_cbdb_groups(reader, Path::new(&source.source_path), own_digest, ids)?
            }
            // Digest uncomputable: transfer without provenance, like
            // pre-propagation.
            _ => Vec::new(),
        };
        if !planned.is_empty() {
            return Ok(planned);
        }
        return Ok(vec![TransferScope::Unattributed { ids: ScopeIds::All }]);
    }
    if source.all_games
        && (source.source_kind == "pgn" || source.source_kind == "chessbase")
    {
        // Phase-1 resolve precomputes the file hash for whole-file sources;
        // a miss (pre-resolved id lists skip chessbase hashing) hashes the
        // file here rather than losing registration.
        let hash = match source_file_hash {
            Some(hash) => hash,
            None => {
                let mut file = File::open(&source.source_path).map_err(|e| {
                    CommandError::new(
                        "io_error",
                        format!("Could not open {}: {e}", source.source_path),
                    )
                })?;
                chess_browser_core::hash_and_count_reader(BufReader::new(&mut file))
                    .map_err(cmd_error)?
                    .0
            }
        };
        return Ok(vec![TransferScope::Provenance {
            file_hash: hash,
            path: Path::new(&source.source_path).to_path_buf(),
            partial_in_source: false,
            register: chess_browser_core::ScopeRegistration::Always,
            ids: ScopeIds::All,
        }]);
    }
    Ok(vec![TransferScope::Unattributed { ids: ScopeIds::All }])
}

/// Ingests one scope's ids into the session — the shared chunk loop for
/// every attribution scope of a source (provenance groups, whole-file
/// sources, and unattributed subset transfers). Cancel errors propagate to
/// the caller, which aborts the session so the open scope registers as
/// partial before the unwind.
#[allow(clippy::too_many_arguments)]
fn ingest_transfer_chunks(
    session: &mut chess_browser_core::BulkImport<'_>,
    source: &TransferSourceDto,
    ids: &[u32],
    mut report: impl FnMut(u64, Option<u64>, String),
    operation_total: u64,
    work_offset: u64,
    source_game_total: u64,
    cancel: &std::sync::atomic::AtomicBool,
    totals: &mut TransferTotals,
    pgn_cache: &PgnSourceCache,
    cbdb_cache: &mut CbdbSourceCache,
    cbh_cache: &mut CbhSourceCache,
) -> Result<(), CommandError> {
    use crate::tasks::TASK_CANCELLED;

    for chunk in ids.chunks(TRANSFER_INGEST_CHUNK) {
        if cancel.load(Ordering::Relaxed) {
            return Err(CommandError::new("cancelled", TASK_CANCELLED));
        }

        // Whole-database ChessBase conversions decode straight into the
        // ingest representation (no PGN text round-trip); every other
        // source — and every ChessBase transfer into a clipboard or PGN
        // destination — goes through PGN text.
        let direct_cbh = source.source_kind == "chessbase";
        let done_base;
        let chunk_report = if direct_cbh {
            let cbh = cached_cbh(cbh_cache, &source.source_path)?;
            // Games already completed in earlier chunks of this source, so
            // progress stays monotonic across chunk boundaries: core ingest
            // reports per-chunk `event.completed`, not cumulative.
            let done_before = totals.texts_done;
            totals.texts_done += chunk.len();
            let ingest = |event: chess_browser_core::ImportProgress| {
                if cancel.load(Ordering::Relaxed) {
                    return Err(chess_browser_core::ChessBrowserError::Other(
                        TASK_CANCELLED.to_string(),
                    ));
                }
                let phase = event.phase.as_str();
                // Chunk progress maps onto the source's work slice: two
                // work units per game (decode + ingest) plus the opening
                // unit.
                let work = work_offset
                    + phase_work(event.phase, done_before as u64 + event.completed, source_game_total);
                report(
                    work,
                    Some(operation_total),
                    format!(
                        "{} · {} · {} added ({}/{})",
                        source.source_name,
                        phase,
                        event.games_added,
                        totals.texts_done,
                        source_game_total
                    ),
                );
                Ok(())
            };
            let mut report_out =
                match session.ingest_chessbase_ids(cbh, chunk, Some(cancel), ingest) {
                    Ok(report) => report,
                    Err(e) => return Err(cmd_error(e)),
                };
            done_base = 0;
            // Decode-skip entries already carry global CBH record ids.
            let remaining = MAX_TRANSFER_SKIP_ERRORS.saturating_sub(totals.errors.len());
            totals.errors.extend(
                std::mem::take(&mut report_out.errors)
                    .into_iter()
                    .take(remaining),
            );
            report_out
        } else {
            let extracted = extract_transfer_texts_cached(
                &source.source_kind,
                &source.source_path,
                source.source_pane.as_deref(),
                chunk,
                pgn_cache,
                cbdb_cache,
                cbh_cache,
            )?;
            totals.extract_skipped_total += extracted.skipped_total;
            let remaining = MAX_TRANSFER_SKIP_ERRORS.saturating_sub(totals.errors.len());
            totals
                .errors
                .extend(extracted.skipped.into_iter().take(remaining));
            if extracted.texts.is_empty() {
                continue;
            }

            let source_pgn = extracted.texts.join("\n\n");
            done_base = totals.texts_done;
            totals.texts_done += extracted.texts.len();

            let ingest = |event: chess_browser_core::ImportProgress| {
                if cancel.load(Ordering::Relaxed) {
                    return Err(chess_browser_core::ChessBrowserError::Other(
                        TASK_CANCELLED.to_string(),
                    ));
                }
                let phase = event.phase.as_str();
                // Chunk progress maps onto the source's work slice: two
                // work units per game (extract + ingest) plus the opening
                // unit. `done_base` is the count of games already completed
                // in earlier chunks, so the bar stays monotonic across chunk
                // boundaries (core ingest reports per-chunk `event.completed`).
                let work = work_offset
                    + phase_work(event.phase, done_base as u64 + event.completed, source_game_total);
                report(
                    work,
                    Some(operation_total),
                    format!(
                        "{} · {} · {} added ({}/{})",
                        source.source_name,
                        phase,
                        event.games_added,
                        totals.texts_done,
                        source_game_total
                    ),
                );
                Ok(())
            };
            match session.ingest_text_chunk(
                &source_pgn,
                PathBuf::from(&source.source_name),
                Some(cancel),
                ingest,
            ) {
                Ok(report) => report,
                Err(e) => return Err(cmd_error(e)),
            }
        };
        totals.games_added += chunk_report.games_added;
        totals.games_restored += chunk_report.games_restored;
        totals.ingest_skipped += chunk_report.games_skipped;
        // Text-chunk ingest error indices are relative to the chunk text;
        // shift them onto the running total for stable global numbering
        // (the direct CBH path's skip entries were already merged above
        // with their global record ids).
        if !direct_cbh {
            let remaining = MAX_TRANSFER_SKIP_ERRORS.saturating_sub(totals.errors.len());
            totals.errors.extend(
                chunk_report
                    .errors
                    .into_iter()
                    .take(remaining)
                    .map(|(i, msg)| (i + done_base, msg)),
            );
        }
    }
    Ok(())
}

/// Runs one source's attribution scopes through `session`: provenance
/// scopes begin/end around their chunk loops so each group's games commit
/// and register under their own source. Cancel and error exits propagate;
/// the caller aborts the session (which registers the open scope as
/// partial) when the error was a cancel.
#[allow(clippy::too_many_arguments)]
fn run_transfer_scopes(
    session: &mut chess_browser_core::BulkImport<'_>,
    source: &TransferSourceDto,
    scopes: &[TransferScope],
    all_ids: &[u32],
    cancel: &std::sync::atomic::AtomicBool,
    mut report: impl FnMut(u64, Option<u64>, String),
    operation_total: u64,
    work_offset: u64,
    source_game_total: u64,
    totals: &mut TransferTotals,
    pgn_cache: &PgnSourceCache,
    cbdb_cache: &mut CbdbSourceCache,
    cbh_cache: &mut CbhSourceCache,
) -> Result<(), CommandError> {
    for scope in scopes {
        if let Some((file_hash, _, _)) = scope.attribution() {
            if cancel.load(Ordering::Relaxed) {
                return Err(CommandError::new(
                    "cancelled",
                    crate::tasks::TASK_CANCELLED,
                ));
            }
            session
                .begin_source_scope(scope.path(), file_hash)
                .map_err(cmd_error)?;
        }
        let scope_ids = scope_id_slice(scope.ids(), all_ids);
        ingest_transfer_chunks(
            session,
            source,
            scope_ids,
            &mut report,
            operation_total,
            work_offset,
            source_game_total,
            cancel,
            totals,
            pgn_cache,
            cbdb_cache,
            cbh_cache,
        )?;
        if let Some((_, partial_in_source, register)) = scope.attribution() {
            session
                .end_source_scope(Some(cancel), register, partial_in_source)
                .map_err(cmd_error)?;
        }
    }
    Ok(())
}

/// Synchronous worker for the game-transfer background task. Mirrors the
/// former `import_game_transfer` command: resolve per-source ids, extract
/// PGN text source-by-source (with cancellation between every unit) and
/// either concatenate into a clipboard destination or stream into the target
/// database (cbdb or PGN file) one source at a time.
pub fn run_game_transfer_job(
    params: &GameTransferParams,
    ctx: &crate::tasks::TaskContext,
) -> Result<Vec<IngestReportDto>, CommandError> {
    use crate::tasks::TASK_CANCELLED;

    let GameTransferParams {
        sources,
        destination_kind,
        destination_path,
        destination_pane,
    } = params;
    let app = ctx.app_handle();
    let cancel = ctx.cancel_flag();
    let cancelled = || cancel.load(Ordering::Relaxed);
    let ensure_active = || -> Result<(), CommandError> {
        if cancelled() {
            return Err(CommandError::new("cancelled", TASK_CANCELLED));
        }
        Ok(())
    };

    ctx.bump_generation();

    // Phase 1: Resolve game IDs for every source (fast for local files, but
    // potentially slow for sources on network mounts). Resolve one source at
    // a time with cancel checks and a progress report per source so the task
    // row shows which source is being prepared instead of sitting silently
    // at 0/0 while the first blocking read is in flight.
    let mut pgn_cache: PgnSourceCache = HashMap::new();
    let mut cbdb_cache: CbdbSourceCache = HashMap::new();
    let mut cbh_cache: CbhSourceCache = HashMap::new();
    let mut file_hash_cache: FileHashCache = HashMap::new();
    let mut source_id_lists = Vec::with_capacity(sources.len());
    for (index, source) in sources.iter().enumerate() {
        ensure_active()?;
        ctx.report(
            0,
            None,
            if sources.len() > 1 {
                format!(
                    "Preparing · {} ({}/{})",
                    source.source_name,
                    index + 1,
                    sources.len()
                )
            } else {
                format!("Preparing · {}", source.source_name)
            },
        );
        let ids = resolve_transfer_ids_cached(
            source,
            &mut pgn_cache,
            &mut cbdb_cache,
            &mut file_hash_cache,
        )?;
        source_id_lists.push(ids);
    }

    let source_games: Vec<u64> = source_id_lists.iter().map(|ids| ids.len() as u64).collect();
    let source_work_totals: Vec<u64> = source_games.iter().map(|games| games * 2 + 1).collect();
    let operation_total: u64 = source_work_totals.iter().sum();
    let source_work_offsets: Vec<u64> = source_work_totals
        .iter()
        .scan(0, |offset, total| {
            let current = *offset;
            *offset += *total;
            Some(current)
        })
        .collect();

    // Phase 2a: Clipboard destination – extract per-source (with cancel
    // checks) and concatenate, then write to the clipboard in one shot.
    if destination_kind == "clipboard" {
        let pane = destination_pane
            .as_deref()
            .unwrap_or(crate::clipboard::PANE_APP);

        let mut all_texts: Vec<String> = Vec::new();
        let mut all_skipped: Vec<(usize, String)> = Vec::new();
        let mut all_skipped_total: usize = 0;
        for (index, source) in sources.iter().enumerate() {
            ensure_active()?;
            if source_games[index] == 0 {
                continue;
            }
            ctx.report(
                source_work_offsets[index],
                Some(operation_total),
                format!("{} · preparing", source.source_name),
            );
            let extracted = extract_transfer_texts_cached(
                &source.source_kind,
                &source.source_path,
                source.source_pane.as_deref(),
                &source_id_lists[index],
                &pgn_cache,
                &mut cbdb_cache,
                &mut cbh_cache,
            )?;
            all_texts.extend(extracted.texts);
            all_skipped_total += extracted.skipped_total;
            let remaining = MAX_TRANSFER_SKIP_ERRORS.saturating_sub(all_skipped.len());
            all_skipped.extend(extracted.skipped.into_iter().take(remaining));
        }

        if all_texts.is_empty() {
            // Nothing convertible (e.g. every CBH game skipped): report the
            // skips instead of an opaque export error.
            return Ok(vec![IngestReportDto {
                file: "Game transfer".into(),
                games_added: 0,
                games_restored: 0,
                games_skipped: all_skipped_total as u32,
                errors: all_skipped,
                error: None,
            }]);
        }
        let pgn = all_texts.join("\n\n");

        ensure_active()?;
        ctx.report(
            operation_total.saturating_sub(1),
            Some(operation_total),
            "Writing to clipboard…".to_string(),
        );

        if pane == crate::clipboard::PANE_APP {
            let state = app.state::<crate::AppState>();
            crate::clipboard::append_to_app_clipboard(&state, &pgn)?;
            crate::clipboard::emit_clipboard_changed(&app, pane);
            let path = crate::clipboard::app_clipboard_path_str();
            let _ = crate::events::GamesChanged(GamesChangedDto { path: path.clone() })
                .emit(&app);
            return Ok(vec![IngestReportDto {
                file: "Game transfer".into(),
                games_added: all_texts.len() as u32,
                games_restored: 0,
                games_skipped: all_skipped_total as u32,
                errors: all_skipped,
                error: None,
            }]);
        }

        // Append after whatever the OS clipboard currently holds, mirroring
        // the historical behavior of paste-into-system-clipboard.
        let current = crate::clipboard::read_os_clipboard_blocking();
        let joined = if current.trim().is_empty() {
            pgn.clone()
        } else {
            format!("{current}\n\n{pgn}")
        };
        let state = app.state::<crate::AppState>();
        if !crate::clipboard::system_write_back_sync(&state, &joined)? {
            crate::clipboard::emit_clipboard_changed(&app, pane);
            return Ok(vec![IngestReportDto {
                file: "Game transfer".into(),
                games_added: all_texts.len() as u32,
                games_restored: 0,
                games_skipped: all_skipped_total as u32,
                errors: all_skipped,
                error: None,
            }]);
        }
        return Err(CommandError::new(
            "clipboard_write_failed",
            "Could not update the system clipboard",
        ));
    }

    // Phase 2b: PGN file destination – extract and append one source at a
    // time, in chunks so whole-database transfers stay memory-bounded.
    // Appending is atomic per operation and does not dedup, matching
    // the clipboard-paste behavior for PGN panes; the cancel flag is checked
    // between every chunk.
    if destination_kind == "pgn" {
        let mut db = PgnDatabase::open(Path::new(destination_path)).map_err(cmd_error)?;
        let mut reports = Vec::new();
        for (index, source) in sources.iter().enumerate() {
            ensure_active()?;

            if source_games[index] == 0 {
                continue;
            }

            ctx.report(
                source_work_offsets[index],
                Some(operation_total),
                format!("{} · preparing", source.source_name),
            );

            let mut games_added = 0u32;
            let mut errors: Vec<(usize, String)> = Vec::new();
            let mut extract_skipped_total = 0usize;
            let mut texts_done = 0usize;
            for chunk in source_id_lists[index].chunks(TRANSFER_INGEST_CHUNK) {
                ensure_active()?;
                let extracted = extract_transfer_texts_cached(
                    &source.source_kind,
                    &source.source_path,
                    source.source_pane.as_deref(),
                    chunk,
                    &pgn_cache,
                    &mut cbdb_cache,
                    &mut cbh_cache,
                )?;
                extract_skipped_total += extracted.skipped_total;
                let remaining = MAX_TRANSFER_SKIP_ERRORS.saturating_sub(errors.len());
                errors.extend(extracted.skipped.into_iter().take(remaining));
                if extracted.texts.is_empty() {
                    continue;
                }
                let source_pgn = extracted.texts.join("\n\n");
                let done_base = texts_done;
                texts_done += extracted.texts.len();
                ctx.report(
                    source_work_offsets[index] + texts_done as u64 * 2,
                    Some(operation_total),
                    format!(
                        "{} · appending to PGN ({texts_done}/{})",
                        source.source_name,
                        source_games[index]
                    ),
                );
                let batch = append_pgn_batch(&mut db, &source.source_name, &source_pgn)?;
                games_added += batch.games_added;
                // Batch error indices are relative to the chunk text; shift
                // them onto the running total for a stable global numbering.
                let remaining = MAX_TRANSFER_SKIP_ERRORS.saturating_sub(errors.len());
                errors.extend(
                    batch
                        .errors
                        .into_iter()
                        .take(remaining)
                        .map(|(i, msg)| (i + done_base, msg)),
                );
            }
            reports.push(IngestReportDto {
                file: source.source_name.clone(),
                games_added,
                games_restored: 0,
                games_skipped: extract_skipped_total as u32,
                errors,
                error: None,
            });
        }
        let _ = crate::events::GamesChanged(GamesChangedDto {
            path: destination_path.clone(),
        })
        .emit(&app);
        return Ok(reports);
    }

    // Phase 2c: chess_browser database destination – extract and import one
    // source at a time, in chunks so whole-database transfers stay
    // memory-bounded. This lets the cancel flag be checked between every
    // chunk and gives visible progress during the (potentially slow) text
    // extraction.
    let mut db =
        Database::open_writer(Path::new(destination_path).to_path_buf()).map_err(cmd_error)?;
    let mut reports = Vec::new();
    for (index, source) in sources.iter().enumerate() {
        ensure_active()?;

        if source_games[index] == 0 {
            continue;
        }

        ctx.report(
            source_work_offsets[index],
            Some(operation_total),
            format!("{} · opening", source.source_name),
        );

        // Registry key for the whole-source re-transfer fast path: the file
        // byte hash for PGN/CBH sources, the identity-set digest for cbdb
        // sources (precomputed in the resolve phase; the guard keeps the
        // text ingest from ever hashing that path, which is a directory).
        // Whole-file attribution scopes reuse the same hash.
        let source_file_hash = whole_source_file_hash(source, &file_hash_cache, &pgn_cache);

        // Whole-source re-transfer fast path (see
        // `transfer_already_ingested`): registered source, nothing missing →
        // skip extraction and ingest entirely. Missing games do not qualify:
        // the transfer must run so it can restore/re-add them.
        if let Some(report) =
            transfer_already_ingested(&mut db, source, &source_id_lists[index], source_file_hash)?
        {
            ctx.report(
                source_work_offsets[index] + source_work_totals[index],
                Some(operation_total),
                format!("{} · already ingested", source.source_name),
            );
            reports.push(report);
            continue;
        }

        // Attribution scopes: whole-database cbdb transfers group the
        // source's games by the registered source they came from, so the
        // destination lists provenance (a, b, c) rather than only the
        // forwarding database; whole-file sources run one scope registered
        // as themselves; subset transfers run without attribution. One
        // bulk session per source: metadata indexes are dropped once and
        // recreated at `finish`, the tombstone set is prepared once, and
        // the board-search indexes compact once at the end (see
        // `BulkImport`).
        let scopes = build_transfer_scopes(
            source,
            source_file_hash,
            &file_hash_cache,
            &mut cbdb_cache,
            &source_id_lists[index],
        )?;
        let mut session = db.begin_bulk_import(None, None).map_err(cmd_error)?;
        let mut totals = TransferTotals::default();
        if let Err(e) = run_transfer_scopes(
            &mut session,
            source,
            &scopes,
            &source_id_lists[index],
            &cancel,
            |work, total, message| ctx.report(work, total, message),
            operation_total,
            source_work_offsets[index],
            source_games[index],
            &mut totals,
            &pgn_cache,
            &mut cbdb_cache,
            &mut cbh_cache,
        ) {
            // Cancel exits register the open scope as partial before
            // unwinding: the session's committed batches stay attributed
            // to their source, and dropping the scope unregistered would
            // leave those games invisible in the destination's properties
            // tab. Non-cancel errors keep the historical discard behavior
            // (nothing registered).
            if cancelled() {
                session.abort();
            }
            return Err(e);
        }
        let texts_done_final = totals.texts_done;
        session
            .finish(Some(&cancel), |event| {
                if cancelled() {
                    return Err(chess_browser_core::ChessBrowserError::Other(
                        TASK_CANCELLED.to_string(),
                    ));
                }
                let work = source_work_offsets[index]
                    + phase_work(event.phase, event.completed, source_games[index]);
                ctx.report(
                    work,
                    Some(operation_total),
                    format!(
                        "{} · {} · {} added ({texts_done_final}/{})",
                        source.source_name,
                        event.phase.as_str(),
                        event.games_added,
                        source_games[index]
                    ),
                );
                Ok(())
            })
            .map_err(cmd_error)?;
        // CBH extraction skips are capped in `errors`; the exact count rides
        // in `games_skipped` alongside ingest-level skips (duplicates).
        reports.push(IngestReportDto {
            file: PathBuf::from(&source.source_name).to_string_lossy().to_string(),
            games_added: totals.games_added,
            games_restored: totals.games_restored,
            games_skipped: totals.ingest_skipped + totals.extract_skipped_total as u32,
            errors: totals.errors,
            error: None,
        });
    }
    let _ = crate::events::GamesChanged(GamesChangedDto {
        path: destination_path.clone(),
    })
    .emit(&app);
    Ok(reports)
}

#[tauri::command]
#[specta::specta]
pub async fn clear_app_clipboard(
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<(), CommandError> {
    let path = crate::clipboard::ensure_app_clipboard_path()?;
    fs::write(&path, "")
        .map_err(|e| CommandError::new("io_error", format!("Failed to clear app clipboard: {e}")))?;
    *state.pgn_clipboard.lock().unwrap() = Some(crate::clipboard::PgnClipboardSlot { path });
    crate::clipboard::emit_clipboard_changed(&app, crate::clipboard::PANE_APP);
    let _ = crate::events::GamesChanged(GamesChangedDto {
        path: crate::clipboard::app_clipboard_path_str(),
    })
    .emit(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::append_pgn_batch;
    use super::chessbase_games_pgn_texts_outcome;
    use super::phase_work;
    use super::resolve_transfer_ids;
    use super::scope_id_slice;
    use super::transfer_already_ingested;
    use crate::dto::{GameSelectorDto, TransferSourceDto};
    use chess_browser_core::{ImportPhase, PgnDatabase};
    use std::collections::HashMap;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::AtomicBool;
    use std::time::{SystemTime, UNIX_EPOCH};

    const SAMPLE_GAME: &str = "[Event \"Transfer Test\"]\n[Site \"?\"]\n[Date \"2024.01.01\"]\n[Round \"1\"]\n[White \"A\"]\n[Black \"B\"]\n[Result \"*\"]\n\n1. e4 e5 *\n";

    fn temp_root(tag: &str) -> PathBuf {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock before epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("chess-browser-paste-{tag}-{suffix}"));
        fs::create_dir(&root).expect("create test directory");
        root
    }

    fn write_pgn(dir: &Path, name: &str, contents: &str) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, contents).expect("write pgn");
        path
    }

    #[test]
    fn append_pgn_batch_appends_games_and_reports() {
        let root = temp_root("append");
        let path = write_pgn(&root, "dest.pgn", SAMPLE_GAME);
        let mut db = PgnDatabase::open(&path).expect("open destination");

        let report = append_pgn_batch(&mut db, "source.pgn", SAMPLE_GAME).expect("append batch");

        assert_eq!(report.file, "source.pgn");
        assert_eq!(report.games_added, 1);
        assert!(report.errors.is_empty());
        let reopened = PgnDatabase::open_existing(&path).expect("reopen destination");
        assert_eq!(reopened.game_count(), 2);
    }

    #[test]
    fn append_pgn_batch_reports_invalid_games() {
        let root = temp_root("append-invalid");
        let path = write_pgn(&root, "dest.pgn", SAMPLE_GAME);
        let mut db = PgnDatabase::open(&path).expect("open destination");

        let report = append_pgn_batch(
            &mut db,
            "broken.pgn",
            "[Event \"Bad\"]\n[Result \"*\"]\n\n1. e5 *\n",
        )
        .expect("append batch");

        assert_eq!(report.games_added, 0);
        assert_eq!(report.errors.len(), 1);
        let reopened = PgnDatabase::open_existing(&path).expect("reopen destination");
        assert_eq!(reopened.game_count(), 1);
    }

    #[test]
    fn phase_work_is_bounded_and_monotonic() {
        let values = [
            phase_work(ImportPhase::Opening, 0, 2),
            phase_work(ImportPhase::Parsing, 1, 2),
            phase_work(ImportPhase::Parsing, 2, 2),
            phase_work(ImportPhase::Persisting, 0, 2),
            phase_work(ImportPhase::Persisting, 3, 2),
            phase_work(ImportPhase::Completed, 1, 2),
        ];

        assert_eq!(values, [0, 1, 2, 2, 5, 5]);
        assert!(values.windows(2).all(|pair| pair[0] <= pair[1]));
    }

    #[test]
    fn phase_work_clamps_parser_count_mismatches() {
        assert_eq!(phase_work(ImportPhase::Parsing, 99, 2), 2);
        assert_eq!(phase_work(ImportPhase::Persisting, 99, 2), 5);
    }

    /// Regression: a multi-chunk source reports per-chunk `event.completed`
    /// (restarting near 0 on every chunk), so the transfer must add the games
    /// already done in earlier chunks (`done_before`) to the within-chunk
    /// count. Without that, the reported work drops back to the source
    /// offset whenever a new chunk begins its Parsing phase.
    #[test]
    fn chunked_transfer_progress_stays_monotonic_across_chunks() {
        // 6 chunks of a 3000-game source.
        let file_games = 3000u64;
        let chunk_size = 512u64;
        let chunks = 6;
        let mut work_sampled: Vec<u64> = Vec::new();
        let mut done_before = 0u64;
        for _ in 0..chunks {
            // First within-chunk event of Parsing (completed resets to 0).
            work_sampled.push(phase_work(ImportPhase::Parsing, done_before, file_games));
            // Last within-chunk event of Parsing.
            work_sampled.push(phase_work(
                ImportPhase::Parsing,
                done_before + chunk_size,
                file_games,
            ));
            done_before += chunk_size;
        }
        // The bar must never slide backwards across chunk boundaries.
        assert!(
            work_sampled.windows(2).all(|w| w[0] <= w[1]),
            "chunked Parsing progress regressed: {work_sampled:?}"
        );
        // And each chunk's very first Parsing event reflects the already-done
        // games rather than resetting the source to its start offset.
        assert_eq!(phase_work(ImportPhase::Parsing, 0, file_games), 0);
        assert!(work_sampled[2] > 0);
    }

    /// Minimal classic-CBH fixture: 4 records (game, guiding text, deleted
    /// game, game). `corrupt_second` points the second game at an out-of-
    /// range CBG offset so extraction must skip (not abort) it.
    fn sparse_cbh_stem(dir: &Path, corrupt_second: bool) -> PathBuf {
        let stem = dir.join("sparse");
        let mut cbh = vec![0u8; 46];
        cbh[6..10].copy_from_slice(&5u32.to_be_bytes());
        let mut record = |flags: u8, cbg_offset: u32| {
            let mut raw = [0u8; 46];
            raw[0] = flags;
            raw[1..5].copy_from_slice(&cbg_offset.to_be_bytes());
            cbh.extend_from_slice(&raw);
        };
        record(0x01, 26);
        record(0x02, 0);
        record(0x81, 0);
        record(0x01, if corrupt_second { 0x00FF_FFFF } else { 30 });
        fs::write(stem.with_extension("cbh"), &cbh).expect("write .cbh");
        let mut cbg = vec![0u8; 26];
        cbg.extend_from_slice(&4u32.to_be_bytes());
        cbg.extend_from_slice(&4u32.to_be_bytes());
        fs::write(stem.with_extension("cbg"), &cbg).expect("write .cbg");
        stem
    }

    fn whole_db_source(stem: &Path) -> TransferSourceDto {
        TransferSourceDto {
            source_kind: "chessbase".to_string(),
            source_path: stem.with_extension("cbh").to_string_lossy().to_string(),
            source_pane: None,
            source_ids: Vec::new(),
            all_games: true,
            // Deliberately present: whole-DB transfers must ignore it.
            selector: Some(GameSelectorDto::AllMatching {
                filter: None,
                exclude_ids: Vec::new(),
            }),
            source_name: "sparse".to_string(),
        }
    }

    #[test]
    fn chessbase_whole_db_resolves_record_ids_ignoring_selector() {
        let root = temp_root("cbh-resolve");
        let stem = sparse_cbh_stem(&root, false);
        let ids = resolve_transfer_ids(&whole_db_source(&stem)).expect("resolve");
        // Record indices, not dense ordinals: ordinal 1 is guiding text.
        assert_eq!(ids, vec![0, 3]);
    }

    #[test]
    fn chessbase_extract_skips_poison_game_instead_of_aborting() {
        let root = temp_root("cbh-skip");
        let stem = sparse_cbh_stem(&root, true);
        let db = chess_browser_core::ChessbaseDb::open(&stem.with_extension("cbh"))
            .expect("open cbh");
        let outcome = chessbase_games_pgn_texts_outcome(&db, &[0, 1, 3]).expect("extract outcome");
        assert_eq!(outcome.texts.len(), 1, "only the healthy game converts");
        assert_eq!(outcome.skipped_total, 2, "guiding text + corrupt game skip");
        assert!(outcome.skipped.iter().any(|(id, _)| *id == 1));
        assert!(outcome.skipped.iter().any(|(id, _)| *id == 3));
        assert!(!outcome.texts[0].is_empty(), "healthy game yields PGN text");
    }

    // -- Import-source registration / "already ingested" fast path ----------

    const TWO_GAME_PGN: &str = "[Event \"One\"]\n[White \"Alice\"]\n[Black \"Bob\"]\n[Result \"1-0\"]\n\n1. e4 e5 1-0\n\n[Event \"Two\"]\n[White \"Carol\"]\n[Black \"Dave\"]\n[Result \"1-0\"]\n\n1. d4 d5 1-0\n";

    /// Creates a cbdb database (a directory) holding the given PGN text.
    fn make_cbdb(dir: &Path, name: &str, pgn: &str) -> PathBuf {
        let path = dir.join(name);
        let mut db =
            chess_browser_core::Database::open_or_create(path.clone()).expect("create cbdb");
        db.ingest_pgn_text_with_progress(pgn, PathBuf::from(name), None, |_| Ok(()))
            .expect("ingest fixture games");
        db.close().expect("close cbdb");
        path
    }

    fn cbdb_source(path: &Path, all_games: bool) -> TransferSourceDto {
        TransferSourceDto {
            source_kind: "chess_browser".to_string(),
            source_path: path.to_string_lossy().to_string(),
            source_pane: None,
            source_ids: Vec::new(),
            all_games,
            selector: None,
            source_name: "source".to_string(),
        }
    }

    /// The bulk-session ingest `run_game_transfer_job` performs into a cbdb
    /// destination, with whole-file attribution/registration.
    fn transfer_into(
        dest: &mut chess_browser_core::Database,
        source_path: &Path,
        source_hash: Option<u64>,
        pgn: &str,
    ) -> chess_browser_core::IngestReport {
        let mut session = dest
            .begin_bulk_import(Some(source_path), source_hash)
            .expect("begin bulk import");
        let report = session
            .ingest_text_chunk(pgn, PathBuf::from("source"), None, |_| Ok(()))
            .expect("ingest transfer chunk");
        session.finish(None, |_| Ok(())).expect("finish session");
        report
    }

    fn first_source_presence(db_path: &Path) -> chess_browser_core::SourcePresence {
        chess_browser_core::maintenance_report(db_path)
            .expect("maintenance report")
            .status
            .imported_files[0]
            .presence
            .expect("source is tracked")
    }

    #[test]
    fn cbdb_whole_transfer_registers_and_attributes_source() {
        let root = temp_root("cbdb-register");
        let src_path = make_cbdb(&root, "source.cbdb", TWO_GAME_PGN);
        let dst_path = root.join("dest.cbdb");
        let digest = chess_browser_core::source_digest_from_path(&src_path).expect("digest");

        // Extract + ingest, exactly as the transfer job does per chunk.
        let src = chess_browser_core::Database::open_reader(src_path.clone()).unwrap();
        let texts = src
            .game_pgn_texts(&[
                chess_browser_core::CbdbGameId(0),
                chess_browser_core::CbdbGameId(1),
            ])
            .unwrap();
        drop(src);
        let mut dst = chess_browser_core::Database::open_or_create(dst_path.clone()).unwrap();
        let report = transfer_into(&mut dst, &src_path, Some(digest), &texts.join("\n\n"));
        assert_eq!(report.games_added, 2);
        assert_eq!(dst.imported_files().len(), 1);
        dst.close().unwrap();

        // The registry names the source path and the ledger credits it with
        // both games — the Properties "Imported files" view relies on this.
        let status = chess_browser_core::maintenance_report(&dst_path).unwrap();
        assert_eq!(status.status.imported_files[0].path, src_path);
        let presence = first_source_presence(&dst_path);
        assert_eq!(presence.expected, Some(2));
        assert_eq!(presence.live, 2);
        assert!(presence.is_complete());
    }

    #[test]
    fn cbdb_cancelled_transfer_without_committed_games_leaves_no_trace() {
        let root = temp_root("cbdb-cancelled");
        let src_path = make_cbdb(&root, "source.cbdb", TWO_GAME_PGN);
        let dst_path = root.join("dest.cbdb");
        let digest = chess_browser_core::source_digest_from_path(&src_path).unwrap();

        // The cancel path for a source whose games never reached a persist
        // batch (under PERSIST_BATCH_SIZE): the session aborts with an
        // empty ledger, so nothing was transferred, nothing is attributed
        // and no partial source is registered.
        let mut dst = chess_browser_core::Database::open_or_create(dst_path.clone()).unwrap();
        let mut session = dst
            .begin_bulk_import(Some(&src_path), Some(digest))
            .unwrap();
        session
            .ingest_text_chunk(TWO_GAME_PGN, PathBuf::from("source"), None, |_| Ok(()))
            .unwrap();
        session.abort();
        assert!(dst.imported_files().is_empty());
        assert_eq!(dst.game_count().unwrap(), 0);
        dst.close().unwrap();
        let status = chess_browser_core::maintenance_report(&dst_path).unwrap();
        assert!(status.status.imported_files.is_empty());
    }

    /// Distinct game bodies so provenance fixtures never collide on game
    /// identity (dedup would otherwise collapse them on transfer).
    fn single_game(event: &str, moves: &str) -> String {
        format!("[Event \"{event}\"]\n[White \"W{event}\"]\n[Black \"B{event}\"]\n[Result \"1-0\"]\n\n{moves} 1-0\n")
    }

    fn bulk_game(i: usize) -> String {
        format!("[Event \"Bulk\"]\n[White \"P{i}\"]\n[Black \"Q{i}\"]\n[Result \"1-0\"]\n\n1. e4 e5 1-0\n")
    }

    /// The provenance-scoped ingest `run_game_transfer_job` performs into a
    /// cbdb destination: resolve (caches the reader and the source digest),
    /// build the attribution scopes, run them through one bulk session.
    fn transfer_into_provenance(
        dest: &mut chess_browser_core::Database,
        source: &TransferSourceDto,
    ) {
        let mut pgn_cache: super::PgnSourceCache = HashMap::new();
        let mut cbdb_cache: super::CbdbSourceCache = HashMap::new();
        let mut cbh_cache: super::CbhSourceCache = HashMap::new();
        let mut file_hash_cache: super::FileHashCache = HashMap::new();
        let ids = super::resolve_transfer_ids_cached(
            source,
            &mut pgn_cache,
            &mut cbdb_cache,
            &mut file_hash_cache,
        )
        .expect("resolve ids");
        let source_file_hash =
            super::whole_source_file_hash(source, &file_hash_cache, &pgn_cache);
        let scopes = super::build_transfer_scopes(
            source,
            source_file_hash,
            &file_hash_cache,
            &mut cbdb_cache,
            &ids,
        )
        .expect("build scopes");
        let mut session = dest.begin_bulk_import(None, None).expect("begin session");
        let mut totals = super::TransferTotals::default();
        let cancel = AtomicBool::new(false);
        if let Err(e) = super::run_transfer_scopes(
            &mut session,
            source,
            &scopes,
            &ids,
            &cancel,
            |_, _, _| {},
            0,
            0,
            ids.len() as u64,
            &mut totals,
            &pgn_cache,
            &mut cbdb_cache,
            &mut cbh_cache,
        ) {
            session.abort();
            panic!("transfer failed: {e}");
        }
        session.finish(None, |_| Ok(())).expect("finish session");
    }

    #[test]
    fn plan_cbdb_groups_partitions_by_source_and_appends_own_group() {
        let root = temp_root("cbdb-plan");
        let pgn_a = single_game("A", "1. e4 e5");
        let pgn_b = single_game("B", "1. d4 d5");
        let pgn_c = single_game("C", "1. c4 e5");
        let a_path = write_pgn(&root, "a.pgn", &pgn_a);
        let b_path = write_pgn(&root, "b.pgn", &pgn_b);
        let c_path = write_pgn(&root, "c.pgn", &pgn_c);

        // x imports a, b and c, plus one pasted game of its own.
        let x_path = root.join("x.cbdb");
        {
            let mut x = chess_browser_core::Database::open_or_create(x_path.clone()).unwrap();
            x.ingest_pgn(&a_path).unwrap();
            x.ingest_pgn(&b_path).unwrap();
            x.ingest_pgn(&c_path).unwrap();
            x.ingest_pgn_text_with_progress(
                &single_game("X", "1. g3 g6"),
                PathBuf::from("x"),
                None,
                |_| Ok(()),
            )
            .unwrap();
            x.close().unwrap();
        }

        let reader = chess_browser_core::Database::open_reader(x_path.clone()).unwrap();
        let own_digest = chess_browser_core::source_digest_from_path(&x_path).unwrap();
        let scopes =
            super::plan_cbdb_groups(&reader, &x_path, own_digest, &[0, 1, 2, 3]).unwrap();

        // Three provenance groups (one per imported file) plus the own
        // group last, carrying the forwarding database's digest and path.
        assert_eq!(scopes.len(), 4);
        let (own_hash, own_path, own_register, own_ids) = match scopes.last().unwrap() {
            super::TransferScope::Provenance {
                file_hash,
                path,
                register,
                ids,
                ..
            } => (*file_hash, path.clone(), *register, ids),
            super::TransferScope::Unattributed { .. } => panic!("expected provenance scope"),
        };
        assert_eq!(own_hash, own_digest);
        assert_eq!(own_path, x_path);
        assert_eq!(
            own_register,
            chess_browser_core::ScopeRegistration::IfContributed
        );
        assert_eq!(scope_id_slice(own_ids, &[0, 1, 2, 3]), &[3]);

        // The provenance groups carry the paths recorded in x's registry,
        // one game each, registered unconditionally.
        let mut paths: Vec<PathBuf> = scopes[..3]
            .iter()
            .map(|scope| match scope {
                super::TransferScope::Provenance { path, .. } => path.clone(),
                super::TransferScope::Unattributed { .. } => panic!("expected provenance scope"),
            })
            .collect();
        paths.sort();
        let mut expected_paths = vec![a_path, b_path, c_path];
        expected_paths.sort();
        assert_eq!(paths, expected_paths);
        for scope in &scopes[..3] {
            match scope {
                super::TransferScope::Provenance {
                    register, ids, ..
                } => {
                    assert_eq!(*register, chess_browser_core::ScopeRegistration::Always);
                    assert_eq!(scope_id_slice(ids, &[0, 1, 2, 3]).len(), 1);
                }
                super::TransferScope::Unattributed { .. } => panic!("expected provenance scope"),
            }
        }
    }

    #[test]
    fn cbdb_transfer_propagates_provenance() {
        let root = temp_root("cbdb-provenance");

        // x.cbdb imports a, b and c; y.cbdb imports d plus two pasted
        // games. Transferring x + y into z must list a, b, c, d and y —
        // not x, which only forwarded games from a, b and c.
        let a_path = write_pgn(&root, "a.pgn", &single_game("A", "1. e4 e5"));
        let b_path = write_pgn(&root, "b.pgn", &single_game("B", "1. d4 d5"));
        let c_path = write_pgn(&root, "c.pgn", &single_game("C", "1. c4 e5"));
        let d_path = write_pgn(&root, "d.pgn", &single_game("D", "1. Nf3 Nf6"));
        let pgn_own = format!(
            "{}\n\n{}",
            single_game("Y1", "1. g3 g6"),
            single_game("Y2", "1. b3 b6")
        );

        let x_path = root.join("x.cbdb");
        {
            let mut x = chess_browser_core::Database::open_or_create(x_path.clone()).unwrap();
            x.ingest_pgn(&a_path).unwrap();
            x.ingest_pgn(&b_path).unwrap();
            x.ingest_pgn(&c_path).unwrap();
            x.close().unwrap();
        }
        let y_path = root.join("y.cbdb");
        {
            let mut y = chess_browser_core::Database::open_or_create(y_path.clone()).unwrap();
            y.ingest_pgn(&d_path).unwrap();
            y.ingest_pgn_text_with_progress(&pgn_own, PathBuf::from("pasted"), None, |_| Ok(()))
                .unwrap();
            y.close().unwrap();
        }

        let z_path = root.join("z.cbdb");
        let mut z = chess_browser_core::Database::open_or_create(z_path.clone()).unwrap();
        transfer_into_provenance(&mut z, &cbdb_source(&x_path, true));
        transfer_into_provenance(&mut z, &cbdb_source(&y_path, true));

        assert_eq!(z.game_count().unwrap(), 6);
        z.close().unwrap();
        let status = chess_browser_core::maintenance_report(&z_path).unwrap();
        let files = &status.status.imported_files;
        let name_of = |p: &Path| {
            p.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default()
        };
        let listed: Vec<String> = files.iter().map(|f| name_of(&f.path)).collect();
        assert_eq!(listed.len(), 5, "{listed:?}");
        for expected in ["a.pgn", "b.pgn", "c.pgn", "d.pgn", "y.cbdb"] {
            assert!(listed.contains(&expected.to_string()), "{listed:?}");
        }
        assert!(!listed.iter().any(|name| name.contains("x.cbdb")));

        // Presence: each propagated source complete with its own games; y
        // owns exactly its two pasted games (d's game belongs to d).
        for (name, expected) in [
            ("a.pgn", 1u64),
            ("b.pgn", 1),
            ("c.pgn", 1),
            ("d.pgn", 1),
            ("y.cbdb", 2),
        ] {
            let entry = files
                .iter()
                .find(|f| name_of(&f.path) == name)
                .unwrap_or_else(|| panic!("{name} listed"));
            let presence = entry.presence.as_ref().unwrap();
            assert_eq!(presence.expected, Some(expected), "{name}");
            assert!(!presence.partial, "{name}");
            assert!(presence.is_complete(), "{name}");
        }
    }

    #[test]
    fn cbdb_transfer_propagates_provenance_with_pre_resolved_ids() {
        // The GUI drop flow resolves ids in the inspect phase and submits the
        // task with them pre-filled; resolve then returns before opening the
        // source, so scope planning must open it itself. Regression: the
        // reader-cache miss used to silently degrade the transfer to the
        // unattributed fallback — games arrived but the destination
        // registered no import source at all.
        let root = temp_root("cbdb-provenance-inspect");
        let a_path = write_pgn(&root, "a.pgn", &single_game("A", "1. e4 e5"));
        let x_path = root.join("x.cbdb");
        {
            let mut x = chess_browser_core::Database::open_or_create(x_path.clone()).unwrap();
            x.ingest_pgn(&a_path).unwrap();
            x.close().unwrap();
        }

        let mut dto = cbdb_source(&x_path, true);
        dto.source_ids = vec![0];
        let z_path = root.join("z.cbdb");
        let mut z = chess_browser_core::Database::open_or_create(z_path.clone()).unwrap();
        transfer_into_provenance(&mut z, &dto);
        assert_eq!(z.game_count().unwrap(), 1);
        z.close().unwrap();

        let status = chess_browser_core::maintenance_report(&z_path).unwrap();
        let files = &status.status.imported_files;
        let listed: Vec<String> = files
            .iter()
            .map(|f| f.path.to_string_lossy().to_string())
            .collect();
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert!(listed[0].ends_with("a.pgn"), "{listed:?}");
        let presence = files[0].presence.as_ref().unwrap();
        assert_eq!(presence.expected, Some(1));
        assert!(!presence.partial);
        assert!(presence.is_complete());
    }

    #[test]
    fn cbdb_transfer_propagates_partial_provenance() {
        let root = temp_root("cbdb-partial-prop");

        // a.pgn's import into x was cancelled after one committed persist
        // batch: x's ledger flags a partial with 10,240 committed games.
        let a_path = write_pgn(
            &root,
            "a.pgn",
            &(0..10_500).map(bulk_game).collect::<Vec<_>>().join("\n\n"),
        );
        let x_path = root.join("x.cbdb");
        {
            let mut x = chess_browser_core::Database::open_or_create(x_path.clone()).unwrap();
            let mut session = x.begin_bulk_import(Some(&a_path), None).unwrap();
            let texts: Vec<String> = (0..10_500).map(bulk_game).collect();
            for chunk in texts.chunks(512) {
                session
                    .ingest_text_chunk(&chunk.join("\n\n"), PathBuf::from("a"), None, |_| Ok(()))
                    .unwrap();
            }
            let cancel = AtomicBool::new(true);
            let tail: Vec<String> = (10_500..11_012).map(bulk_game).collect();
            session
                .ingest_text_chunk(
                    &tail.join("\n\n"),
                    PathBuf::from("a"),
                    Some(&cancel),
                    |_| Ok(()),
                )
                .unwrap();
            session.abort();
            x.close().unwrap();
        }

        // Transferring x into z propagates a with its partial flag: the
        // chain never completed a's import, so z must not call it complete.
        let z_path = root.join("z.cbdb");
        let mut z = chess_browser_core::Database::open_or_create(z_path.clone()).unwrap();
        transfer_into_provenance(&mut z, &cbdb_source(&x_path, true));
        let status = chess_browser_core::maintenance_report(&z_path).unwrap();
        assert_eq!(status.status.imported_files.len(), 1);
        let presence = status.status.imported_files[0]
            .presence
            .as_ref()
            .expect("a tracked");
        assert_eq!(presence.expected, Some(10_240));
        assert_eq!(presence.live, 10_240);
        assert!(presence.partial);
        assert!(!presence.is_complete());
        assert_eq!(z.game_count().unwrap(), 10_240);
        z.close().unwrap();
    }

    #[test]
    fn cbdb_retransfer_skips_and_renamed_copy_still_skips() {
        let root = temp_root("cbdb-skip");
        let src_path = make_cbdb(&root, "source.cbdb", TWO_GAME_PGN);
        let mut dst =
            chess_browser_core::Database::open_or_create(root.join("dest.cbdb")).unwrap();
        let digest = chess_browser_core::source_digest_from_path(&src_path).unwrap();
        let dto = cbdb_source(&src_path, true);

        // Fresh destination: nothing registered yet, no skip.
        assert!(transfer_already_ingested(&mut dst, &dto, &[0, 1], Some(digest))
            .unwrap()
            .is_none());

        transfer_into(&mut dst, &src_path, Some(digest), TWO_GAME_PGN);

        // Second transfer of the same source: registered, nothing missing →
        // skip completely.
        let report = transfer_already_ingested(&mut dst, &dto, &[0, 1], Some(digest))
            .unwrap()
            .expect("skip on retransfer");
        assert_eq!(report.games_added, 0);
        assert_eq!(report.games_skipped, 2);
        assert_eq!(report.errors, vec![(0, "File already ingested".to_string())]);

        // A renamed copy of the source digests identically: the skip must
        // not depend on the file name.
        let renamed = root.join("renamed.cbdb");
        fs::create_dir_all(&renamed).unwrap();
        for name in ["games.dat", "games.idx", "metadata.db"] {
            fs::copy(src_path.join(name), renamed.join(name)).unwrap();
        }
        assert_eq!(
            chess_browser_core::source_digest_from_path(&renamed).unwrap(),
            digest
        );
        let renamed_dto = cbdb_source(&renamed, true);
        assert!(transfer_already_ingested(&mut dst, &renamed_dto, &[0, 1], Some(digest))
            .unwrap()
            .is_some());

        // An unknown digest never skips.
        assert!(transfer_already_ingested(&mut dst, &dto, &[0, 1], Some(digest ^ 1))
            .unwrap()
            .is_none());
    }

    #[test]
    fn cbdb_missing_game_blocks_skip_until_restored() {
        let root = temp_root("cbdb-restore");
        let src_path = make_cbdb(&root, "source.cbdb", TWO_GAME_PGN);
        let mut dst =
            chess_browser_core::Database::open_or_create(root.join("dest.cbdb")).unwrap();
        let digest = chess_browser_core::source_digest_from_path(&src_path).unwrap();
        transfer_into(&mut dst, &src_path, Some(digest), TWO_GAME_PGN);

        // A soft-deleted game is missing: no skip, the transfer must run to
        // restore it.
        dst.delete_game(chess_browser_core::CbdbGameId(0)).unwrap();
        let dto = cbdb_source(&src_path, true);
        assert!(transfer_already_ingested(&mut dst, &dto, &[0, 1], Some(digest))
            .unwrap()
            .is_none());

        let report = transfer_into(&mut dst, &src_path, Some(digest), TWO_GAME_PGN);
        assert_eq!(report.games_restored, 1);
        assert_eq!(report.games_added, 0);
        assert!(transfer_already_ingested(&mut dst, &dto, &[0, 1], Some(digest))
            .unwrap()
            .is_some());
    }

    #[test]
    fn cbdb_partial_transfer_never_skips() {
        let root = temp_root("cbdb-partial");
        let src_path = make_cbdb(&root, "source.cbdb", TWO_GAME_PGN);
        let mut dst =
            chess_browser_core::Database::open_or_create(root.join("dest.cbdb")).unwrap();
        let digest = chess_browser_core::source_digest_from_path(&src_path).unwrap();
        transfer_into(&mut dst, &src_path, Some(digest), TWO_GAME_PGN);

        // Selector/row-subset transfers are not whole-file sources: presence
        // semantics belong to all-games transfers only.
        let dto = cbdb_source(&src_path, false);
        assert!(transfer_already_ingested(&mut dst, &dto, &[0], Some(digest))
            .unwrap()
            .is_none());
    }

    #[test]
    fn pgn_source_transfer_skips_until_identity_edited() {
        let root = temp_root("pgn-skip");
        let src_path = write_pgn(&root, "source.pgn", TWO_GAME_PGN);
        let mut dst =
            chess_browser_core::Database::open_or_create(root.join("dest.cbdb")).unwrap();
        let mut file = fs::File::open(&src_path).unwrap();
        let (hash, _) = chess_browser_core::hash_and_count_reader(&mut file).unwrap();

        // No registry entry yet: no skip.
        let dto = TransferSourceDto {
            source_kind: "pgn".to_string(),
            source_path: src_path.to_string_lossy().to_string(),
            source_pane: None,
            source_ids: Vec::new(),
            all_games: true,
            selector: None,
            source_name: "source.pgn".to_string(),
        };
        assert!(transfer_already_ingested(&mut dst, &dto, &[0, 1], Some(hash))
            .unwrap()
            .is_none());

        // Whole-file PGN transfer registers the file by content hash.
        let report = transfer_into(&mut dst, &src_path, Some(hash), TWO_GAME_PGN);
        assert_eq!(report.games_added, 2);
        assert!(transfer_already_ingested(&mut dst, &dto, &[0, 1], Some(hash))
            .unwrap()
            .is_some());

        // Editing a destination game's identity makes the original missing:
        // the next transfer must run and re-add it.
        let mut tags = dst
            .get_game(chess_browser_core::CbdbGameId(0))
            .unwrap()
            .unwrap()
            .tags;
        tags.white = Some("Mallory".into());
        dst.save_game(
            chess_browser_core::CbdbGameId(0),
            &tags,
            &[],
            &chess_browser_core::AnnotatedGame {
                initial_comment: None,
                initial_tags: Vec::new(),
                moves: vec![
                    chess_browser_core::AnnotatedMove {
                        san: "e4".into(),
                        uci: "e2e4".into(),
                        nags: vec![],
                        comment: None,
                        tags: vec![],
                        variations: vec![],
                    },
                    chess_browser_core::AnnotatedMove {
                        san: "e5".into(),
                        uci: "e7e5".into(),
                        nags: vec![],
                        comment: None,
                        tags: vec![],
                        variations: vec![],
                    },
                ],
            },
        )
        .unwrap();
        assert!(transfer_already_ingested(&mut dst, &dto, &[0, 1], Some(hash))
            .unwrap()
            .is_none());
        let restored = transfer_into(&mut dst, &src_path, Some(hash), TWO_GAME_PGN);
        assert_eq!(restored.games_added, 1);
    }

    #[test]
    fn cbh_source_transfer_skips_on_retransfer() {
        let root = temp_root("cbh-retransfer");
        let stem = sparse_cbh_stem(&root, false);
        let cbh_path = stem.with_extension("cbh");
        let mut dst =
            chess_browser_core::Database::open_or_create(root.join("dest.cbdb")).unwrap();
        let mut file = fs::File::open(&cbh_path).unwrap();
        let (hash, _) = chess_browser_core::hash_and_count_reader(&mut file).unwrap();

        // Extract the two healthy games exactly like the transfer job does,
        // then ingest with whole-file attribution. The identity hashes the
        // CBH collector derives must match what the ingest computes —
        // otherwise the re-transfer below could never skip.
        let outcome = chessbase_games_pgn_texts_outcome(
            &chess_browser_core::ChessbaseDb::open(&cbh_path).unwrap(),
            &resolve_transfer_ids(&whole_db_source(&stem)).unwrap(),
        )
        .unwrap();
        assert_eq!(outcome.texts.len(), 2);
        // Both fixture games are empty with no tags, so they share one
        // identity and the ingest dedups them into a single stored game.
        let report = transfer_into(&mut dst, &cbh_path, Some(hash), &outcome.texts.join("\n\n"));
        assert_eq!(report.games_added, 1);

        let dto = whole_db_source(&stem);
        let skipped = transfer_already_ingested(&mut dst, &dto, &[0, 3], Some(hash))
            .unwrap()
            .expect("cbh retransfer skips");
        assert_eq!(skipped.games_skipped, 2);
    }

    #[test]
    fn cbh_chunked_bulk_session_dedups_across_chunks_and_registers_source() {
        let root = temp_root("cbh-bulk");
        let stem = sparse_cbh_stem(&root, false);
        let cbh_path = stem.with_extension("cbh");
        let mut dst =
            chess_browser_core::Database::open_or_create(root.join("dest.cbdb")).unwrap();
        let mut file = fs::File::open(&cbh_path).unwrap();
        let (hash, _) = chess_browser_core::hash_and_count_reader(&mut file).unwrap();

        // One game per chunk: the two fixture games share an identity and
        // land in different chunks, so the second must be skipped through
        // the session's unpersisted-window seen set.
        let db = chess_browser_core::ChessbaseDb::open(&cbh_path).unwrap();
        let ids = resolve_transfer_ids(&whole_db_source(&stem)).unwrap();
        let outcome = chessbase_games_pgn_texts_outcome(&db, &ids).unwrap();

        let mut session = dst
            .begin_bulk_import(Some(&cbh_path), Some(hash))
            .unwrap();
        let mut added = 0;
        let mut skipped = 0;
        for text in &outcome.texts {
            let report = session
                .ingest_text_chunk(text, PathBuf::from("sparse"), None, |_| Ok(()))
                .unwrap();
            added += report.games_added;
            skipped += report.games_skipped;
        }
        session.finish(None, |_| Ok(())).unwrap();
        assert_eq!(added, 1, "the duplicate identity is skipped cross-chunk");
        assert_eq!(skipped, 1);
        assert_eq!(dst.game_count().unwrap(), 1);
        assert_eq!(dst.imported_files().len(), 1);

        // Whole-source re-transfer of the same CBH skips via the registry.
        let dto = whole_db_source(&stem);
        let skipped_report =
            transfer_already_ingested(&mut dst, &dto, &ids, Some(hash)).unwrap();
        assert!(skipped_report.is_some(), "cbh retransfer skips");
    }

    /// The convert flow's direct arm: `ingest_chessbase_ids` decodes without
    /// any PGN text, dedups duplicate identities across chunks, and the
    /// whole-source registration still lets a re-transfer skip.
    #[test]
    fn cbh_direct_bulk_session_dedups_and_registers_source() {
        let root = temp_root("cbh-direct");
        let stem = sparse_cbh_stem(&root, false);
        let cbh_path = stem.with_extension("cbh");
        let mut dst =
            chess_browser_core::Database::open_or_create(root.join("dest.cbdb")).unwrap();
        let mut file = fs::File::open(&cbh_path).unwrap();
        let (hash, _) = chess_browser_core::hash_and_count_reader(&mut file).unwrap();

        let db = chess_browser_core::ChessbaseDb::open(&cbh_path).unwrap();
        let ids = resolve_transfer_ids(&whole_db_source(&stem)).unwrap();

        let mut session = dst
            .begin_bulk_import(Some(&cbh_path), Some(hash))
            .unwrap();
        let mut added = 0u32;
        let mut skipped = 0u32;
        for chunk in ids.chunks(1) {
            let report = session
                .ingest_chessbase_ids(&db, chunk, None, |_| Ok(()))
                .unwrap();
            added += report.games_added;
            skipped += report.games_skipped;
        }
        session.finish(None, |_| Ok(())).unwrap();
        // Both fixture games share one identity; the second chunk skips.
        assert_eq!(added, 1);
        assert_eq!(skipped, 1);
        assert_eq!(dst.game_count().unwrap(), 1);
        assert_eq!(dst.imported_files().len(), 1);

        let dto = whole_db_source(&stem);
        assert!(
            transfer_already_ingested(&mut dst, &dto, &ids, Some(hash))
                .unwrap()
                .is_some(),
            "direct-path retransfer skips via the registry"
        );
    }

    #[test]
    fn resolve_caches_cbdb_digest_for_whole_db_sources() {
        let root = temp_root("cbdb-resolve-cache");
        let src_path = make_cbdb(&root, "source.cbdb", TWO_GAME_PGN);
        let digest = chess_browser_core::source_digest_from_path(&src_path).unwrap();
        let dto = cbdb_source(&src_path, true);

        // Fresh resolve (no ids): digest lands in the cache for phase 2.
        let mut pgn_cache = super::PgnSourceCache::new();
        let mut cbdb_cache = super::CbdbSourceCache::new();
        let mut hash_cache = super::FileHashCache::new();
        let ids = super::resolve_transfer_ids_cached(
            &dto,
            &mut pgn_cache,
            &mut cbdb_cache,
            &mut hash_cache,
        )
        .unwrap();
        assert_eq!(ids, vec![0, 1]);
        assert_eq!(hash_cache.get(dto.source_path.as_str()), Some(&digest));

        // Pre-resolved ids (inspect flow): the early-return branch must
        // populate the digest cache as well. The reader cache is fresh, as
        // in the real flow — inspect runs in its own command, so the task
        // job starts without any opened source.
        let mut dto_inspect = cbdb_source(&src_path, true);
        dto_inspect.source_ids = vec![0, 1];
        let mut cbdb_cache = super::CbdbSourceCache::new();
        let mut hash_cache = super::FileHashCache::new();
        super::resolve_transfer_ids_cached(
            &dto_inspect,
            &mut pgn_cache,
            &mut cbdb_cache,
            &mut hash_cache,
        )
        .unwrap();
        assert_eq!(hash_cache.get(dto.source_path.as_str()), Some(&digest));
        // Resolve deliberately does not open the source (phase 2 owns that);
        // scope planning opens it on demand (see
        // cbdb_transfer_propagates_provenance_with_pre_resolved_ids).
        assert!(!cbdb_cache.contains_key(dto.source_path.as_str()));

        // Partial (selector/row) transfers never need a digest: none is
        // computed for them.
        let partial = cbdb_source(&src_path, false);
        let mut hash_cache = super::FileHashCache::new();
        super::resolve_transfer_ids_cached(
            &partial,
            &mut pgn_cache,
            &mut cbdb_cache,
            &mut hash_cache,
        )
        .unwrap();
        assert!(!hash_cache.contains_key(partial.source_path.as_str()));
    }
}
