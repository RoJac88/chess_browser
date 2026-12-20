//! Game editing: metadata/tag updates, annotation trees, game creation and
//! soft delete / restore / physical purge.

use super::*;
use super::rebuild::MaskKeySet;

impl Database {
    pub fn get_game(&self, id: CbdbGameId) -> Result<Option<GameInfo>> {
        if self.metadata_db.is_deleted(id.0)? {
            return Ok(None);
        }
        if let Some(stored_game) = self.storage.read_game(id)? {
            let tags = self.metadata_db.get_by_id(id.0)?.unwrap_or_default();
            Ok(Some(GameInfo {
                id,
                initial_fen: stored_game.initial_fen,
                moves: stored_game.moves,
                tags,
            }))
        } else {
            Ok(None)
        }
    }

    /// The game's stored custom (non-standard) PGN tags, in source order.
    pub fn custom_tags(&self, id: CbdbGameId) -> Result<Vec<(String, String)>> {
        self.metadata_db.get_custom_tags(id.0)
    }

    pub fn get_game_annotations(&self, id: CbdbGameId) -> Result<Option<AnnotatedGame>> {
        self.metadata_db.get_annotations(id.0)
    }

    /// Serializes a stored game to canonical PGN text with all its standard
    /// tags, stored custom (non-standard) tags, moves and annotations
    /// (NAGs, comments, variations).
    ///
    /// Returns `None` for soft-deleted or missing games.
    pub fn game_pgn_text(&self, id: CbdbGameId) -> Result<Option<String>> {
        let Some(info) = self.get_game(id)? else {
            return Ok(None);
        };
        let annotations = match self.get_game_annotations(id)? {
            Some(a) => a,
            None => crate::annotation::annotated_from_ucis(&info.initial_fen, &info.moves)?,
        };
        let customs = self.metadata_db.get_custom_tags(id.0)?;
        let text = crate::pgn_writer::serialize_game_with_initial_tags(
            &customs,
            &info.tags,
            None,
            &info.initial_fen,
            annotations.initial_comment.as_deref(),
            &annotations.initial_tags,
            &annotations.moves,
        )?;
        Ok(Some(text))
    }

    pub fn game_pgn_texts(&self, ids: &[CbdbGameId]) -> Result<Vec<String>> {
        ids.iter()
            .map(|id| self.game_pgn_text(*id))
            .collect::<Result<Vec<_>>>()
            .map(|games| games.into_iter().flatten().collect())
    }

    /// Persists a fully edited game: metadata tags and the annotation tree
    /// (mainline, variations, NAGs, comments).
    ///
    /// The mainline has **no length limit**: it is stored and transported as a
    /// flat `Vec<AnnotatedMove>`, so game length never affects nesting depth.
    /// Variation *nesting* is bounded by [`crate::MAX_VARIATION_DEPTH`]; a
    /// variation chain's own length is unbounded. Every mainline move and every
    /// variation is replayed from the stored initial position to validate
    /// legality, and the new mainline is derived from the annotation moves.
    ///
    /// The cost depends on what changed:
    /// - Edits that leave the mainline untouched are cheap and scale with the
    ///   size of the edit, not the database: metadata updates go to the
    ///   SQLite `metadata` row, annotation updates to the SQLite
    ///   `annotations` row. Changing White, Black or Year additionally patches
    ///   the game's single fixed-size `games.idx` hash entry in place, because
    ///   those fields are part of the dedup identity.
    /// - Editing the mainline itself is **expensive on large databases**, but
    ///   the cost is deferred. The `games.dat` record is variable-length and
    ///   cannot be rewritten in place, so [`Storage::rewrite_game`] rewrites
    ///   the whole `games.dat` / `games.idx` pair immediately (O(total games)
    ///   in file size). The append-only position and mask indexes (which only
    ///   index mainline positions) are instead flagged dirty and rebuilt from
    ///   scratch by replaying every game via [`Database::rebuild_indexes`] on
    ///   demand, the first time a board search needs them. Saving therefore
    ///   stays proportional to the database file size, and repeated mainline
    ///   edits trigger a single deferred rebuild instead of one per save.
    ///
    /// Transport note: Tauri parses every incoming IPC payload into a
    /// `serde_json::Value` with a hard-capped nesting depth of 128 (see
    /// `tauri`'s `ipc/protocol.rs`), so **`GameTreeNode` must never be sent
    /// from the frontend to the backend** — its depth grows with game length.
    /// This command receives the shallow [`AnnotatedGame`] instead (callers
    /// convert the tree with `annotated_game_from_tree`), whose depth is
    /// bounded by [`crate::MAX_VARIATION_DEPTH`] and independent of mainline
    /// length.
    pub fn save_game(
        &mut self,
        id: CbdbGameId,
        tags: &GameTags,
        custom_tags: &[(String, String)],
        annotations: &AnnotatedGame,
    ) -> Result<()> {
        self.save_game_with_initial_fen(id, tags, custom_tags, annotations, "")
    }

