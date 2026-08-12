use std::path::{Path, PathBuf};
use std::fs;

use chess_browser_core::{Database, GameId, PgnDatabase};
use tauri::Emitter;

use crate::dto::{
    CopyGamesPgnDto, GamesChangedDto, IngestReportDto, PasteOutcomeDto, PasteResolveDto,
    PasteSourceDto, PasteSourcesDto,
};
use crate::error::{CommandError, cmd_error, paste_error};

pub fn ingest_pgn_blocking(path: &str, format: &str, pgn: &str) -> Result<IngestReportDto, CommandError> {
    if format == "pgn" {
        let mut db = PgnDatabase::open(Path::new(path)).map_err(cmd_error)?;
        let (added, errors) = db.append_pgn_text(pgn).map_err(cmd_error)?;
        Ok(IngestReportDto {
            file: path.to_string(),
            games_added: added,
            games_restored: 0,
            games_skipped: 0,
            errors,
            error: None,
        })
    } else {
        let mut db = Database::open(Path::new(path).to_path_buf()).map_err(cmd_error)?;
        let report = db
            .ingest_pgn_text(pgn, PathBuf::from("Clipboard"))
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
    state.games_cache.lock().unwrap().remove(path);
    let _ = app.emit("games-changed", GamesChangedDto { path: path.to_string() });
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
pub async fn apply_paste_game(req: crate::dto::PasteGameRequest) -> Result<PasteOutcomeDto, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let buffer = chess_browser_core::AnnotatedGame {
            initial_comment: req.initial_comment,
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
            chess_browser_core::PasteOutcome::Applied { data } => {
                PasteOutcomeDto::Applied { data }
            }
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
    ids: Vec<u32>,
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::AppState>,
) -> Result<CopyGamesPgnDto, CommandError> {
    let copy_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut parts: Vec<String> = Vec::new();
        if format == "pgn" {
            let db = PgnDatabase::open(Path::new(&copy_path)).map_err(cmd_error)?;
            for &id in &ids {
                if let Some(text) = db.raw_game_text(id) {
                    parts.push(text.trim_end().to_string());
                }
            }
        } else {
            let db = Database::open(Path::new(&copy_path).to_path_buf()).map_err(cmd_error)?;
            for &id in &ids {
                if let Some(text) = db.game_pgn_text(GameId(id)).map_err(cmd_error)? {
                    parts.push(text.trim_end().to_string());
                }
            }
        }
        Ok((parts.join("\n\n"), parts.len()))
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;

    let (text, count) = result;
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
    let verified = match tokio::time::timeout(std::time::Duration::from_secs(3), verified_fut).await
    {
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
    fs::write(&scratch_path, &text)
        .map_err(|e| CommandError::new("io_error", format!("Failed to write app clipboard: {e}")))?;
    *state.pgn_clipboard.lock().unwrap() = Some(crate::clipboard::PgnClipboardSlot {
        path: scratch_path,
    });
    Ok(CopyGamesPgnDto {
        bytes: text.len(),
        count,
        destination: "scratch".to_string(),
    })
}

#[tauri::command]
pub async fn paste_from_clipboard(
    path: String,
    format: String,
    os_text: String,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<PasteResolveDto, CommandError> {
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

    let same = os_valid
        && scratch_valid
        && {
            let mut a = os_hashes.clone();
            a.sort_unstable();
            let mut b = scratch_hashes.clone();
            b.sort_unstable();
            a == b
        };

    if os_valid && (!scratch_valid || same) {
        let pgn = os_text;
        let paste_path = path.clone();
        let result = tauri::async_runtime::spawn_blocking(move || {
            ingest_pgn_blocking(&paste_path, &format, &pgn)
        })
        .await
        .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
        let report = finalize_ingest(&state, &app, &path, result);
        return Ok(PasteResolveDto {
            status: "pasted".to_string(),
            report: Some(report),
            sources: None,
        });
    }

    if scratch_valid && !os_valid {
        let pgn = scratch_text.unwrap();
        let paste_path = path.clone();
        let result = tauri::async_runtime::spawn_blocking(move || {
            ingest_pgn_blocking(&paste_path, &format, &pgn)
        })
        .await
        .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
        let report = finalize_ingest(&state, &app, &path, result);
        return Ok(PasteResolveDto {
            status: "pasted".to_string(),
            report: Some(report),
            sources: None,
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
    let pgn = crate::clipboard::read_scratch(&state).ok_or_else(|| {
        CommandError::new("clipboard_empty", "The app clipboard is empty")
    })?;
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
    ids: Vec<u32>,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<usize, CommandError> {
    let append_path = path.clone();
    let parts = tauri::async_runtime::spawn_blocking(move || {
        let mut parts: Vec<String> = Vec::new();
        if format == "pgn" {
            let db = PgnDatabase::open(Path::new(&append_path)).map_err(cmd_error)?;
            for &id in &ids {
                if let Some(text) = db.raw_game_text(id) {
                    parts.push(text.trim_end().to_string());
                }
            }
        } else {
            let db = Database::open(Path::new(&append_path).to_path_buf()).map_err(cmd_error)?;
            for &id in &ids {
                if let Some(text) = db.game_pgn_text(GameId(id)).map_err(cmd_error)? {
                    parts.push(text.trim_end().to_string());
                }
            }
        }
        Ok::<Vec<String>, CommandError>(parts)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;

    if parts.is_empty() {
        return Ok(0);
    }

    let text = parts.join("\n\n");
    crate::clipboard::append_to_scratch(&state, &app, &text)?;
    crate::clipboard::emit_clipboard_changed(&app, crate::clipboard::PANE_SCRATCH);
    let _ = app.emit("games-changed", GamesChangedDto { path: crate::clipboard::scratch_path_str(&app)? });
    Ok(parts.len())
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
    let _ = app.emit("games-changed", GamesChangedDto { path: crate::clipboard::scratch_path_str(&app)? });
    Ok(())
}
