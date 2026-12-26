//! PGN ingestion: file and text import with dedup, soft-delete restore,
//! batched persistence and progress reporting.

use super::*;
use super::rebuild::position_postings_from_replayed;
use rayon::prelude::*;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};

pub(crate) const PERSIST_BATCH_SIZE: usize = 10_000;
pub(crate) const PROGRESS_INTERVAL: usize = 100;

/// What the ingest loops should do with a parsed game (see
/// [`Database::ingest_classify`]).
enum IngestClass {
    New,
    Skip,
    Restore(Vec<CbdbGameId>),
}

/// Attribution context for one import: credits the source file's ledger
/// (metadata schema v2 `sources` table) inside the persist transactions so
/// game attribution commits atomically with the game rows.
struct SourceAttribution {
    file_hash: u64,
    /// Ledger slots refillable without extending `expected`: games this
    /// file hash contributed that were purged or edited away since. Games
    /// re-added by a reimport of the same file refill these slots first;
    /// only the excess extends the ledger.
    empty_slots: u64,
}

impl SourceAttribution {
    fn prepare(db: &MetadataDb, file_hash: u64) -> Result<Self> {
        let (expected, live, restorable) = db.source_slot_state(file_hash)?;
        let empty_slots = expected.unwrap_or(0).saturating_sub(live + restorable);
        Ok(Self {
            file_hash,
            empty_slots,
        })
    }
}

/// Per-call persist configuration shared by the file/text ingest loops and
/// the bulk session.
struct PersistConfig<'a> {
    attribution: &'a mut Option<SourceAttribution>,
    options: &'a IngestOptions,
    /// Bulk-session mode: the metadata indexes were dropped when the session
    /// began and are recreated once by its `finish` (see [`BulkImport`]).
    /// Per-call drop/recreate over a growing multi-million-row table is
    /// quadratic overall.
    bulk: bool,
    /// Tracker external-identity attribution for newly persisted games.
    external: Option<ExternalPersist<'a>>,
}

/// External-identity information for one external ingest batch, applied to
/// the games the batch actually commits. `external_ids` is index-aligned with
/// the `new_games` vector passed to
/// [`Database::persist_new_games_with_progress`]; entries past a mid-persist
/// cancellation are simply never written.
struct ExternalPersist<'a> {
    provider: &'a str,
    tracker_id: i64,
    external_ids: &'a [String],
}

/// Current wall-clock time as Unix seconds; tracker attribution and external
/// identity rows use it. Sat before the epoch only if the clock is wrong.
fn unix_now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Running totals of one file ingest (games + parse errors + the monotone
/// section counter the Parsing progress events report).
#[derive(Default)]
struct FileIngestTotals {
    added: u32,
    restored: u32,
    skipped: u32,
    section: usize,
    errors: Vec<(usize, String)>,
}

impl FileIngestTotals {
    /// Error count including a sequential path's not-yet-merged batch.
    fn errors_len(&self, batch: &[(usize, String)]) -> usize {
        self.errors.len() + batch.len()
    }
}

/// Parallel parse fan-out: one worker per core, capped so per-worker range
/// buffers stay bounded on many-core machines (same cap pattern as the
/// opening-book and index rebuilds).
fn parse_worker_count() -> usize {
    std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .clamp(1, 16)
}

/// Reads `[start, end)` from `path` into a fresh buffer — one open per
/// group; the parallel parse reads groups concurrently.
fn read_file_range(path: &Path, start: u64, end: u64) -> std::io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(start))?;
    let mut buffer = Vec::with_capacity((end - start) as usize);
    file.take(end - start).read_to_end(&mut buffer)?;
    Ok(buffer)
}

impl Database {
    pub fn ingest_pgn(&mut self, path: &Path) -> Result<IngestReport> {
        self.ingest_pgn_with_options(path, &IngestOptions::default())
    }

    /// Imports a PGN file with custom tunables (see [`IngestOptions`]).
    pub fn ingest_pgn_with_options(
        &mut self,
        path: &Path,
        options: &IngestOptions,
    ) -> Result<IngestReport> {
        self.ingest_pgn_with_options_progress(path, options, |_| Ok(()))
    }

    pub fn ingest_pgn_with_progress<F>(
        &mut self,
        path: &Path,
        on_progress: F,
    ) -> Result<IngestReport>
    where
        F: FnMut(ImportProgress) -> Result<()>,
    {
        self.ingest_pgn_with_options_progress(path, &IngestOptions::default(), on_progress)
    }

    /// Like [`Self::ingest_pgn_with_progress`] with custom tunables.
    pub fn ingest_pgn_with_options_progress<F>(
        &mut self,
        path: &Path,
        options: &IngestOptions,
        on_progress: F,
    ) -> Result<IngestReport>
    where
        F: FnMut(ImportProgress) -> Result<()>,
    {
        let deleted = self.deleted_ids()?;
        self.ingest_pgn_with_progress_cancel(path, None, &deleted, options, on_progress)
    }
    pub fn deleted_ids(&self) -> Result<HashSet<u32>> {
        self.metadata_db.deleted_ids()
    }

    /// Dedup policy shared by the file and text ingest loops: a game whose
    /// identity hash was already seen earlier in the same source is skipped;
    /// one already stored is restored when soft-deleted (all tombstoned ids
    /// sharing the hash are collected) or skipped otherwise; anything else is
    /// new and must be persisted.
    fn ingest_classify(
        &mut self,
        seen_in_source: &mut HashSet<u64>,
        hash: u64,
        deleted: &HashSet<u32>,
    ) -> Result<IngestClass> {
        if !seen_in_source.insert(hash) {
            return Ok(IngestClass::Skip);
        }
        if self.has_game(hash)? {
            let map = self.ensure_hash_to_ids()?;
            let mut restore_ids = Vec::new();
            if let Some(ids) = map.get(&hash) {
                for &id in ids {
                    if deleted.contains(&id.0) {
                        restore_ids.push(id);
                    }
                }
            }
            if restore_ids.is_empty() {
                return Ok(IngestClass::Skip);
            }
            return Ok(IngestClass::Restore(restore_ids));
        }
        Ok(IngestClass::New)
    }

    /// Imports one PGN file. The heavy lifting (hash+scan pass, fast path,
    /// sequential-or-parallel parse, per-file scope) lives in
    /// [`BulkImport::ingest_pgn_file`]; this wrapper scopes the file into a
    /// single-file session so the metadata import indexes are dropped once
    /// and recreated once, with compaction at the end. The `deleted` snapshot
    /// and `options` keep their historical per-call meaning.
    pub fn ingest_pgn_with_progress_cancel<F>(
        &mut self,
        path: &Path,
        cancel: Option<&AtomicBool>,
        deleted: &HashSet<u32>,
        options: &IngestOptions,
        mut on_progress: F,
    ) -> Result<IngestReport>
    where
        F: FnMut(ImportProgress) -> Result<()>,
    {
        let mut session =
            self.begin_bulk_import_for(None, None, Some(deleted.clone()), *options)?;
        let report = session.ingest_pgn_file(path, cancel, &mut on_progress)?;
        session.finish(cancel, on_progress)?;
        Ok(report)
    }

