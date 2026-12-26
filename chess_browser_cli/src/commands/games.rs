use std::path::{Path, PathBuf};

use chess_browser_core::{CbdbGameId, Database, IngestOptions, Result};

use crate::cli::DeferIndexesArg;

fn defer_arg_to_defer(arg: DeferIndexesArg) -> chess_browser_core::DeferIndexes {
    match arg {
        DeferIndexesArg::None => chess_browser_core::DeferIndexes::None,
        DeferIndexesArg::Positions => chess_browser_core::DeferIndexes::Positions,
        DeferIndexesArg::Mask => chess_browser_core::DeferIndexes::Mask,
        DeferIndexesArg::All => chess_browser_core::DeferIndexes::All,
    }
}

pub(crate) fn run_import(
    db_path: &Path,
    pgn_file: PathBuf,
    defer_indexes: DeferIndexesArg,
) -> Result<()> {
    if !pgn_file.exists() {
        return Err(chess_browser_core::ChessBrowserError::Other(format!(
            "File not found: {}",
            pgn_file.display()
        )));
    }

    if !db_path.exists()
        && let Some(parent) = db_path.parent()
        && !parent.exists()
    {
        return Err(chess_browser_core::ChessBrowserError::Other(format!(
            "Cannot create database: parent directory does not exist: {}\nPlease create the parent directory first or choose a different path.",
            parent.display()
        )));
    }

    let mut db = Database::open_or_create(db_path.to_path_buf())?;
    let options = IngestOptions {
        defer: defer_arg_to_defer(defer_indexes),
    };
    let report = db.ingest_pgn_with_options(&pgn_file, &options)?;

    if report.errors.is_empty() {
        if report.games_skipped > 0 {
            println!(
                "Imported {} game(s), skipped {} duplicate(s)",
                report.games_added, report.games_skipped
            );
        } else {
            println!("Imported {} game(s)", report.games_added);
        }
    } else {
        println!("File: {}", report.file.display());
        println!(
            "Imported {} game(s), skipped {} duplicate(s), {} errors:",
            report.games_added,
            report.games_skipped,
            report.errors.len()
        );
        for (game_number, err) in &report.errors {
            println!("  Game {}: {}", game_number, err);
        }
    }

    Ok(())
}

pub(crate) fn run_list(db_path: &Path) -> Result<()> {
    let db = Database::open_reader(db_path.to_path_buf())?;
    let count = db.game_count()?;

    println!("Database: {}", db_path.display());
    println!("Total games: {}", count);
    println!();

    for id in 0..count {
        if let Some(game) = db.get_game(CbdbGameId(id))? {
            println!("Game {}:", game.id.0);
            println!("  Initial FEN: {}", game.initial_fen);
            println!("  Moves: {}", game.moves.len());
        }
    }

    Ok(())
}

pub(crate) fn run_show(db_path: &Path, id: u32) -> Result<()> {
    let db = Database::open_reader(db_path.to_path_buf())?;

    let game = match db.get_game(CbdbGameId(id))? {
        Some(g) => g,
        None => {
            return Err(chess_browser_core::ChessBrowserError::Other(format!(
                "Game {id} not found"
            )));
        }
    };

    println!("Game {}:", game.id.0);
    println!("  Initial: {}", game.initial_fen);
    println!(
        "  Opening: {}",
        crate::commands::openings::describe_game(&game.initial_fen, &game.moves)
    );
    println!("  Moves ({} total):", game.moves.len());

    for (i, uci) in game.moves.iter().enumerate() {
        let move_number = (i / 2) + 1;
        let is_white = i % 2 == 0;

        if is_white {
            println!("  {move_number}. {uci}");
        } else {
            println!("  {move_number}... {uci}");
        }
    }

    Ok(())
}
