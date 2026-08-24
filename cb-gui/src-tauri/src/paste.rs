use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use chess_browser_core::{CbdbGameId, Database, ImportPhase, ImportProgress, PgnDatabase};
use tauri::Emitter;

use crate::dto::{
    CopyGamesPgnDto, GamesChangedDto, ImportProgressDto, IngestReportDto, PasteOutcomeDto,
    PasteResolveDto, PasteSourceDto, PasteSourcesDto, TransferInspectionDto, TransferSourceDto,
};
use crate::error::{cmd_error, paste_error, CommandError};

pub(crate) fn phase_work(phase: ImportPhase, completed: u64, file_games: u64) -> u64 {
    let file_total = file_games.saturating_mul(2).saturating_add(1);
    match phase {
        ImportPhase::Opening => 0,
        ImportPhase::Parsing => completed.min(file_games),
        ImportPhase::Persisting => file_games
            .saturating_add(completed.min(file_games.saturating_add(1)))
            .min(file_total),
        ImportPhase::Completed => file_total,
    }
}

fn transfer_progress(
    file_index: usize,
    total_files: usize,
    file: String,
    phase: &str,
    completed: u64,
    total: Option<u64>,
    completed_work: u64,
    total_work: u64,
    games_added: u32,
    games_restored: u32,
    games_skipped: u32,
    error_count: usize,
) -> ImportProgressDto {
    ImportProgressDto {
        phase: phase.to_string(),
        file_index,
        total_files,
        file,
        completed,
        total,
        completed_work,
        total_work,
        games_added,
        games_restored,
        games_skipped,
        error_count,
        errors: Vec::new(),
        error: None,
    }
}

fn transfer_progress_from_core(
    file_index: usize,
    total_files: usize,
    file: String,
    progress: ImportProgress,
    file_games: u64,
    work_offset: u64,
    operation_total: u64,
) -> ImportProgressDto {
    let phase = match progress.phase {
        ImportPhase::Opening => "opening",
        ImportPhase::Parsing => "parsing",
        ImportPhase::Persisting => "persisting",
        ImportPhase::Completed => "completed",
    };
    transfer_progress(
        file_index,
        total_files,
        file,
        phase,
        progress.completed,
        progress.total,
        work_offset + phase_work(progress.phase, progress.completed, file_games),
        operation_total,
        progress.games_added,
        progress.games_restored,
        progress.games_skipped,
        progress.errors,
    )
}

fn extract_game_texts(path: &str, format: &str, ids: &[u32]) -> Result<Vec<String>, CommandError> {
    if format == "pgn" {
        let db = PgnDatabase::open_existing(Path::new(path)).map_err(cmd_error)?;
        Ok(db.raw_games_text(ids))
    } else {
        let db = Database::open_existing(Path::new(path).to_path_buf()).map_err(cmd_error)?;
        let game_ids = ids.iter().copied().map(CbdbGameId).collect::<Vec<_>>();
        Ok(db
            .game_pgn_texts(&game_ids)
            .map_err(cmd_error)?
            .into_iter()
            .map(|text| text.trim_end().to_string())
            .collect())
    }
}

/// Above this game count copies skip the system clipboard entirely and stream
/// straight into the app clipboard file (~8 MB of PGN at typical game sizes).
const COPY_SYSTEM_CLIPBOARD_MAX_GAMES: usize = 8000;
/// Games extracted per batch while streaming; bounds peak memory per step.
const EXPORT_BATCH_SIZE: usize = 256;

/// Streams each selected game's PGN text through `sink` in bounded batches,
/// returning the number of games emitted. Never materializes the full text.
fn for_each_game_text<F>(
    path: &str,
    format: &str,
    ids: &[u32],
    mut sink: F,
) -> Result<usize, CommandError>
where
    F: FnMut(&str) -> Result<(), CommandError>,
{
    if format == "pgn" {
        let db = PgnDatabase::open_existing(Path::new(path)).map_err(cmd_error)?;
        let mut count = 0usize;
        for chunk in ids.chunks(EXPORT_BATCH_SIZE) {
            for text in db.raw_games_text(chunk) {
                sink(text.trim_end())?;
                count += 1;
            }
        }
        Ok(count)
    } else {
        let db = Database::open_existing(Path::new(path).to_path_buf()).map_err(cmd_error)?;
        let mut count = 0usize;
        for chunk in ids.chunks(EXPORT_BATCH_SIZE) {
            let game_ids = chunk.iter().copied().map(CbdbGameId).collect::<Vec<_>>();
            for text in db.game_pgn_texts(&game_ids).map_err(cmd_error)? {
                sink(text.trim_end())?;
                count += 1;
            }
        }
        Ok(count)
    }
}

