//! Inspection and storage upkeep: health/status reports, deferred import
//! finalization, index compaction and vacuum.

use super::*;

/// One row of the source-attribution ledger (see
/// [`Database::source_ledger`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceLedgerEntry {
    /// Registry key of the source (xxh3-64 of the file bytes for PGN/CBH
    /// sources, the seeded identity-set digest for cbdb sources).
    pub file_hash: u64,
    /// Games the source contributed (committed games only).
    pub expected: u64,
    /// True when the last import that registered the source was cancelled
    /// before completion.
    pub partial: bool,
}

impl Database {
    pub fn game_count(&self) -> Result<u32> {
        self.storage.game_count()
    }

    pub fn imported_files(&self) -> &HashMap<u64, Option<PathBuf>> {
        &self.ingested_files
    }

    /// The source-attribution ledger: tracked game counts and partial
    /// flags per registered source hash. Read-only; works on reader
    /// handles. Transfer jobs read a forwarding database's ledger to
    /// propagate provenance (paths come from [`Self::imported_files`]).
    pub fn source_ledger(&self) -> Result<Vec<SourceLedgerEntry>> {
        Ok(self
            .metadata_db
            .source_ownership_counts()?
            .into_iter()
            .map(|(file_hash, _live, _restorable, expected, partial)| SourceLedgerEntry {
                file_hash,
                expected: expected.unwrap_or(0),
                partial,
            })
            .collect())
    }

    /// Health report for a database directory, assembled from the filesystem
    /// and metadata store without opening the CBDB files. Safe on databases
    /// whose format version differs from this build — `format_version` tells
    /// the caller whether a migration applies. Registered source paths are
    /// never stat'd: presence comes entirely from the attribution ledger.
    pub fn inspect_status(db_path: &Path) -> Result<DatabaseStatus> {
        let format_version = crate::migration::detect_format_version(db_path)?;
        let game_count = Self::game_count_on_disk(db_path)?;

        let metadata = if db_path.join("metadata.db").is_file() {
            Some(MetadataDb::open_existing(db_path)?)
        } else {
            None
        };
        let deleted_games = match &metadata {
            Some(db) => db.deleted_ids()?.len() as u64,
            None => 0,
        };
        let source_counts = match &metadata {
            Some(db) => db.source_ownership_counts()?,
            None => Vec::new(),
        };

        let imported_files = Self::imported_files_on_disk(db_path, &source_counts)?;

        let mut indexes = Vec::with_capacity(2);
        for index in [DbIndex::Positions, DbIndex::Mask] {
            let dir = db_path.join(index.directory_name());
            indexes.push(IndexStatus {
                index,
                size_bytes: if dir.is_dir() {
                    crate::storage::dir_size(&dir)
                } else {
                    0
                },
                segment_count: PositionIndex::segment_count_on_disk(&dir),
                dirty: Self::index_is_dirty(db_path, index.to_kind()),
            });
        }

        Ok(DatabaseStatus {
            format_version,
            components: Self::component_versions_on_disk(db_path)?,
            game_count,
            deleted_games,
            imported_files,
            total_size_bytes: crate::storage::dir_size(db_path),
            indexes,
            compression_level_default: match &metadata {
                Some(db) => db
                    .db_setting(crate::metadata_db::DB_SETTING_COMPRESSION_LEVEL)?
                    .and_then(|value| value.parse::<i32>().ok())
                    .filter(|level| (1..=22).contains(level))
                    .unwrap_or(crate::storage::DEFAULT_ZSTD_LEVEL),
                None => crate::storage::DEFAULT_ZSTD_LEVEL,
            },
        })
    }

    /// Collects `(component name, version)` pairs from every header-bearing
    /// file. Pre-v4 databases return an empty list.
    fn component_versions_on_disk(db_path: &Path) -> Result<Vec<(String, u16)>> {
        use std::io::Read;
        let mut versions: std::collections::BTreeMap<u16, u16> = Default::default();
        let mut consider = |path: &Path| -> Result<()> {
            if !path.is_file() {
                return Ok(());
            }
            let mut file = File::open(path)?;
            let mut magic = [0u8; 4];
            if file.read_exact(&mut magic).is_err() || magic != crate::format::MAGIC {
                return Ok(());
            }
            let mut rest = [0u8; crate::format::HEADER_SIZE - 4];
            if file.read_exact(&mut rest).is_err() {
                return Ok(()); // legacy header or truncated
            }
            let mut header = [0u8; crate::format::HEADER_SIZE];
            header[0..4].copy_from_slice(&magic);
            header[4..].copy_from_slice(&rest);
            let epoch = u16::from_le_bytes(rest[0..2].try_into().unwrap());
            let header_size = u16::from_le_bytes(rest[6..8].try_into().unwrap());
            if epoch != crate::format::LAYOUT_EPOCH
                || header_size != crate::format::HEADER_SIZE as u16
            {
                return Ok(()); // legacy flat header
            }
            let component = u16::from_le_bytes(rest[2..4].try_into().unwrap());
            let version = u16::from_le_bytes(rest[4..6].try_into().unwrap());
            versions
                .entry(component)
                .and_modify(|v| *v = (*v).min(version))
                .or_insert(version);
            Ok(())
        };
        for name in ["games.dat", "games.idx"] {
            consider(&db_path.join(name))?;
        }
        for dir in ["positions", "mask"] {
            if let Ok(entries) = std::fs::read_dir(db_path.join(dir)) {
                for entry in entries.filter_map(std::result::Result::ok) {
                    let path = entry.path();
                    if path.extension().and_then(|e| e.to_str()) == Some("dat") {
                        consider(&path)?;
                    }
                }
            }
        }
        Ok(versions
            .into_iter()
            .map(|(id, version)| (crate::format::component::name(id).to_string(), version))
            .collect())
    }