    /// Like [`Database::save_game`], but `initial_fen` overrides the stored
    /// starting position (the GUI's "set up position" feature): the
    /// annotation moves are validated against it, the record is rewritten
    /// with it, and it becomes part of the dedup identity. A FEN change
    /// therefore always takes the full-rewrite path. An empty or
    /// whitespace-only FEN keeps the stored position.
    pub fn save_game_with_initial_fen(
        &mut self,
        id: CbdbGameId,
        tags: &GameTags,
        custom_tags: &[(String, String)],
        annotations: &AnnotatedGame,
        initial_fen: &str,
    ) -> Result<()> {
        self.ensure_writable()?;
        if self.metadata_db.is_deleted(id.0)? {
            return Err(game_deleted_error(id));
        }
        let annotations = annotations.normalized();
        let stored = self
            .storage
            .read_game(id)?
            .ok_or_else(|| crate::ChessBrowserError::Other(format!("Game {} not found", id.0)))?;

        // An explicit, non-empty FEN replaces the stored starting position;
        // everything else keeps the stored one. The annotation moves are
        // always validated against the effective FEN.
        let effective_fen = {
            let trimmed = initial_fen.trim();
            if trimmed.is_empty() {
                &stored.initial_fen
            } else {
                trimmed
            }
        };

        let mut board = BoardState::new(Some(effective_fen))?;
        let mut new_mainline = Vec::with_capacity(annotations.moves.len());
        for mv in &annotations.moves {
            Self::validate_annotated_move(&mut board, mv, 0)?;
            new_mainline.push(mv.uci.clone());
        }

        let new_hash = pgn::game_identity_from_ucis(
            effective_fen,
            tags.white.as_deref().unwrap_or_default(),
            tags.black.as_deref().unwrap_or_default(),
            tags.date.and_then(|d| d.year),
            &new_mainline,
        );

        let stored_tags = self.metadata_db.get_by_id(id.0)?.unwrap_or_default();
        let position_changed = effective_fen != stored.initial_fen;
        let mainline_changed = new_mainline != stored.moves;
        let hash_changed = new_hash != stored.game_hash;
        let tags_changed = &stored_tags != tags;
        let annotations_changed = {
            let stored = self.metadata_db.get_annotations(id.0)?;
            match stored {
                Some(prev) => serde_json::to_string(&prev)? != serde_json::to_string(&annotations)?,
                None => !annotations.is_empty(),
            }
        };

        if !mainline_changed && !hash_changed && !tags_changed && !annotations_changed {
            return Ok(());
        }

        // Cross-file transaction (see `journal`): binaries first, SQLite
        // commit second, journal commit last. The journaled tags and
        // annotation payload let recovery replay the SQLite side if a crash
        // lands between the binary swap and the metadata commit.
        // A rewritten record is encoded like a fresh import into this
        // database; every other record keeps its stored bytes.
        let compression_level = self.effective_compression_level()?;
        let txn = journal::next_txn_id(&self.metadata_db)?;
        let facts_before = crate::facts::current_generation(&self.path, &self.metadata_db);
        let outcome = journal::scoped(
            self.path.clone(),
            txn,
            "edit",
            serde_json::json!({
                "game_id": id.0,
                "moves_count": new_mainline.len(),
                "tags": tags,
                "annotations": annotations,
            }),
            |txn| {
                let mut binaries_len: Option<(u64, u64)> = None;
                if mainline_changed || position_changed {
                    self.storage
                        .rewrite_game(
                            id,
                            effective_fen,
                            &new_mainline,
                            new_hash,
                            compression_level,
                        )?;
                    // Incremental maintenance: the game is queued for delta
                    // re-indexing and tombstoned so stale postings vanish from
                    // queries immediately. No full rebuild marker.
                    crate::index_maintenance::add_to_list(
                        &self.path,
                        crate::index_maintenance::DIRTY_IDS_FILE,
                        &[id.0],
                    )?;
                    crate::index_maintenance::tombstone_ids(&self.path, &[id.0])?;
                    binaries_len = Some((
                        std::fs::metadata(self.path.join("games.dat"))?.len(),
                        std::fs::metadata(self.path.join("games.idx"))?.len(),
                    ));
                } else if hash_changed {
                    self.storage
                        .update_game_hash(id, stored.game_hash, new_hash)?;
                    // In-place 24-byte patch: nothing for recovery to redo.
                    binaries_len = Some((
                        std::fs::metadata(self.path.join("games.dat"))?.len(),
                        std::fs::metadata(self.path.join("games.idx"))?.len(),
                    ));
                }
                Journal::record(
                    &self.path,
                    txn,
                    "edit",
                    "binaries",
                    Some(serde_json::json!({
                        "new_dat_len": binaries_len.map(|(d, _)| d),
                        "new_idx_len": binaries_len.map(|(_, i)| i),
                    })),
                )?;

                let tx = self.metadata_db.begin_transaction()?;
                let first_uci = new_mainline.first().map(|s| s.as_str());
                let (is_standard, _) =
                    crate::metadata_db::book_start_for_game(effective_fen, first_uci);
                let stored_first = if is_standard { first_uci } else { None };
                self.metadata_db.update_tags_with_book_start(
                    id.0,
                    tags,
                    new_mainline.len() as u16,
                    is_standard,
                    stored_first,
                )?;
                if annotations.is_empty() {
                    self.metadata_db.delete_annotations(id.0)?;
                } else {
                    self.metadata_db.write_annotations(id.0, &annotations)?;
                }
                self.metadata_db.write_custom_tags(id.0, custom_tags)?;
                if hash_changed {
                    // The game no longer carries the identity its source
                    // file imported; drop the attribution so the file's
                    // ledger reports the game missing (a reimport adds the
                    // original back alongside this edited version).
                    self.metadata_db.clear_game_source(id.0)?;
                }
                self.metadata_db.record_txn(txn, "edit")?;
                tx.commit()?;

                if mainline_changed || hash_changed {
                    self.hash_to_ids = None;
                }

                Ok(())
            },
        );
        // The tags may carry a new result, rating or year.
        crate::facts::patch(&self.path, &self.metadata_db, facts_before, &[id.0]);
        outcome
    }