fn extract_transfer_texts(
    app: &tauri::AppHandle,
    source_kind: &str,
    source_path: &str,
    source_pane: Option<&str>,
    ids: &[u32],
) -> Result<Vec<String>, CommandError> {
    match source_kind {
        "clipboard" => {
            let text = if source_pane == Some(crate::clipboard::PANE_SCRATCH) {
                let db = crate::clipboard::open_scratch_pane(app)?;
                return Ok(db.raw_games_text(ids));
            } else {
                crate::clipboard::read_os_clipboard_blocking()
            };
            let (db, snapshot) = crate::clipboard::open_system_pane(app, &text)?;
            let result = db.raw_games_text(ids);
            let _ = std::fs::remove_file(snapshot);
            Ok(result)
        }
        "pgn" | "chess_browser" => extract_game_texts(source_path, source_kind, ids),
        _ => Err(CommandError::new(
            "invalid_transfer",
            "Unsupported game transfer source",
        )),
    }
}

fn resolve_transfer_ids(
    app: &tauri::AppHandle,
    source: &TransferSourceDto,
) -> Result<Vec<u32>, CommandError> {
    if !source.all_games && source.selector.is_none() {
        return Ok(source.source_ids.clone());
    }
    match source.source_kind.as_str() {
        "chess_browser" => {
            let mut db = Database::open_existing(Path::new(&source.source_path).to_path_buf())
                .map_err(cmd_error)?;
            if let Some(selector) = &source.selector {
                let ids = selector.resolve_ids(&mut db).map_err(cmd_error)?;
                return Ok(ids.into_iter().map(|id| id.0).collect());
            }
            Ok(db
                .list_games()
                .map_err(cmd_error)?
                .into_iter()
                .filter(|g| !g.deleted)
                .map(|g| g.id.0)
                .collect())
        }
        "pgn" => Ok(PgnDatabase::open_existing(Path::new(&source.source_path))
            .map_err(cmd_error)?
            .list_games()
            .into_iter()
            .map(|g| g.id.0)
            .collect()),
        "clipboard" => {
            if source.source_pane.as_deref() == Some(crate::clipboard::PANE_SCRATCH) {
                Ok(crate::clipboard::open_scratch_pane(app)?
                    .list_games()
                    .into_iter()
                    .map(|g| g.id.0)
                    .collect())
            } else {
                let text = crate::clipboard::read_os_clipboard_blocking();
                let (db, snapshot) = crate::clipboard::open_system_pane(app, &text)?;
                let ids = db.list_games().into_iter().map(|g| g.id.0).collect();
                let _ = std::fs::remove_file(snapshot);
                Ok(ids)
            }
        }
        _ => Err(CommandError::new(
            "invalid_transfer",
            "Unsupported game transfer source",
        )),
    }
}

type PgnSourceCache = HashMap<String, PgnDatabase>;

fn resolve_transfer_ids_cached(
    app: &tauri::AppHandle,
    source: &TransferSourceDto,
    pgn_cache: &mut PgnSourceCache,
) -> Result<Vec<u32>, CommandError> {
    if !source.all_games && source.selector.is_none() {
        return Ok(source.source_ids.clone());
    }
    match source.source_kind.as_str() {
        "chess_browser" => {
            let mut db = Database::open_existing(Path::new(&source.source_path).to_path_buf())
                .map_err(cmd_error)?;
            if let Some(selector) = &source.selector {
                let ids = selector.resolve_ids(&mut db).map_err(cmd_error)?;
                return Ok(ids.into_iter().map(|id| id.0).collect());
            }
            Ok(db
                .list_games()
                .map_err(cmd_error)?
                .into_iter()
                .filter(|g| !g.deleted)
                .map(|g| g.id.0)
                .collect())
        }
        "pgn" => {
            let db =
                PgnDatabase::open_existing(Path::new(&source.source_path)).map_err(cmd_error)?;
            let ids = db.list_games().into_iter().map(|g| g.id.0).collect();
            pgn_cache.insert(source.source_path.clone(), db);
            Ok(ids)
        }
        "clipboard" => {
            if source.source_pane.as_deref() == Some(crate::clipboard::PANE_SCRATCH) {
                Ok(crate::clipboard::open_scratch_pane(app)?
                    .list_games()
                    .into_iter()
                    .map(|g| g.id.0)
                    .collect())
            } else {
                let text = crate::clipboard::read_os_clipboard_blocking();
                let (db, snapshot) = crate::clipboard::open_system_pane(app, &text)?;
                let ids = db.list_games().into_iter().map(|g| g.id.0).collect();
                let _ = std::fs::remove_file(snapshot);
                Ok(ids)
            }
        }
        _ => Err(CommandError::new(
            "invalid_transfer",
            "Unsupported game transfer source",
        )),
    }
}

