use std::path::Path;

use chess_browser_core::{
    MigrationOutcome, Result, maintenance_report, migrate_database, migrate_dry_run,
    verify_database,
};

use crate::output::format_bytes;

/// One line of `status` output per ingested source: how many of its games
/// are still live, plus deleted/missing counts (reimport restores them).
/// Presence comes from the database's attribution ledger; source files are
/// never stat'd.
fn describe_imported_file(file: &chess_browser_core::ImportedFileInfo) -> String {
    let name = file
        .path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| file.path.display().to_string());
    let not_tracked = || format!("{name} — presence not tracked (reimport to track)");
    match &file.presence {
        Some(presence) if presence.partial => {
            let mut detail = format!(
                "{name} — partial import ({}/{} committed, cancelled) — reimport to finish",
                presence.live,
                presence.expected.unwrap_or(0)
            );
            if presence.restorable > 0 {
                detail.push_str(&format!(", {} deleted", presence.restorable));
            }
            if presence.missing > 0 {
                detail.push_str(&format!(", {} missing", presence.missing));
            }
            detail
        }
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
    }
}

pub(crate) fn run_migrate(db_path: &Path, dry_run_flag: bool) -> Result<()> {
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

pub(crate) fn run_status(db_path: &Path, json: bool) -> Result<()> {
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
    for file in &status.imported_files {
        println!("  {}", describe_imported_file(file));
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

pub(crate) fn run_verify(db_path: &Path, deep: bool, json: bool) -> Result<()> {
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
