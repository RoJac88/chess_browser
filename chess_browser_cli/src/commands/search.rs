use std::io::Write;
use std::path::Path;

use chess_browser_core::{
    BookIndexState, BookPositionStats, Color, Database, MaskConstraint, PieceType, Result,
    parse_square,
};

use crate::output::{display_matches, format_match_line};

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

pub(crate) fn run_query_mask(db_path: &Path, constraints: Vec<String>) -> Result<()> {
    let mut db = Database::open_reader(db_path.to_path_buf())?;
    let parsed: Vec<MaskConstraint> = constraints
        .iter()
        .map(|s| parse_constraint(s))
        .collect::<Result<_>>()?;

    let matches = db.search_by_mask(&parsed)?;
    display_matches(&matches)
}

pub(crate) fn run_query_position(db_path: &Path, fen: String) -> Result<()> {
    let mut db = Database::open_reader(db_path.to_path_buf())?;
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

pub(crate) fn run_book(db_path: &Path, fen: String, limit: Option<usize>) -> Result<()> {
    let db = Database::open_reader(db_path.to_path_buf())?;
    match db.book_index_status()?.state {
        BookIndexState::Missing => {
            return Err(chess_browser_core::ChessBrowserError::Other(
                "The position index has not been built yet; import games or run \
                 'chess_browser_cli reindex --force positions' first"
                    .into(),
            ));
        }
        BookIndexState::Dirty => println!(
            "Warning: the position index needs a full rebuild; counts may be stale."
        ),
        BookIndexState::Stale { pending } => println!(
            "Warning: {pending} edited game(s) awaiting re-index; counts may be stale."
        ),
        BookIndexState::Ready => {}
    }

    let stats: BookPositionStats = db.book_position_stats(&fen, limit.unwrap_or(20))?;

    println!("Position: {fen}");
    if stats.total_games == 0 {
        println!("Games in this position: 0");
        return Ok(());
    }
    let decided = stats.white_wins + stats.draws + stats.black_wins;
    println!(
        "Games in this position: {} (W/D/L {}/{}/{}, unknown {}, avg rating {}, perf {})",
        stats.total_games,
        stats.white_wins,
        stats.draws,
        stats.black_wins,
        stats.unknown,
        stats
            .avg_rating
            .map(|r| r.to_string())
            .unwrap_or_else(|| "-".into()),
        stats
            .performance
            .map(|p| p.to_string())
            .unwrap_or_else(|| "-".into()),
    );
    println!();
    println!(
        "{:<8} {:>8} {:>6}  {:>12} {:>6} {:>6}",
        "Move", "Games", "%", "W/D/L", "Avg", "Perf"
    );
    for mv in &stats.moves {
        let pct = (mv.games * 100 + stats.total_games / 2) / stats.total_games;
        println!(
            "{:<8} {:>8} {:>5}%  {:>12} {:>6} {:>6}",
            mv.san,
            mv.games,
            pct,
            format!("{}/{}/{}", mv.white_wins, mv.draws, mv.black_wins),
            mv.avg_rating
                .map(|r| r.to_string())
                .unwrap_or_else(|| "-".into()),
            mv.performance
                .map(|p| p.to_string())
                .unwrap_or_else(|| "-".into()),
        );
    }
    if decided == 0 && stats.unknown > 0 {
        println!("(all games have an unknown result)");
    }
    Ok(())
}
