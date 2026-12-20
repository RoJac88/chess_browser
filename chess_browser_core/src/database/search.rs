//! Queries: exact-position and piece-square-mask search streams, plus the
//! metadata listing / matching facade shared by both frontends.

use super::*;

const MATCH_CHUNK_SIZE: usize = 50_000;

impl Database {
    /// Streams every match for `fen` through `on_match`, returning the
    /// matched-game count. The index stores one deduplicated posting per
    /// `(position, game)`, so each game is reported once; the match ply is
    /// recovered by replaying the game to its first occurrence of the
    /// position. Memory is bounded by [`MATCH_CHUNK_SIZE`] games plus one
    /// streamed posting, never by the size of the result set.
    pub fn for_each_position_match<F>(&mut self, fen: &str, mut on_match: F) -> Result<u64>
    where
        F: FnMut(PositionMatch) -> Result<()>,
    {
        self.ensure_indexes_current(IndexKind::Exact)?;
        let board = BoardState::new(Some(fen))?;
        let hash = board.hash();

        let mut count = 0u64;
        let mut chunk: Vec<crate::position_index::PositionPosting> =
            Vec::with_capacity(MATCH_CHUNK_SIZE);
        let mut matches = Vec::with_capacity(MATCH_CHUNK_SIZE);

        let tombstones = self.tombstone_filter()?;
        let stream = crate::index_maintenance::FilteredPostings::new(
            self.position_index.query_streaming(hash)?,
            tombstones,
        );
        for posting in stream {
            chunk.push(posting?);
            if chunk.len() == MATCH_CHUNK_SIZE {
                self.append_chunk_matches(&chunk, hash, &mut matches)?;
                chunk.clear();
                for m in matches.drain(..) {
                    on_match(m)?;
                    count += 1;
                }
            }
        }
        if !chunk.is_empty() {
            self.append_chunk_matches(&chunk, hash, &mut matches)?;
            for m in matches.drain(..) {
                on_match(m)?;
                count += 1;
            }
        }

        Ok(count)
    }

    /// Deduped game ids whose mainline contains the exact position `fen`,
    /// streamed straight from the position index. No headers or full rows are
    /// loaded: peak memory is roughly 4 bytes per matched game, which
    /// keeps multi-million-game databases (e.g. every game containing the
    /// initial position) far away from OOM.
    pub fn search_position_ids(&mut self, fen: &str) -> Result<Vec<CbdbGameId>> {
        self.ensure_indexes_current(IndexKind::Exact)?;
        let board = BoardState::new(Some(fen))?;
        let hash = board.hash();

        let mut ids: Vec<u32> = Vec::new();
        let tombstones = self.tombstone_filter()?;
        let stream = crate::index_maintenance::FilteredPostings::new(
            self.position_index.query_streaming(hash)?,
            tombstones,
        );
        for posting in stream {
            ids.push(posting?.game_id.0);
        }
        ids.sort_unstable();
        ids.dedup();
        Ok(ids.into_iter().map(CbdbGameId).collect())
    }

    /// Finds every (game, ply) occurrence of a position containing all
    /// constrained pieces. The mask index narrows the field to candidate
    /// games cheaply; each candidate is then replayed to confirm that a
    /// single position satisfies all constraints at once, because the index
    /// only knows each piece appeared somewhere in the game.
    pub fn search_by_mask(&mut self, constraints: &[MaskConstraint]) -> Result<Vec<PositionMatch>> {
        let mut matches = Vec::new();
        self.for_each_mask_match(constraints, false, &mut |m| {
            matches.push(m);
            Ok(())
        })?;
        Ok(matches)
    }

    /// Streams mask matches through `on_match`. With
    /// `early_exit_per_game`, verification stops at a game's first matching
    /// ply — enough for callers that dedupe to game ids.
    pub fn for_each_mask_match(
        &mut self,
        constraints: &[MaskConstraint],
        early_exit_per_game: bool,
        on_match: &mut dyn FnMut(PositionMatch) -> Result<()>,
    ) -> Result<()> {
        if constraints.is_empty() {
            return Ok(());
        }

        self.ensure_indexes_current(IndexKind::Mask)?;
        let candidates = self.mask_candidate_ids(constraints)?;
        self.verify_mask_candidates(candidates, constraints, early_exit_per_game, on_match)
    }