    /// The board-search indexes that a dirty marker currently flags as stale.
    fn game_count_on_disk(db_path: &Path) -> Result<u64> {
        use std::io::Read;
        let idx_path = db_path.join("games.idx");
        if !idx_path.exists() {
            return Ok(0);
        }
        let len = std::fs::metadata(&idx_path)?.len();
        if len == 0 {
            return Ok(0);
        }
        // Current indexes carry the 32-byte component header; legacy ones
        // (pre-migration) are bare entry streams without any magic.
        let mut f = std::fs::File::open(&idx_path)?;
        let mut magic = [0u8; 4];
        f.read_exact(&mut magic)?;
        let header_len = if magic == crate::format::MAGIC {
            crate::format::HEADER_SIZE as u64
        } else {
            0
        };
        Ok(len.saturating_sub(header_len) / crate::storage::IDX_ENTRY_SIZE)
    }

    fn imported_files_on_disk(
        db_path: &Path,
        source_counts: &[crate::metadata_db::SourceCountsRow],
    ) -> Result<Vec<ImportedFileInfo>> {
        // Attribution ledger counts by file hash. Counts for hashes without
        // a registry entry (registry line lost or hand-edited) have no row
        // to attach to and are ignored.
        let counts: HashMap<u64, (u64, u64, Option<u64>, bool)> = source_counts
            .iter()
            .map(|&(hash, live, restorable, expected, partial)| {
                (hash, (live, restorable, expected, partial))
            })
            .collect();
        let registry = Self::load_file_registry(db_path)?;
        let files: Vec<ImportedFileInfo> = registry
            .files
            .into_iter()
            .map(|(file_hash, path)| {
                let presence =
                    counts
                        .get(&file_hash)
                        .map(|&(live, restorable, expected, partial)| {
                            let missing = expected
                                .map(|expected| expected.saturating_sub(live + restorable))
                                .unwrap_or(0);
                            SourcePresence {
                                expected,
                                live,
                                restorable,
                                missing,
                                partial,
                            }
                        });
                ImportedFileInfo {
                    file_hash,
                    path: path.unwrap_or_default(),
                    presence,
                }
            })
            .collect();
        let mut files = files;
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(files)
    }

    /// Segment count of each board-search index, `[positions, mask]`. More
    /// than one means [`Self::compact_indexes`] has work to do.
    pub fn index_segment_counts(&self) -> [usize; 2] {
        [
            self.position_index.segment_count(),
            self.mask_index.segment_count(),
        ]
    }

    /// Compacts both position indexes once all batches have been appended.
    /// Should be called once at the end of a multi-file import (or when the
    /// user cancels — it still compacts whatever was already committed).
    pub fn finish_import(&mut self, cancel: Option<&AtomicBool>) -> Result<()> {
        self.ensure_writable()?;
        const MAX_SEGMENTS: usize = 128;
        let tombstones = crate::index_maintenance::tombstone_map(&self.path)?;
        let skip = tombstones.as_ref();
        let mut merged_any = false;
        if self.position_index.segment_count() > MAX_SEGMENTS {
            if let Err(error) = self.position_index.compact(cancel, skip) {
                self.mark_indexes_dirty()?;
                return Err(error);
            }
            merged_any = true;
        }
        if self.mask_index.segment_count() > MAX_SEGMENTS {
            if let Err(error) = self.mask_index.compact(cancel, skip) {
                self.mark_indexes_dirty()?;
                return Err(error);
            }
            merged_any = true;
        }
        // Tombstoned postings were physically removed from every rewritten
        // segment; the tombstone list is no longer needed.
        if merged_any {
            crate::index_maintenance::remove_list(
                &self.path,
                crate::index_maintenance::TOMBSTONES_FILE,
            );
        }
        // Background maintenance: segments written by older builds may lack
        // their key filters; queries treat a missing filter as permissive.
        self.position_index.backfill_filters()?;
        self.mask_index.backfill_filters()?;
        Ok(())
    }

