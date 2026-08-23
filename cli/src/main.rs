mod cli;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use chess_browser_core::{
    CbdbGameId, Color, Database, MaskConstraint, PieceType, PositionMatch, Result, parse_square,
};
use clap::Parser;

use crate::cli::{Cli, Command};

fn run_import(db_path: &Path, pgn_file: PathBuf) -> Result<()> {
    if !pgn_file.exists() {
        return Err(chess_browser_core::ChessBrowserError::Other(format!(
            "File not found: {}",
            pgn_file.display()
        )));
    }

    if !db_path.exists() {
        if let Some(parent) = db_path.parent() {
            if !parent.exists() {
                return Err(chess_browser_core::ChessBrowserError::Other(format!(
                    "Cannot create database: parent directory does not exist: {}\nPlease create the parent directory first or choose a different path.",
                    parent.display()
                )));
            }
        }
    }

    let mut db = if db_path.exists() {
        Database::open_existing(db_path.to_path_buf())?
    } else {
        Database::create(db_path.to_path_buf())?
    };
    let report = db.ingest_pgn(&pgn_file)?;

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

fn run_list(db_path: &Path) -> Result<()> {
    let db = Database::open_existing(db_path.to_path_buf())?;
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

fn run_show(db_path: &Path, id: u32) -> Result<()> {
    let db = Database::open_existing(db_path.to_path_buf())?;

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

fn format_match_line(m: &PositionMatch) -> String {
    if m.ply == 0 {
        format!("Game {}, ply 0 (initial)", m.game_id.0)
    } else {
        let move_num = (m.ply - 1) / 2 + 1;
        let is_white = (m.ply - 1) % 2 == 0;
        if is_white {
            format!("Game {}, after {move_num}. (ply {})", m.game_id.0, m.ply)
        } else {
            format!("Game {}, after {move_num}... (ply {})", m.game_id.0, m.ply)
        }
    }
}

fn display_matches(matches: &[PositionMatch]) -> Result<()> {
    if matches.is_empty() {
        println!("Found 0 occurrences");
        return Ok(());
    }

    let match_count = matches.len();
    println!("Found {match_count} occurrences:");

    for m in matches {
        println!("  {}", format_match_line(m));
    }

    Ok(())
}

fn parse_constraint(s: &str) -> Result<MaskConstraint> {
    let b = s.as_bytes();
    if b.len() < 3 {
        return Err(chess_browser_core::ChessBrowserError::Other(format!(
            "Invalid constraint '{s}': expected format like wNf3 or bKg8"
        )));
    }
    let color = match Color::from_pgn_char(b[0]) {
        Some(color) => color,
        None => {
            return Err(chess_browser_core::ChessBrowserError::Other(format!(
                "Invalid color '{}' in '{s}': expected 'w' or 'b'",
                b[0] as char
            )));
        }
    };
    let piece = match PieceType::from_pgn_char(b[1]) {
        Some(piece) => piece,
        None => {
            return Err(chess_browser_core::ChessBrowserError::Other(format!(
                "Invalid piece '{}' in '{s}': expected K/Q/R/B/N/P",
                b[1] as char
            )));
        }
    };
    let sq_str = &s[2..];
    let square = parse_square(sq_str).ok_or_else(|| {
        chess_browser_core::ChessBrowserError::Other(format!("Invalid square '{sq_str}' in '{s}'"))
    })?;
    Ok(MaskConstraint {
        piece,
        color,
        square,
    })
}

fn run_query_mask(db_path: &Path, constraints: Vec<String>) -> Result<()> {
    let mut db = Database::open_existing(db_path.to_path_buf())?;
    let parsed: Vec<MaskConstraint> = constraints
        .iter()
        .map(|s| parse_constraint(s))
        .collect::<Result<_>>()?;

    let matches = db.search_by_mask(&parsed)?;
    display_matches(&matches)
}

fn run_query_position(db_path: &Path, fen: String) -> Result<()> {
    let mut db = Database::open_existing(db_path.to_path_buf())?;
    println!("Position: {fen}");

    // Matches are printed as they stream from the index, so memory stays
    // flat even when the position occurs in millions of games.
    let stdout = std::io::stdout();
    let mut out = std::io::BufWriter::new(stdout.lock());

    let count = db.for_each_position_match(&fen, |m| {
        writeln!(out, "  {}", format_match_line(&m))?;
        Ok(())
    })?;
    out.flush()?;

    println!("Found {count} occurrences");
    Ok(())
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    let result = match cli.command {
        Command::Import { db_path, pgn_file } => run_import(&db_path, pgn_file),
        Command::List { db_path } => run_list(&db_path),
        Command::Show { db_path, id } => run_show(&db_path, id),
        Command::QueryPosition { db_path, fen } => run_query_position(&db_path, fen),
        Command::QueryMask {
            db_path,
            constraints,
        } => run_query_mask(&db_path, constraints),
    };

    if let Err(e) = result {
        eprintln!("Error: {e}");
        return ExitCode::from(1);
    }

    ExitCode::SUCCESS
}
