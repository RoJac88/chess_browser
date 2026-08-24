use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::{Result, format, pgn::GameMove, types::CbdbGameId};

pub(crate) const IDX_ENTRY_SIZE: u64 = 16;

pub struct Storage {
    data_path: PathBuf,
    idx_path: PathBuf,
    known_hashes: Option<HashSet<u64>>,
}

#[derive(Debug)]
pub struct StoredGame {
    pub id: CbdbGameId,
    pub game_hash: u64,
    pub initial_fen: String,
    pub moves: Vec<String>,
}

#[derive(Debug)]
pub struct StoredGameHeader {
    pub game_hash: u64,
    pub initial_fen: String,
}

impl Storage {
    pub fn open(db_path: &Path) -> Result<Self> {
        let data_path = db_path.join("games.dat");
        let idx_path = db_path.join("games.idx");

        if data_path.exists() {
            let mut f = File::open(&data_path)?;
            Self::check_header(&mut f)?;
        } else {
            let mut f = File::create(&data_path)?;
            Self::write_header(&mut f)?;
        }

        if !idx_path.exists() {
            File::create(&idx_path)?;
        }

        Ok(Self {
            data_path,
            idx_path,
            known_hashes: None,
        })
    }

    pub fn open_existing(db_path: &Path) -> Result<Self> {
        let data_path = db_path.join("games.dat");
        let idx_path = db_path.join("games.idx");
        let mut data = File::open(&data_path)?;
        Self::check_header(&mut data)?;
        let _ = File::open(&idx_path)?;
        Ok(Self {
            data_path,
            idx_path,
            known_hashes: None,
        })
    }

    fn check_header(f: &mut File) -> Result<()> {
        let mut buf = [0u8; format::HEADER_SIZE];
        f.read_exact(&mut buf)?;

        let magic = &buf[0..4];
        let version = u16::from_le_bytes(buf[4..6].try_into().unwrap());

        if magic != &format::MAGIC {
            return Err(crate::ChessBrowserError::InvalidFormat(
                "games.dat is not a valid chess browser database".into(),
            ));
        }
        if version != format::CURRENT_VERSION {
            return Err(crate::ChessBrowserError::IncompatibleVersion {
                found: version,
                supported: format::CURRENT_VERSION,
            });
        }

        Ok(())
    }

    fn write_header(f: &mut File) -> Result<()> {
        use std::io::Write;
        f.write_all(&format::MAGIC)?;
        f.write_all(&format::CURRENT_VERSION.to_le_bytes())?;
        f.write_all(&format::RESERVED.to_le_bytes())?;
        f.flush()?;
        Ok(())
    }

    fn load_hashes(idx_path: &Path) -> Result<HashSet<u64>> {
        let mut hashes = HashSet::new();
        if !idx_path.exists() {
            return Ok(hashes);
        }
        let idx_file = File::open(idx_path)?;
        let count = idx_file.metadata()?.len() / IDX_ENTRY_SIZE;
        hashes.reserve(count as usize);
        let mut idx_file = BufReader::new(idx_file);
        for _ in 0..count {
            let mut entry = [0u8; IDX_ENTRY_SIZE as usize];
            idx_file.read_exact(&mut entry)?;
            let hash = u64::from_le_bytes(entry[8..16].try_into().unwrap());
            hashes.insert(hash);
        }
        Ok(hashes)
    }

    /// Loads the identity hash and game ID for every stored record without
    /// decoding the variable-size game data. This is used by import deduplication.
    pub fn read_hash_ids(&self) -> Result<HashMap<u64, Vec<CbdbGameId>>> {
        let idx_file = File::open(&self.idx_path)?;
        let count = idx_file.metadata()?.len() / IDX_ENTRY_SIZE;
        let mut idx_file = BufReader::new(idx_file);
        let mut hashes = HashMap::new();
        hashes.reserve(count as usize);

        for id in 0..count {
            let mut entry = [0u8; IDX_ENTRY_SIZE as usize];
            idx_file.read_exact(&mut entry)?;
            let hash = u64::from_le_bytes(entry[8..16].try_into().unwrap());
            hashes
                .entry(hash)
                .or_insert_with(Vec::new)
                .push(CbdbGameId(id as u32));
        }

        Ok(hashes)
    }

