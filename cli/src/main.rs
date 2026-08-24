mod cli;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use chess_browser_core::{
    CbdbGameId, Color, Database, MaskConstraint, PieceType, PositionMatch, Result, parse_square,
};
use clap::Parser;

use crate::cli::{Cli, Command, IndexArg};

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
        Database::open_writer(db_path.to_path_buf())?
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

fn run_show(db_path: &Path, id: u32) -> Result<()> {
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
    let mut db = Database::open_reader(db_path.to_path_buf())?;
    let parsed: Vec<MaskConstraint> = constraints
        .iter()
        .map(|s| parse_constraint(s))
        .collect::<Result<_>>()?;

    let matches = db.search_by_mask(&parsed)?;
    display_matches(&matches)
}

fn run_query_position(db_path: &Path, fen: String) -> Result<()> {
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

fn format_bytes(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * KB;
    const GB: u64 = 1024 * MB;
    if bytes < KB {
        format!("{bytes} B")
    } else if bytes < MB {
        format!("{:.1} KB", bytes as f64 / KB as f64)
    } else if bytes < GB {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    } else {
        format!("{:.1} GB", bytes as f64 / GB as f64)
    }
}

fn index_arg_to_db_index(index: IndexArg) -> chess_browser_core::DbIndex {
    match index {
        IndexArg::Positions => chess_browser_core::DbIndex::Positions,
        IndexArg::Mask => chess_browser_core::DbIndex::Mask,
    }
}

fn attach_rebuild_progress(db: &mut Database) {
    db.set_rebuild_observer(Some(Box::new(|progress| {
        eprint!(
            "\r  rebuilding… {}/{} games, {} segment(s) flushed   ",
            progress.games_done, progress.games_total, progress.segments_flushed
        );
        std::io::stderr().flush()?;
        Ok(())
    })));
}

fn finish_rebuild_progress() {
    eprintln!();
}

fn run_migrate(db_path: &Path, dry_run_flag: bool) -> Result<()> {
    use chess_browser_core::{MigrationOutcome, migrate_database, migrate_dry_run};

    println!("Database: {}", db_path.display());

    if dry_run_flag {
        let plan = migrate_dry_run(db_path)?;
        println!("Dry run (format v{}):", plan.from_version);
        println!("  Files scanned:          {}", plan.files_scanned);
        println!("  Files to rewrite:       {}", plan.files_to_rewrite);
        println!("  Game records re-framed: {}", plan.game_records);
        let delta = plan.estimated_bytes_delta;
        println!(
            "  Estimated size change:  {}{}",
            if delta < 0 { "-" } else { "+" },
            format_bytes(delta.unsigned_abs())
        );
        return Ok(());
    }

    match migrate_database(db_path)? {
        MigrationOutcome::AlreadyCurrent { version } => {
            println!("Already at the current format (v{version}); nothing to do.");
        }
        MigrationOutcome::Migrated(report) => {
            println!(
                "Migrated format v{} -> v{}:",
                report.from_version,
                chess_browser_core::CURRENT_VERSION,
            );
            println!("  Files scanned:          {}", report.files_scanned);
            println!(
                "  Game records re-framed: {}",
                report.game_records_rewritten
            );
            println!("  Segment files reheaded: {}", report.files_rewritten);
            println!(
                "  Bytes written:          {}",
                format_bytes(report.bytes_written)
            );
            println!("Index contents are unchanged; no rebuild is needed.");
        }
    }
    Ok(())
}

fn run_status(db_path: &Path) -> Result<()> {
    let status = chess_browser_core::Database::inspect_status(db_path)?;

    println!("Database: {}", db_path.display());
    if status.format_is_current() {
        println!("Format: v{} (current)", status.format_version);
    } else {
        println!(
            "Format: v{} (run 'chess_browser migrate' to upgrade)",
            status.format_version
        );
    }
    if status.deleted_games > 0 {
        println!(
            "Games: {} ({} soft-deleted)",
            status.game_count, status.deleted_games
        );
    } else {
        println!("Games: {}", status.game_count);
    }
    if !status.components.is_empty() {
        println!("Components:");
        for (name, version) in &status.components {
            println!("  {name}: v{version}");
        }
    }
    println!("Imported files: {}", status.imported_files.len());
    println!("Disk usage: {}", format_bytes(status.total_size_bytes));
    println!("Indexes:");
    for index in &status.indexes {
        println!(
            "  {:<10} {:>9}  {:>4} segment(s)  {}",
            index.index.directory_name(),
            format_bytes(index.size_bytes),
            index.segment_count,
            if index.dirty {
                "NEEDS REBUILD"
            } else {
                "up to date"
            }
        );
    }
    Ok(())
}

fn run_verify(db_path: &Path, deep: bool) -> Result<()> {
    use chess_browser_core::verify_database;

    let report = verify_database(db_path, deep)?;
    println!("Database: {}", db_path.display());
    for file in &report.files {
        if file.ok {
            println!("  OK      {}", file.path);
        } else {
            println!(
                "  BROKEN  {}: {}",
                file.path,
                file.problem.as_deref().unwrap_or("?")
            );
        }
    }
    if deep {
        println!(
            "Checked {} game record(s) and {} index entr{}.",
            report.records_checked,
            report.idx_entries_checked,
            if report.idx_entries_checked == 1 {
                "y"
            } else {
                "ies"
            }
        );
    }
    if report.is_clean() {
        println!("All checks passed.");
        Ok(())
    } else {
        Err(chess_browser_core::ChessBrowserError::Other(format!(
            "{} file(s) failed verification",
            report.failures().len()
        )))
    }
}

fn run_reindex(db_path: &Path, index: Option<IndexArg>, force: bool) -> Result<()> {
    let mut db = Database::open_writer(db_path.to_path_buf())?;

    let Some(index) = index else {
        let targets = db.dirty_indexes();
        if targets.is_empty() {
            println!("All indexes are up to date.");
            return Ok(());
        }
        for target in &targets {
            println!("Rebuilding {} index", target.directory_name());
        }
        attach_rebuild_progress(&mut db);
        let rebuilt = db.reindex_dirty()?;
        finish_rebuild_progress();
        for target in rebuilt {
            println!("Rebuilt {} index", target.directory_name());
        }
        return Ok(());
    };

    let target = index_arg_to_db_index(index);
    let is_dirty = db.dirty_indexes().contains(&target);
    if !is_dirty && !force {
        return Err(chess_browser_core::ChessBrowserError::Other(format!(
            "The {} index is not stale; pass --force to rebuild it anyway",
            target.directory_name()
        )));
    }
    println!(
        "Rebuilding {} index{}",
        target.directory_name(),
        if is_dirty { "" } else { " (forced)" }
    );
    attach_rebuild_progress(&mut db);
    db.reindex_forced(target)?;
    finish_rebuild_progress();
    println!("Rebuilt {} index", target.directory_name());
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
        Command::Migrate { db_path, dry_run } => run_migrate(&db_path, dry_run),
        Command::Status { db_path } => run_status(&db_path),
        Command::Verify { db_path, deep } => run_verify(&db_path, deep),
        Command::Reindex {
            db_path,
            index,
            force,
        } => run_reindex(&db_path, index, force),
    };

    if let Err(e) = result {
        eprintln!("Error: {e}");
        return ExitCode::from(1);
    }

    ExitCode::SUCCESS
}
