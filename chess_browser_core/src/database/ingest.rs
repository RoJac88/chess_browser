//! PGN ingestion: file and text import with dedup, soft-delete restore,
//! batched persistence and progress reporting.

use super::*;
use super::rebuild::position_postings_from_replayed;
use std::fs::File;
use std::io::{BufReader, Seek, SeekFrom};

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
        self.ensure_writable()?;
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

        // D4: single handle for hash+count and main parse — saves one File::open
        // (CIFS RTT) vs previous two separate opens; throughput still 2 passes
        // but ideal would be TeeReader single pass (deferred to avoid complexity).
        let mut file_for_hash = File::open(path)?;
        let (file_hash, estimated_total) =
            pgn::hash_and_count_reader(BufReader::new(&mut file_for_hash))?;
        file_for_hash.seek(SeekFrom::Start(0))?;
        let mut attribution = Some(SourceAttribution::prepare(&self.metadata_db, file_hash)?);

        if self.ingested_files.contains_key(&file_hash) {
            // P0: reuse same handle + seek instead of second File::open (1 RTT saved on re-import).
            file_for_hash.seek(SeekFrom::Start(0))?;
            let source_hashes =
                pgn::collect_hashes_only_reader(BufReader::new(&mut file_for_hash))?;
            file_for_hash.seek(SeekFrom::Start(0))?;
            if self.source_is_complete(&source_hashes)? {
                let report = IngestReport {
                    file: path.to_path_buf(),
                    games_added: 0,
                    games_restored: 0,
                    games_skipped: 0,
                    errors: vec![(0, "File already ingested".to_string())],
                };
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
                return Ok(report);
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

        let mut reader = Reader::new(BufReader::new(file_for_hash));
        let mut visitor = pgn::MoveCollector::new();
        let mut seen_in_file = HashSet::new();
        let mut errors: Vec<(usize, String)> = Vec::new();
        let mut section = 0usize;
        let deleted = deleted.clone();

        let mut total_games_skipped = 0u32;
        let mut total_games_restored = 0u32;
        let mut total_games_added = 0u32;

        let mut batch: Vec<pgn::GameWithMoves> = Vec::new();
        let mut batch_to_restore: Vec<CbdbGameId> = Vec::new();
        let mut batch_games_skipped = 0u32;
        let mut batch_games_restored = 0u32;
        let mut batch_errors: Vec<(usize, String)> = Vec::new();

        loop {
            if cancel.is_some_and(|f| f.load(Ordering::Relaxed)) {
                break;
            }
            let outcome = reader.read_game(&mut visitor);
            section += 1;
            match outcome {
                Ok(None) => break,
                Ok(Some(Ok(game))) => {
                    match self.ingest_classify(&mut seen_in_file, game.identity_hash, &deleted)? {
                        IngestClass::New => batch.push(game),
                        IngestClass::Skip => batch_games_skipped += 1,
                        IngestClass::Restore(ids) => {
                            batch_to_restore.extend(ids);
                            batch_games_restored += 1;
                        }
                    }

                    if section.is_multiple_of(PROGRESS_INTERVAL) || section == 1 {
                        on_progress(ImportProgress {
                            file: file.clone(),
                            phase: ImportPhase::Parsing,
                            completed: section as u64,
                            total: Some(estimated_total),
                            games_added: total_games_added + batch.len() as u32,
                            games_restored: total_games_restored + batch_games_restored,
                            games_skipped: total_games_skipped + batch_games_skipped,
                            errors: errors.len() + batch_errors.len(),
                        })?;
                    }
                }
                Ok(Some(Err(_))) => {
                    let err_msg = visitor
                        .error
                        .take()
                        .unwrap_or_else(|| "unknown error".to_string());
                    batch_errors.push((section, err_msg));
                    if section.is_multiple_of(PROGRESS_INTERVAL) {
                        on_progress(ImportProgress {
                            file: file.clone(),
                            phase: ImportPhase::Parsing,
                            completed: section as u64,
                            total: Some(estimated_total),
                            games_added: total_games_added + batch.len() as u32,
                            games_restored: total_games_restored + batch_games_restored,
                            games_skipped: total_games_skipped + batch_games_skipped,
                            errors: errors.len() + batch_errors.len(),
                        })?;
                    }
                }
                Err(e) => return Err(e.into()),
            }

            if batch.len() >= PERSIST_BATCH_SIZE {
                total_games_skipped += batch_games_skipped;
                total_games_restored += batch_games_restored;
                errors.append(&mut batch_errors);
                let report = self.persist_new_games_with_progress(
                    batch,
                    &batch_to_restore,
                    cancel,
                    PersistConfig {
                        attribution: &mut attribution,
                        options,
                        bulk: false,
                    },
                    &mut on_progress,
                )?;
                total_games_added += report.games_added;
                batch = Vec::new();
                batch_to_restore.clear();
                batch_games_skipped = 0;
                batch_games_restored = 0;
                if cancel.is_some_and(|f| f.load(Ordering::Relaxed)) {
                    break;
                }
            }
        }

        total_games_skipped += batch_games_skipped;
        total_games_restored += batch_games_restored;
        errors.append(&mut batch_errors);
        if !batch.is_empty() || !batch_to_restore.is_empty() {
            let report = self.persist_new_games_with_progress(
                batch,
                &batch_to_restore,
                cancel,
                PersistConfig {
                    attribution: &mut attribution,
                    options,
                    bulk: false,
                },
                &mut on_progress,
            )?;
            total_games_added += report.games_added;
        }

        // A fully-skipped import (every game already present elsewhere)
        // still marks the file tracked so its presence is ledger-reported.
        if let Some(attr) = attribution.as_ref() {
            self.metadata_db.source_ensure_tracked(attr.file_hash)?;
        }

        if !cancel.is_some_and(|f| f.load(Ordering::Relaxed)) {
            on_progress(ImportProgress {
                file: file.clone(),
                phase: ImportPhase::Parsing,
                completed: section as u64,
                total: Some(estimated_total),
                games_added: total_games_added,
                games_restored: total_games_restored,
                games_skipped: total_games_skipped,
                errors: errors.len(),
            })?;
        }

        self.register_file(file_hash, path)?;
        let _ = on_progress(ImportProgress {
            file: path.to_path_buf(),
            phase: ImportPhase::Completed,
            completed: 1,
            total: Some(1),
            games_added: total_games_added,
            games_restored: total_games_restored,
            games_skipped: total_games_skipped,
            errors: errors.len(),
        });
        Ok(IngestReport {
            file: path.to_path_buf(),
            games_added: total_games_added,
            games_restored: total_games_restored,
            games_skipped: total_games_skipped,
            errors,
        })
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
        let mut metadata_entries: Vec<(u32, &GameTags, u16)> = Vec::new();
        let mut annotation_entries: Vec<(u32, &AnnotatedGame)> = Vec::new();
        // Non-standard PGN tags per game, preserved losslessly for export.
        let mut custom_tag_entries: Vec<(u32, Vec<(String, String)>)> = Vec::new();
        let mut hash_pairs: Vec<(u64, CbdbGameId)> = Vec::new();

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

                let compression_level = match config.options.compression_level {
                    Some(level) => level,
                    None => self.effective_compression_level()?,
                };
                let mut appender = self
                    .storage
                    .begin_append_with_compression(compression_level)?;

                for (i, game) in new_games.iter().enumerate() {
                    if cancel.is_some_and(|f| f.load(Ordering::Relaxed)) {
                        break;
                    }
                    let game_id = CbdbGameId(start_id.0 + i as u32);
                    let game_hash = game.identity_hash;
                    appender.write_game(game_id, &game.initial_fen, &game.moves, game_hash)?;
                    metadata_entries.push((game_id.0, &game.tags, game.moves.len() as u16));
                    let customs = crate::types::split_custom_tags(&game.raw_tags);
                    if !customs.is_empty() {
                        custom_tag_entries.push((game_id.0, customs));
                    }
                    if let Some(ref annotations) = game.annotations {
                        annotation_entries.push((game_id.0, annotations));
                    }
                    games_added += 1;

                    let (mut game_exact, mut game_mask) =
                        position_postings_from_replayed(&game.replay, game_id);
                    if !config.options.defer.defer_positions() {
                        exact_postings.append(&mut game_exact);
                    }
                    if !config.options.defer.defer_mask() {
                        mask_postings.append(&mut game_mask);
                    }

                    hash_pairs.push((game_hash, game_id));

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
                self.metadata_db.batch_append(&metadata_entries)?;
                if !config.bulk {
                    self.metadata_db.recreate_import_indexes()?;
                }
                for (game_id, annotations) in &annotation_entries {
                    self.metadata_db.write_annotations(*game_id, annotations)?;
                }
                for (game_id, customs) in &custom_tag_entries {
                    self.metadata_db.write_custom_tags(*game_id, customs)?;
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
    /// options: the import uses the database's stored per-database
    /// compression default.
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
    /// `options` carries the tunables (`None` compression level = the
    /// database's stored per-database default).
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
                },
                &mut on_progress,
            )?
        };

        // Register the source file and make sure it is ledger-tracked even
        // when nothing was persisted (every game already present).
        if let (Some(attr), Some(path)) = (attribution.as_ref(), source_file) {
            self.metadata_db.source_ensure_tracked(attr.file_hash)?;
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
}

// ---------------------------------------------------------------------------
// Bulk import session
// ---------------------------------------------------------------------------

/// Cross-chunk bulk ingest session for streamed transfers (whole-database
/// conversions and friends). Ingesting a multi-million-game source as N
/// independent `ingest_pgn_text_...` chunks pays per-chunk costs thousands
/// of times: the six metadata import indexes are dropped and rebuilt over
/// the *entire growing table* on every chunk (quadratic overall), the
/// tombstone set and the source-attribution ledger are re-derived, and every
/// chunk end compacts the board-search indexes. On Mega-database-sized
/// sources that overhead dominates the run time.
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
/// Dropping the session without `finish`/`abort` (an error return or panic
/// unwind) recreates the metadata indexes best-effort via [`Drop`], so a
/// cancelled or failed transfer never leaves the database indexless.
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
        let deleted = self.deleted_ids()?;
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
            finished: false,
        })
    }
}

