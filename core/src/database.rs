use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use crate::{annotation::AnnotatedGame, metadata_db::MetadataDb, pgn, board::BoardState, position_index::PositionIndex, storage::Storage, types::*, Result};

pub struct Database {
    path: PathBuf,
    storage: Storage,
    position_index: PositionIndex,
    mask_index: PositionIndex,
    metadata_db: MetadataDb,
    ingested_files: HashSet<u64>,
}

impl Database {
    pub fn open(path: PathBuf) -> Result<Self> {
        if path.exists() && !path.is_dir() {
            return Err(crate::ChessBrowserError::Other(
                format!("Path exists but is not a directory: {}", path.display())
            ));
        }
        std::fs::create_dir_all(&path)?;
        let storage = Storage::open(&path)?;
        let position_index = PositionIndex::open(&path, "positions")?;
        let mask_index = PositionIndex::open(&path, "mask")?;
        let metadata_db = MetadataDb::open(&path)?;
        let ingested_files = Self::load_file_registry(&path)?;
        Ok(Self { path, storage, position_index, mask_index, metadata_db, ingested_files })
    }

    fn registry_path(db_path: &Path) -> PathBuf {
        db_path.join("ingested_files")
    }

    fn load_file_registry(db_path: &Path) -> Result<HashSet<u64>> {
        let registry_path = Self::registry_path(db_path);
        let mut hashes = HashSet::new();

        if !registry_path.exists() {
            return Ok(hashes);
        }

        let file = File::open(&registry_path)?;
        let reader = BufReader::new(file);

        for line in reader.lines() {
            let line = line?;
            let trimmed = line.trim();
            if !trimmed.is_empty() && !trimmed.starts_with('#') {
                if let Ok(hash) = trimmed.parse::<u64>() {
                    hashes.insert(hash);
                }
            }
        }

        Ok(hashes)
    }

    fn register_file(&mut self, file_hash: u64) -> Result<()> {
        self.ingested_files.insert(file_hash);

        let registry_path = Self::registry_path(&self.path);
        let tmp_path = Self::registry_path(&self.path).with_extension("tmp");

        let mut content = String::from("# ingested PGN files\n");
        for &hash in &self.ingested_files {
            content.push_str(&format!("{hash}\n"));
        }

        std::fs::write(&tmp_path, &content)?;
        std::fs::rename(&tmp_path, &registry_path)?;

        Ok(())
    }

    fn hash_file(path: &Path) -> Result<u64> {
        use xxhash_rust::xxh3::Xxh3;
        let file = File::open(path)?;
        let mut reader = BufReader::new(file);
        let mut hasher = Xxh3::new();
        let mut buf = [0u8; 8192];
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 { break; }
            hasher.update(&buf[..n]);
        }
        Ok(hasher.digest())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn ingest_pgn(&mut self, path: &Path) -> Result<IngestReport> {
        let file_hash = Self::hash_file(path)?;

        if self.ingested_files.contains(&file_hash) {
            return Ok(IngestReport {
                file: path.to_path_buf(),
                games_added: 0,
                games_skipped: 0,
                errors: vec![(0, "File already ingested".to_string())],
            });
        }

        let (games, parse_errors) = pgn::collect_games(path)?;
        let errors = parse_errors;

        let mut new_games = Vec::new();
        let mut games_skipped = 0;

        for game in &games {
            let game_hash = pgn::game_hash(&game.moves);
            if self.storage.has_game(game_hash) {
                games_skipped += 1;
            } else {
                new_games.push((game, game_hash));
            }
        }

        let start_id = self.storage.game_count()?;
        let mut games_added = 0;
        let mut exact_postings = Vec::new();
        let mut mask_postings = Vec::new();

        self.metadata_db.begin_transaction()?;

        for (i, (game, game_hash)) in new_games.iter().enumerate() {
            let game_id = start_id + i as u32;
            self.storage.write_game(game_id, &game.initial_fen, &game.moves, *game_hash)?;
            self.metadata_db.append(game_id, &game.tags, game.moves.len() as u16)?;
            if let Some(ref annotations) = game.annotations {
                self.metadata_db.write_annotations(game_id, annotations)?;
            }
            games_added += 1;

            exact_postings.push((game.initial_hash, game_id, 0));
            for &key in &game.initial_piece_keys {
                mask_postings.push((key, game_id, 0));
            }

            for (ply_idx, mv) in game.moves.iter().enumerate() {
                exact_postings.push((mv.hash, game_id, (ply_idx + 1) as u32));
                for &key in &mv.piece_keys {
                    mask_postings.push((key, game_id, (ply_idx + 1) as u32));
                }
            }
        }

        self.metadata_db.commit()?;

        if !exact_postings.is_empty() {
            self.position_index.append_segment(&exact_postings)?;
        }
        if !mask_postings.is_empty() {
            self.mask_index.append_segment(&mask_postings)?;
        }

        self.register_file(file_hash)?;

        Ok(IngestReport {
            file: path.to_path_buf(),
            games_added,
            games_skipped,
            errors,
        })
    }