    /// Intersects the per-key game-id lists of the mask index. Every list is
    /// ascending and duplicate-free, so the intersection keeps ids from the
    /// smallest list that appear in all others.
    fn mask_candidate_ids(&mut self, constraints: &[MaskConstraint]) -> Result<Vec<u32>> {
        let keys: Vec<u64> = constraints
            .iter()
            .map(|c| piece_square_key(c.piece, c.color, c.square))
            .collect();

        let tombstones = self.tombstone_filter()?;
        let mut lists: Vec<Vec<u32>> = Vec::with_capacity(keys.len());
        for &key in &keys {
            let stream = crate::index_maintenance::FilteredIds::new(
                self.mask_index.stream_ids(key)?,
                tombstones.clone(),
            );
            lists.push(
                stream
                    .map(|item| item.map(|(_, id)| id))
                    .collect::<Result<Vec<u32>>>()?,
            );
            if lists.last().is_some_and(Vec::is_empty) {
                return Ok(Vec::new());
            }
        }
        // Ids ascend within a segment but not across segments, and segments
        // can overlap after parallel rebuilds; normalize before intersecting.
        for list in &mut lists {
            list.sort_unstable();
            list.dedup();
        }

        lists.sort_by_key(|l| l.len());
        let mut candidates: Vec<u32> = lists[0].clone();
        for other in &lists[1..] {
            candidates.retain(|id| other.binary_search(id).is_ok());
            if candidates.is_empty() {
                break;
            }
        }
        Ok(candidates)
    }

    /// Replays candidate games in id order, emitting a match for every ply
    /// whose position contains all constrained pieces. Soft-deleted and
    /// unreadable games are skipped.
    fn verify_mask_candidates(
        &mut self,
        candidates: Vec<u32>,
        constraints: &[MaskConstraint],
        early_exit_per_game: bool,
        on_match: &mut dyn FnMut(PositionMatch) -> Result<()>,
    ) -> Result<()> {
        // One query (served by the partial `idx_metadata_deleted` index)
        // instead of a metadata lookup per candidate.
        let deleted = self.metadata_db.deleted_ids()?;
        let mut games = self.storage.reader()?;
        for game_id in candidates {
            if deleted.contains(&game_id) {
                continue;
            }
            let Some(game) = games.read_game(CbdbGameId(game_id))? else {
                continue;
            };

            let mut board = BoardState::new(Some(&game.initial_fen))?;
            let emit = |ply: u32, on_match: &mut dyn FnMut(PositionMatch) -> Result<()>| {
                on_match(PositionMatch {
                    game_id: CbdbGameId(game_id),
                    ply,
                    game_hash: game.game_hash,
                    initial_fen: game.initial_fen.clone(),
                })
            };

            if Self::constraints_satisfied(&board, constraints) {
                emit(0, on_match)?;
                if early_exit_per_game {
                    continue;
                }
            }
            for (i, uci) in game.moves.iter().enumerate() {
                board.apply_uci(uci)?;
                if Self::constraints_satisfied(&board, constraints) {
                    emit((i + 1) as u32, on_match)?;
                    if early_exit_per_game {
                        break;
                    }
                }
            }
        }
        Ok(())
    }

    fn constraints_satisfied(board: &BoardState, constraints: &[MaskConstraint]) -> bool {
        constraints
            .iter()
            .all(|c| board.has_piece(c.piece, c.color, c.square))
    }

    /// Resolves one chunk of exact-index game ids into matches. The index
    /// no longer stores plies, so each game is read and replayed to its
    /// first occurrence of `hash` to recover the match ply; games whose
    /// stored mainline no longer reaches the position (stale postings the
    /// tombstones missed) are skipped.
    fn append_chunk_matches(
        &mut self,
        chunk: &[crate::position_index::PositionPosting],
        hash: u64,
        results: &mut Vec<PositionMatch>,
    ) -> Result<()> {
        let mut games = self.storage.reader()?;
        for posting in chunk {
            let Some(stored_game) = games.read_game(posting.game_id)? else {
                continue;
            };
            let Some(ply) =
                super::book::first_match_ply(&stored_game.initial_fen, &stored_game.moves, hash)
            else {
                continue;
            };
            results.push(PositionMatch {
                game_id: posting.game_id,
                ply,
                game_hash: stored_game.game_hash,
                initial_fen: stored_game.initial_fen.clone(),
            });
        }
        Ok(())
    }

    /// Tombstones for query-time filtering, loaded once per query.
    pub(crate) fn tombstone_filter(&self) -> Result<Option<std::collections::HashMap<u32, u32>>> {
        crate::index_maintenance::tombstone_map(&self.path)
    }

    pub fn list_games(&self) -> Result<Vec<ListedGame>> {
        self.metadata_db.list_all()
    }

