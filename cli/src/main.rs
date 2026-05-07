mod cli;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use chess_browser_core::{Database, GameId, Result};

use crate::cli::{Cli, Command};

fn run_import(db_path: &Path, pgn_file: PathBuf) -> Result<()> {
    if !pgn_file.exists() {
        return Err(chess_browser_core::ChessBrowserError::Other(
            format!("File not found: {}", pgn_file.display())
        ));
    }

    let mut db = Database::open(db_path.to_path_buf())?;
    let report = db.ingest_pgn(&pgn_file)?;

    if report.errors.is_empty() {
        if report.games_skipped > 0 {
            println!("Imported {} game(s), skipped {} duplicate(s)", report.games_added, report.games_skipped);
        } else {
            println!("Imported {} game(s)", report.games_added);
        }
    } else {
        println!("File: {}", report.file.display());
        println!("Imported {} game(s), skipped {} duplicate(s), {} errors:",
            report.games_added, report.games_skipped, report.errors.len());
        for (game_number, err) in &report.errors {
            println!("  Game {}: {}", game_number, err);
        }
    }

    Ok(())
}

fn run_list(db_path: &Path) -> Result<()> {
    let db = Database::open(db_path.to_path_buf())?;
    let count = db.game_count()?;

    println!("Database: {}", db_path.display());
    println!("Total games: {}", count);
    println!();

    for id in 0..count {
        if let Some(game) = db.get_game(GameId(id))? {
            println!("Game {}:", game.id.0);
            println!("  Initial FEN: {}", game.initial_fen);
            println!("  Moves: {}", game.moves.len());
        }
    }

    Ok(())
}

fn run_show(db_path: &Path, id: u32) -> Result<()> {
    let db = Database::open(db_path.to_path_buf())?;

    let game = match db.get_game(GameId(id))? {
        Some(g) => g,
        None => {
            return Err(chess_browser_core::ChessBrowserError::Other(
                format!("Game {id} not found")
            ));
        }
    };

    println!("Game {}:", game.id.0);
    println!("  Initial: {}", game.initial_fen);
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

fn run_query_position(db_path: &Path, fen: String) -> Result<()> {
    let db = Database::open(db_path.to_path_buf())?;
    let matches = db.search_by_position(&fen)?;

    println!("Position: {fen}");

    if matches.is_empty() {
        println!("Found 0 occurrences");
        return Ok(());
    }

    let match_count = matches.len();
    println!("Found {match_count} occurrences:");

    for m in &matches {
        if m.ply == 0 {
            println!("  Game {}, ply 0 (initial)", m.game_id.0);
        } else {
            let move_num = (m.ply - 1) / 2 + 1;
            let is_white = (m.ply - 1) % 2 == 0;
            if is_white {
                println!("  Game {}, after {move_num}. (ply {})", m.game_id.0, m.ply);
            } else {
                println!("  Game {}, after {move_num}... (ply {})", m.game_id.0, m.ply);
            }
        }
    }

    Ok(())
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    let result = match cli.command {
        Command::Import { db_path, pgn_file } => run_import(&db_path, pgn_file),
        Command::List { db_path } => run_list(&db_path),
        Command::Show { db_path, id } => run_show(&db_path, id),
        Command::QueryPosition { db_path, fen } => run_query_position(&db_path, fen),
    };

    if let Err(e) = result {
        eprintln!("Error: {e}");
        return ExitCode::from(1);
    }

    ExitCode::SUCCESS
}