impl BulkImport<'_> {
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
                    match self
                        .db
                        .ingest_classify(&mut self.seen, game.identity_hash, &self.deleted)?
                    {
                        IngestClass::New => self.pending.push(game),
                        IngestClass::Skip => games_skipped += 1,
                        IngestClass::Restore(ids) => {
                            self.pending_restores.extend(ids);
                            games_restored += 1;
                        }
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
        if self.pending.len() >= PERSIST_BATCH_SIZE {
            self.persist_pending(cancel, &mut on_progress)?;
        }

        Ok(IngestReport {
            file: report_file,
            games_added: chunk_added,
            games_restored,
            games_skipped,
            errors,
        })
    }

    /// Persists the accumulated window (one journal transaction). Called
    /// when the window is full and once more by `finish`.
    fn persist_pending<F>(
        &mut self,
        cancel: Option<&AtomicBool>,
        on_progress: &mut F,
    ) -> Result<IngestReport>
    where
        F: FnMut(ImportProgress) -> Result<()>,
    {
        let games = std::mem::take(&mut self.pending);
        let restores = std::mem::take(&mut self.pending_restores);
        let report = self.db.persist_new_games_with_progress(
            games,
            &restores,
            cancel,
            PersistConfig {
                attribution: &mut self.attribution,
                options: &IngestOptions::default(),
                bulk: true,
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
    /// metadata indexes once, registers the source file (when attributing)
    /// and compacts the board-search indexes. Committed batches are kept
    /// when `cancel` fires mid-persist.
    pub fn finish<F>(mut self, cancel: Option<&AtomicBool>, on_progress: F) -> Result<()>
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
        // when nothing was persisted (every game already present).
        if let (Some(attr), Some(path)) =
            (self.attribution.as_ref(), self.source_file.as_deref())
        {
            self.db.metadata_db.source_ensure_tracked(attr.file_hash)?;
            self.db.register_file(attr.file_hash, path)?;
        }
        // Index compaction is an optimization. A failed compaction marks the
        // indexes dirty and they will be rebuilt lazily before a search.
        let _ = self.db.finish_import(cancel);
        self.finished = true;
        Ok(())
    }

    /// Ends the session without persisting the pending window; the metadata
    /// indexes are recreated so the database stays fully queryable for the
    /// batches that were already committed.
    pub fn abort(mut self) {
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

