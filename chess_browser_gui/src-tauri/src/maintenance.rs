//! Shared helpers for database maintenance operations. The interactive
//! commands were replaced by the background task system (`tasks.rs`); this
//! module keeps the DTO mapping used by maintenance task workers.

use std::path::Path;

use chess_browser_core::{ChessBrowserError, CompactionReport};

use crate::dto::{CompactionResultDto, IndexCompactionDto};

pub(crate) fn open_writer(path: &str) -> Result<chess_browser_core::Database, ChessBrowserError> {
    chess_browser_core::Database::open_writer(Path::new(path).to_path_buf())
}

/// Maps a core compaction report to its IPC representation.
pub(crate) fn into_compaction_dto(report: CompactionReport) -> CompactionResultDto {
    CompactionResultDto {
        tombstones_cleared: report.tombstones_cleared,
        filters_backfilled: report.filters_backfilled,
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