    pub fn game_count(&self) -> Result<u32> {
        let idx_file = File::open(&self.idx_path)?;
        let len = idx_file.metadata()?.len();
        Ok((len / IDX_ENTRY_SIZE) as u32)
    }

    pub fn has_game(&mut self, game_hash: u64) -> Result<bool> {
        if self.known_hashes.is_none() {
            self.known_hashes = Some(Self::load_hashes(&self.idx_path)?);
        }
        Ok(self
            .known_hashes
            .as_ref()
            .is_some_and(|hashes| hashes.contains(&game_hash)))
    }

    pub fn begin_append(&mut self) -> Result<StorageAppender<'_>> {
        let data_file = BufWriter::new(
            OpenOptions::new()
                .write(true)
                .append(true)
                .open(&self.data_path)?,
        );
        let idx_file = BufWriter::new(
            OpenOptions::new()
                .write(true)
                .append(true)
                .open(&self.idx_path)?,
        );
        let start_data_len = data_file.get_ref().metadata()?.len();
        let start_idx_len = idx_file.get_ref().metadata()?.len();
        Ok(StorageAppender {
            storage: self,
            data_file,
            idx_file,
            buffer: Vec::new(),
            start_data_len,
            start_idx_len,
            current_data_offset: start_data_len,
            current_idx_offset: start_idx_len,
            added_hashes: Vec::new(),
            committed: false,
        })
    }

    /// Replaces a game's record in `games.dat` and `games.idx`, keeping every
    /// other game's id and byte layout intact.
    ///
    /// Game records are variable-length (each move is length-prefixed), so the
    /// edited record cannot generally be rewritten in place: the whole data
    /// file and index file are rewritten through temp files and renamed over
    /// the originals. The old game hash is removed from the dedup set and the
    /// new one inserted.
    pub fn rewrite_game(
        &mut self,
        id: CbdbGameId,
        initial_fen: &str,
        moves: &[String],
        game_hash: u64,
    ) -> Result<()> {
        let games = self.read_all_games()?;
        if !games.iter().any(|g| g.id == id) {
            return Err(crate::ChessBrowserError::Other(format!(
                "Game {} not found",
                id.0
            )));
        }

        let data_tmp = self.data_path.with_extension("dat.tmp");
        let idx_tmp = self.idx_path.with_extension("idx.tmp");

        let mut old_hash = None;
        {
            let mut data_file = File::create(&data_tmp)?;
            Self::write_header(&mut data_file)?;
            let mut idx_file = File::create(&idx_tmp)?;

            let mut record = Vec::new();
            let mut offset: u64 = format::HEADER_SIZE as u64;
            for g in &games {
                let (fen, moves_ref, hash) = if g.id == id {
                    (initial_fen, moves, game_hash)
                } else {
                    (g.initial_fen.as_str(), g.moves.as_slice(), g.game_hash)
                };
                if g.id == id {
                    old_hash = Some(g.game_hash);
                }

                Self::serialize_record(&mut record, g.id, fen, moves_ref);
                data_file.write_all(&record)?;

                let mut entry = [0u8; IDX_ENTRY_SIZE as usize];
                entry[0..8].copy_from_slice(&offset.to_le_bytes());
                entry[8..16].copy_from_slice(&hash.to_le_bytes());
                idx_file.write_all(&entry)?;

                offset += record.len() as u64;
            }
        }

        std::fs::rename(&data_tmp, &self.data_path)?;
        std::fs::rename(&idx_tmp, &self.idx_path)?;

        self.ensure_hashes()?;
        let hashes = self.known_hashes.as_mut().unwrap();
        if let Some(old) = old_hash {
            hashes.remove(&old);
        }
        hashes.insert(game_hash);

        Ok(())
    }

    /// Patches a single `games.idx` entry's hash in place. Used when metadata
    /// that is part of the game identity (White, Black or Year) changes while
    /// the mainline stays the same: the record itself is untouched, only the
    /// fixed-size hash slot and the dedup set are updated.
    pub fn update_game_hash(&mut self, id: CbdbGameId, old_hash: u64, new_hash: u64) -> Result<()> {
        let count = self.game_count()?;
        if id.0 >= count {
            return Err(crate::ChessBrowserError::Other(format!(
                "Game {} not found",
                id.0
            )));
        }

        let offset = id.0 as u64 * IDX_ENTRY_SIZE + 8;
        let mut idx_file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&self.idx_path)?;
        idx_file.seek(SeekFrom::Start(offset))?;
        idx_file.write_all(&new_hash.to_le_bytes())?;
        idx_file.flush()?;

        self.ensure_hashes()?;
        let hashes = self.known_hashes.as_mut().unwrap();
        hashes.remove(&old_hash);
        hashes.insert(new_hash);
        Ok(())
    }

    /// Physically removes games from the database and renumbers the survivors
    /// so ids stay contiguous (`0..N`).
    ///
    /// Because game records are variable-length, the whole `games.dat` /
    /// `games.idx` pair is rewritten through temp files and renamed over the
    /// originals (mirroring [`Storage::rewrite_game`]). Surviving games keep
    /// their records but get new ids; the dedup hash set is reloaded from the
    /// rewritten index, so the purged games' hashes are freed for re-import.
    ///
    /// Returns the old id -> new id map for every surviving game.
    pub fn purge_games(
        &mut self,
        deleted: &HashSet<CbdbGameId>,
    ) -> Result<HashMap<CbdbGameId, CbdbGameId>> {
        let games = self.read_all_games()?;

        let data_tmp = self.data_path.with_extension("dat.tmp");
        let idx_tmp = self.idx_path.with_extension("idx.tmp");

        let mut remap = HashMap::new();
        {
            let mut data_file = File::create(&data_tmp)?;
            Self::write_header(&mut data_file)?;
            let mut idx_file = File::create(&idx_tmp)?;

            let mut record = Vec::new();
            let mut offset: u64 = format::HEADER_SIZE as u64;
            for g in &games {
                if deleted.contains(&g.id) {
                    continue;
                }
                let new_id = CbdbGameId(remap.len() as u32);
                remap.insert(g.id, new_id);

                Self::serialize_record(&mut record, new_id, &g.initial_fen, &g.moves);
                data_file.write_all(&record)?;

                let mut entry = [0u8; IDX_ENTRY_SIZE as usize];
                entry[0..8].copy_from_slice(&offset.to_le_bytes());
                entry[8..16].copy_from_slice(&g.game_hash.to_le_bytes());
                idx_file.write_all(&entry)?;

                offset += record.len() as u64;
            }
        }

        std::fs::rename(&data_tmp, &self.data_path)?;
        std::fs::rename(&idx_tmp, &self.idx_path)?;

        self.known_hashes = Some(Self::load_hashes(&self.idx_path)?);

        Ok(remap)
    }

    /// Appends the wire bytes of one game record to `buf`. Mirrors the layout
    /// produced by [`StorageAppender::write_game`].
    fn serialize_record(buf: &mut Vec<u8>, id: CbdbGameId, initial_fen: &str, moves: &[String]) {
        buf.clear();
        buf.extend_from_slice(&id.0.to_le_bytes());
        buf.extend_from_slice(&(initial_fen.len() as u16).to_le_bytes());
        buf.extend_from_slice(initial_fen.as_bytes());
        buf.extend_from_slice(&(moves.len() as u16).to_le_bytes());
        for m in moves {
            let bytes = m.as_bytes();
            buf.push(bytes.len() as u8);
            buf.extend_from_slice(bytes);
        }
    }

    fn ensure_hashes(&mut self) -> Result<()> {
        if self.known_hashes.is_none() {
            self.known_hashes = Some(Self::load_hashes(&self.idx_path)?);
        }
        Ok(())
    }

    pub fn read_game(&self, id: CbdbGameId) -> Result<Option<StoredGame>> {
        let count = self.game_count()?;
        if id.0 >= count {
            return Ok(None);
        }

        let offset = id.0 as u64 * IDX_ENTRY_SIZE;
        let mut idx_file = File::open(&self.idx_path)?;
        idx_file.seek(SeekFrom::Start(offset))?;

        let mut entry = [0u8; IDX_ENTRY_SIZE as usize];
        idx_file.read_exact(&mut entry)?;

        let data_offset = u64::from_le_bytes(entry[0..8].try_into().unwrap());
        let game_hash = u64::from_le_bytes(entry[8..16].try_into().unwrap());

        Self::read_game_at(&self.data_path, data_offset, game_hash)
    }

    /// Reads headers for several games while reusing the opened storage files.
    pub fn read_game_headers(
        &self,
        ids: impl IntoIterator<Item = CbdbGameId>,
    ) -> Result<HashMap<CbdbGameId, StoredGameHeader>> {
        let count = self.game_count()?;
        let mut idx_file = File::open(&self.idx_path)?;
        let mut data_file = File::open(&self.data_path)?;
        let mut headers = HashMap::new();

        for id in ids {
            if id.0 >= count || headers.contains_key(&id) {
                continue;
            }

            let offset = id.0 as u64 * IDX_ENTRY_SIZE;
            idx_file.seek(SeekFrom::Start(offset))?;
            let mut entry = [0u8; IDX_ENTRY_SIZE as usize];
            idx_file.read_exact(&mut entry)?;
            let data_offset = u64::from_le_bytes(entry[0..8].try_into().unwrap());
            let game_hash = u64::from_le_bytes(entry[8..16].try_into().unwrap());

            if let Some(header) =
                Self::read_game_header_from(&mut data_file, data_offset, game_hash)?
            {
                headers.insert(id, header);
            }
        }

        Ok(headers)
    }

    /// Opens a sequential scan over every stored game, reading one game at a
    /// time so memory stays bounded regardless of database size.
    pub fn iter_all_games(&self) -> Result<StoredGamesIter> {
        Self::open_stored_games_iter(&self.data_path, &self.idx_path)
    }

    /// Opens a sequential iterator over `[start, end)`. Both files are
    /// positioned once at the range boundary, keeping parallel consumers
    /// buffered instead of seeking for every game.
    pub fn iter_game_range(
        &self,
        start: CbdbGameId,
        end: CbdbGameId,
    ) -> Result<StoredGameRangeIter> {
        let count = self.game_count()?;
        let start = start.0.min(count);
        let end = end.0.min(count).max(start);

        let mut idx_file = File::open(&self.idx_path)?;
        let idx_offset = start as u64 * IDX_ENTRY_SIZE;
        idx_file.seek(SeekFrom::Start(idx_offset))?;

        let data_offset = if start < end {
            let mut entry = [0u8; IDX_ENTRY_SIZE as usize];
            idx_file.read_exact(&mut entry)?;
            u64::from_le_bytes(entry[0..8].try_into().unwrap())
        } else {
            format::HEADER_SIZE as u64
        };
        idx_file.seek(SeekFrom::Start(idx_offset))?;

        let mut data_file = File::open(&self.data_path)?;
        data_file.seek(SeekFrom::Start(data_offset))?;
        Ok(StoredGameRangeIter {
            inner: StoredGamesIter {
                data: BufReader::new(data_file),
                idx: BufReader::new(idx_file),
            },
            remaining: end - start,
        })
    }

    pub fn read_all_games(&self) -> Result<Vec<StoredGame>> {
        let mut games = Vec::new();
        for game in Self::open_stored_games_iter(&self.data_path, &self.idx_path)? {
            games.push(game?);
        }
        Ok(games)
    }

    fn open_stored_games_iter(data_path: &Path, idx_path: &Path) -> Result<StoredGamesIter> {
        let mut data_file = File::open(data_path)?;
        let idx_file = File::open(idx_path)?;

        data_file.seek(SeekFrom::Start(format::HEADER_SIZE as u64))?;

        Ok(StoredGamesIter {
            data: BufReader::new(data_file),
            idx: BufReader::new(idx_file),
        })
    }

    fn read_game_at(
        data_path: &PathBuf,
        offset: u64,
        game_hash: u64,
    ) -> Result<Option<StoredGame>> {
        let mut data_file = File::open(data_path)?;
        data_file.seek(SeekFrom::Start(offset))?;
        Ok(Some(Self::parse_stored_game(&mut data_file, game_hash)?))
    }

    /// Parses one game record positioned at the current stream offset.
    fn parse_stored_game<R: Read>(data: &mut R, game_hash: u64) -> Result<StoredGame> {
        let mut id_bytes = [0u8; 4];
        data.read_exact(&mut id_bytes)?;
        let stored_id = CbdbGameId(u32::from_le_bytes(id_bytes));

        let mut fen_len_bytes = [0u8; 2];
        data.read_exact(&mut fen_len_bytes)?;
        let fen_len = u16::from_le_bytes(fen_len_bytes) as usize;

        let mut fen_buf = vec![0u8; fen_len];
        data.read_exact(&mut fen_buf)?;
        let initial_fen = String::from_utf8(fen_buf)?;

        let mut move_count_bytes = [0u8; 2];
        data.read_exact(&mut move_count_bytes)?;
        let move_count = u16::from_le_bytes(move_count_bytes);

        let mut moves = Vec::with_capacity(move_count as usize);
        for _ in 0..move_count {
            let mut len_byte = [0u8; 1];
            data.read_exact(&mut len_byte)?;
            let len = len_byte[0] as usize;

            let mut buf = vec![0u8; len];
            data.read_exact(&mut buf)?;
            moves.push(String::from_utf8(buf)?);
        }

        Ok(StoredGame {
            id: stored_id,
            game_hash,
            initial_fen,
            moves,
        })
    }

    fn read_game_header_from(
        data_file: &mut File,
        offset: u64,
        game_hash: u64,
    ) -> Result<Option<StoredGameHeader>> {
        data_file.seek(SeekFrom::Start(offset))?;

        let mut id_bytes = [0u8; 4];
        data_file.read_exact(&mut id_bytes)?;

        let mut fen_len_bytes = [0u8; 2];
        data_file.read_exact(&mut fen_len_bytes)?;
        let fen_len = u16::from_le_bytes(fen_len_bytes) as usize;
        let mut fen_buf = vec![0u8; fen_len];
        data_file.read_exact(&mut fen_buf)?;

        Ok(Some(StoredGameHeader {
            game_hash,
            initial_fen: String::from_utf8(fen_buf)?,
        }))
    }
}