    pub fn search_by_position(&self, fen: &str) -> Result<Vec<PositionMatch>> {
        let board = BoardState::new(Some(fen))?;
        let hash = board.hash();
        let postings = self.position_index.query(hash)?;
        self.postings_to_matches(postings)
    }

    pub fn search_by_mask(&self, constraints: &[MaskConstraint]) -> Result<Vec<PositionMatch>> {
        if constraints.is_empty() {
            return Ok(Vec::new());
        }

        let keys: Vec<u64> = constraints
            .iter()
            .map(|c| piece_square_key(c.piece, c.color, c.square))
            .collect();

        let mut lists: Vec<Vec<(u32, u32)>> = Vec::with_capacity(keys.len());
        for &key in &keys {
            lists.push(self.mask_index.query(key)?);
        }

        lists.sort_by_key(|l| l.len());

        let mut candidates: HashSet<(u32, u32)> = lists[0].iter().copied().collect();
        for list in &lists[1..] {
            let next: HashSet<(u32, u32)> = list.iter().copied().collect();
            candidates.retain(|pair| next.contains(pair));
        }

        self.postings_to_matches(candidates.into_iter())
    }

    fn postings_to_matches<I>(&self, postings: I) -> Result<Vec<PositionMatch>>
    where
        I: IntoIterator<Item = (u32, u32)>,
    {
        let mut results = Vec::new();
        for (game_id, ply) in postings {
            if let Some(stored_game) = self.storage.read_game(game_id)? {
                results.push(PositionMatch {
                    game_id: GameId(game_id),
                    ply,
                    game_hash: stored_game.game_hash,
                    initial_fen: stored_game.initial_fen,
                });
            }
        }
        Ok(results)
    }

    pub fn get_game(&self, id: GameId) -> Result<Option<GameInfo>> {
        if let Some(stored_game) = self.storage.read_game(id.0)? {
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

    pub fn get_game_annotations(&self, id: GameId) -> Result<Option<AnnotatedGame>> {
        self.metadata_db.get_annotations(id.0)
    }

    pub fn search_by_metadata(&mut self, query: &MetadataQuery) -> Result<Vec<GameId>> {
        self.metadata_db.search(query, None)
    }

    pub fn search_by_position_and_metadata(
        &mut self,
        fen: &str,
        query: &MetadataQuery,
    ) -> Result<Vec<PositionMatch>> {
        let position_matches = self.search_by_position(fen)?;
        if position_matches.is_empty() {
            return Ok(Vec::new());
        }

        let candidate_ids: Vec<GameId> =
            position_matches.iter().map(|pm| pm.game_id).collect();
        let metadata_ids = self.metadata_db.search(query, Some(&candidate_ids))?;
        if metadata_ids.is_empty() {
            return Ok(Vec::new());
        }

        let metadata_set: HashSet<GameId> = metadata_ids.into_iter().collect();
        Ok(position_matches
            .into_iter()
            .filter(|pm| metadata_set.contains(&pm.game_id))
            .collect())
    }

    pub fn game_count(&self) -> Result<u32> {
        self.storage.game_count()
    }

    pub fn list_games(&self) -> Result<Vec<ListedGame>> {
        self.metadata_db.list_all()
    }

    pub fn filter_games(
        &mut self,
        metadata: &MetadataQuery,
        board: Option<&BoardFilter>,
    ) -> Result<Vec<ListedGame>> {
        match board {
            None => self.filter_metadata_only(metadata),
            Some(BoardFilter::Exact(fen)) => self.filter_by_position(fen, metadata),
            Some(BoardFilter::Mask(constraints)) => self.filter_by_mask(constraints, metadata),
        }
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

    fn filter_metadata_only(&mut self, metadata: &MetadataQuery) -> Result<Vec<ListedGame>> {
        if Self::has_metadata_filter(metadata) {
            self.metadata_db.search_listed(metadata)
        } else {
            self.metadata_db.list_all()
        }
    }

    fn filter_by_position(
        &mut self,
        fen: &str,
        metadata: &MetadataQuery,
    ) -> Result<Vec<ListedGame>> {
        let matches = self.search_by_position(fen)?;
        self.matches_to_listed(matches, metadata)
    }

    fn filter_by_mask(
        &mut self,
        constraints: &[MaskConstraint],
        metadata: &MetadataQuery,
    ) -> Result<Vec<ListedGame>> {
        let matches = self.search_by_mask(constraints)?;
        self.matches_to_listed(matches, metadata)
    }

    fn matches_to_listed(
        &mut self,
        matches: Vec<PositionMatch>,
        metadata: &MetadataQuery,
    ) -> Result<Vec<ListedGame>> {
        let mut seen = HashSet::new();
        let matched_ids: Vec<GameId> = matches
            .into_iter()
            .map(|pm| pm.game_id)
            .filter(|id| seen.insert(*id))
            .collect();

        if matched_ids.is_empty() {
            return Ok(Vec::new());
        }

        if Self::has_metadata_filter(metadata) {
            let ids = self.metadata_db.search(metadata, Some(&matched_ids))?;
            self.metadata_db.list_by_ids(&ids)
        } else {
            self.metadata_db.list_by_ids(&matched_ids)
        }
    }

    pub fn close(self) -> Result<()> {
        Ok(())
    }
}