fn extract_transfer_texts_cached(
    app: &tauri::AppHandle,
    source_kind: &str,
    source_path: &str,
    source_pane: Option<&str>,
    ids: &[u32],
    pgn_cache: &PgnSourceCache,
) -> Result<Vec<String>, CommandError> {
    match source_kind {
        "pgn" => {
            if let Some(db) = pgn_cache.get(source_path) {
                Ok(db.raw_games_text(ids))
            } else {
                extract_game_texts(source_path, source_kind, ids)
            }
        }
        "chess_browser" => extract_game_texts(source_path, source_kind, ids),
        "clipboard" => extract_transfer_texts(app, source_kind, source_path, source_pane, ids),
        _ => Err(CommandError::new(
            "invalid_transfer",
            "Unsupported game transfer source",
        )),
    }
}

pub fn ingest_pgn_blocking(
    path: &str,
    format: &str,
    pgn: &str,
) -> Result<IngestReportDto, CommandError> {
    ingest_pgn_blocking_with_progress(path, format, pgn, |_| Ok(()))
}

pub fn ingest_pgn_blocking_with_progress<F>(
    path: &str,
    format: &str,
    pgn: &str,
    mut on_progress: F,
) -> Result<IngestReportDto, CommandError>
where
    F: FnMut(ImportProgress) -> Result<(), CommandError>,
{
    if format == "pgn" {
        on_progress(ImportProgress {
            file: PathBuf::from(path),
            phase: ImportPhase::Opening,
            completed: 0,
            total: None,
            games_added: 0,
            games_restored: 0,
            games_skipped: 0,
            errors: 0,
        })?;
        let mut db = PgnDatabase::open(Path::new(path)).map_err(cmd_error)?;
        let (added, errors) = db.append_pgn_text(pgn).map_err(cmd_error)?;
        on_progress(ImportProgress {
            file: PathBuf::from(path),
            phase: ImportPhase::Completed,
            completed: 1,
            total: Some(1),
            games_added: added,
            games_restored: 0,
            games_skipped: 0,
            errors: errors.len(),
        })?;
        Ok(IngestReportDto {
            file: path.to_string(),
            games_added: added,
            games_restored: 0,
            games_skipped: 0,
            errors,
            error: None,
        })
    } else {
        let mut db = Database::open_existing(Path::new(path).to_path_buf()).map_err(cmd_error)?;
        let report = db
            .ingest_pgn_text_with_progress(pgn, PathBuf::from("Clipboard"), |progress| {
                on_progress(progress).map_err(|_| {
                    chess_browser_core::ChessBrowserError::Other(
                        "Import progress channel closed".into(),
                    )
                })
            })
            .map_err(cmd_error)?;
        Ok(IngestReportDto {
            file: report.file.to_string_lossy().to_string(),
            games_added: report.games_added,
            games_restored: report.games_restored,
            games_skipped: report.games_skipped,
            errors: report.errors,
            error: None,
        })
    }
}

pub fn finalize_ingest(
    state: &tauri::State<'_, crate::AppState>,
    app: &tauri::AppHandle,
    path: &str,
    dto: IngestReportDto,
) -> IngestReportDto {
    let _ = app.emit(
        "games-changed",
        GamesChangedDto {
            path: path.to_string(),
        },
    );
    dto
}