/// Sequential reader over every game in a database, yielding one
/// [`StoredGame`] at a time. Memory is proportional to a single game, never to
/// the total number of games.
pub struct StoredGamesIter {
    data: BufReader<File>,
    idx: BufReader<File>,
}

/// Bounded sequential view over a contiguous game-id range.
pub struct StoredGameRangeIter {
    inner: StoredGamesIter,
    remaining: u32,
}

impl Iterator for StoredGameRangeIter {
    type Item = Result<StoredGame>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }
        self.remaining -= 1;
        self.inner.next()
    }
}

impl Iterator for StoredGamesIter {
    type Item = Result<StoredGame>;

    fn next(&mut self) -> Option<Self::Item> {
        let mut id_bytes = [0u8; 4];
        match self.data.read_exact(&mut id_bytes) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return None,
            Err(e) => return Some(Err(e.into())),
        }

        let mut fen_len_bytes = [0u8; 2];
        if let Err(e) = self.data.read_exact(&mut fen_len_bytes) {
            return Some(Err(e.into()));
        }
        let fen_len = u16::from_le_bytes(fen_len_bytes) as usize;

        let mut fen_buf = vec![0u8; fen_len];
        if let Err(e) = self.data.read_exact(&mut fen_buf) {
            return Some(Err(e.into()));
        }
        let initial_fen = match String::from_utf8(fen_buf) {
            Ok(fen) => fen,
            Err(e) => return Some(Err(e.into())),
        };

