use std::fs;
use std::path::{Path, PathBuf};

use chess_browser_core::{CbdbGameId, Database, PgnDatabase};
use tauri::Emitter;

use crate::dto::{
    CopyGamesPgnDto, GamesChangedDto, IngestReportDto, PasteOutcomeDto, PasteResolveDto,
    PasteSourceDto, PasteSourcesDto, TransferInspectionDto, TransferSourceDto,
};
use crate::error::{cmd_error, paste_error, CommandError};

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
    if !source.all_games {
        return Ok(source.source_ids.clone());
    }
    match source.source_kind.as_str() {
        "chess_browser" => {
            let db = Database::open_existing(Path::new(&source.source_path).to_path_buf())
                .map_err(cmd_error)?;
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

pub fn ingest_pgn_blocking(
    path: &str,
    format: &str,
    pgn: &str,
) -> Result<IngestReportDto, CommandError> {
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
        let mut db = Database::open_existing(Path::new(path).to_path_buf()).map_err(cmd_error)?;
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
    req: crate::dto::PasteGameRequest,
) -> Result<PasteOutcomeDto, CommandError> {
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
    ids: Vec<u32>,
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::AppState>,
) -> Result<CopyGamesPgnDto, CommandError> {
    let copy_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let parts = extract_game_texts(&copy_path, &format, &ids)?;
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
    fs::write(&scratch_path, &text).map_err(|e| {
        CommandError::new("io_error", format!("Failed to write app clipboard: {e}"))
    })?;
    *state.pgn_clipboard.lock().unwrap() =
        Some(crate::clipboard::PgnClipboardSlot { path: scratch_path });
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

    let same = os_valid && scratch_valid && {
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
        extract_game_texts(&append_path, &format, &ids)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;

    if parts.is_empty() {
        return Ok(0);
    }

    let text = parts.join("\n\n");
    crate::clipboard::append_to_scratch(&state, &app, &text)?;
    crate::clipboard::emit_clipboard_changed(&app, crate::clipboard::PANE_SCRATCH);
    let _ = app.emit(
        "games-changed",
        GamesChangedDto {
            path: crate::clipboard::scratch_path_str(&app)?,
        },
    );
    Ok(parts.len())
}

#[tauri::command]
pub async fn inspect_game_transfer(
    sources: Vec<TransferSourceDto>,
    app: tauri::AppHandle,
) -> Result<Vec<TransferInspectionDto>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        sources
            .iter()
            .map(|source| {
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
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<Vec<IngestReportDto>, CommandError> {
    if sources.is_empty() {
        return Err(CommandError::new(
            "empty_transfer",
            "No games were selected",
        ));
    }

    let source_descriptors = sources.clone();
    let source_texts = tauri::async_runtime::spawn_blocking({
        let app = app.clone();
        move || {
            source_descriptors
                .iter()
                .map(|source| {
                    let ids = resolve_transfer_ids(&app, source)?;
                    extract_transfer_texts(
                        &app,
                        &source.source_kind,
                        &source.source_path,
                        source.source_pane.as_deref(),
                        &ids,
                    )
                })
                .collect::<Result<Vec<Vec<String>>, CommandError>>()
        }
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
    let texts: Vec<String> = source_texts.iter().flatten().cloned().collect();
    let pgn = texts.join("\n\n");
    if pgn.trim().is_empty() {
        return Err(CommandError::new(
            "empty_transfer",
            "The selected games could not be exported",
        ));
    }

    if destination_kind == "clipboard" {
        let pane = destination_pane
            .as_deref()
            .unwrap_or(crate::clipboard::PANE_SCRATCH);
        if pane == crate::clipboard::PANE_SCRATCH {
            crate::clipboard::append_to_scratch(&state, &app, &pgn)?;
            crate::clipboard::emit_clipboard_changed(&app, pane);
            let path = crate::clipboard::scratch_path_str(&app)?;
            let _ = app.emit("games-changed", GamesChangedDto { path: path.clone() });
            return Ok(vec![IngestReportDto {
                file: "Game transfer".into(),
                games_added: texts.len() as u32,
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
            games_added: texts.len() as u32,
            games_restored: 0,
            games_skipped: 0,
            errors: Vec::new(),
            error: None,
        }]);
    }

    let destination = destination_path.clone();
    let reports = tauri::async_runtime::spawn_blocking(move || {
        let mut reports = Vec::new();
        for (source, texts) in sources.iter().zip(source_texts) {
            if texts.is_empty() {
                continue;
            }
            let source_pgn = texts.join("\n\n");
            let mut report = ingest_pgn_blocking(&destination, &destination_kind, &source_pgn)?;
            report.file = source.source_name.clone();
            reports.push(report);
        }
        Ok::<Vec<IngestReportDto>, CommandError>(reports)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
    state.games_cache.lock().unwrap().remove(&destination_path);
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