    /// Persists a brand-new game the user typed into the viewer (moves, tags,
    /// annotations) at the given initial position.
    ///
    /// Unlike an import, no dedup check is performed: the user explicitly
    /// asked for this game, so it is appended even if an identical game
    /// already exists. The mainline is derived from the annotation moves,
    /// validated by replaying from `initial_fen`, then appended to
    /// `games.dat` / `games.idx`; metadata and annotations are written to
    /// SQLite, and the position/mask indexes gain the new game's postings
    /// immediately so board searches find it.
    ///
    /// Returns the new game's id (the next sequential id in the database).
    pub fn create_game(
        &mut self,
        initial_fen: &str,
        tags: &GameTags,
        custom_tags: &[(String, String)],
        annotations: &AnnotatedGame,
    ) -> Result<u32> {
        self.ensure_writable()?;
        let annotations = annotations.normalized();
        let mut board = BoardState::new(Some(initial_fen))?;
        let mut mainline = Vec::with_capacity(annotations.moves.len());
        for mv in &annotations.moves {
            Self::validate_annotated_move(&mut board, mv, 0)?;
            if !mv.uci.is_empty() {
                mainline.push(mv.uci.clone());
            }
        }

        let game_hash = pgn::game_identity_from_ucis(
            initial_fen,
            tags.white.as_deref().unwrap_or_default(),
            tags.black.as_deref().unwrap_or_default(),
            tags.date.and_then(|d| d.year),
            &mainline,
        );

        let game_id = CbdbGameId(self.storage.game_count()?);

        let mut board = BoardState::new(Some(initial_fen))?;
        let initial_hash = board.hash();
        let initial_keys = board.piece_keys();
        let mut moves: Vec<pgn::GameMove> = Vec::with_capacity(mainline.len());
        let mut hashes: Vec<u64> = Vec::with_capacity(mainline.len() + 1);
        let mut seen_keys = MaskKeySet::default();
        hashes.push(initial_hash);
        for key in &initial_keys {
            seen_keys.insert(*key);
        }
        for uci in &mainline {
            board.apply_uci(uci)?;
            hashes.push(board.hash());
            for key in board.piece_keys() {
                seen_keys.insert(key);
            }
            moves.push(pgn::GameMove { uci: uci.clone() });
        }
        // One exact posting per distinct position (repetitions collapse).
        let mut exact_postings: Vec<ExactPosting> = Vec::with_capacity(hashes.len());
        crate::position_index::exact_postings(
            &hashes,
            |ply| mainline[ply].as_str(),
            game_id,
            &mut exact_postings,
        );
        let mut mask_postings = seen_keys.postings(game_id);

        let txn = journal::next_txn_id(&self.metadata_db)?;
        let dat_len = std::fs::metadata(self.path.join("games.dat"))?.len();
        let idx_len = std::fs::metadata(self.path.join("games.idx"))?.len();
        journal::scoped(
            self.path.clone(),
            txn,
            "ingest",
            serde_json::json!({ "dat_len": dat_len, "idx_len": idx_len }),
            |txn| {
                {
                    let mut appender = self.storage.begin_append()?;
                    appender.write_game(game_id, initial_fen, &moves, game_hash)?;
                    appender.finish()?;
                }
                Journal::record(&self.path, txn, "ingest", "binaries", None)?;

                let tx = self.metadata_db.begin_transaction()?;
                let first_uci = mainline.first().map(|s| s.as_str());
                let (is_standard, _) =
                    crate::metadata_db::book_start_for_game(initial_fen, first_uci);
                let stored_first = if is_standard { first_uci } else { None };
                self.metadata_db.batch_append_with_book_start(&[(
                    game_id.0,
                    tags,
                    mainline.len() as u16,
                    is_standard,
                    stored_first,
                )])?;
                if !annotations.is_empty() {
                    self.metadata_db
                        .write_annotations(game_id.0, &annotations)?;
                }
                if !custom_tags.is_empty() {
                    self.metadata_db.write_custom_tags(game_id.0, custom_tags)?;
                }
                self.metadata_db.record_txn(txn, "ingest")?;
                tx.commit()?;
                Journal::record(&self.path, txn, "ingest", "sqlite", None)?;

                if let Some(hash_to_ids) = self.hash_to_ids.as_mut() {
                    hash_to_ids.entry(game_hash).or_default().push(game_id);
                }

                if !exact_postings.is_empty() {
                    self.position_index
                        .append_exact_segment(&mut exact_postings)?;
                }
                if !mask_postings.is_empty() {
                    self.mask_index.append_mask_segment(&mut mask_postings)?;
                }

                Ok(())
            },
        )?;

        Ok(game_id.0)
    }