        let mut move_count_bytes = [0u8; 2];
        if let Err(e) = self.data.read_exact(&mut move_count_bytes) {
            return Some(Err(e.into()));
        }
        let move_count = u16::from_le_bytes(move_count_bytes);

        let mut moves = Vec::with_capacity(move_count as usize);
        for _ in 0..move_count {
            let mut len_byte = [0u8; 1];
            if let Err(e) = self.data.read_exact(&mut len_byte) {
                return Some(Err(e.into()));
            }
            let len = len_byte[0] as usize;

            let mut buf = vec![0u8; len];
            if let Err(e) = self.data.read_exact(&mut buf) {
                return Some(Err(e.into()));
            }
            match String::from_utf8(buf) {
                Ok(m) => moves.push(m),
                Err(e) => return Some(Err(e.into())),
            }
        }

        let mut entry = [0u8; IDX_ENTRY_SIZE as usize];
        if let Err(e) = self.idx.read_exact(&mut entry) {
            return Some(Err(e.into()));
        }
        let game_hash = u64::from_le_bytes(entry[8..16].try_into().unwrap());

        Some(Ok(StoredGame {
            id: CbdbGameId(u32::from_le_bytes(id_bytes)),
            game_hash,
            initial_fen,
            moves,
        }))
    }
}