    fn persist_new_games_with_progress<F>(
        &mut self,
        new_games: Vec<pgn::GameWithMoves>,
        to_restore: &[CbdbGameId],
        cancel: Option<&AtomicBool>,
        config: PersistConfig<'_>,
        on_progress: &mut F,
    ) -> Result<IngestReport>
    where
        F: FnMut(ImportProgress) -> Result<()>,
    {
        let start_id = CbdbGameId(self.storage.game_count()?);
        let game_count = new_games.len();
        let mut games_added = 0u32;
        let mut exact_postings: Vec<ExactPosting> = Vec::new();
        let mut mask_postings: Vec<MaskPosting> = Vec::new();
        let mut metadata_entries: Vec<(u32, &GameTags, crate::metadata_db::MoveColumns<'_>)> =
            Vec::new();
        let mut annotation_entries: Vec<(u32, &AnnotatedGame)> = Vec::new();
        // Non-standard PGN tags per game, preserved losslessly for export.
        let mut custom_tag_entries: Vec<(u32, Vec<(String, String)>)> = Vec::new();
        let mut hash_pairs: Vec<(u64, CbdbGameId)> = Vec::new();
        // Tracker attribution: external id + content hash per committed game,
        // and (game, tracker) "tracked by" pairs. Populated only when the
        // caller passed an `external` config (see `ExternalPersist`).
        let mut external_entries: Vec<(String, u32, u64)> = Vec::new();
        let mut tracked_entries: Vec<(u32, i64)> = Vec::new();

        on_progress(ImportProgress {
            file: PathBuf::new(),
            phase: ImportPhase::Persisting,
            completed: 0,
            total: Some(game_count as u64 + 1),
            games_added: 0,
            games_restored: to_restore.len() as u32,
            games_skipped: 0,
            errors: 0,
        })?;

        // Cross-file transaction (see `journal`): binaries are appended and
        // fsynced FIRST, SQLite commits second, index segments follow, and
        // only then does the journal record the commit. A crash anywhere
        // leaves a state `recover_if_needed` can undo or finish.
        let txn = journal::next_txn_id(&self.metadata_db)?;
        let dat_len = std::fs::metadata(self.path.join("games.dat"))?.len();
        let idx_len = std::fs::metadata(self.path.join("games.idx"))?.len();
        journal::scoped(
            self.path.clone(),
            txn,
            "ingest",
            serde_json::json!({ "dat_len": dat_len, "idx_len": idx_len }),
            |txn| {
                let tx = self.metadata_db.begin_transaction()?;

                for id in to_restore {
                    self.metadata_db.restore(id.0)?;
                }

                let mut appender = self.storage.begin_append()?;

                for (i, game) in new_games.iter().enumerate() {
                    if cancel.is_some_and(|f| f.load(Ordering::Relaxed)) {
                        break;
                    }
                    let game_id = CbdbGameId(start_id.0 + i as u32);
                    let game_hash = game.identity_hash;
                    appender.write_game(game_id, &game.initial_fen, &game.moves, game_hash)?;
                    let first_uci = game.moves.first().map(|m| m.uci.as_str());
                    let (is_standard, _) =
                        crate::metadata_db::book_start_for_game(&game.initial_fen, first_uci);
                    // Store the first move only for standard starts; other
                    // positions fall back to the replay scan.
                    let stored_first = if is_standard { first_uci } else { None };
                    // The parser already hashed every position: naming the
                    // opening is a few table lookups.
                    let replay = &game.replay;
                    let opening = crate::openings::classify_key(
                        std::iter::once(replay.initial_hash)
                            .chain(replay.positions.iter().map(|&(hash, _)| hash)),
                    );
                    metadata_entries.push((
                        game_id.0,
                        &game.tags,
                        crate::metadata_db::MoveColumns {
                            moves: game.moves.len() as u16,
                            is_standard_start: is_standard,
                            first_move_uci: stored_first,
                            opening,
                        },
                    ));
                    let customs = crate::types::split_custom_tags(&game.raw_tags);
                    if !customs.is_empty() {
                        custom_tag_entries.push((game_id.0, customs));
                    }
                    if let Some(ref annotations) = game.annotations {
                        annotation_entries.push((game_id.0, annotations));
                    }
                    games_added += 1;

                    let (mut game_exact, mut game_mask) =
                        position_postings_from_replayed(&game.replay, &game.moves, game_id);
                    if !config.options.defer.defer_positions() {
                        exact_postings.append(&mut game_exact);
                    }
                    if !config.options.defer.defer_mask() {
                        mask_postings.append(&mut game_mask);
                    }

                    hash_pairs.push((game_hash, game_id));

                    if let Some(external) = config.external.as_ref() {
                        // Only games actually written reach this point (the
                        // cancellation check is at the loop head), so the
                        // index stays aligned with the committed rows.
                        external_entries.push((
                            external.external_ids[i].clone(),
                            game_id.0,
                            game_hash,
                        ));
                        tracked_entries.push((game_id.0, external.tracker_id));
                    }

                    if (i + 1) % PROGRESS_INTERVAL == 0 || i + 1 == game_count {
                        on_progress(ImportProgress {
                            file: PathBuf::new(),
                            phase: ImportPhase::Persisting,
                            completed: (i + 1) as u64,
                            total: Some(game_count as u64 + 1),
                            games_added,
                            games_restored: to_restore.len() as u32,
                            games_skipped: 0,
                            errors: 0,
                        })?;
                    }
                }

                if !config.bulk {
                    self.metadata_db.drop_import_indexes()?;
                }
                self.metadata_db.batch_append_with_move_columns(&metadata_entries)?;
                if !config.bulk {
                    self.metadata_db.recreate_import_indexes()?;
                }
                for (game_id, annotations) in &annotation_entries {
                    self.metadata_db.write_annotations(*game_id, annotations)?;
                }
                for (game_id, customs) in &custom_tag_entries {
                    self.metadata_db.write_custom_tags(*game_id, customs)?;
                }

                // Tracker external identity + "tracked by" rows commit in the
                // same transaction as the game rows they describe.
                if let Some(external) = config.external.as_ref() {
                    let now = unix_now_secs();
                    self.metadata_db.attach_external_ids(
                        external.provider,
                        &external_entries,
                        now,
                    )?;
                    self.metadata_db
                        .mark_tracked_batch(&tracked_entries, now)?;
                }

                // Credit the source file's ledger in the same transaction:
                // new games are attributed to the file, soft-deleted games
                // with no owner yet change hands, and the expected count
                // grows only by slots the ledger does not already owe
                // (refilling purged/edited-away games is free).
                if let Some(attr) = config.attribution.as_mut() {
                    let new_ids: Vec<u32> = hash_pairs.iter().map(|(_, id)| id.0).collect();
                    self.metadata_db
                        .attribute_games(attr.file_hash, &new_ids)?;
                    let restore_ids: Vec<u32> = to_restore.iter().map(|id| id.0).collect();
                    let restored_null = self
                        .metadata_db
                        .attribute_restored_games(attr.file_hash, &restore_ids)?;
                    let added = new_ids.len() as u64;
                    let bump = added.saturating_sub(attr.empty_slots);
                    attr.empty_slots = attr.empty_slots.saturating_sub(added);
                    self.metadata_db
                        .sources_track(attr.file_hash, bump + restored_null)?;
                }

                // Durable binaries before any SQLite commit becomes visible.
                appender.finish()?;
                drop(appender);
                Journal::record(&self.path, txn, "ingest", "binaries", None)?;

                self.metadata_db.record_txn(txn, "ingest")?;
                tx.commit()?;
                Journal::record(&self.path, txn, "ingest", "sqlite", None)?;

                if let Some(hash_to_ids) = self.hash_to_ids.as_mut() {
                    for (hash, game_id) in hash_pairs {
                        hash_to_ids.entry(hash).or_default().push(game_id);
                    }
                }

                let defer_positions = config.options.defer.defer_positions();
                let defer_mask = config.options.defer.defer_mask();

                if defer_positions && (games_added > 0 || !to_restore.is_empty()) {
                    Self::write_index_dirty_marker(&self.path, crate::position_index::IndexKind::Exact)?;
                } else if !exact_postings.is_empty() {
                    self.position_index
                        .append_exact_segment(&mut exact_postings)?;
                }
                if defer_mask && (games_added > 0 || !to_restore.is_empty()) {
                    Self::write_index_dirty_marker(&self.path, crate::position_index::IndexKind::Mask)?;
                } else if !mask_postings.is_empty() {
                    self.mask_index.append_mask_segment(&mut mask_postings)?;
                }

                Ok(())
            },
        )?;

        on_progress(ImportProgress {
            file: PathBuf::new(),
            phase: ImportPhase::Persisting,
            completed: game_count as u64 + 1,
            total: Some(game_count as u64 + 1),
            games_added,
            games_restored: to_restore.len() as u32,
            games_skipped: 0,
            errors: 0,
        })?;

        Ok(IngestReport {
            file: PathBuf::new(),
            games_added,
            games_restored: to_restore.len() as u32,
            games_skipped: 0,
            errors: Vec::new(),
        })
    }

    /// Like [`Self::ingest_pgn_text_with_options_progress`] with default
    /// options.
    pub fn ingest_pgn_text_with_progress<F>(
        &mut self,
        text: &str,
        report_file: PathBuf,
        source_file: Option<&Path>,
        on_progress: F,
    ) -> Result<IngestReport>
    where
        F: FnMut(ImportProgress) -> Result<()>,
    {
        self.ingest_pgn_text_with_options_progress(
            text,
            report_file,
            source_file,
            &IngestOptions::default(),
            on_progress,
        )
    }

    /// Imports PGN text (e.g. from the clipboard) with the same duplicate
    /// policy as [`Self::ingest_pgn`]: games already present are skipped,
    /// soft-deleted ones are restored, and duplicates within the pasted
    /// text are skipped.
    ///
    /// `source_file` registers the PGN file the text came from: its games
    /// are attributed to the file's ledger (when whole file was transferred)
    /// and the file joins the ingested-files registry. `None` leaves the
    /// pasted games unattributed and registers nothing.
    ///
    /// `options` carries the import tunables.
    pub fn ingest_pgn_text_with_options_progress<F>(
        &mut self,
        text: &str,
        report_file: PathBuf,
        source_file: Option<&Path>,
        options: &IngestOptions,
        on_progress: F,
    ) -> Result<IngestReport>
    where
        F: FnMut(ImportProgress) -> Result<()>,
    {
        self.ingest_pgn_text_with_options_and_hash_progress(
            text,
            report_file,
            source_file,
            None,
            options,
            on_progress,
        )
    }

    /// Like `ingest_pgn_text_with_options_progress` but accepts a precomputed
    /// `source_file_hash` to avoid a second `File::open` + streaming `xxh3`
    /// (500 MB read) when the hash was already computed from the same file
    /// (e.g. per-job `PgnSourceCache` / `hash_and_count_reader`). General
    /// dedup, not CIFS-specific; saves one full 500 MB read per PGN allGames
    /// → CBDB transfer.
    pub fn ingest_pgn_text_with_options_and_hash_progress<F>(
        &mut self,
        text: &str,
        report_file: PathBuf,
        source_file: Option<&Path>,
        source_file_hash: Option<u64>,
        options: &IngestOptions,
        mut on_progress: F,
    ) -> Result<IngestReport>
    where
        F: FnMut(ImportProgress) -> Result<()>,
    {
        // `mut` on `on_progress` is needed for `FnMut` calls; clippy's `unused_mut`
        // is a false positive when the closure is only borrowed as `&mut`.
        let _ = &mut on_progress;
        self.ensure_writable()?;
        let file = report_file.clone();
        on_progress(ImportProgress {
            file: file.clone(),
            phase: ImportPhase::Opening,
            completed: 0,
            total: None,
            games_added: 0,
            games_restored: 0,
            games_skipped: 0,
            errors: 0,
        })?;

        let bytes = text.as_bytes();
        let estimated_total = pgn::count_game_sections(bytes) as u64;
        on_progress(ImportProgress {
            file: file.clone(),
            phase: ImportPhase::Parsing,
            completed: 0,
            total: Some(estimated_total),
            games_added: 0,
            games_restored: 0,
            games_skipped: 0,
            errors: 0,
        })?;

        let mut reader = Reader::new(bytes);
        let mut visitor = pgn::MoveCollector::new();
        let mut new_games: Vec<pgn::GameWithMoves> = Vec::new();
        let mut to_restore: Vec<CbdbGameId> = Vec::new();
        let mut seen_in_file = HashSet::new();
        let mut games_skipped = 0u32;
        let mut games_restored = 0u32;
        let mut errors: Vec<(usize, String)> = Vec::new();
        let mut section = 0usize;
        let deleted = self.metadata_db.deleted_ids()?;
        let mut attribution = match source_file {
            Some(path) => {
                let hash = match source_file_hash {
                    Some(h) => h,
                    None => pgn::hash_file(path)?,
                };
                Some(SourceAttribution::prepare(&self.metadata_db, hash)?)
            }
            None => None,
        };

        loop {
            let outcome = reader.read_game(&mut visitor);
            section += 1;
            match outcome {
                Ok(None) => break,
                Ok(Some(Ok(game))) => {
                    match self.ingest_classify(&mut seen_in_file, game.identity_hash, &deleted)? {
                        IngestClass::New => new_games.push(game),
                        IngestClass::Skip => games_skipped += 1,
                        IngestClass::Restore(ids) => {
                            to_restore.extend(ids);
                            games_restored += 1;
                        }
                    }

                    if section.is_multiple_of(PROGRESS_INTERVAL)
                        || section == estimated_total as usize
                    {
                        on_progress(ImportProgress {
                            file: file.clone(),
                            phase: ImportPhase::Parsing,
                            completed: section as u64,
                            total: Some(estimated_total),
                            games_added: new_games.len() as u32,
                            games_restored,
                            games_skipped,
                            errors: errors.len(),
                        })?;
                    }
                }
                Ok(Some(Err(_))) => {
                    let err_msg = visitor
                        .error
                        .take()
                        .unwrap_or_else(|| "unknown error".to_string());
                    errors.push((section, err_msg));
                    on_progress(ImportProgress {
                        file: file.clone(),
                        phase: ImportPhase::Parsing,
                        completed: section as u64,
                        total: Some(estimated_total),
                        games_added: new_games.len() as u32,
                        games_restored,
                        games_skipped,
                        errors: errors.len(),
                    })?;
                }
                Err(e) => return Err(e.into()),
            }
        }

        if section > 0 && (section as u64) != estimated_total {
            on_progress(ImportProgress {
                file: file.clone(),
                phase: ImportPhase::Parsing,
                completed: section as u64,
                total: Some(estimated_total),
                games_added: new_games.len() as u32,
                games_restored,
                games_skipped,
                errors: errors.len(),
            })?;
        }

        let report = if new_games.is_empty() && to_restore.is_empty() {
            IngestReport {
                file: PathBuf::new(),
                games_added: 0,
                games_restored: 0,
                games_skipped: 0,
                errors: Vec::new(),
            }
        } else {
            self.persist_new_games_with_progress(
                new_games,
                &to_restore,
                None,
                PersistConfig {
                    attribution: &mut attribution,
                    options,
                    bulk: false,
                    external: None,
                },
                &mut on_progress,
            )?
        };

        // Register the source file and make sure it is ledger-tracked even
        // when nothing was persisted (every game already present). The
        // persist above ran without a cancel flag, so the scope is complete.
        if let (Some(attr), Some(path)) = (attribution.as_ref(), source_file) {
            self.metadata_db.sources_finalize(attr.file_hash, false)?;
            self.register_file(attr.file_hash, path)?;
        }

        // Index compaction is an optimization. A failed compaction marks the
        // indexes dirty and they will be rebuilt lazily before a search.
        let _ = self.finish_import(None);

        let mut report = report;
        report.file = report_file.clone();
        report.games_skipped = games_skipped;
        report.games_restored = games_restored;

        on_progress(ImportProgress {
            file,
            phase: ImportPhase::Completed,
            completed: 1,
            total: Some(1),
            games_added: report.games_added,
            games_restored: report.games_restored,
            games_skipped: report.games_skipped,
            errors: report.errors.len(),
        })?;
        Ok(report)
    }

    /// Imports games fetched from an external provider (a tracker source).
    ///
    /// Each [`ExternalGame`] is parsed with the normal PGN machinery and
    /// classified with the normal content-identity dedup: new games are
    /// persisted, soft-deleted ones restored, content duplicates skipped. On
    /// top of that the provider's stable `external_id` is recorded (for
    /// incremental fetch/cursor support and future live updates) and every
    /// touched game is marked as tracked by `tracker_id` (`game_trackers`).
    ///
    /// The source-file ledger/registry is not used: trackers are not files
    /// and are incremental rather than "import once".
    pub fn ingest_external_games_with_progress<F>(
        &mut self,
        provider: &str,
        tracker_id: i64,
        games: &[ExternalGame],
        options: &IngestOptions,
        mut on_progress: F,
    ) -> Result<IngestReport>
    where
        F: FnMut(ImportProgress) -> Result<()>,
    {
        self.ensure_writable()?;
        let total = games.len() as u64;
        on_progress(ImportProgress {
            file: PathBuf::new(),
            phase: ImportPhase::Opening,
            completed: 0,
            total: None,
            games_added: 0,
            games_restored: 0,
            games_skipped: 0,
            errors: 0,
        })?;
        on_progress(ImportProgress {
            file: PathBuf::new(),
            phase: ImportPhase::Parsing,
            completed: 0,
            total: Some(total),
            games_added: 0,
            games_restored: 0,
            games_skipped: 0,
            errors: 0,
        })?;

        let deleted = self.metadata_db.deleted_ids()?;
        let now = unix_now_secs();
        let mut new_games: Vec<pgn::GameWithMoves> = Vec::new();
        let mut new_external_ids: Vec<String> = Vec::new();
        let mut to_restore: Vec<CbdbGameId> = Vec::new();
        let mut seen_in_source: HashSet<u64> = HashSet::new();
        let mut games_skipped = 0u32;
        let mut games_restored = 0u32;
        let mut errors: Vec<(usize, String)> = Vec::new();

        for (index, ext) in games.iter().enumerate() {
            let (mut parsed, parse_errors) = pgn::collect_games_bytes(ext.pgn.as_bytes())?;
            match parsed.pop() {
                Some(game) => {
                    if !parse_errors.is_empty() {
                        errors.extend(
                            parse_errors
                                .into_iter()
                                .map(|(_, message)| (index + 1, message)),
                        );
                    }
                    let game_hash = game.identity_hash;

                    if let Some((game_id, stored_hash)) = self
                        .metadata_db
                        .external_game(provider, &ext.external_id)?
                    {
                        // Already have this exact external game. Refresh the
                        // content hash when the provider's copy changed so a
                        // later run recognizes "same content"; v1 player
                        // games are terminal, so the stored game is left as
                        // is (live/broadcast updates land here later).
                        if stored_hash != game_hash {
                            self.metadata_db.update_external_hash(
                                provider,
                                &ext.external_id,
                                game_hash,
                            )?;
                        }
                        self.metadata_db
                            .mark_tracked(game_id, tracker_id, now)?;
                        games_skipped += 1;
                    } else {
                        match self.ingest_classify(
                            &mut seen_in_source,
                            game_hash,
                            &deleted,
                        )? {
                            IngestClass::New => {
                                new_games.push(game);
                                new_external_ids.push(ext.external_id.clone());
                            }
                            IngestClass::Skip => {
                                // Content already present from another
                                // source: backfill the external id onto the
                                // live row and mark it tracked-by, without
                                // touching its original provenance.
                                if let Some(game_id) =
                                    self.live_game_id(game_hash, &deleted)?
                                {
                                    self.metadata_db.attach_external_id(
                                        provider,
                                        &ext.external_id,
                                        game_id.0,
                                        game_hash,
                                        now,
                                    )?;
                                    self.metadata_db.mark_tracked(
                                        game_id.0,
                                        tracker_id,
                                        now,
                                    )?;
                                }
                                games_skipped += 1;
                            }
                            IngestClass::Restore(ids) => {
                                for id in &ids {
                                    self.metadata_db.attach_external_id(
                                        provider,
                                        &ext.external_id,
                                        id.0,
                                        game_hash,
                                        now,
                                    )?;
                                    self.metadata_db.mark_tracked(
                                        id.0,
                                        tracker_id,
                                        now,
                                    )?;
                                }
                                to_restore.extend(ids);
                                games_restored += 1;
                            }
                        }
                    }
                }
                None => {
                    let message = parse_errors
                        .into_iter()
                        .next()
                        .map(|(_, message)| message)
                        .unwrap_or_else(|| "no game could be parsed".to_string());
                    errors.push((index + 1, message));
                }
            }

            if (index + 1) % PROGRESS_INTERVAL == 0 || index + 1 == games.len() {
                on_progress(ImportProgress {
                    file: PathBuf::new(),
                    phase: ImportPhase::Parsing,
                    completed: (index + 1) as u64,
                    total: Some(total),
                    games_added: new_games.len() as u32,
                    games_restored,
                    games_skipped,
                    errors: errors.len(),
                })?;
            }
        }

        let report = if new_games.is_empty() && to_restore.is_empty() {
            IngestReport {
                file: PathBuf::new(),
                games_added: 0,
                games_restored,
                games_skipped,
                errors,
            }
        } else {
            let external = (!new_games.is_empty()).then(|| ExternalPersist {
                provider,
                tracker_id,
                external_ids: &new_external_ids,
            });
            let mut attribution = None;
            let mut persisted = self.persist_new_games_with_progress(
                new_games,
                &to_restore,
                None,
                PersistConfig {
                    attribution: &mut attribution,
                    options,
                    bulk: false,
                    external,
                },
                &mut on_progress,
            )?;
            persisted.games_skipped = games_skipped;
            persisted.games_restored = games_restored;
            persisted.errors = errors;
            persisted
        };

        on_progress(ImportProgress {
            file: PathBuf::new(),
            phase: ImportPhase::Completed,
            completed: 1,
            total: Some(1),
            games_added: report.games_added,
            games_restored: report.games_restored,
            games_skipped: report.games_skipped,
            errors: report.errors.len(),
        })?;
        Ok(report)
    }

    /// A live (non-soft-deleted) game id carrying `hash`, if any. Used by
    /// the external ingest to backfill provenance onto an existing row.
    fn live_game_id(
        &mut self,
        hash: u64,
        deleted: &HashSet<u32>,
    ) -> Result<Option<CbdbGameId>> {
        let map = self.ensure_hash_to_ids()?;
        Ok(map
            .get(&hash)
            .and_then(|ids| ids.iter().copied().find(|id| !deleted.contains(&id.0))))
    }
}

// ---------------------------------------------------------------------------
// Bulk import session
// ---------------------------------------------------------------------------

/// What [`BulkImport::ingest_game`] did with a parsed game; callers count
/// these for their reports (the classification itself lives in the session).
pub(crate) enum Accumulated {
    New,
    Skip,
    Restored,
}

/// Cross-chunk bulk ingest session for streamed transfers (whole-database
/// conversions, PGN file imports and friends). Ingesting a multi-million-game
/// source as N independent `ingest_pgn_text_...` chunks pays per-chunk costs
/// thousands of times: the six metadata import indexes are dropped and
/// rebuilt over the *entire growing table* on every chunk (quadratic
/// overall), the tombstone set and the source-attribution ledger are
/// re-derived, and every chunk end compacts the board-search indexes. On
/// Mega-database-sized sources that overhead dominates the run time.
///
/// The session pays each of them once: metadata indexes are dropped at
/// [`Database::begin_bulk_import`] and recreated in [`BulkImport::finish`],
/// the deleted set and attribution are prepared once, and compaction runs
/// once at the end. Persist still happens in [`PERSIST_BATCH_SIZE`] batches
/// with one journal transaction per batch, so crash safety is identical to
/// the file ingest. Per-game classification semantics (dedup, skip, restore)
/// match the per-chunk text ingest: the seen-hash window is cleared at each
/// persist, after which duplicates are caught via the storage lookup.
///
/// File imports scope a whole source *run* into one session through
/// [`BulkImport::begin_file`]/[`BulkImport::end_file`], so a multi-file
/// import drops and recreates the metadata indexes once for the run instead
/// of once per file.
///
/// Dropping the session without `finish`/`abort` (an error return or panic
/// unwind) recreates the metadata indexes best-effort via [`Drop`], so a
/// cancelled or failed transfer never leaves the database indexless.
/// Registration policy for [`BulkImport::end_source_scope`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeRegistration {
    /// Register the source even when the scope committed nothing (every
    /// game was a duplicate or the group is being refreshed): keeps
    /// propagated provenance listed and refreshes its path/partial state.
    Always,
    /// Register only when the scope contributed games (committed new or
    /// restored) or the hash is already tracked — used for the forwarding
    /// database's own games, which must not be listed when it only
    /// forwarded other sources' games.
    IfContributed,
    /// Attribute games to the hash but never register it: used for
    /// provenance groups whose source path was lost from the forwarding
    /// database's registry (nothing to display; the ledger row stays
    /// invisible without a registry entry).
    AttributeOnly,
}