    /// Rebuilds the exact-position and piece-square mask indexes from scratch
    /// by replaying every stored game. Called lazily on the first board
    /// search after a mainline change (see [`Database::ensure_indexes_current`]):
    /// the indexes are append-only segments with no in-place deletion, so the
    /// whole index is rebuilt as fresh segments.
    ///
    /// Games are replayed across worker threads above
    /// [`PARALLEL_REBUILD_MIN_GAMES`] (capped at [`REBUILD_MAX_WORKERS`]);
    /// each worker streams its id range through a random-access reader and
    /// hands sorted posting batches to the coordinator over a bounded
    /// channel, so peak memory stays bounded by the per-worker buffers
    /// regardless of database size. A registered observer
    /// ([`Database::set_rebuild_observer`]) receives throttled progress and
    /// a shared flag ([`Database::set_rebuild_cancel`]) stops the rebuild
    /// between work units.
    ///
    /// The indexes are reset up front and the dirty marker is only cleared
    /// after this returns successfully, so a failure, cancellation or crash
    /// leaves the database flagged and the rebuild self-heals on the next
    /// search.
    fn validate_annotated_move(
        board: &mut BoardState,
        mv: &AnnotatedMove,
        variation_depth: usize,
    ) -> Result<()> {
        crate::game_view::validate_annotated_move(board, mv, variation_depth)
    }

