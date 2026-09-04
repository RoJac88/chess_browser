mod cli;

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use chess_browser_core::{
    BookIndexState, CbdbGameId, Color, Database, IngestOptions, MaskConstraint, PieceType,
    PositionMatch, Result, parse_square,
};
use clap::Parser;

use crate::cli::{Cli, Command, DeferIndexesArg, IndexArg};

fn defer_arg_to_defer(arg: DeferIndexesArg) -> chess_browser_core::DeferIndexes {
    match arg {
        DeferIndexesArg::None => chess_browser_core::DeferIndexes::None,
        DeferIndexesArg::Positions => chess_browser_core::DeferIndexes::Positions,
        DeferIndexesArg::Mask => chess_browser_core::DeferIndexes::Mask,
        DeferIndexesArg::All => chess_browser_core::DeferIndexes::All,
    }
}

fn run_import(
    db_path: &Path,
    pgn_file: PathBuf,
    compression_level: Option<i32>,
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
        compression_level,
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
        let is_white = (m.ply - 1).is_multiple_of(2);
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

fn run_book(db_path: &Path, fen: String, limit: Option<usize>) -> Result<()> {
    use chess_browser_core::BookPositionStats;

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

/// One line of `status` output per ingested source: how many of its games
/// are still live, plus deleted/missing counts (reimport restores them).
/// Presence comes from the database's attribution ledger; `stat` (from the
/// deep checks) only adds the on-disk caveats.
fn describe_imported_file(
    file: &chess_browser_core::ImportedFileInfo,
    stat: Option<&chess_browser_core::SourceStatInfo>,
) -> String {
    let name = file
        .path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| file.path.display().to_string());
    let not_tracked = || format!("{name} — presence not tracked (reimport to track)");
    let mut line = match &file.presence {
        Some(presence) => match presence.expected {
            Some(expected) if presence.is_complete() => {
                format!("{name} — complete ({expected} games)")
            }
            Some(expected) => {
                let mut detail = format!("{name} — {}/{} present", presence.live, expected);
                if presence.restorable > 0 {
                    detail.push_str(&format!(", {} deleted", presence.restorable));
                }
                if presence.missing > 0 {
                    detail.push_str(&format!(", {} missing", presence.missing));
                }
                detail
            }
            None => not_tracked(),
        },
        None => not_tracked(),
    };
    if let Some(stat) = stat {
        if !stat.exists {
            line.push_str(" (source file missing on disk)");
        } else if stat.modified_since_import {
            line.push_str(" (modified since import)");
        }
    }
    line
}

fn run_status(db_path: &Path, json: bool) -> Result<()> {
    use chess_browser_core::maintenance_report;

    let report = maintenance_report(db_path)?;

    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }

    println!("Database: {}", db_path.display());
    let status = &report.status;
    if status.format_is_current() {
        println!("Format: v{} (current)", status.format_version);
    } else {
        println!(
            "Format: v{} (run 'chess_browser_cli migrate' to upgrade)",
            status.format_version
        );
    }
    if !status.components.is_empty() {
        println!("Components:");
        for (name, version) in &status.components {
            println!("  {name}: v{version}");
        }
    }
    if status.deleted_games > 0 {
        println!(
            "Games: {} ({} soft-deleted)",
            status.game_count, status.deleted_games
        );
    } else {
        println!("Games: {}", status.game_count);
    }
    println!("Imported files: {}", status.imported_files.len());
    println!(
        "Import compression level: {}{}",
        status.compression_level_default,
        if status.compression_level_default == 3 {
            " (built-in default)"
        } else {
            " (database default)"
        }
    );
    let source_stats: std::collections::HashMap<u64, &chess_browser_core::SourceStatInfo> = report
        .sources
        .iter()
        .map(|stat| (stat.file_hash, stat))
        .collect();
    for file in &status.imported_files {
        println!(
            "  {}",
            describe_imported_file(file, source_stats.get(&file.file_hash).copied())
        );
    }
    println!();

    println!("Storage:");
    for entry in &report.storage {
        println!("  {:<14} {}", entry.name, format_bytes(entry.size_bytes));
    }
    println!(
        "  {:<14} {}",
        "total",
        format_bytes(status.total_size_bytes)
    );

    if let Some(stats) = &report.compression {
        println!();
        println!(
            "Compression: {}/{} record(s) compressed, saved {} ({:.0}%)",
            stats.compressed_records,
            stats.records,
            format_bytes(stats.saved_bytes()),
            stats.ratio() * 100.0
        );
    }

    println!();
    println!("Maintenance:");
    match &report.journal {
        Some(pending) => println!(
            "  Journal:          interrupted {} (txn {}) — resolved on next open",
            pending.op, pending.txn
        ),
        None => println!("  Journal:          clean"),
    }
    println!("  Pending edits:    {}", report.pending_edits);
    println!("  Tombstones:       {}", report.tombstones);

    println!();
    println!("Indexes:");
    for index in &status.indexes {
        let filters = report
            .filters
            .iter()
            .find(|f| f.index == index.index.directory_name());
        let filter_note = match filters {
            Some(f) => format!("{}/{}", f.segments_with_filter, f.total_segments),
            None => "-".to_string(),
        };
        println!(
            "  {:<10} {:>9}  {:>4} segment(s)  filters {}  {}",
            index.index.directory_name(),
            format_bytes(index.size_bytes),
            index.segment_count,
            filter_note,
            if index.dirty {
                "NEEDS REBUILD"
            } else if report.pending_edits > 0 {
                "updates pending"
            } else {
                "up to date"
            }
        );
    }

    println!();
    if report.integrity.ok {
        println!("Integrity: structure OK (run 'verify --deep' for a full scan)");
    } else {
        println!("Integrity: {} problem(s):", report.integrity.problems.len());
        for (file, problem) in &report.integrity.problems {
            println!("  {file}: {problem}");
        }
        println!("  Run 'chess_browser_cli verify --deep' for details.");
    }
    Ok(())
}

