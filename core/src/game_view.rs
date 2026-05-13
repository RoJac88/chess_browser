use std::collections::HashMap;

use serde::Serialize;

use crate::board::BoardState;
use crate::annotation::AnnotatedGame;
use crate::types::{Color, GameId, GameTags};

#[derive(Debug, Clone, Serialize)]
pub struct GameViewData {
    pub game_id: u32,
    pub initial_fen: String,
    pub fens: Vec<String>,
    pub turn_colors: Vec<Color>,
    pub is_check: Vec<bool>,
    pub legal_moves: Vec<HashMap<String, Vec<String>>>,
    pub sans: Vec<String>,
    pub annotations: Option<AnnotatedGame>,
    pub tags: GameTagsDto,
}

#[derive(Debug, Clone, Serialize)]
pub struct GameTagsDto {
    pub white: String,
    pub black: String,
    pub event: String,
    pub date: String,
    pub result: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct VariationPositions {
    pub fens: Vec<String>,
    pub turn_colors: Vec<Color>,
    pub is_check: Vec<bool>,
    pub legal_moves: Vec<HashMap<String, Vec<String>>>,
}

impl GameTagsDto {
    pub fn from_tags(tags: &GameTags) -> Self {
        Self {
            white: tags.white.clone().unwrap_or_default(),
            black: tags.black.clone().unwrap_or_default(),
            event: tags.event.clone().unwrap_or_default(),
            date: tags.date.map(|d| {
                let y = d.year.map(|v| format!("{v:04}")).unwrap_or_else(|| "????".into());
                let m = d.month.map(|v| format!("{v:02}")).unwrap_or_else(|| "??".into());
                let day = d.day.map(|v| format!("{v:02}")).unwrap_or_else(|| "??".into());
                format!("{y}.{m}.{day}")
            }).unwrap_or_else(|| "????.??.??".into()),
            result: tags.result.map(|r| match r {
                crate::types::GameResult::WhiteWins => "1-0".to_string(),
                crate::types::GameResult::BlackWins => "0-1".to_string(),
                crate::types::GameResult::Draw => "1/2-1/2".to_string(),
                crate::types::GameResult::Unknown => "*".to_string(),
            }).unwrap_or_else(|| "*".to_string()),
        }
    }
}

pub fn load_game_view(
    db: &crate::Database,
    id: GameId,
) -> crate::Result<GameViewData> {
    let game_info = db.get_game(id)?
        .ok_or_else(|| crate::ChessBrowserError::Other(format!("Game {} not found", id.0)))?;

    let annotations = db.get_game_annotations(id)?;

    let initial_fen = game_info.initial_fen.clone();
    let mut board = BoardState::new(Some(&initial_fen))?;

    let mut fens = Vec::with_capacity(game_info.moves.len() + 1);
    let mut turn_colors = Vec::with_capacity(game_info.moves.len() + 1);
    let mut is_check = Vec::with_capacity(game_info.moves.len() + 1);
    let mut legal_moves = Vec::with_capacity(game_info.moves.len() + 1);
    let mut sans = Vec::with_capacity(game_info.moves.len());

    fens.push(board.fen());
    turn_colors.push(board.turn_color());
    is_check.push(board.is_check());
    legal_moves.push(board.legal_moves_map());

    for uci in &game_info.moves {
        let san = board.san_for_uci(uci)?;
        sans.push(san);
        board.apply_uci(uci)?;
        fens.push(board.fen());
        turn_colors.push(board.turn_color());
        is_check.push(board.is_check());
        legal_moves.push(board.legal_moves_map());
    }

    Ok(GameViewData {
        game_id: id.0,
        initial_fen,
        fens,
        turn_colors,
        is_check,
        legal_moves,
        sans,
        annotations,
        tags: GameTagsDto::from_tags(&game_info.tags),
    })
}

pub fn compute_variation_positions(
    initial_fen: &str,
    moves: &[String],
) -> crate::Result<VariationPositions> {
    let mut board = BoardState::new(Some(initial_fen))?;

    let mut fens = Vec::with_capacity(moves.len() + 1);
    let mut turn_colors = Vec::with_capacity(moves.len() + 1);
    let mut is_check = Vec::with_capacity(moves.len() + 1);
    let mut legal_moves = Vec::with_capacity(moves.len() + 1);

    fens.push(board.fen());
    turn_colors.push(board.turn_color());
    is_check.push(board.is_check());
    legal_moves.push(board.legal_moves_map());

    for uci in moves {
        board.apply_uci(uci)?;
        fens.push(board.fen());
        turn_colors.push(board.turn_color());
        is_check.push(board.is_check());
        legal_moves.push(board.legal_moves_map());
    }

    Ok(VariationPositions {
        fens,
        turn_colors,
        is_check,
        legal_moves,
    })
}