    /// Forces a merge of every segment in both board-search indexes,
    /// regardless of the import-time compaction thresholds. Tombstoned
    /// postings (from incrementally maintained edits) are physically pruned
    /// during the merge; when anything was rewritten the tombstone list is
    /// cleared.
    ///
    /// Single-segment indexes cannot be compacted further by merging; use
    /// [`Database::reindex_forced`] for a from-scratch rebuild in that case.
    pub fn compact_indexes(&mut self, cancel: Option<&AtomicBool>) -> Result<CompactionReport> {
        self.compact_indexes_with_progress(cancel, None)
    }

    /// Like [`Self::compact_indexes`] but reports merge progress per index as
    /// [`OperationProgress`] updates (`stage = "merge"`).
    pub fn compact_indexes_with_progress(
        &mut self,
        cancel: Option<&AtomicBool>,
        mut progress: Option<&mut dyn FnMut(OperationProgress)>,
    ) -> Result<CompactionReport> {
        self.ensure_writable()?;
        let tombstones = crate::index_maintenance::tombstone_map(&self.path)?;
        let skip = tombstones.as_ref();

        let mut indexes = Vec::new();
        let mut merged_any = false;

        let db_path = self.path.clone();

        // Compacts one index, reporting merge progress through `progress`.
        macro_rules! compact_one {
            ($index:expr, $db_index:expr) => {{
                let name = $db_index.directory_name().to_string();
                let dir = db_path.join($db_index.directory_name());
                let segments_before = $index.segment_count();
                let bytes_before = crate::storage::dir_size(&dir);
                let mut mapper = |keys_done: u64, keys_total: u64| {
                    if let Some(sink) = progress.as_deref_mut() {
                        sink(
                            OperationProgress::new("merge", format!("Merging {}", name))
                                .with_counts(keys_done, Some(keys_total)),
                        );
                    }
                };
                let merged = match $index.compact_with_progress(cancel, skip, Some(&mut mapper)) {
                    Ok(merged) => merged,
                    // A cancelled merge deletes only its own partial output;
                    // the old segments and manifest are untouched and still
                    // valid, so the index must not be thrown away for it.
                    Err(error) if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) => {
                        return Err(error);
                    }
                    Err(error) => {
                        Self::write_index_dirty_marker(&db_path, IndexKind::Exact)?;
                        Self::write_index_dirty_marker(&db_path, IndexKind::Mask)?;
                        return Err(error);
                    }
                };
                IndexCompactionReport {
                    name,
                    segments_before,
                    segments_after: $index.segment_count(),
                    bytes_before,
                    bytes_after: crate::storage::dir_size(&dir),
                    merged,
                }
            }};
        }

        indexes.push(compact_one!(self.position_index, DbIndex::Positions));
        merged_any |= indexes[0].merged;
        indexes.push(compact_one!(self.mask_index, DbIndex::Mask));
        merged_any |= indexes[1].merged;

        let tombstones_cleared = if merged_any && tombstones.is_some_and(|m| !m.is_empty()) {
            crate::index_maintenance::remove_list(
                &self.path,
                crate::index_maintenance::TOMBSTONES_FILE,
            );
            true
        } else {
            false
        };

        // Regenerate any key filters missing from older segments so queries
        // keep their cheap absence proofs.
        let filters_backfilled =
            self.position_index.backfill_filters()? + self.mask_index.backfill_filters()?;

        Ok(CompactionReport {
            indexes,
            tombstones_cleared,
            filters_backfilled,
        })
    }

    /// Reclaims free pages inside `metadata.db`. Returns the bytes reclaimed
    /// (an approximation while SQLite's WAL files are involved).
    pub fn vacuum(&self) -> Result<u64> {
        self.vacuum_with_cancel(None)
    }

    /// Like [`Self::vacuum`] but aborts cleanly when `cancel` is set.
    pub fn vacuum_with_cancel(&self, cancel: Option<Arc<AtomicBool>>) -> Result<u64> {
        self.ensure_writable()?;
        let size = |name: &str| {
            std::fs::metadata(self.path.join(name))
                .map(|m| m.len())
                .unwrap_or(0)
        };
        let before = size("metadata.db") + size("metadata.db-wal") + size("metadata.db-shm");
        self.metadata_db.vacuum_with_cancel(cancel)?;
        let after = size("metadata.db") + size("metadata.db-wal") + size("metadata.db-shm");
        Ok(before.saturating_sub(after))
    }
}