fn run_verify(db_path: &Path, deep: bool, json: bool) -> Result<()> {
    use chess_browser_core::verify_database;

    let report = verify_database(db_path, deep)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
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
        if force {
            for target in [chess_browser_core::DbIndex::Positions, chess_browser_core::DbIndex::Mask] {
                println!("Rebuilding {} index (forced)", target.directory_name());
            }
            attach_rebuild_progress(&mut db);
            let rebuilt = db.reindex_forced_all()?;
            finish_rebuild_progress();
            for target in rebuilt {
                println!("Rebuilt {} index", target.directory_name());
            }
            return Ok(());
        }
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

fn confirm_or_yes(yes: bool, prompt: &str) -> Result<()> {
    if yes {
        return Ok(());
    }
    if !std::io::stdin().is_terminal() {
        return Err(chess_browser_core::ChessBrowserError::Other(
            "refusing to proceed without --yes when stdin is not a terminal".into(),
        ));
    }
    print!("{prompt} [y/N] ");
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    if answer.trim().eq_ignore_ascii_case("y") || answer.trim().eq_ignore_ascii_case("yes") {
        Ok(())
    } else {
        Err(chess_browser_core::ChessBrowserError::Other(
            "aborted by user".into(),
        ))
    }
}

fn run_purge(db_path: &Path, yes: bool) -> Result<()> {
    use chess_browser_core::{Database, DatabaseStatus};

    let status = Database::inspect_status(db_path)?;
    let DatabaseStatus { deleted_games, .. } = &status;
    if *deleted_games == 0 {
        println!("No soft-deleted games; nothing to purge.");
        return Ok(());
    }
    println!(
        "Purging {} soft-deleted game(s) from {}.",
        deleted_games,
        db_path.display()
    );
    println!("This physically rewrites games.dat/games.idx and rebuilds both indexes.");
    confirm_or_yes(yes, "Proceed?")?;

    let mut db = Database::open_writer(db_path.to_path_buf())?;
    attach_rebuild_progress(&mut db);
    let purged = db.purge_deleted()?;
    finish_rebuild_progress();
    println!("Purged {purged} game(s).");
    Ok(())
}

fn run_compact(db_path: &Path) -> Result<()> {
    use chess_browser_core::CompactionReport;

    let mut db = Database::open_writer(db_path.to_path_buf())?;
    let report: CompactionReport = db.compact_indexes(None)?;
    for index in &report.indexes {
        if index.merged {
            println!(
                "  {}: {} segment(s) -> {}, {} -> {}",
                index.name,
                index.segments_before,
                index.segments_after,
                format_bytes(index.bytes_before),
                format_bytes(index.bytes_after)
            );
        } else {
            println!(
                "  {}: already a single segment; nothing to merge",
                index.name
            );
        }
    }
    if report.tombstones_cleared {
        println!("  tombstone list cleared (stale postings pruned)");
    }
    if report.filters_backfilled > 0 {
        println!(
            "  backfilled {} missing key filter(s)",
            report.filters_backfilled
        );
    }
    Ok(())
}

fn run_vacuum(db_path: &Path) -> Result<()> {
    let db = Database::open_writer(db_path.to_path_buf())?;
    let reclaimed = db.vacuum()?;
    println!("Reclaimed {} from metadata.db.", format_bytes(reclaimed));
    Ok(())
}

fn run_set_compression_level(db_path: &Path, level: Option<i32>) -> Result<()> {
    let mut db = Database::open_writer(db_path.to_path_buf())?;
    db.set_compression_level_default(level)?;
    let current = db.compression_level_default()?.unwrap_or(3);
    match level {
        Some(level) => println!(
            "Default compression level for imports set to {level} (1 = fastest/largest, 22 = slowest/smallest)."
        ),
        None => println!(
            "Default compression level for imports reset to the built-in default ({current})."
        ),
    }
    Ok(())
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    let result = match cli.command {
        Command::Import {
            db_path,
            pgn_file,
            compression_level,
            defer_indexes,
        } => run_import(&db_path, pgn_file, compression_level, defer_indexes),
        Command::List { db_path } => run_list(&db_path),
        Command::Show { db_path, id } => run_show(&db_path, id),
        Command::QueryPosition { db_path, fen } => run_query_position(&db_path, fen),
        Command::Book {
            db_path,
            fen,
            limit,
        } => run_book(&db_path, fen, limit),
        Command::QueryMask {
            db_path,
            constraints,
        } => run_query_mask(&db_path, constraints),
        Command::Migrate { db_path, dry_run } => run_migrate(&db_path, dry_run),
        Command::Status { db_path, json } => run_status(&db_path, json),
        Command::Verify {
            db_path,
            deep,
            json,
        } => run_verify(&db_path, deep, json),
        Command::Purge { db_path, yes } => run_purge(&db_path, yes),
        Command::Compact { db_path } => run_compact(&db_path),
        Command::Vacuum { db_path } => run_vacuum(&db_path),
        Command::Reindex {
            db_path,
            index,
            force,
        } => run_reindex(&db_path, index, force),
        Command::SetCompressionLevel { db_path, level } => {
            run_set_compression_level(&db_path, level)
        }
    };

    if let Err(e) = result {
        eprintln!("Error: {e}");
        return ExitCode::from(1);
    }

    ExitCode::SUCCESS
}