/// Appends games during an ingest with file handles kept open and each
/// game record written as a single buffered write.
///
/// If the appender is dropped without calling [`StorageAppender::finish`],
/// the partially written data and index entries are truncated back to the
/// lengths captured at [`Storage::begin_append`], and the hashes of any
/// games written by this appender are removed from the dedup set.
pub struct StorageAppender<'a> {
    storage: &'a mut Storage,
    data_file: BufWriter<File>,
    idx_file: BufWriter<File>,
    buffer: Vec<u8>,
    start_data_len: u64,
    start_idx_len: u64,
    current_data_offset: u64,
    current_idx_offset: u64,
    added_hashes: Vec<u64>,
    committed: bool,
}

impl StorageAppender<'_> {
    /// Marks the append as successful so the drop guard keeps the data.
    pub fn finish(&mut self) {
        let _ = self.data_file.flush();
        let _ = self.idx_file.flush();
        self.committed = true;
    }

    pub fn write_game(
        &mut self,
        id: CbdbGameId,
        initial_fen: &str,
        moves: &[GameMove],
        game_hash: u64,
    ) -> Result<()> {
        let buffer = &mut self.buffer;
        buffer.clear();
        buffer.extend_from_slice(&id.0.to_le_bytes());
        buffer.extend_from_slice(&(initial_fen.len() as u16).to_le_bytes());
        buffer.extend_from_slice(initial_fen.as_bytes());
        buffer.extend_from_slice(&(moves.len() as u16).to_le_bytes());
        for m in moves {
            let bytes = m.uci.as_bytes();
            buffer.push(bytes.len() as u8);
            buffer.extend_from_slice(bytes);
        }

        let offset = self.current_data_offset;
        self.data_file.write_all(buffer)?;
        self.current_data_offset += buffer.len() as u64;

        let mut entry = [0u8; IDX_ENTRY_SIZE as usize];
        entry[0..8].copy_from_slice(&offset.to_le_bytes());
        entry[8..16].copy_from_slice(&game_hash.to_le_bytes());
        self.idx_file.write_all(&entry)?;
        self.current_idx_offset += IDX_ENTRY_SIZE;

        self.storage.ensure_hashes()?;
        self.storage
            .known_hashes
            .as_mut()
            .unwrap()
            .insert(game_hash);
        self.added_hashes.push(game_hash);

        Ok(())
    }
}