pub struct BulkImport<'a> {
    db: &'a mut Database,
    source_file: Option<PathBuf>,
    attribution: Option<SourceAttribution>,
    /// Tombstone snapshot for classification; restored ids are removed after
    /// each persist (the per-chunk ingest re-derives the set every call).
    deleted: HashSet<u32>,
    /// Games parsed but not yet persisted; persisted whenever the window
    /// reaches [`PERSIST_BATCH_SIZE`], spanning chunk boundaries.
    pending: Vec<pgn::GameWithMoves>,
    pending_restores: Vec<CbdbGameId>,
    /// Identity hashes of games in the unpersisted window. Cleared on
    /// persist; later duplicates are caught via the storage lookup, which
    /// matches the per-chunk ingest's semantics.
    seen: HashSet<u64>,
    options: IngestOptions,
    finished: bool,
}

impl Database {
    /// Begins a bulk import session for streamed chunked ingest. See
    /// [`BulkImport`] for the session contract. `source_file`/`source_file_hash`
    /// carry the same attribution meaning as the text ingest's
    /// `source_file` parameter (whole-source transfers register the file).
    pub fn begin_bulk_import(
        &mut self,
        source_file: Option<&Path>,
        source_file_hash: Option<u64>,
    ) -> Result<BulkImport<'_>> {
        self.begin_bulk_import_for(source_file, source_file_hash, None, IngestOptions::default())
    }

    /// Like [`Self::begin_bulk_import`] with an explicit tombstone snapshot
    /// and import options. `deleted = None` fetches the set from the
    /// database; callers that own a snapshot (the multi-file run loads it
    /// once for every file) pass it here.
    pub fn begin_bulk_import_for(
        &mut self,
        source_file: Option<&Path>,
        source_file_hash: Option<u64>,
        deleted: Option<HashSet<u32>>,
        options: IngestOptions,
    ) -> Result<BulkImport<'_>> {
        self.ensure_writable()?;
        let attribution = match source_file {
            Some(path) => {
                let hash = match source_file_hash {
                    Some(hash) => hash,
                    None => pgn::hash_file(path)?,
                };
                Some(SourceAttribution::prepare(&self.metadata_db, hash)?)
            }
            None => None,
        };
        let deleted = match deleted {
            Some(deleted) => deleted,
            None => self.deleted_ids()?,
        };
        // One-time instead of once per chunk: batch inserts run without the
        // six metadata indexes until `finish` recreates them.
        self.metadata_db.drop_import_indexes()?;
        Ok(BulkImport {
            db: self,
            source_file: source_file.map(Path::to_path_buf),
            attribution,
            deleted,
            pending: Vec::new(),
            pending_restores: Vec::new(),
            seen: HashSet::new(),
            options,
            finished: false,
        })
    }
}