#[tauri::command]
pub async fn copy_game_pgn(
    path: String,
    format: String,
    new_game: bool,
    req: crate::dto::CopyGameRequest,
) -> Result<String, CommandError> {
    let copy_path = path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let raw_tags: Vec<(String, String)> = if format == "pgn" && !new_game {
            PgnDatabase::open(Path::new(&copy_path).to_path_buf())
                .map_err(cmd_error)?
                .get_game_edit(req.game_id)
                .map(|edit| edit.raw_tags)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let tags = req.tags.into_tags();
        let initial_comment = req.initial_comment.clone();
        let annotations = chess_browser_core::AnnotatedGame {
            initial_comment: initial_comment.clone(),
            initial_tags: req.initial_tags,
            moves: req.annotations,
        };
        chess_browser_core::serialize_buffer_to_pgn(
            &raw_tags,
            &tags,
            &req.initial_fen,
            initial_comment.as_deref(),
            &annotations,
        )
        .map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
}

#[tauri::command]
pub async fn apply_paste_game(
    state: tauri::State<'_, crate::AppState>,
    req: crate::dto::PasteGameRequest,
) -> Result<PasteOutcomeDto, CommandError> {
    state.bump_generation();
    tauri::async_runtime::spawn_blocking(move || {
        let buffer = chess_browser_core::AnnotatedGame {
            initial_comment: req.initial_comment,
            initial_tags: req.initial_tags,
            moves: req.annotations,
        };
        let tags = req.tags.into_tags();
        let pasted = chess_browser_core::parse_pgn_text(&req.pgn).map_err(paste_error)?;
        let outcome = chess_browser_core::apply_paste(chess_browser_core::PasteRequest {
            game_id: req.game_id,
            buffer_annotations: &buffer,
            buffer_tags: &tags,
            buffer_initial_fen: &req.initial_fen,
            pasted,
            mode: chess_browser_core::PasteMode::from_opt(req.mode.as_deref()),
        })
        .map_err(cmd_error)?;
        Ok(match outcome {
            chess_browser_core::PasteOutcome::Applied { data } => PasteOutcomeDto::Applied { data },
            chess_browser_core::PasteOutcome::Conflict {
                ply,
                buffer_san,
                pasted_san,
                can_insert_variation,
            } => PasteOutcomeDto::Conflict {
                ply,
                buffer_san,
                pasted_san,
                can_insert_variation,
            },
        })
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
}

#[tauri::command]
pub async fn copy_games_pgn(
    path: String,
    format: String,
    selector: crate::dto::GameSelectorDto,
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::AppState>,
) -> Result<CopyGamesPgnDto, CommandError> {
    let resolve_path = path.clone();
    let ids = tauri::async_runtime::spawn_blocking(move || {
        let mut db =
            Database::open_existing(Path::new(&resolve_path).to_path_buf()).map_err(cmd_error)?;
        selector
            .resolve_ids(&mut db)
            .map(|list| list.into_iter().map(|id| id.0).collect::<Vec<u32>>())
            .map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;

    if ids.is_empty() {
        return Ok(CopyGamesPgnDto {
            bytes: 0,
            count: 0,
            destination: "scratch".to_string(),
        });
    }

    // Small selections keep the verified system-clipboard flow; large ones
    // stream straight into the app clipboard so memory stays bounded.
    if ids.len() <= COPY_SYSTEM_CLIPBOARD_MAX_GAMES {
        let extract_path = path.clone();
        let text = tauri::async_runtime::spawn_blocking(move || {
            let mut joined = String::new();
            for_each_game_text(&extract_path, &format, &ids, |part| {
                if !joined.is_empty() {
                    joined.push_str("\n\n");
                }
                joined.push_str(part);
                Ok(())
            })
            .map(|count| (joined, count))
        })
        .await
        .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;

        let (text, count) = text;
        if count == 0 {
            return Ok(CopyGamesPgnDto {
                bytes: 0,
                count: 0,
                destination: "scratch".to_string(),
            });
        }

        let verify_text = text.clone();
        let verified_fut = tauri::async_runtime::spawn_blocking(move || {
            crate::clipboard::system_clipboard_write_verified(&verify_text)
        });
        let verified =
            match tokio::time::timeout(std::time::Duration::from_secs(3), verified_fut).await {
                Ok(Ok(v)) => v,
                _ => false,
            };
        if verified {
            crate::clipboard::clear_scratch(&state);
            return Ok(CopyGamesPgnDto {
                bytes: text.len(),
                count,
                destination: "system".to_string(),
            });
        }

        let scratch_path = crate::clipboard::scratch_file_path(&app)?;
        if let Some(parent) = scratch_path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                CommandError::new("io_error", format!("Failed to create app data dir: {e}"))
            })?;
        }
        fs::write(&scratch_path, &text).map_err(|e| {
            CommandError::new("io_error", format!("Failed to write app clipboard: {e}"))
        })?;
        *state.pgn_clipboard.lock().unwrap() =
            Some(crate::clipboard::PgnClipboardSlot { path: scratch_path });
        return Ok(CopyGamesPgnDto {
            bytes: text.len(),
            count,
            destination: "scratch".to_string(),
        });
    }

    // Streaming path: write batches to the app clipboard file.
    let stream_path = path.clone();
    let stream_app = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut bytes = 0usize;
        let mut first = true;
        let scratch_path = crate::clipboard::scratch_file_path(&stream_app)?;
        if let Some(parent) = scratch_path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                CommandError::new("io_error", format!("Failed to create app data dir: {e}"))
            })?;
        }
        use std::io::Write;
        let file = fs::File::create(&scratch_path).map_err(|e| {
            CommandError::new("io_error", format!("Failed to open app clipboard: {e}"))
        })?;
        let mut writer = std::io::BufWriter::with_capacity(1 << 20, file);
        let count = for_each_game_text(&stream_path, &format, &ids, |text| {
            if !first {
                writer
                    .write_all(b"\n\n")
                    .map_err(|e| CommandError::new("io_error", e.to_string()))?;
            }
            first = false;
            writer
                .write_all(text.as_bytes())
                .map_err(|e| CommandError::new("io_error", e.to_string()))?;
            bytes += text.len();
            Ok(())
        })?;
        writer
            .flush()
            .map_err(|e| CommandError::new("io_error", e.to_string()))?;
        Ok(CopyGamesPgnDto {
            bytes,
            count,
            destination: "scratch".to_string(),
        })
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;

    let scratch_slot_path = crate::clipboard::scratch_file_path(&app)?;
    *state.pgn_clipboard.lock().unwrap() = Some(crate::clipboard::PgnClipboardSlot {
        path: scratch_slot_path,
    });
    Ok(result)
}