impl Drop for StorageAppender<'_> {
    fn drop(&mut self) {
        if !self.committed {
            let _ = self.data_file.flush();
            let _ = self.idx_file.flush();
            let _ = self.data_file.get_ref().set_len(self.start_data_len);
            let _ = self.idx_file.get_ref().set_len(self.start_idx_len);
            for hash in &self.added_hashes {
                if let Some(hashes) = self.storage.known_hashes.as_mut() {
                    hashes.remove(hash);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static TEST_COUNTER: AtomicU32 = AtomicU32::new(0);

    fn temp_path() -> PathBuf {
        let dir = std::env::temp_dir().join("chess_browser_storage_test");
        std::fs::create_dir_all(&dir).unwrap();
        let n = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = dir.join(format!("s_{n}"));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn test_abandoned_append_rolls_back_files() {
        let path = temp_path();
        let mut storage = Storage::open(&path).unwrap();

        {
            let mut appender = storage.begin_append().unwrap();
            appender
                .write_game(
                    CbdbGameId(0),
                    "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
                    &[],
                    0x1234,
                )
                .unwrap();
            appender
                .write_game(
                    CbdbGameId(1),
                    "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
                    &[],
                    0x5678,
                )
                .unwrap();
        }

        assert_eq!(storage.game_count().unwrap(), 0);
        assert!(!storage.has_game(0x1234).unwrap());
        assert!(!storage.has_game(0x5678).unwrap());

        let _ = std::fs::remove_dir_all(&path);
    }

    #[test]
    fn test_finished_append_keeps_games() {
        let path = temp_path();
        let mut storage = Storage::open(&path).unwrap();

        {
            let mut appender = storage.begin_append().unwrap();
            appender
                .write_game(
                    CbdbGameId(0),
                    "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
                    &[],
                    0x1234,
                )
                .unwrap();
            appender.finish();
        }

        assert_eq!(storage.game_count().unwrap(), 1);
        assert!(storage.has_game(0x1234).unwrap());

        let _ = std::fs::remove_dir_all(&path);
    }

    #[test]
    fn test_read_hash_ids_uses_index_records() {
        let path = temp_path();
        let mut storage = Storage::open(&path).unwrap();
        appender_write(
            &mut storage,
            &[
                (CbdbGameId(0), 0x1234),
                (CbdbGameId(1), 0x5678),
                (CbdbGameId(2), 0x1234),
            ],
        );

        assert_eq!(
            storage.read_hash_ids().unwrap(),
            HashMap::from([
                (0x1234, vec![CbdbGameId(0), CbdbGameId(2)]),
                (0x5678, vec![CbdbGameId(1)]),
            ])
        );

        let _ = std::fs::remove_dir_all(&path);
    }

    #[test]
    fn range_iterator_reads_only_its_contiguous_ids() {
        let path = temp_path();
        let mut storage = Storage::open(&path).unwrap();
        appender_write(
            &mut storage,
            &[
                (CbdbGameId(0), 0x1111),
                (CbdbGameId(1), 0x2222),
                (CbdbGameId(2), 0x3333),
            ],
        );

        let ids: Vec<_> = storage
            .iter_game_range(CbdbGameId(1), CbdbGameId(3))
            .unwrap()
            .map(|game| game.unwrap().id)
            .collect();
        assert_eq!(ids, vec![CbdbGameId(1), CbdbGameId(2)]);

        let _ = std::fs::remove_dir_all(&path);
    }

    fn appender_write(storage: &mut Storage, games: &[(CbdbGameId, u64)]) {
        let mut appender = storage.begin_append().unwrap();
        for (id, hash) in games {
            appender
                .write_game(
                    *id,
                    "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
                    &[],
                    *hash,
                )
                .unwrap();
        }
        appender.finish();
    }

    #[test]
    fn test_purge_games_compacts_and_renumbers() {
        let path = temp_path();
        let mut storage = Storage::open(&path).unwrap();
        appender_write(
            &mut storage,
            &[
                (CbdbGameId(0), 0x1111),
                (CbdbGameId(1), 0x2222),
                (CbdbGameId(2), 0x3333),
            ],
        );

        let remap = storage
            .purge_games(&HashSet::from([CbdbGameId(1)]))
            .unwrap();
        assert_eq!(
            remap,
            HashMap::from([
                (CbdbGameId(0), CbdbGameId(0)),
                (CbdbGameId(2), CbdbGameId(1))
            ])
        );
        assert_eq!(storage.game_count().unwrap(), 2);
        assert!(storage.has_game(0x1111).unwrap());
        assert!(!storage.has_game(0x2222).unwrap());
        assert!(storage.has_game(0x3333).unwrap());

        let survivor = storage.read_game(CbdbGameId(1)).unwrap().unwrap();
        assert_eq!(survivor.id, CbdbGameId(1));
        assert_eq!(survivor.game_hash, 0x3333);

        // A fresh append continues the compacted sequence.
        appender_write(&mut storage, &[(CbdbGameId(2), 0x4444)]);
        assert_eq!(storage.game_count().unwrap(), 3);
        assert_eq!(
            storage.read_game(CbdbGameId(2)).unwrap().unwrap().game_hash,
            0x4444
        );

        // Purge nothing leaves the files untouched.
        let remap = storage.purge_games(&HashSet::new()).unwrap();
        assert_eq!(
            remap,
            HashMap::from([
                (CbdbGameId(0), CbdbGameId(0)),
                (CbdbGameId(1), CbdbGameId(1)),
                (CbdbGameId(2), CbdbGameId(2))
            ])
        );
        assert_eq!(storage.game_count().unwrap(), 3);

        let _ = std::fs::remove_dir_all(&path);
    }

    #[test]
    fn test_purge_all_games_leaves_empty_database() {
        let path = temp_path();
        let mut storage = Storage::open(&path).unwrap();
        appender_write(
            &mut storage,
            &[(CbdbGameId(0), 0x1111), (CbdbGameId(1), 0x2222)],
        );

        let remap = storage
            .purge_games(&HashSet::from([CbdbGameId(0), CbdbGameId(1)]))
            .unwrap();
        assert!(remap.is_empty());
        assert_eq!(storage.game_count().unwrap(), 0);
        assert!(!storage.has_game(0x1111).unwrap());

        // Can still ingest into the emptied database.
        appender_write(&mut storage, &[(CbdbGameId(0), 0x5555)]);
        assert_eq!(storage.game_count().unwrap(), 1);

        let _ = std::fs::remove_dir_all(&path);
    }
}
