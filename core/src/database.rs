use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use crate::{
    annotation::AnnotatedGame, board::BoardState, metadata_db::MetadataDb, pgn,
    position_index::{pack_mask_posting, IndexKind, PositionIndex}, storage::Storage, types::*, Result,
};

pub struct IndexInfo {
    pub name: String,
    pub size_bytes: u64,
}

pub struct ImportedFileInfo {
    pub path: PathBuf,
    pub exists: bool,
    pub size_bytes: Option<u64>,
}

pub struct DatabaseProperties {
    pub game_count: u64,
    pub indexes: Vec<IndexInfo>,
    pub imported_files: Vec<ImportedFileInfo>,
}

pub struct Database {
    path: PathBuf,
    storage: Storage,
    position_index: PositionIndex,
    mask_index: PositionIndex,
    metadata_db: MetadataDb,
    ingested_files: HashMap<u64, Option<PathBuf>>,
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
        let position_index = PositionIndex::open(&path, "positions", IndexKind::Exact)?;
        let mask_index = PositionIndex::open(&path, "mask", IndexKind::Mask)?;
        let metadata_db = MetadataDb::open(&path)?;
        let ingested_files = Self::load_file_registry(&path)?;
        Ok(Self { path, storage, position_index, mask_index, metadata_db, ingested_files })
    }

    fn registry_path(db_path: &Path) -> PathBuf {
        db_path.join("ingested_files")
    }

    fn load_file_registry(db_path: &Path) -> Result<HashMap<u64, Option<PathBuf>>> {
        let registry_path = Self::registry_path(db_path);
        let mut files = HashMap::new();

        if !registry_path.exists() {
            return Ok(files);
        }

        let file = File::open(&registry_path)?;
        let reader = BufReader::new(file);

        for line in reader.lines() {
            let line = line?;
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let mut parts = trimmed.split('\t');
            let hash = parts.next().and_then(|h| h.trim().parse::<u64>().ok());
            let path = parts.next().map(|p| PathBuf::from(p.trim()));
            if let Some(hash) = hash {
                files.insert(hash, path);
            }
        }

        Ok(files)
    }

    fn register_file(&mut self, file_hash: u64, path: &Path) -> Result<()> {
        self.ingested_files.insert(file_hash, Some(path.to_path_buf()));

        let registry_path = Self::registry_path(&self.path);
        let tmp_path = Self::registry_path(&self.path).with_extension("tmp");

        let mut content = String::from("# ingested PGN files\n");
        let mut entries: Vec<(u64, Option<PathBuf>)> =
            self.ingested_files.iter().map(|(h, p)| (*h, p.clone())).collect();
        entries.sort_by_key(|(h, _)| *h);
        for (hash, path) in entries {
            if let Some(path) = path {
                content.push_str(&format!("{hash}\t{}\n", path.display()));
            } else {
                content.push_str(&format!("{hash}\n"));
            }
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

        if self.ingested_files.contains_key(&file_hash) {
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
        let mut mask_postings: Vec<u64> = Vec::new();

        let tx = self.metadata_db.begin_transaction()?;

        let mut appender = self.storage.begin_append()?;

        for (i, (game, game_hash)) in new_games.iter().enumerate() {
            let game_id = start_id + i as u32;
            appender.write_game(game_id, &game.initial_fen, &game.moves, *game_hash)?;
            self.metadata_db.append(game_id, &game.tags, game.moves.len() as u16)?;
            if let Some(ref annotations) = game.annotations {
                self.metadata_db.write_annotations(game_id, annotations)?;
            }
            games_added += 1;

            exact_postings.push((game.initial_hash, game_id, 0));
            for &key in &game.initial_piece_keys {
                mask_postings.push(pack_mask_posting(key as u16, game_id, 0));
            }

            for (ply_idx, mv) in game.moves.iter().enumerate() {
                exact_postings.push((mv.hash, game_id, (ply_idx + 1) as u32));
                for &key in &mv.piece_keys {
                    mask_postings.push(pack_mask_posting(
                        key as u16,
                        game_id,
                        (ply_idx + 1) as u16,
                    ));
                }
            }
        }

        appender.finish();
        drop(appender);

        tx.commit()?;

        if !exact_postings.is_empty() {
            self.position_index.append_exact_segment(&mut exact_postings)?;
        }
        if !mask_postings.is_empty() {
            self.mask_index.append_mask_segment(&mut mask_postings)?;
        }

        self.register_file(file_hash, path)?;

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

    pub fn imported_files(&self) -> &HashMap<u64, Option<PathBuf>> {
        &self.ingested_files
    }

    pub fn inspect(path: &Path) -> Result<DatabaseProperties> {
        let game_count = Self::game_count_on_disk(path)?;
        let indexes = Self::index_sizes_on_disk(path)?;
        let imported_files = Self::imported_files_on_disk(path)?;
        Ok(DatabaseProperties { game_count, indexes, imported_files })
    }

    fn game_count_on_disk(db_path: &Path) -> Result<u64> {
        let idx_path = db_path.join("games.idx");
        if !idx_path.exists() {
            return Ok(0);
        }
        let len = std::fs::metadata(&idx_path)?.len();
        Ok(len / crate::storage::IDX_ENTRY_SIZE)
    }

    fn index_sizes_on_disk(db_path: &Path) -> Result<Vec<IndexInfo>> {
        let mut indexes = Vec::new();
        for name in ["games.dat", "games.idx", "metadata.db"] {
            let path = db_path.join(name);
            if path.is_file() {
                indexes.push(IndexInfo {
                    name: name.to_string(),
                    size_bytes: std::fs::metadata(&path)?.len(),
                });
            }
        }
        for dir in ["positions", "mask"] {
            let path = db_path.join(dir);
            if path.is_dir() {
                indexes.push(IndexInfo {
                    name: dir.to_string(),
                    size_bytes: Self::dir_size(&path)?,
                });
            }
        }
        Ok(indexes)
    }

    fn dir_size(dir: &Path) -> Result<u64> {
        let mut total = 0;
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let file_type = entry.file_type()?;
            if file_type.is_dir() {
                total += Self::dir_size(&path)?;
            } else if file_type.is_file() {
                total += std::fs::metadata(&path)?.len();
            }
        }
        Ok(total)
    }

    fn imported_files_on_disk(db_path: &Path) -> Result<Vec<ImportedFileInfo>> {
        let mut files: Vec<ImportedFileInfo> = Self::load_file_registry(db_path)?
            .into_iter()
            .map(|(_, path)| {
                let exists = path.as_ref().map_or(false, |p| p.is_file());
                let size_bytes = path.as_ref().and_then(|p| std::fs::metadata(p).ok().map(|m| m.len()));
                ImportedFileInfo { path: path.unwrap_or_default(), exists, size_bytes }
            })
            .collect();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(files)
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static TEST_COUNTER: AtomicU32 = AtomicU32::new(0);

    fn temp_db() -> PathBuf {
        let dir = std::env::temp_dir().join("chess_browser_db_test");
        std::fs::create_dir_all(&dir).unwrap();
        let n = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = dir.join(format!("db_{n}"));
        let _ = std::fs::remove_dir_all(&path);
        path
    }

    fn write_pgn(path: &Path) {
        let content = r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 e5 1-0
"#;
        std::fs::write(path, content).unwrap();
    }

    #[test]
    fn test_ingest_chess960_game() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("chess960.pgn");
        let content = r#"[Event "960"]
[White "A"]
[Black "B"]
[Result "1-0"]
[FEN "rk1r3b/pppppppp/8/8/8/8/PPPPPPPP/RK1R3B w KQkq - 0 1"]

1. O-O 1-0
"#;
        std::fs::write(&pgn_path, content).unwrap();
        let report = db.ingest_pgn(&pgn_path).unwrap();
        assert_eq!(report.games_added, 1);
        assert!(report.errors.is_empty());

        let view = crate::load_game_view(&db, GameId(0)).unwrap();
        assert_eq!(view.initial_fen, "rk1r3b/pppppppp/8/8/8/8/PPPPPPPP/RK1R3B w KQkq - 0 1");
        assert_eq!(view.tree.children.len(), 1);
        let node = &view.tree.children[0];
        assert_eq!(node.san, "O-O");
        assert_eq!(node.uci, "b1d1");

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_search_by_position_roundtrip() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("games.pgn");
        let content = r#"[Event "A"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 e5 2. Nf3 Nc6 1-0

[Event "B"]
[White "C"]
[Black "D"]
[Result "1-0"]

1. e4 c5 1-0
"#;
        std::fs::write(&pgn_path, content).unwrap();
        let report = db.ingest_pgn(&pgn_path).unwrap();
        assert_eq!(report.games_added, 2);
        assert!(report.errors.is_empty());

        let initial = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        assert_eq!(db.search_by_position(initial).unwrap().len(), 2);

        let after_e4 = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
        assert_eq!(db.search_by_position(after_e4).unwrap().len(), 2);

        let mask_matches = db
            .search_by_mask(&[MaskConstraint {
                piece: PieceType::Pawn,
                color: Color::White,
                square: parse_square("e4").unwrap(),
            }])
            .unwrap();
        let mut by_game: HashMap<u32, Vec<u32>> = HashMap::new();
        for m in &mask_matches {
            by_game.entry(m.game_id.0).or_default().push(m.ply);
        }
        by_game.values_mut().for_each(|v| v.sort_unstable());
        assert_eq!(by_game[&0], vec![1, 2, 3, 4]);
        assert_eq!(by_game[&1], vec![1, 2]);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_failed_ingest_does_not_poison_db() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let good_path = db_path.join("good.pgn");
        write_pgn(&good_path);
        assert_eq!(db.ingest_pgn(&good_path).unwrap().games_added, 1);

        let missing_path = db_path.join("missing.pgn");
        assert!(db.ingest_pgn(&missing_path).is_err());

        let good2_path = db_path.join("good2.pgn");
        let content2 = r#"[Event "Test 2"]
[White "C"]
[Black "D"]
[Result "1/2-1/2"]

1. e4 c5 1/2-1/2
"#;
        std::fs::write(&good2_path, content2).unwrap();
        assert_eq!(db.ingest_pgn(&good2_path).unwrap().games_added, 1);
        assert_eq!(db.storage.game_count().unwrap(), 2);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_inspect_reports_games_and_imported_files() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("games.pgn");
        write_pgn(&pgn_path);
        let report = db.ingest_pgn(&pgn_path).unwrap();
        assert_eq!(report.games_added, 1);

        let props = Database::inspect(&db_path).unwrap();
        assert_eq!(props.game_count, 1);

        assert_eq!(props.imported_files.len(), 1);
        let imported = &props.imported_files[0];
        assert!(imported.exists);
        assert_eq!(imported.path, pgn_path);
        assert!(imported.size_bytes.is_some());

        let names: Vec<&str> = props.indexes.iter().map(|i| i.name.as_str()).collect();
        assert!(names.contains(&"games.dat"));
        assert!(names.contains(&"games.idx"));
        assert!(names.contains(&"metadata.db"));
        assert!(names.contains(&"positions"));
        assert!(names.contains(&"mask"));

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_registry_backward_compat() {
        let db_path = temp_db();
        Database::open(db_path.clone()).unwrap();

        let registry = db_path.join("ingested_files");
        std::fs::write(&registry, "# ingested PGN files\n12345\n67890\t/some/path.pgn\n").unwrap();

        let loaded = Database::load_file_registry(&db_path).unwrap();
        assert_eq!(loaded.get(&12345), Some(&None));
        assert_eq!(loaded.get(&67890), Some(&Some(PathBuf::from("/some/path.pgn"))));
        assert_eq!(loaded.len(), 2);

        let _ = std::fs::remove_dir_all(&db_path);
    }
}
