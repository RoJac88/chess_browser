use std::path::Path;

use chess_browser_core::{BoardState, CbdbGameId, Database, DbKind, ReplyMoves, ChessBrowserError};

use crate::error::{cmd_error, task_panicked, CommandError};

/// Per-root-move engine intel (check flag, post-move threat, opponent reply
/// map) for the Heumas suggester's strategic ranking.
#[tauri::command]
#[specta::specta]
pub fn reply_moves(fen: String) -> Result<ReplyMoves, CommandError> {
    let board = BoardState::new(Some(&fen)).map_err(cmd_error)?;
    Ok(board.reply_moves())
}

#[tauri::command]
#[specta::specta]
pub async fn load_game(
    path: String,
    game_id: u32,
) -> Result<chess_browser_core::GameViewData, CommandError> {
    // Read-only check now routes through the capability trait `DbKind::Cbh`
    // + `ChessBrowserError::Unsupported` instead of a scattered string match.
    // `MutableGameStore` is only implemented for `Database`/`PgnDatabase`;
    // `ChessbaseDb` intentionally does not implement it, so any write path
    // fails at the trait bound before reaching `is_chessbase_path`.
    if chess_browser_core::is_chessbase_path(Path::new(&path)) {
        return Err(cmd_error(ChessBrowserError::Unsupported {
            kind: DbKind::Cbh,
            op: "load_game — use the ChessBase viewer; copy the game to a writable database to edit".into(),
        }));
    }
    tauri::async_runtime::spawn_blocking(move || {
        let db = Database::open_reader(Path::new(&path).to_path_buf()).map_err(cmd_error)?;
        chess_browser_core::load_game_view(&db, CbdbGameId(game_id)).map_err(cmd_error)
    })
    .await
    .map_err(task_panicked)?
}

#[tauri::command]
#[specta::specta]
pub async fn save_game(
    path: String,
    req: crate::dto::SaveGameRequest,
    state: tauri::State<'_, crate::AppState>,
) -> Result<(), CommandError> {
    if chess_browser_core::is_chessbase_path(Path::new(&path)) {
        return Err(cmd_error(ChessBrowserError::Unsupported {
            kind: DbKind::Cbh,
            op: "save_game — ChessBase databases are read-only; copy the game to a writable database or the clipboard to edit".into(),
        }));
    }
    state.bump_generation();
    let save_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut db =
            Database::open_writer(Path::new(&save_path).to_path_buf()).map_err(cmd_error)?;
        let annotations = crate::dto::assemble_annotations(
            req.initial_comment,
            req.initial_tags,
            req.annotations,
        );
        let custom_tags = req.tags.custom_tags.clone();
        db.save_game_with_initial_fen(
            CbdbGameId(req.game_id),
            &req.tags.into_tags(),
            custom_tags.as_slice(),
            &annotations,
            req.initial_fen.as_deref().unwrap_or(""),
        )
        .map_err(cmd_error)
    })
    .await
    .map_err(task_panicked)?
    .map(|()| {});
    result
}

#[tauri::command]
#[specta::specta]
pub fn new_game_view() -> Result<chess_browser_core::GameViewData, CommandError> {
    let board = BoardState::new(None).map_err(cmd_error)?;
    chess_browser_core::build_game_view(
        0,
        board.fen(),
        &[],
        None,
        &chess_browser_core::GameTags::default(),
        None,
    )
    .map_err(cmd_error)
}

#[tauri::command]
#[specta::specta]
pub fn validate_move(
    fen: String,
    uci: String,
) -> Result<chess_browser_core::MoveResult, CommandError> {
    let mut board = BoardState::new(Some(&fen)).map_err(cmd_error)?;
    board.try_move(&uci).map_err(cmd_error)
}

/// Static position description for an arbitrary FEN (tree root for the
/// "set up position" feature). Also validates the FEN (shakmaty rejects
/// illegal positions such as missing kings).
#[tauri::command]
#[specta::specta]
pub fn position_info(fen: String) -> Result<chess_browser_core::PositionInfo, CommandError> {
    let board = BoardState::new(Some(&fen)).map_err(cmd_error)?;
    Ok(board.position_info())
}
