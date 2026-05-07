use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::{format, Result};

const IDX_ENTRY_SIZE: u64 = 16;

pub struct Storage {
    data_path: PathBuf,
    idx_path: PathBuf,
    known_hashes: HashSet<u64>,
}

#[derive(Debug)]
pub struct StoredGame {
    pub id: u32,
    pub game_hash: u64,
    pub initial_fen: String,
    pub moves: Vec<String>,
}

impl Storage {
    pub fn open(db_path: &Path) -> Result<Self> {
        let data_path = db_path.join("games.dat");
        let idx_path = db_path.join("games.idx");

        if data_path.exists() {
            let mut f = File::open(&data_path)?;
            Self::check_header(&mut f)?;
        } else {
            let f = File::create(&data_path)?;
            Self::write_header(f)?;
        }

        if !idx_path.exists() {
            File::create(&idx_path)?;
        }

        let known_hashes = Self::load_hashes(&idx_path)?;

        Ok(Self { data_path, idx_path, known_hashes })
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

    fn write_header(mut f: File) -> Result<()> {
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
        let mut idx_file = File::open(idx_path)?;
        let count = idx_file.metadata()?.len() / IDX_ENTRY_SIZE;
        for _ in 0..count {
            let mut entry = [0u8; IDX_ENTRY_SIZE as usize];
            idx_file.read_exact(&mut entry)?;
            let hash = u64::from_le_bytes(entry[8..16].try_into().unwrap());
            hashes.insert(hash);
        }
        Ok(hashes)
    }

    pub fn game_count(&self) -> Result<u32> {
        let idx_file = File::open(&self.idx_path)?;
        let len = idx_file.metadata()?.len();
        Ok((len / IDX_ENTRY_SIZE) as u32)
    }

    pub fn has_game(&self, game_hash: u64) -> bool {
        self.known_hashes.contains(&game_hash)
    }

    pub fn write_game(
        &mut self,
        id: u32,
        initial_fen: &str,
        moves: &[String],
        game_hash: u64,
    ) -> Result<()> {
        let mut data_file = OpenOptions::new()
            .write(true)
            .append(true)
            .open(&self.data_path)?;

        let offset = data_file.metadata()?.len();

        data_file.write_all(&id.to_le_bytes())?;
        data_file.write_all(&(initial_fen.len() as u16).to_le_bytes())?;
        data_file.write_all(initial_fen.as_bytes())?;
        data_file.write_all(&(moves.len() as u16).to_le_bytes())?;
        for m in moves {
            let bytes = m.as_bytes();
            data_file.write_all(&(bytes.len() as u8).to_le_bytes())?;
            data_file.write_all(bytes)?;
        }

        data_file.flush()?;

        let mut idx_file = OpenOptions::new()
            .write(true)
            .append(true)
            .open(&self.idx_path)?;

        idx_file.write_all(&offset.to_le_bytes())?;
        idx_file.write_all(&game_hash.to_le_bytes())?;
        idx_file.flush()?;

        self.known_hashes.insert(game_hash);

        Ok(())
    }

    pub fn read_game(&self, id: u32) -> Result<Option<StoredGame>> {
        let count = self.game_count()?;
        if id >= count {
            return Ok(None);
        }

        let offset = id as u64 * IDX_ENTRY_SIZE;
        let mut idx_file = File::open(&self.idx_path)?;
        idx_file.seek(SeekFrom::Start(offset))?;

        let mut entry = [0u8; IDX_ENTRY_SIZE as usize];
        idx_file.read_exact(&mut entry)?;

        let data_offset = u64::from_le_bytes(entry[0..8].try_into().unwrap());
        let game_hash = u64::from_le_bytes(entry[8..16].try_into().unwrap());

        Self::read_game_at(&self.data_path, data_offset, game_hash)
    }

    pub fn read_all_games(&self) -> Result<Vec<StoredGame>> {
        let mut data_file = File::open(&self.data_path)?;

        data_file.seek(SeekFrom::Start(format::HEADER_SIZE as u64))?;

        let mut games = Vec::new();

        loop {
            let mut id_bytes = [0u8; 4];
            match data_file.read_exact(&mut id_bytes) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
                Err(e) => return Err(e.into()),
            }

            let mut fen_len_bytes = [0u8; 2];
            data_file.read_exact(&mut fen_len_bytes)?;
            let fen_len = u16::from_le_bytes(fen_len_bytes) as usize;

            let mut fen_buf = vec![0u8; fen_len];
            data_file.read_exact(&mut fen_buf)?;
            let initial_fen = String::from_utf8(fen_buf)?;

            let mut move_count_bytes = [0u8; 2];
            data_file.read_exact(&mut move_count_bytes)?;
            let move_count = u16::from_le_bytes(move_count_bytes);

            let mut moves = Vec::with_capacity(move_count as usize);
            for _ in 0..move_count {
                let mut len_byte = [0u8; 1];
                data_file.read_exact(&mut len_byte)?;
                let len = len_byte[0] as usize;

                let mut buf = vec![0u8; len];
                data_file.read_exact(&mut buf)?;
                moves.push(String::from_utf8(buf)?);
            }

            let stored_id = u32::from_le_bytes(id_bytes);
            let game_hash = crate::pgn::game_hash(
                &moves.iter()
                    .map(|s| crate::pgn::GameMove {
                        san: String::new(),
                        uci: s.clone(),
                        fen: String::new(),
                        hash: 0,
                    })
                    .collect::<Vec<_>>()
            );

            games.push(StoredGame {
                id: stored_id,
                game_hash,
                initial_fen,
                moves,
            });
        }

        Ok(games)
    }

    fn read_game_at(
        data_path: &PathBuf,
        offset: u64,
        game_hash: u64,
    ) -> Result<Option<StoredGame>> {
        let mut data_file = File::open(data_path)?;
        data_file.seek(SeekFrom::Start(offset))?;

        let mut id_bytes = [0u8; 4];
        data_file.read_exact(&mut id_bytes)?;
        let stored_id = u32::from_le_bytes(id_bytes);

        let mut fen_len_bytes = [0u8; 2];
        data_file.read_exact(&mut fen_len_bytes)?;
        let fen_len = u16::from_le_bytes(fen_len_bytes) as usize;

        let mut fen_buf = vec![0u8; fen_len];
        data_file.read_exact(&mut fen_buf)?;
        let initial_fen = String::from_utf8(fen_buf)?;

        let mut move_count_bytes = [0u8; 2];
        data_file.read_exact(&mut move_count_bytes)?;
        let move_count = u16::from_le_bytes(move_count_bytes);

        let mut moves = Vec::with_capacity(move_count as usize);
        for _ in 0..move_count {
            let mut len_byte = [0u8; 1];
            data_file.read_exact(&mut len_byte)?;
            let len = len_byte[0] as usize;

            let mut buf = vec![0u8; len];
            data_file.read_exact(&mut buf)?;
            moves.push(String::from_utf8(buf)?);
        }

        Ok(Some(StoredGame {
            id: stored_id,
            game_hash,
            initial_fen,
            moves,
        }))
    }
}
