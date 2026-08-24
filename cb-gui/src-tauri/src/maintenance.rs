//! Database maintenance commands backing the properties dialog: migration,
//! integrity verification, index compaction and metadata vacuuming.

use std::path::Path;

use chess_browser_core::{ChessBrowserError, CompactionReport, MigrationOutcome};

use crate::dto::{
    CompactionResultDto, IndexCompactionDto, MigrationReportDto, MigrationResultDto, VerifyFileDto,
    VerifyReportDto,
};
use crate::error::{cmd_error, CommandError};

fn open_writer(path: &str) -> Result<chess_browser_core::Database, ChessBrowserError> {
    chess_browser_core::Database::open_writer(Path::new(path).to_path_buf())
}

async fn spawn<T, F>(work: F) -> Result<T, CommandError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, ChessBrowserError> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
        .map_err(cmd_error)
}

/// Upgrades a legacy database to the current format in place.
#[tauri::command]
pub async fn migrate_database(path: String) -> Result<MigrationResultDto, CommandError> {
    spawn(move || {
        let outcome = chess_browser_core::migrate_database(Path::new(&path))?;
        Ok(match outcome {
            MigrationOutcome::AlreadyCurrent { version } => MigrationResultDto {
                migrated: false,
                from_version: version,
                report: None,
            },
            MigrationOutcome::Migrated(report) => MigrationResultDto {
                migrated: true,
                from_version: report.from_version,
                report: Some(MigrationReportDto {
                    files_scanned: report.files_scanned,
                    game_records_rewritten: report.game_records_rewritten,
                    files_rewritten: report.files_rewritten,
                    bytes_written: report.bytes_written,
                }),
            },
        })
    })
    .await
}

/// Runs an integrity verification pass.
#[tauri::command]
pub async fn verify_database(path: String, deep: bool) -> Result<VerifyReportDto, CommandError> {
    spawn(move || {
        let depth = if deep {
            chess_browser_core::VerifyDepth::Records
        } else {
            chess_browser_core::VerifyDepth::Payloads
        };
        let report = chess_browser_core::verify_database_with(Path::new(&path), depth)?;

        Ok(VerifyReportDto {
            files: report
                .files
                .into_iter()
                .map(|f| VerifyFileDto {
                    path: f.path,
                    ok: f.ok,
                    problem: f.problem,
                })
                .collect(),
            records_checked: report.records_checked,
            idx_entries_checked: report.idx_entries_checked,
        })
    })
    .await
}

fn into_compaction_dto(report: CompactionReport) -> CompactionResultDto {
    CompactionResultDto {
        tombstones_cleared: report.tombstones_cleared,
        indexes: report
            .indexes
            .into_iter()
            .map(|i| IndexCompactionDto {
                name: i.name,
                segments_before: i.segments_before,
                segments_after: i.segments_after,
                bytes_before: i.bytes_before,
                bytes_after: i.bytes_after,
                merged: i.merged,
            })
            .collect(),
    }
}

/// Forces a merge of every index segment, pruning stale postings.
#[tauri::command]
pub async fn compact_database(path: String) -> Result<CompactionResultDto, CommandError> {
    spawn(move || {
        let report = open_writer(&path)?.compact_indexes(None)?;
        Ok(into_compaction_dto(report))
    })
    .await
}

/// Reclaims free space inside `metadata.db`; returns bytes reclaimed.
#[tauri::command]
pub async fn vacuum_database(path: String) -> Result<u64, CommandError> {
    spawn(move || {
        let db = open_writer(&path)?;
        db.vacuum()
    })
    .await
}