impl BulkImport<'_> {
    /// Scopes one source file into the session: prepares its attribution
    /// ledger. The file is registered by [`Self::end_file_scope`] (or by
    /// `finish` for sessions that never open a file scope).
    fn begin_file_scope(&mut self, path: &Path, file_hash: u64) -> Result<()> {
        self.source_file = Some(path.to_path_buf());
        self.attribution = Some(SourceAttribution::prepare(&self.db.metadata_db, file_hash)?);
        Ok(())
    }

    /// Ends a file scope: persists the file's leftover window (so its games
    /// commit under this file's attribution), then ledger-tracks and
    /// registers the file even when every game was skipped. A cancelled
    /// scope is finalized with the ledger's `partial` flag set (see
    /// [`MetadataDb::sources_finalize`]). Returns the remainder persist's
    /// report.
    fn end_file_scope<F>(
        &mut self,
        cancel: Option<&AtomicBool>,
        on_progress: &mut F,
    ) -> Result<IngestReport>
    where
        F: FnMut(ImportProgress) -> Result<()>,
    {
        let remainder = self.persist_pending(cancel, on_progress)?;
        // Checked after the remainder persist: a cancel that tripped during
        // the parse or the persist means games of this file may never have
        // been read or committed.
        let partial = cancel.is_some_and(|f| f.load(Ordering::Relaxed));
        if let (Some(attr), Some(path)) =
            (self.attribution.as_ref(), self.source_file.as_deref())
        {
            self.db
                .metadata_db
                .sources_finalize(attr.file_hash, partial)?;
            self.db.register_file(attr.file_hash, path)?;
        }
        self.attribution = None;
        self.source_file = None;
        Ok(remainder)
    }

    /// Discards an aborted file scope: the unpersisted window is dropped
    /// (it was never committed, so it must not leak into the next file's
    /// attribution) and nothing is tracked or registered — matching the
    /// historical per-file ingest's error behavior.
    fn discard_file_scope(&mut self) {
        self.pending.clear();
        self.pending_restores.clear();
        self.seen.clear();
        self.attribution = None;
        self.source_file = None;
    }

    /// Opens a provenance scope for a transfer group: subsequent chunk
    /// ingests attribute their games to `file_hash`, and
    /// [`Self::end_source_scope`] registers `path` under that hash. One
    /// session can run scopes back to back — the metadata import indexes
    /// are dropped once at session start and recreated once at `finish`.
    pub fn begin_source_scope(&mut self, path: &Path, file_hash: u64) -> Result<()> {
        self.begin_file_scope(path, file_hash)
    }

    /// Ends the current provenance scope: persists the window remainder
    /// under the scope's attribution, then ledger-finalizes and (per
    /// `register`) registers the source. The ledger's `partial` flag is
    /// set when the forwarding database's own ledger flags the source
    /// (`source_partial`, propagated provenance) or when `cancel` fires
    /// during this persist. The returned report covers only the remainder
    /// persist; the caller aggregates chunk reports on its own.
    pub fn end_source_scope(
        &mut self,
        cancel: Option<&AtomicBool>,
        register: ScopeRegistration,
        source_partial: bool,
    ) -> Result<IngestReport> {
        let remainder = self.persist_pending(cancel, &mut |_: ImportProgress| Ok(()))?;
        // Checked after the remainder persist: a cancel that tripped here
        // means games of this group may never have been committed.
        let partial = source_partial || cancel.is_some_and(|f| f.load(Ordering::Relaxed));
        if let (Some(attr), Some(path)) =
            (self.attribution.as_ref(), self.source_file.as_deref())
        {
            let register_it = match register {
                ScopeRegistration::Always => true,
                ScopeRegistration::IfContributed => {
                    let (expected, live, restorable) = self
                        .db
                        .metadata_db
                        .source_slot_state(attr.file_hash)?;
                    expected.unwrap_or(0) > 0
                        || live > 0
                        || restorable > 0
                        || self.db.ingested_files.contains_key(&attr.file_hash)
                }
                ScopeRegistration::AttributeOnly => false,
            };
            if register_it {
                self.db
                    .metadata_db
                    .sources_finalize(attr.file_hash, partial)?;
                self.db.register_file(attr.file_hash, path)?;
            }
        }
        self.attribution = None;
        self.source_file = None;
        Ok(remainder)
    }

    /// Finalizes a cancelled file scope: drops the unpersisted window and
    /// tracks (with the ledger's `partial` flag) and registers the file so
    /// its committed games stay attributed *and* visible in the properties
    /// tab — the ledger alone cannot distinguish them from a complete
    /// import. Files that own no games at all are left unregistered, so a
    /// cancelled session that never committed anything leaves no trace.
    fn finalize_cancelled_scope(&mut self) {
        if let (Some(attr), Some(path)) =
            (self.attribution.as_ref(), self.source_file.as_deref())
        {
            let owns_games = self
                .db
                .metadata_db
                .source_slot_state(attr.file_hash)
                .map(|(expected, live, restorable)| {
                    expected.unwrap_or(0) > 0 || live > 0 || restorable > 0
                })
                .unwrap_or(false);
            if owns_games {
                let _ = self.db.metadata_db.sources_finalize(attr.file_hash, true);
                let _ = self.db.register_file(attr.file_hash, path);
            }
        }
        self.discard_file_scope();
    }

    /// Imports one PGN file into the session. The single hash+scan pass
    /// collects the file hash, attribution hash and exact section-start
    /// offsets; the already-ingested fast path may skip the file entirely;
    /// the parse then runs either sequentially (single-section files, so a
    /// giant game never has to be buffered whole) or in parallel rounds over
    /// section byte ranges. A cancel that surfaces as a progress-callback
    /// error finalizes the file as a partial source (its committed games
    /// stay attributed and registered); a genuine failure leaves no
    /// attribution and no unpersisted window behind.
    pub fn ingest_pgn_file<F>(
        &mut self,
        path: &Path,
        cancel: Option<&AtomicBool>,
        on_progress: &mut F,
    ) -> Result<IngestReport>
    where
        F: FnMut(ImportProgress) -> Result<()>,
    {
        match self.ingest_pgn_file_inner(path, cancel, on_progress) {
            Ok(report) => Ok(report),
            Err(e) => {
                if cancel.is_some_and(|f| f.load(Ordering::Relaxed)) {
                    self.finalize_cancelled_scope();
                } else {
                    self.discard_file_scope();
                }
                Err(e)
            }
        }
    }

    fn ingest_pgn_file_inner<F>(
        &mut self,
        path: &Path,
        cancel: Option<&AtomicBool>,
        on_progress: &mut F,
    ) -> Result<IngestReport>
    where
        F: FnMut(ImportProgress) -> Result<()>,
    {
        let file = path.to_path_buf();
        on_progress(ImportProgress {
            file: file.clone(),
            phase: ImportPhase::Opening,
            completed: 0,
            total: None,
            games_added: 0,
            games_restored: 0,
            games_skipped: 0,
            errors: 0,
        })?;

        // Single streaming pass: xxh3 of the bytes plus the exact section
        // start offsets (the SectionScanner already runs in this pass; the
        // offsets partition the file into per-section byte ranges for the
        // parallel parse). The same read the hash pass always did.
        let mut file_handle = File::open(path)?;
        let (file_hash, starts) =
            pgn::hash_count_and_starts_reader(BufReader::new(&mut file_handle))?;
        file_handle.seek(SeekFrom::Start(0))?;
        self.begin_file_scope(path, file_hash)?;
        let estimated_total = starts.len() as u64;

        if self.db.ingested_files.contains_key(&file_hash) {
            // Reuse the open handle + seek instead of a second File::open.
            file_handle.seek(SeekFrom::Start(0))?;
            let source_hashes =
                pgn::collect_hashes_only_reader(BufReader::new(&mut file_handle))?;
            file_handle.seek(SeekFrom::Start(0))?;
            if self.db.source_is_complete(&source_hashes)? {
                // Already fully present: register nothing and track nothing,
                // exactly like the historical per-file ingest's fast path.
                self.attribution = None;
                self.source_file = None;
                let _ = on_progress(ImportProgress {
                    file: file.clone(),
                    phase: ImportPhase::Completed,
                    completed: 1,
                    total: Some(1),
                    games_added: 0,
                    games_restored: 0,
                    games_skipped: 0,
                    errors: 1,
                });
                return Ok(IngestReport {
                    file: path.to_path_buf(),
                    games_added: 0,
                    games_restored: 0,
                    games_skipped: 0,
                    errors: vec![(0, "File already ingested".to_string())],
                });
            }
        }

        on_progress(ImportProgress {
            file: file.clone(),
            phase: ImportPhase::Opening,
            completed: 0,
            total: None,
            games_added: 0,
            games_restored: 0,
            games_skipped: 0,
            errors: 0,
        })?;
        on_progress(ImportProgress {
            file: file.clone(),
            phase: ImportPhase::Parsing,
            completed: 0,
            total: Some(estimated_total),
            games_added: 0,
            games_restored: 0,
            games_skipped: 0,
            errors: 0,
        })?;

        let mut totals = FileIngestTotals::default();

        if starts.len() <= 1 {
            // Sequential streaming parse: a file with at most one section may
            // hold a single enormous game; buffering it whole (as the
            // parallel path would) is unnecessary.
            let mut reader = Reader::new(BufReader::new(file_handle));
            let mut visitor = pgn::MoveCollector::new();
            let mut batch_errors: Vec<(usize, String)> = Vec::new();
            loop {
                if cancel.is_some_and(|f| f.load(Ordering::Relaxed)) {
                    break;
                }
                match reader.read_game(&mut visitor) {
                    Ok(None) => break,
                    Ok(Some(Ok(game))) => {
                        totals.section += 1;
                        // Committed counts come from the persist reports
                        // (a cancelled persist commits fewer games than it
                        // was handed); classification only feeds `skipped`.
                        match self.ingest_game(game)? {
                            Accumulated::New => {}
                            Accumulated::Skip => totals.skipped += 1,
                            Accumulated::Restored => {}
                        }
                        if totals.section.is_multiple_of(PROGRESS_INTERVAL) || totals.section == 1
                        {
                            on_progress(ImportProgress {
                                file: file.clone(),
                                phase: ImportPhase::Parsing,
                                completed: totals.section as u64,
                                total: Some(estimated_total),
                                games_added: totals.added,
                                games_restored: totals.restored,
                                games_skipped: totals.skipped,
                                errors: totals.errors_len(&batch_errors),
                            })?;
                        }
                    }
                    Ok(Some(Err(_))) => {
                        totals.section += 1;
                        let err_msg = visitor
                            .error
                            .take()
                            .unwrap_or_else(|| "unknown error".to_string());
                        batch_errors.push((totals.section, err_msg));
                        if totals.section.is_multiple_of(PROGRESS_INTERVAL) {
                            on_progress(ImportProgress {
                                file: file.clone(),
                                phase: ImportPhase::Parsing,
                                completed: totals.section as u64,
                                total: Some(estimated_total),
                                games_added: totals.added,
                                games_restored: totals.restored,
                                games_skipped: totals.skipped,
                                errors: totals.errors_len(&batch_errors),
                            })?;
                        }
                    }
                    Err(e) => return Err(e.into()),
                }
                if let Some(persisted) = self.persist_if_full(cancel, on_progress)? {
                    totals.added += persisted.games_added;
                    totals.restored += persisted.games_restored;
                }
            }
            totals.errors.append(&mut batch_errors);
        } else {
            let file_len = std::fs::metadata(path)?.len();
            let workers = parse_worker_count();
            // Groups of contiguous sections; each group's byte range spans
            // exactly its sections (`starts[j]` is where section j begins),
            // so a worker's buffer always holds whole sections only.
            const PARSE_GROUP_SECTIONS: usize = 2048;
            let mut first_section = 0usize;
            while first_section < starts.len() {
                if cancel.is_some_and(|f| f.load(Ordering::Relaxed)) {
                    break;
                }
                let remaining = starts.len() - first_section;
                let group_count = workers.min(remaining.div_ceil(PARSE_GROUP_SECTIONS));
                let per_group = remaining.div_ceil(group_count);
                let ranges: Vec<(usize, usize)> = (0..group_count)
                    .map(|k| {
                        let start = first_section + k * per_group;
                        let end = (start + per_group).min(starts.len());
                        (start, end)
                    })
                    .collect();
                let parsed: Vec<pgn::ParsedRange> = ranges
                    .par_iter()
                    .map(|&(g0, g1)| {
                        let start = starts[g0];
                        let end = if g1 == starts.len() {
                            file_len
                        } else {
                            starts[g1]
                        };
                        let buffer = read_file_range(path, start, end)?;
                        pgn::parse_range_bytes(&buffer)
                    })
                    .collect::<Result<Vec<_>>>()?;
                for (k, (games, errors)) in parsed.into_iter().enumerate() {
                    let (g0, _g1) = ranges[k];
                    for game in games {
                        match self.ingest_game(game)? {
                            Accumulated::New => {}
                            Accumulated::Skip => totals.skipped += 1,
                            Accumulated::Restored => {}
                        }
                    }
                    // Local 1-based section indices rebase onto the file's
                    // global numbering (section g0 is 0-based).
                    for (local, msg) in errors {
                        totals.errors.push((g0 + local, msg));
                    }
                    // Persist before reporting the group's Parsing progress:
                    // a cancel tripped by a progress callback must not
                    // discard the just-merged batch uncommitted.
                    if let Some(persisted) = self.persist_if_full(cancel, on_progress)? {
                        totals.added += persisted.games_added;
                        totals.restored += persisted.games_restored;
                    }
                    totals.section = first_section
                        + ranges[..=k].iter().map(|&(g0, g1)| g1 - g0).sum::<usize>();
                    on_progress(ImportProgress {
                        file: file.clone(),
                        phase: ImportPhase::Parsing,
                        completed: totals.section as u64,
                        total: Some(estimated_total),
                        games_added: totals.added,
                        games_restored: totals.restored,
                        games_skipped: totals.skipped,
                        errors: totals.errors.len(),
                    })?;
                }
                first_section += ranges.iter().map(|&(g0, g1)| g1 - g0).sum::<usize>();
            }
        }

        // A cancelled parse still tracks and registers the file so its
        // committed games stay attributed — flagged partial, since games
        // after the cancel point were never read (historical behavior).
        let remainder = self.end_file_scope(cancel, on_progress)?;
        totals.added += remainder.games_added;
        totals.restored += remainder.games_restored;

        if !cancel.is_some_and(|f| f.load(Ordering::Relaxed)) {
            on_progress(ImportProgress {
                file: file.clone(),
                phase: ImportPhase::Parsing,
                completed: totals.section as u64,
                total: Some(estimated_total),
                games_added: totals.added,
                games_restored: totals.restored,
                games_skipped: totals.skipped,
                errors: totals.errors.len(),
            })?;
        }

        let _ = on_progress(ImportProgress {
            file: path.to_path_buf(),
            phase: ImportPhase::Completed,
            completed: 1,
            total: Some(1),
            games_added: totals.added,
            games_restored: totals.restored,
            games_skipped: totals.skipped,
            errors: totals.errors.len(),
        });
        Ok(IngestReport {
            file: path.to_path_buf(),
            games_added: totals.added,
            games_restored: totals.restored,
            games_skipped: totals.skipped,
            errors: totals.errors,
        })
    }

    /// Classifies and accumulates one parsed game with the session's dedup
    /// semantics (dedup, skip, restore — identical to the per-chunk text
    /// ingest).
    fn ingest_game(&mut self, game: pgn::GameWithMoves) -> Result<Accumulated> {
        let class = self
            .db
            .ingest_classify(&mut self.seen, game.identity_hash, &self.deleted)?;
        Ok(match class {
            IngestClass::New => {
                self.pending.push(game);
                Accumulated::New
            }
            IngestClass::Skip => Accumulated::Skip,
            IngestClass::Restore(ids) => {
                self.pending_restores.extend(ids);
                Accumulated::Restored
            }
        })
    }

    /// Persists the window when it has reached [`PERSIST_BATCH_SIZE`].
    /// Returns the persist report so callers can count committed games
    /// (a cancelled persist commits fewer games than it was handed).
    fn persist_if_full<F>(
        &mut self,
        cancel: Option<&AtomicBool>,
        on_progress: &mut F,
    ) -> Result<Option<IngestReport>>
    where
        F: FnMut(ImportProgress) -> Result<()>,
    {
        if self.pending.len() < PERSIST_BATCH_SIZE {
            return Ok(None);
        }
        Ok(Some(self.persist_pending(cancel, on_progress)?))
    }

    /// Ingests one chunk of PGN text with the same per-game semantics as
    /// [`Database::ingest_pgn_text_with_progress`] (dedup, skip, restore),
    /// accumulating new games into the session. Persist fires at the end of
    /// a chunk that pushed the window past [`PERSIST_BATCH_SIZE`]; the
    /// persist transactions check `cancel`. Errors abort the session via
    /// [`Drop`].
    pub fn ingest_text_chunk<F>(
        &mut self,
        text: &str,
        report_file: PathBuf,
        cancel: Option<&AtomicBool>,
        mut on_progress: F,
    ) -> Result<IngestReport>
    where
        F: FnMut(ImportProgress) -> Result<()>,
    {
        on_progress(ImportProgress {
            file: report_file.clone(),
            phase: ImportPhase::Opening,
            completed: 0,
            total: None,
            games_added: 0,
            games_restored: 0,
            games_skipped: 0,
            errors: 0,
        })?;

        let bytes = text.as_bytes();
        let estimated_total = pgn::count_game_sections(bytes) as u64;
        on_progress(ImportProgress {
            file: report_file.clone(),
            phase: ImportPhase::Parsing,
            completed: 0,
            total: Some(estimated_total),
            games_added: 0,
            games_restored: 0,
            games_skipped: 0,
            errors: 0,
        })?;

        let mut reader = Reader::new(bytes);
        let mut visitor = pgn::MoveCollector::new();
        let mut games_skipped = 0u32;
        let mut games_restored = 0u32;
        let mut errors: Vec<(usize, String)> = Vec::new();
        let mut section = 0usize;
        let pending_before = self.pending.len();

        loop {
            let outcome = reader.read_game(&mut visitor);
            section += 1;
            match outcome {
                Ok(None) => break,
                Ok(Some(Ok(game))) => {
                    match self.ingest_game(game)? {
                        Accumulated::New => {}
                        Accumulated::Skip => games_skipped += 1,
                        Accumulated::Restored => games_restored += 1,
                    }

                    if section.is_multiple_of(PROGRESS_INTERVAL)
                        || section == estimated_total as usize
                    {
                        on_progress(ImportProgress {
                            file: report_file.clone(),
                            phase: ImportPhase::Parsing,
                            completed: section as u64,
                            total: Some(estimated_total),
                            games_added: self.pending.len() as u32,
                            games_restored,
                            games_skipped,
                            errors: errors.len(),
                        })?;
                    }
                }
                Ok(Some(Err(_))) => {
                    let err_msg = visitor
                        .error
                        .take()
                        .unwrap_or_else(|| "unknown error".to_string());
                    errors.push((section, err_msg));
                    on_progress(ImportProgress {
                        file: report_file.clone(),
                        phase: ImportPhase::Parsing,
                        completed: section as u64,
                        total: Some(estimated_total),
                        games_added: self.pending.len() as u32,
                        games_restored,
                        games_skipped,
                        errors: errors.len(),
                    })?;
                }
                Err(e) => return Err(e.into()),
            }
        }

        if section > 0 && (section as u64) != estimated_total {
            on_progress(ImportProgress {
                file: report_file.clone(),
                phase: ImportPhase::Parsing,
                completed: section as u64,
                total: Some(estimated_total),
                games_added: self.pending.len() as u32,
                games_restored,
                games_skipped,
                errors: errors.len(),
            })?;
        }

        let chunk_added = (self.pending.len() - pending_before) as u32;
        self.persist_if_full(cancel, &mut on_progress)?;

        Ok(IngestReport {
            file: report_file,
            games_added: chunk_added,
            games_restored,
            games_skipped,
            errors,
        })
    }

    /// Ingests one chunk of CBH record ids directly into the session: games
    /// are decoded straight into the ingest representation across the rayon
    /// pool — no PGN serialization, re-parse, or second board walk — and
    /// classified with the same dedup/skip/restore semantics as the text
    /// path. Decode failures ride the report as skips carrying the CBH
    /// record id, exactly like the text path's extraction skips. Persist
    /// fires when the window reaches [`PERSIST_BATCH_SIZE`]; the persist
    /// transactions check `cancel`.
    pub fn ingest_chessbase_ids<F>(
        &mut self,
        source: &crate::chessbase::ChessbaseDb,
        ids: &[u32],
        cancel: Option<&AtomicBool>,
        mut on_progress: F,
    ) -> Result<IngestReport>
    where
        F: FnMut(ImportProgress) -> Result<()>,
    {
        on_progress(ImportProgress {
            file: PathBuf::new(),
            phase: ImportPhase::Opening,
            completed: 0,
            total: None,
            games_added: 0,
            games_restored: 0,
            games_skipped: 0,
            errors: 0,
        })?;
        let estimated_total = ids.len() as u64;
        on_progress(ImportProgress {
            file: PathBuf::new(),
            phase: ImportPhase::Parsing,
            completed: 0,
            total: Some(estimated_total),
            games_added: 0,
            games_restored: 0,
            games_skipped: 0,
            errors: 0,
        })?;

        let pending_before = self.pending.len();
        let (games, decode_skipped) = source.games_to_ingest(ids);
        let mut games_skipped = decode_skipped.len() as u32;
        let mut games_restored = 0u32;
        let errors: Vec<(usize, String)> = decode_skipped
            .iter()
            .map(|(id, msg)| (*id as usize, msg.clone()))
            .collect();
        let mut section = 0usize;

        for game in games {
            match self.ingest_game(game)? {
                Accumulated::New => {}
                Accumulated::Skip => games_skipped += 1,
                Accumulated::Restored => games_restored += 1,
            }
            section += 1;
            if section.is_multiple_of(PROGRESS_INTERVAL) || section == ids.len() {
                on_progress(ImportProgress {
                    file: PathBuf::new(),
                    phase: ImportPhase::Parsing,
                    completed: section as u64,
                    total: Some(estimated_total),
                    games_added: self.pending.len() as u32,
                    games_restored,
                    games_skipped,
                    errors: errors.len(),
                })?;
            }
        }

        if section > 0 && section != ids.len() {
            on_progress(ImportProgress {
                file: PathBuf::new(),
                phase: ImportPhase::Parsing,
                completed: section as u64,
                total: Some(estimated_total),
                games_added: self.pending.len() as u32,
                games_restored,
                games_skipped,
                errors: errors.len(),
            })?;
        }

        let chunk_added = (self.pending.len() - pending_before) as u32;
        self.persist_if_full(cancel, &mut on_progress)?;

        Ok(IngestReport {
            file: PathBuf::new(),
            games_added: chunk_added,
            games_restored,
            games_skipped,
            errors,
        })
    }

    /// Persists the accumulated window (one journal transaction). A
    /// completely empty window (nothing new, nothing to restore) is a no-op
    /// — the historical per-file ingest skipped its remainder persist in
    /// that case, and its persist-phase progress events must not outlive the
    /// file's Completed event. Called when the window is full and once more
    /// by `finish`.
    fn persist_pending<F>(
        &mut self,
        cancel: Option<&AtomicBool>,
        on_progress: &mut F,
    ) -> Result<IngestReport>
    where
        F: FnMut(ImportProgress) -> Result<()>,
    {
        if self.pending.is_empty() && self.pending_restores.is_empty() {
            return Ok(IngestReport {
                file: PathBuf::new(),
                games_added: 0,
                games_restored: 0,
                games_skipped: 0,
                errors: Vec::new(),
            });
        }
        let games = std::mem::take(&mut self.pending);
        let restores = std::mem::take(&mut self.pending_restores);
        let report = self.db.persist_new_games_with_progress(
            games,
            &restores,
            cancel,
            PersistConfig {
                attribution: &mut self.attribution,
                options: &self.options,
                bulk: true,
                external: None,
            },
            on_progress,
        )?;
        // Restored games left the tombstone set; mirrors the per-chunk
        // ingest re-deriving `deleted_ids` after every chunk.
        for id in &restores {
            self.deleted.remove(&id.0);
        }
        // The window is persisted; later duplicates of these hashes are
        // caught via the storage lookup (same as the per-chunk ingest).
        self.seen.clear();
        Ok(report)
    }

    /// Ends the session: persists the remaining window, recreates the
    /// metadata indexes once, registers the source file (when a file scope
    /// is still open) and compacts the board-search indexes. Committed
    /// batches are kept when `cancel` fires mid-persist; a cancelled finish
    /// registers the source with the ledger's `partial` flag set so the
    /// properties tab does not report it as complete.
    pub fn finish<F>(mut self, cancel: Option<&AtomicBool>, on_progress: F) -> Result<()>
    where
        F: FnMut(ImportProgress) -> Result<()>,
    {
        let result = self.finish_inner(cancel, on_progress);
        if result.is_err() && cancel.is_some_and(|f| f.load(Ordering::Relaxed)) {
            // The error was (or may have been) the cancel surfacing through
            // the progress callback: the session still owns its committed
            // batches, so register the source as partial instead of letting
            // the scope drop unregistered. Index recreation is left to
            // `Drop` (`finished` stays false).
            self.finalize_cancelled_scope();
        }
        result
    }

    fn finish_inner<F>(&mut self, cancel: Option<&AtomicBool>, on_progress: F) -> Result<()>
    where
        F: FnMut(ImportProgress) -> Result<()>,
    {
        {
            let mut on_progress = on_progress;
            self.persist_pending(cancel, &mut on_progress)?;
        }
        // One recreate for the whole session (see struct docs).
        self.db.metadata_db.recreate_import_indexes()?;
        // Register the source file and make sure it is ledger-tracked even
        // when nothing was persisted (every game already present). File
        // scopes register in `end_file` instead; this only fires for
        // sessions whose attribution was set at `begin_*_import` time. A
        // cancel that fired during the persist marks the source partial:
        // the persist commits fewer games than it was handed.
        let partial = cancel.is_some_and(|f| f.load(Ordering::Relaxed));
        if let (Some(attr), Some(path)) =
            (self.attribution.as_ref(), self.source_file.as_deref())
        {
            self.db
                .metadata_db
                .sources_finalize(attr.file_hash, partial)?;
            self.db.register_file(attr.file_hash, path)?;
        }
        // Index compaction is an optimization. A failed compaction marks the
        // indexes dirty and they will be rebuilt lazily before a search.
        let _ = self.db.finish_import(cancel);
        self.finished = true;
        Ok(())
    }

    /// Ends the session without persisting the pending window; a still-open
    /// file scope is registered as a partial source (see
    /// [`Self::finalize_cancelled_scope`]). The metadata indexes are
    /// recreated so the database stays fully queryable for the batches that
    /// were already committed.
    pub fn abort(mut self) {
        self.finalize_cancelled_scope();
        let _ = self.db.metadata_db.recreate_import_indexes();
        self.finished = true;
    }
}