#[tauri::command]
pub async fn paste_from_clipboard(
    path: String,
    format: String,
    os_text: String,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<PasteResolveDto, CommandError> {
    state.bump_generation();
    let scratch_text = crate::clipboard::read_scratch(&state);

    let os_hashes = chess_browser_core::pgn_identity_hashes(&os_text).unwrap_or_default();
    let scratch_hashes = match &scratch_text {
        Some(text) => chess_browser_core::pgn_identity_hashes(text).unwrap_or_default(),
        None => Vec::new(),
    };

    let os_valid = !os_hashes.is_empty();
    let scratch_valid = !scratch_hashes.is_empty();

    if !os_valid && !scratch_valid {
        return Ok(PasteResolveDto {
            status: "empty".to_string(),
            report: None,
            sources: None,
        });
    }

    let same = os_valid && scratch_valid && {
        let mut a = os_hashes.clone();
        a.sort_unstable();
        let mut b = scratch_hashes.clone();
        b.sort_unstable();
        a == b
    };

    if os_valid && (!scratch_valid || same) {
        return Ok(PasteResolveDto {
            status: "conflict".to_string(),
            report: None,
            sources: Some(PasteSourcesDto {
                system: PasteSourceDto {
                    count: os_hashes.len(),
                },
                app: PasteSourceDto { count: 0 },
            }),
        });
    }

    if scratch_valid && !os_valid {
        return Ok(PasteResolveDto {
            status: "conflict".to_string(),
            report: None,
            sources: Some(PasteSourcesDto {
                system: PasteSourceDto { count: 0 },
                app: PasteSourceDto {
                    count: scratch_hashes.len(),
                },
            }),
        });
    }

    Ok(PasteResolveDto {
        status: "conflict".to_string(),
        report: None,
        sources: Some(PasteSourcesDto {
            system: PasteSourceDto {
                count: os_hashes.len(),
            },
            app: PasteSourceDto {
                count: scratch_hashes.len(),
            },
        }),
    })
}

#[tauri::command]
pub async fn paste_games_scratch(
    path: String,
    format: String,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<IngestReportDto, CommandError> {
    state.bump_generation();
    let pgn = crate::clipboard::read_scratch(&state)
        .ok_or_else(|| CommandError::new("clipboard_empty", "The app clipboard is empty"))?;
    let paste_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        ingest_pgn_blocking(&paste_path, &format, &pgn)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
    Ok(finalize_ingest(&state, &app, &path, result))
}

#[tauri::command]
pub async fn paste_games_both(
    path: String,
    format: String,
    os_text: String,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<IngestReportDto, CommandError> {
    state.bump_generation();
    let mut combined = os_text;
    if let Some(scratch) = crate::clipboard::read_scratch(&state) {
        if !scratch.trim().is_empty() {
            if !combined.trim().is_empty() {
                combined.push_str("\n\n");
            }
            combined.push_str(&scratch);
        }
    }
    if combined.trim().is_empty() {
        return Err(CommandError::new("invalid_pgn", "Nothing to paste"));
    }
    let paste_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        ingest_pgn_blocking(&paste_path, &format, &combined)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
    Ok(finalize_ingest(&state, &app, &path, result))
}

#[tauri::command]
pub async fn paste_games(
    path: String,
    format: String,
    pgn: String,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<IngestReportDto, CommandError> {
    state.bump_generation();
    if pgn.trim().is_empty() {
        return Err(CommandError::new("invalid_pgn", "Clipboard is empty"));
    }
    let paste_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        ingest_pgn_blocking(&paste_path, &format, &pgn)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
    Ok(finalize_ingest(&state, &app, &path, result))
}

#[tauri::command]
pub async fn append_games_to_scratchpad(
    path: String,
    format: String,
    selector: crate::dto::GameSelectorDto,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<usize, CommandError> {
    state.bump_generation();
    let resolve_path = path.clone();
    let ids = tauri::async_runtime::spawn_blocking(move || {
        let mut db =
            Database::open_existing(Path::new(&resolve_path).to_path_buf()).map_err(cmd_error)?;
        selector
            .resolve_ids(&mut db)
            .map(|list| list.into_iter().map(|id| id.0).collect::<Vec<u32>>())
            .map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;

    if ids.is_empty() {
        return Ok(0);
    }

    // Register the slot up front (cheap), then stream batches into the
    // scratch file without ever building the joined text.
    let scratch_path = crate::clipboard::ensure_scratch_path(&app)?;
    *state.pgn_clipboard.lock().unwrap() = Some(crate::clipboard::PgnClipboardSlot {
        path: scratch_path.clone(),
    });

    let append_path = path.clone();
    let count = tauri::async_runtime::spawn_blocking(move || {
        let mut appender = crate::clipboard::ScratchAppender::open(scratch_path);
        for_each_game_text(&append_path, &format, &ids, |text| appender.append(text))
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;

    if count > 0 {
        crate::clipboard::emit_clipboard_changed(&app, crate::clipboard::PANE_SCRATCH);
        let _ = app.emit(
            "games-changed",
            GamesChangedDto {
                path: crate::clipboard::scratch_path_str(&app)?,
            },
        );
    }
    Ok(count)
}

#[tauri::command]
pub async fn inspect_game_transfer(
    sources: Vec<TransferSourceDto>,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<Vec<TransferInspectionDto>, CommandError> {
    state.import_cancel.store(false, Ordering::Relaxed);
    let cancel = state.import_cancel.clone();
    tauri::async_runtime::spawn_blocking(move || {
        sources
            .iter()
            .map(|source| {
                if cancel.load(Ordering::Relaxed) {
                    return Err(CommandError::new("import_cancelled", "Import cancelled"));
                }
                let ids = resolve_transfer_ids(&app, source)?;
                Ok(TransferInspectionDto {
                    count: ids.len() as u32,
                    source_ids: ids,
                })
            })
            .collect()
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
}

#[tauri::command]
pub async fn import_game_transfer(
    sources: Vec<TransferSourceDto>,
    destination_kind: String,
    destination_path: String,
    destination_pane: Option<String>,
    on_progress: tauri::ipc::Channel<ImportProgressDto>,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<Vec<IngestReportDto>, CommandError> {
    state.bump_generation();
    if sources.is_empty() {
        return Err(CommandError::new(
            "empty_transfer",
            "No games were selected",
        ));
    }

    state.import_cancel.store(false, Ordering::Relaxed);
    let cancel = state.import_cancel.clone();

    let source_total = sources.len();

    // Phase 1: Resolve game IDs for every source (fast – metadata only).
    // This gives us per-source game counts so the progress bar can be
    // calibrated before the slow text extraction begins.
    let (source_id_lists, pgn_cache) = {
        let descriptors = sources.clone();
        let app_clone = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let mut pgn_cache: PgnSourceCache = HashMap::new();
            let ids = descriptors
                .iter()
                .map(|source| resolve_transfer_ids_cached(&app_clone, source, &mut pgn_cache))
                .collect::<Result<Vec<Vec<u32>>, CommandError>>()?;
            Ok::<_, CommandError>((ids, pgn_cache))
        })
        .await
        .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??
    };

    let source_games: Vec<u64> = source_id_lists.iter().map(|ids| ids.len() as u64).collect();
    let source_work_totals: Vec<u64> = source_games.iter().map(|games| games * 2 + 1).collect();
    let operation_total: u64 = source_work_totals.iter().sum();
    let source_work_offsets: Vec<u64> = source_work_totals
        .iter()
        .scan(0, |offset, total| {
            let current = *offset;
            *offset += *total;
            Some(current)
        })
        .collect();

    // Phase 2a: Clipboard destination – extract per-source (with cancel
    // checks) and concatenate, then write to the clipboard in one shot.
    if destination_kind == "clipboard" {
        let pane = destination_pane
            .as_deref()
            .unwrap_or(crate::clipboard::PANE_SCRATCH);

        let mut all_texts: Vec<String> = Vec::new();
        for (index, source) in sources.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err(CommandError::new("import_cancelled", "Import cancelled"));
            }
            if source_games[index] == 0 {
                continue;
            }
            on_progress
                .send(transfer_progress(
                    index,
                    source_total,
                    source.source_name.clone(),
                    "opening",
                    0,
                    None,
                    source_work_offsets[index],
                    operation_total,
                    0,
                    0,
                    0,
                    0,
                ))
                .map_err(|e| CommandError::new("progress_closed", e.to_string()))?;
            let texts = tauri::async_runtime::spawn_blocking({
                let app = app.clone();
                let ids = source_id_lists[index].clone();
                let source = source.clone();
                move || {
                    extract_transfer_texts(
                        &app,
                        &source.source_kind,
                        &source.source_path,
                        source.source_pane.as_deref(),
                        &ids,
                    )
                }
            })
            .await
            .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
            all_texts.extend(texts);
        }

        let pgn = all_texts.join("\n\n");
        if pgn.trim().is_empty() {
            return Err(CommandError::new(
                "empty_transfer",
                "The selected games could not be exported",
            ));
        }

        if cancel.load(Ordering::Relaxed) {
            return Err(CommandError::new("import_cancelled", "Import cancelled"));
        }
        on_progress
            .send(transfer_progress(
                source_total.saturating_sub(1),
                source_total,
                "Game transfer".into(),
                "completed",
                1,
                Some(1),
                operation_total,
                operation_total,
                all_texts.len() as u32,
                0,
                0,
                0,
            ))
            .map_err(|e| CommandError::new("progress_closed", e.to_string()))?;

        if pane == crate::clipboard::PANE_SCRATCH {
            crate::clipboard::append_to_scratch(&state, &app, &pgn)?;
            crate::clipboard::emit_clipboard_changed(&app, pane);
            let path = crate::clipboard::scratch_path_str(&app)?;
            let _ = app.emit("games-changed", GamesChangedDto { path: path.clone() });
            return Ok(vec![IngestReportDto {
                file: "Game transfer".into(),
                games_added: all_texts.len() as u32,
                games_restored: 0,
                games_skipped: 0,
                errors: Vec::new(),
                error: None,
            }]);
        }

        let current =
            tauri::async_runtime::spawn_blocking(crate::clipboard::read_os_clipboard_blocking)
                .await
                .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?;
        let joined = if current.trim().is_empty() {
            pgn.clone()
        } else {
            format!("{current}\n\n{pgn}")
        };
        if crate::clipboard::system_write_back(&state, &app, &joined).await? {
            return Err(CommandError::new(
                "clipboard_write_failed",
                "Could not update the system clipboard",
            ));
        }
        crate::clipboard::emit_clipboard_changed(&app, pane);
        return Ok(vec![IngestReportDto {
            file: "Game transfer".into(),
            games_added: all_texts.len() as u32,
            games_restored: 0,
            games_skipped: 0,
            errors: Vec::new(),
            error: None,
        }]);
    }

    // Phase 2b: Database destination – extract and import one source at a
    // time.  This lets the cancel flag be checked between every source and
    // gives the user visible progress during the (potentially slow) text
    // extraction phase.
    let destination = destination_path.clone();
    let destination_progress = on_progress.clone();
    let app_clone = app.clone();
    let reports = tauri::async_runtime::spawn_blocking(move || {
        let mut db =
            Database::open_existing(Path::new(&destination).to_path_buf()).map_err(cmd_error)?;
        let mut reports = Vec::new();
        for (index, source) in sources.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err(CommandError::new("import_cancelled", "Import cancelled"));
            }

            // --- Extract texts for this source ---
            if source_games[index] == 0 {
                destination_progress
                    .send(transfer_progress(
                        index,
                        source_total,
                        source.source_name.clone(),
                        "completed",
                        1,
                        Some(1),
                        source_work_offsets[index] + 1,
                        operation_total,
                        0,
                        0,
                        0,
                        0,
                    ))
                    .map_err(|e| CommandError::new("progress_closed", e.to_string()))?;
                continue;
            }

            // Tell the dialog which source we are working on.
            destination_progress
                .send(transfer_progress(
                    index,
                    source_total,
                    source.source_name.clone(),
                    "opening",
                    0,
                    None,
                    source_work_offsets[index],
                    operation_total,
                    0,
                    0,
                    0,
                    0,
                ))
                .map_err(|e| CommandError::new("progress_closed", e.to_string()))?;

            let texts = extract_transfer_texts_cached(
                &app_clone,
                &source.source_kind,
                &source.source_path,
                source.source_pane.as_deref(),
                &source_id_lists[index],
                &pgn_cache,
            )?;

            if cancel.load(Ordering::Relaxed) {
                return Err(CommandError::new("import_cancelled", "Import cancelled"));
            }

            // --- Import texts for this source ---
            let source_pgn = texts.join("\n\n");
            let progress = destination_progress.clone();
            let cancel_clone = cancel.clone();
            let report = db
                .ingest_pgn_text_with_progress(
                    &source_pgn,
                    PathBuf::from(&source.source_name),
                    |event| {
                        if cancel_clone.load(Ordering::Relaxed) {
                            return Err(chess_browser_core::ChessBrowserError::Other(
                                "Import cancelled".into(),
                            ));
                        }
                        progress
                            .send(transfer_progress_from_core(
                                index,
                                source_total,
                                source.source_name.clone(),
                                event,
                                source_games[index],
                                source_work_offsets[index],
                                operation_total,
                            ))
                            .map_err(|e| {
                                chess_browser_core::ChessBrowserError::Other(e.to_string())
                            })?;
                        Ok(())
                    },
                )
                .map_err(cmd_error)?;
            if source.all_games && source.source_kind == "pgn" {
                db.register_source_file(Path::new(&source.source_path))
                    .map_err(cmd_error)?;
            }
            let mut report = report;
            report.file = PathBuf::from(&source.source_name);
            reports.push(IngestReportDto {
                file: report.file.to_string_lossy().to_string(),
                games_added: report.games_added,
                games_restored: report.games_restored,
                games_skipped: report.games_skipped,
                errors: report.errors,
                error: None,
            });
        }
        Ok::<Vec<IngestReportDto>, CommandError>(reports)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
    let _ = app.emit(
        "games-changed",
        GamesChangedDto {
            path: destination_path,
        },
    );
    Ok(reports)
}

#[tauri::command]
pub async fn clear_scratchpad(
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<(), CommandError> {
    let path = crate::clipboard::ensure_scratch_path(&app)?;
    fs::write(&path, "")
        .map_err(|e| CommandError::new("io_error", format!("Failed to clear app scratch: {e}")))?;
    *state.pgn_clipboard.lock().unwrap() = Some(crate::clipboard::PgnClipboardSlot { path });
    crate::clipboard::emit_clipboard_changed(&app, crate::clipboard::PANE_SCRATCH);
    let _ = app.emit(
        "games-changed",
        GamesChangedDto {
            path: crate::clipboard::scratch_path_str(&app)?,
        },
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::phase_work;
    use chess_browser_core::ImportPhase;

    #[test]
    fn phase_work_is_bounded_and_monotonic() {
        let values = [
            phase_work(ImportPhase::Opening, 0, 2),
            phase_work(ImportPhase::Parsing, 1, 2),
            phase_work(ImportPhase::Parsing, 2, 2),
            phase_work(ImportPhase::Persisting, 0, 2),
            phase_work(ImportPhase::Persisting, 3, 2),
            phase_work(ImportPhase::Completed, 1, 2),
        ];

        assert_eq!(values, [0, 1, 2, 2, 5, 5]);
        assert!(values.windows(2).all(|pair| pair[0] <= pair[1]));
    }

    #[test]
    fn phase_work_clamps_parser_count_mismatches() {
        assert_eq!(phase_work(ImportPhase::Parsing, 99, 2), 2);
        assert_eq!(phase_work(ImportPhase::Persisting, 99, 2), 5);
    }
}
