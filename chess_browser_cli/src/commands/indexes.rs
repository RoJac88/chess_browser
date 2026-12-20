use std::path::Path;

use chess_browser_core::{CompactionReport, Database, DatabaseStatus, Result};

use crate::cli::IndexArg;
use crate::output::format_bytes;
use crate::progress::{attach_rebuild_progress, confirm_or_yes, finish_rebuild_progress};

fn index_arg_to_db_index(index: IndexArg) -> chess_browser_core::DbIndex {
    match index {
        IndexArg::Positions => chess_browser_core::DbIndex::Positions,
        IndexArg::Mask => chess_browser_core::DbIndex::Mask,
    }
}

/// Merges the segments a rebuild or purge just flushed (one per flush, so
/// hundreds on large databases), which every exact lookup would otherwise
/// probe. Best effort: the rebuilt index is complete either way.
fn compact_after_rebuild(db: &mut Database) {
    let segments_before = db.index_segment_counts();
    if segments_before.iter().all(|&count| count <= 1) {
        return;
    }
    println!("Compacting indexes");
    if let Err(error) = db.compact_indexes(None) {
        eprintln!("warning: index compaction failed ({error}); run `compact` to retry");
    }
}

pub(crate) fn run_reindex(db_path: &Path, index: Option<IndexArg>, force: bool) -> Result<()> {
    let mut db = Database::open_writer(db_path.to_path_buf())?;

    let Some(index) = index else {
        if force {
            for target in [
                chess_browser_core::DbIndex::Positions,
                chess_browser_core::DbIndex::Mask,
            ] {
                println!("Rebuilding {} index (forced)", target.directory_name());
            }
            attach_rebuild_progress(&mut db);
            let rebuilt = db.reindex_forced_all()?;
            finish_rebuild_progress();
            for target in rebuilt {
                println!("Rebuilt {} index", target.directory_name());
            }
            compact_after_rebuild(&mut db);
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
        compact_after_rebuild(&mut db);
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
    compact_after_rebuild(&mut db);
    Ok(())
}

pub(crate) fn run_purge(db_path: &Path, yes: bool) -> Result<()> {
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
    compact_after_rebuild(&mut db);
    Ok(())
}

pub(crate) fn run_compact(db_path: &Path) -> Result<()> {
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

pub(crate) fn run_vacuum(db_path: &Path) -> Result<()> {
    let db = Database::open_writer(db_path.to_path_buf())?;
    let reclaimed = db.vacuum()?;
    println!("Reclaimed {} from metadata.db.", format_bytes(reclaimed));
    Ok(())
}

pub(crate) fn run_set_compression_level(db_path: &Path, level: Option<i32>) -> Result<()> {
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