impl Drop for BulkImport<'_> {
    fn drop(&mut self) {
        if !self.finished {
            // Best effort: an error return or panic unwind must not leave the
            // metadata indexes missing for the batches already committed.
            let _ = self.db.metadata_db.recreate_import_indexes();
        }
    }
}

#[cfg(test)]
mod external_ingest_tests {
    use super::*;
    use crate::testutil::temp_db;
    use crate::types::{ExternalGame, GameMeta};

    fn game(white: &str, black: &str) -> String {
        format!(
            "[Event \"Tracked\"]\n[White \"{white}\"]\n[Black \"{black}\"]\n\
             [Date \"2026.01.01\"]\n[Result \"1-0\"]\n\n1. e4 e5 1-0\n"
        )
    }

    fn external(id: &str, white: &str, black: &str) -> ExternalGame {
        ExternalGame {
            external_id: id.to_string(),
            pgn: game(white, black),
            meta: GameMeta::default(),
        }
    }

    #[test]
    fn external_identity_dedups_and_backfills_content() {
        let path = temp_db();
        let mut db = Database::create(path).unwrap();
        let options = IngestOptions::default();

        let first = vec![external("abc", "A", "B")];
        let report = db
            .ingest_external_games_with_progress(
                "lichess",
                7,
                &first,
                &options,
                |_| Ok(()),
            )
            .unwrap();
        assert_eq!(report.games_added, 1);
        assert_eq!(db.game_count().unwrap(), 1);
        assert!(
            db.metadata_db
                .external_game("lichess", "abc")
                .unwrap()
                .is_some()
        );

        // Same external id: skipped, no new row.
        let report = db
            .ingest_external_games_with_progress(
                "lichess",
                7,
                &first,
                &options,
                |_| Ok(()),
            )
            .unwrap();
        assert_eq!(report.games_added, 0);
        assert_eq!(report.games_skipped, 1);
        assert_eq!(db.game_count().unwrap(), 1);

        // Different external id, identical content: content-hash dedup keeps
        // one row and backfills the new external identity onto it.
        let duplicate = vec![external("def", "A", "B")];
        let report = db
            .ingest_external_games_with_progress(
                "lichess",
                7,
                &duplicate,
                &options,
                |_| Ok(()),
            )
            .unwrap();
        assert_eq!(report.games_added, 0);
        assert_eq!(report.games_skipped, 1);
        assert_eq!(db.game_count().unwrap(), 1);
        let (game_id, _) = db
            .metadata_db
            .external_game("lichess", "def")
            .unwrap()
            .expect("backfilled external id");
        assert_eq!(game_id, 0);
    }

    #[test]
    fn distinct_content_is_added() {
        let path = temp_db();
        let mut db = Database::create(path).unwrap();
        let options = IngestOptions::default();
        let games = vec![external("g1", "A", "B"), external("g2", "C", "D")];
        let report = db
            .ingest_external_games_with_progress(
                "lichess",
                3,
                &games,
                &options,
                |_| Ok(()),
            )
            .unwrap();
        assert_eq!(report.games_added, 2);
        assert_eq!(db.game_count().unwrap(), 2);
    }
}