    /// Per-game provenance for `ids`, order-aligned with the input: the
    /// registered source hash each game is attributed to (`None` when the
    /// game has no registered source — pasted, created manually, or
    /// imported by an older build). Read-only; works on reader handles.
    pub fn game_source_hashes(&self, ids: &[u32]) -> Result<Vec<Option<u64>>> {
        self.metadata_db.source_hashes_for_ids(ids)
    }

    pub fn list_games_page(
        &self,
        metadata: &MetadataQuery,
        params: ListParams<'_>,
    ) -> Result<(u64, Vec<ListedGame>)> {
        self.metadata_db.list_page_full(metadata, params)
    }

    pub fn mark_matching_excluding(
        &mut self,
        metadata: &MetadataQuery,
        deleted: bool,
        excluded: &[CbdbGameId],
    ) -> Result<u32> {
        self.ensure_writable()?;
        self.metadata_db
            .mark_matching_excluding(metadata, deleted, excluded)
    }

    /// Paged listing restricted to a position-search candidate set.
    pub fn list_games_page_candidates(
        &self,
        metadata: &MetadataQuery,
        candidates: &[CbdbGameId],
        params: ListParams<'_>,
    ) -> Result<(u64, Vec<ListedGame>)> {
        self.metadata_db
            .page_rows(metadata, Some(candidates), params)
    }

    /// Paged game-id slices over the same ordering used by [`Self::list_games_page`].
    pub fn page_game_ids(
        &self,
        metadata: &MetadataQuery,
        candidates: Option<&[CbdbGameId]>,
        sort: &str,
        descending: bool,
        offset: u64,
        limit: u32,
    ) -> Result<(u64, Vec<CbdbGameId>)> {
        self.metadata_db
            .page_ids(metadata, candidates, sort, descending, offset, limit)
    }

    pub fn count_matching_games(
        &self,
        metadata: &MetadataQuery,
        deleted: Option<bool>,
        excluded: &[CbdbGameId],
    ) -> Result<u64> {
        self.metadata_db.count_matching(metadata, deleted, excluded)
    }

    /// Counts games in a position-search candidate set (already filtered by
    /// the metadata query), optionally restricted to active/deleted rows.
    pub fn count_candidate_games(
        &self,
        candidates: &[CbdbGameId],
        deleted: Option<bool>,
    ) -> Result<u64> {
        self.metadata_db.count_candidates(candidates, deleted)
    }

    /// All non-deleted (or all) game ids matching a metadata query.
    pub fn matching_game_ids(
        &self,
        metadata: &MetadataQuery,
        only_active: bool,
    ) -> Result<Vec<CbdbGameId>> {
        self.metadata_db.matching_ids(metadata, only_active)
    }

    /// Counts how many of the given game ids exist, optionally restricted to
    /// active/deleted rows.
    pub fn count_game_ids(&self, ids: &[CbdbGameId], deleted: Option<bool>) -> Result<u64> {
        self.metadata_db.count_ids(ids, deleted)
    }

    /// Deduped game ids matching a board filter intersected with an optional
    /// metadata query. Exact-position filters stream ids straight from the
    /// index, so memory stays proportional to the number of matches (4 bytes
    /// per id), never to headers or full game rows.
    pub fn position_candidate_ids(
        &mut self,
        board: &BoardFilter,
        metadata: &MetadataQuery,
    ) -> Result<Vec<CbdbGameId>> {
        let ids = match board {
            BoardFilter::Exact(fen) => self.search_position_ids(fen)?,
            BoardFilter::Mask(constraints) => {
                // Early exit per game: the caller only consumes game ids, so
                // one verified ply per game is enough.
                let mut ids = Vec::new();
                self.for_each_mask_match(constraints, true, &mut |m| {
                    ids.push(m.game_id);
                    Ok(())
                })?;
                ids
            }
        };
        if ids.is_empty() || !Self::has_metadata_filter(metadata) {
            return Ok(ids);
        }
        self.metadata_db.search(metadata, Some(&ids))
    }

    pub fn list_players(&self) -> Result<Vec<PlayerEntry>> {
        self.metadata_db.list_players()
    }

    pub fn list_events(&self) -> Result<Vec<EventEntry>> {
        self.metadata_db.list_events()
    }

    fn has_metadata_filter(q: &MetadataQuery) -> bool {
        q.player.is_some()
            || q.white.is_some()
            || q.black.is_some()
            || q.white_elo.is_some()
            || q.black_elo.is_some()
            || q.rating_diff.is_some()
            || q.event.is_some()
            || q.site.is_some()
            || q.date.is_some()
            || q.result.is_some()
            || q.round.is_some()
            || q.moves.is_some()
    }
}

