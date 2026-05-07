use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GameId(pub u32);

#[derive(Debug, Clone)]
pub struct PositionMatch {
    pub game_id: GameId,
    pub ply: u32,
    pub game_hash: u64,
    pub initial_fen: String,
}

#[derive(Debug, Clone)]
pub struct GameInfo {
    pub id: GameId,
    pub initial_fen: String,
    pub moves: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct IngestReport {
    pub file: PathBuf,
    pub games_added: u32,
    pub games_skipped: u32,
    pub errors: Vec<(usize, String)>,
}