    /// Soft-deletes a game from the custom database format.
    ///
    /// The game keeps its record and still appears in listings (flagged via
    /// [`ListedGame::deleted`]) but can no longer be opened or edited. An
    /// error is returned if the game does not exist; deleting an already
    /// deleted game is a no-op. Use [`Database::purge_deleted`] to physically
    /// remove deleted games.
    pub fn delete_game(&self, id: CbdbGameId) -> Result<()> {
        self.delete_games(&[id]).map(|_| ())
    }

    pub fn delete_games(&self, ids: &[CbdbGameId]) -> Result<u32> {
        self.ensure_writable()?;
        self.with_facts_patch(ids, |id| self.metadata_db.soft_delete(id))?;
        Ok(ids.len() as u32)
    }

    /// Clears the soft-delete flag so a deleted game is live again.
    pub fn restore_game(&self, id: CbdbGameId) -> Result<()> {
        self.restore_games(&[id]).map(|_| ())
    }

    pub fn restore_games(&self, ids: &[CbdbGameId]) -> Result<u32> {
        self.ensure_writable()?;
        self.with_facts_patch(ids, |id| self.metadata_db.restore(id))?;
        Ok(ids.len() as u32)
    }

    /// Runs `change` for each of `ids`, then brings their `games.facts`
    /// rows up to date, so routine edits never leave the file for a full
    /// rebuild. Rows are re-read from SQLite even when `change` fails
    /// part way: whatever landed is mirrored.
    fn with_facts_patch(
        &self,
        ids: &[CbdbGameId],
        mut change: impl FnMut(u32) -> Result<()>,
    ) -> Result<()> {
        let before = crate::facts::current_generation(&self.path, &self.metadata_db);
        let result = ids.iter().try_for_each(|id| change(id.0));
        let raw: Vec<u32> = ids.iter().map(|id| id.0).collect();
        crate::facts::patch(&self.path, &self.metadata_db, before, &raw);
        result
    }

    /// Physically removes all soft-deleted games: the `games.dat` /
    /// `games.idx` pair is compacted with survivors renumbered contiguously,
    /// the metadata database drops their rows and renumbers, and the position
    /// and mask indexes are rebuilt from scratch. Freed identity hashes can be
    /// re-imported afterwards.
    ///
    /// Returns the number of games removed (0 when nothing is deleted).
    pub fn purge_deleted(&mut self) -> Result<u32> {
        self.ensure_writable()?;
        let deleted_ids = self.metadata_db.deleted_ids()?;
        let deleted: HashSet<CbdbGameId> = deleted_ids.into_iter().map(CbdbGameId).collect();
        if deleted.is_empty() {
            return Ok(0);
        }

        // Cross-file transaction (see `journal`): the renumbering remap is
        // journaled so recovery can replay the SQLite side exactly.
        let txn = journal::next_txn_id(&self.metadata_db)?;
        let deleted_list: Vec<u32> = deleted.iter().map(|id| id.0).collect();
        journal::scoped(
            self.path.clone(),
            txn,
            "purge",
            serde_json::json!({ "deleted": deleted_list }),
            |txn| {
                let remap = self.storage.purge_games(&deleted)?;
                Journal::record(
                    &self.path,
                    txn,
                    "purge",
                    "binaries",
                    Some(serde_json::json!({
                        "new_dat_len": std::fs::metadata(self.path.join("games.dat"))?.len(),
                        "new_idx_len": std::fs::metadata(self.path.join("games.idx"))?.len(),
                    })),
                )?;

                let purged_any = !remap.is_empty();
                let raw_remap: HashMap<u32, u32> =
                    remap.iter().map(|(old, new)| (old.0, new.0)).collect();
                if purged_any {
                    Journal::record(
                        &self.path,
                        txn,
                        "purge",
                        "remap",
                        Some(serde_json::to_value(&raw_remap)?),
                    )?;
                }

                // The sentinel row is written inside purge's own transaction.
                if purged_any {
                    self.metadata_db.purge(&raw_remap, Some(txn))?;
                } else {
                    self.metadata_db.purge_all(Some(txn))?;
                }
                self.metadata_db.vacuum()?;
                self.mark_indexes_dirty()?;
                crate::index_maintenance::clear_all(&self.path);

                self.hash_to_ids = None;

                Ok(())
            },
        )?;
        // Ids were renumbered: every row is stale, and the next reader
        // rebuilds the file.
        crate::facts::remove(&self.path);
        self.rebuild_indexes()?;
        let _ = std::fs::remove_file(self.dirty_marker_path());

        Ok(deleted.len() as u32)
    }
}

