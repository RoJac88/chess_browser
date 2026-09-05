use std::fs;
use std::path::PathBuf;

use chess_browser_core::PgnDatabase;
use tauri::{Emitter, Manager};

use crate::dto::pgn_to_dto;
use crate::dto::{
    ClipboardChangedDto, ClipboardDbDto, ClipboardMoveDto, ClipboardSourceDto,
    ClipboardWriteBackDto, GameRecordDto, GamesChangedDto, PgnErrorDto,
};
use crate::error::{cmd_error, task_panicked, CommandError};

pub const PANE_SYSTEM: &str = "system";
pub const PANE_APP: &str = "app";

#[derive(Clone)]
pub struct PgnClipboardSlot {
    pub path: PathBuf,
}

pub fn emit_clipboard_changed(app: &tauri::AppHandle, pane: &str) {
    let _ = app.emit(
        "clipboard-changed",
        ClipboardChangedDto {
            pane: pane.to_string(),
        },
    );
}

pub fn ensure_app_clipboard_path(app: &tauri::AppHandle) -> Result<PathBuf, CommandError> {
    let path = app_clipboard_file_path(app)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            CommandError::new("io_error", format!("Failed to create app data dir: {e}"))
        })?;
    }
    Ok(path)
}

pub fn app_clipboard_path_str(app: &tauri::AppHandle) -> Result<String, CommandError> {
    ensure_app_clipboard_path(app).map(|p| p.to_string_lossy().into_owned())
}

pub fn read_os_clipboard_blocking() -> String {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("clipboard-read".into())
        .spawn(move || {
            let result = arboard::Clipboard::new()
                .and_then(|mut c| c.get_text())
                .unwrap_or_default();
            let _ = tx.send(result);
        });
    rx.recv_timeout(std::time::Duration::from_secs(5))
        .unwrap_or_default()
}

fn system_snapshot_path(app: &tauri::AppHandle) -> Result<PathBuf, CommandError> {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| CommandError::new("io_error", e.to_string()))?;
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Ok(dir.join(format!("clipboard-sync-{}-{n}.pgn", std::process::id())))
}

pub fn open_system_pane(
    app: &tauri::AppHandle,
    text: &str,
) -> Result<(PgnDatabase, PathBuf), CommandError> {
    let snapshot = system_snapshot_path(app)?;
    if let Some(parent) = snapshot.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            CommandError::new("io_error", format!("Failed to create app data dir: {e}"))
        })?;
    }
    if let Err(e) = fs::write(&snapshot, text) {
        return Err(CommandError::new(
            "io_error",
            format!("Failed to write clipboard snapshot: {e}"),
        ));
    }
    match PgnDatabase::open(&snapshot) {
        Ok(db) => Ok((db, snapshot)),
        Err(e) => {
            let _ = fs::remove_file(&snapshot);
            Err(cmd_error(e))
        }
    }
}

/// Deletes the given ordinals highest-first, skipping unknown ids; shared by
/// the app/system-pane delete and move paths.
fn delete_descending(db: &mut PgnDatabase, ids: &[u32]) -> chess_browser_core::Result<()> {
    let mut desc = ids.to_vec();
    desc.sort_unstable_by(|a, b| b.cmp(a));
    desc.dedup();
    db.delete_games(&desc)?;
    Ok(())
}

pub fn open_app_clipboard(app: &tauri::AppHandle) -> Result<PgnDatabase, CommandError> {
    let path = ensure_app_clipboard_path(app)?;
    if !path.exists() {
        fs::write(&path, "").map_err(|e| {
            CommandError::new("io_error", format!("Failed to create app clipboard: {e}"))
        })?;
    }
    PgnDatabase::open(&path).map_err(cmd_error)
}

fn build_source(text: &str, db: &PgnDatabase) -> ClipboardSourceDto {
    let games: Vec<GameRecordDto> = db.list_games().into_iter().map(pgn_to_dto).collect();
    let errors: Vec<PgnErrorDto> = db
        .errors()
        .iter()
        .map(|(section, message)| PgnErrorDto {
            section: *section,
            message: message.clone(),
        })
        .collect();
    ClipboardSourceDto {
        status: db.text_status(text).as_str().to_string(),
        games,
        errors,
        error: None,
    }
}

pub fn apply_pgn_save(
    db: &mut PgnDatabase,
    game_id: u32,
    req: crate::dto::SaveGameRequest,
) -> Result<(), CommandError> {
    crate::pgn::apply_pgn_save(db, game_id, req).map_err(crate::error::cmd_error)
}

pub fn append_to_app_clipboard(
    state: &tauri::State<'_, crate::AppState>,
    app: &tauri::AppHandle,
    text: &str,
) -> Result<(), CommandError> {
    if text.trim().is_empty() {
        return Ok(());
    }
    let path = ensure_app_clipboard_path(app)?;
    let mut existing = String::new();
    if path.exists() {
        existing = std::fs::read_to_string(&path).map_err(|e| {
            CommandError::new("io_error", format!("Failed to read app clipboard: {e}"))
        })?;
    }
    let joined = if existing.trim().is_empty() {
        text.to_string()
    } else {
        format!("{existing}\n\n{text}")
    };
    fs::write(&path, joined).map_err(|e| {
        CommandError::new("io_error", format!("Failed to write app clipboard: {e}"))
    })?;
    *state.pgn_clipboard.lock().unwrap() = Some(PgnClipboardSlot { path });
    Ok(())
}

/// Incremental app clipboard writer: appends batches without ever holding the full
/// clipboard text in memory. Tracks whether a separator is due between games.
pub struct AppClipboardAppender {
    path: PathBuf,
    pending_sep: bool,
}

impl AppClipboardAppender {
    /// Prepares an appender for the app clipboard file at `path`. The caller is
    /// responsible for registering the slot in `AppState`.
    pub fn open(path: PathBuf) -> Self {
        let pending_sep = fs::metadata(&path).map(|m| m.len() > 0).unwrap_or(false);
        Self { path, pending_sep }
    }

    pub fn append(&mut self, text: &str) -> Result<(), CommandError> {
        if text.is_empty() {
            return Ok(());
        }
        use std::io::Write;
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(|e| {
                CommandError::new("io_error", format!("Failed to open app clipboard: {e}"))
            })?;
        if self.pending_sep {
            file.write_all(b"\n\n").map_err(|e| {
                CommandError::new("io_error", format!("Failed to write app clipboard: {e}"))
            })?;
        }
        self.pending_sep = true;
        file.write_all(text.as_bytes()).map_err(|e| {
            CommandError::new("io_error", format!("Failed to write app clipboard: {e}"))
        })
    }
}

pub async fn system_write_back(
    state: &tauri::State<'_, crate::AppState>,
    app: &tauri::AppHandle,
    text: &str,
) -> Result<bool, CommandError> {
    if text.trim().is_empty() {
        let _ = system_clipboard_write_verified("");
        return Ok(false);
    }
    let verify_text = text.to_string();
    let verified_fut =
        tauri::async_runtime::spawn_blocking(move || system_clipboard_write_verified(&verify_text));
    let verified = match tokio::time::timeout(WRITE_BACK_DEADLINE, verified_fut).await {
        Ok(Ok(v)) => v,
        _ => false,
    };
    write_back_result(state, app, text, verified)
}

/// Blocking variant of [`system_write_back`] for background-task workers that
/// already run on the blocking pool. Returns `true` when the write failed and
/// the text was saved to the app clipboard instead.
pub fn system_write_back_sync(
    state: &tauri::State<'_, crate::AppState>,
    app: &tauri::AppHandle,
    text: &str,
) -> Result<bool, CommandError> {
    if text.trim().is_empty() {
        let _ = system_clipboard_write_verified("");
        return Ok(false);
    }
    let verified = std::thread::scope(|scope| {
        let handle = scope.spawn(|| system_clipboard_write_verified(text));
        // Bound the (rare) hang case like the async variant does.
        let deadline = std::time::Instant::now() + WRITE_BACK_DEADLINE;
        loop {
            if handle.is_finished() {
                break handle.join().unwrap_or(false);
            }
            if std::time::Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    });
    write_back_result(state, app, text, verified)
}

/// Deadline shared by both OS-clipboard write-back variants: after three
/// seconds the platform API is assumed hung and the app clipboard fallback wins.
const WRITE_BACK_DEADLINE: std::time::Duration = std::time::Duration::from_secs(3);

/// Shared tail of [`system_write_back`] / [`system_write_back_sync`]: a
/// verified OS write needs no fallback; anything else appends the text to
/// the app clipboard pane and reports the fallback (`true`).
fn write_back_result(
    state: &tauri::State<'_, crate::AppState>,
    app: &tauri::AppHandle,
    text: &str,
    verified: bool,
) -> Result<bool, CommandError> {
    if verified {
        return Ok(false);
    }
    append_to_app_clipboard(state, app, text)?;
    Ok(true)
}

pub fn system_clipboard_write_verified(text: &str) -> bool {
    let mut clipboard = match arboard::Clipboard::new() {
        Ok(c) => c,
        Err(_) => return false,
    };
    if clipboard.set_text(text.to_owned()).is_err() {
        return false;
    }
    matches!(clipboard.get_text(), Ok(read_back) if read_back == text)
}

pub fn app_clipboard_file_path(app: &tauri::AppHandle) -> Result<PathBuf, CommandError> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| CommandError::new("io_error", e.to_string()))?;
    Ok(dir.join("clipboard.pgn"))
}

#[tauri::command]
pub fn get_app_clipboard_path(app: tauri::AppHandle) -> Result<String, CommandError> {
    let path = app_clipboard_file_path(&app)?;
    Ok(path.to_string_lossy().into_owned())
}

pub fn clear_app_clipboard(state: &tauri::State<'_, crate::AppState>) {
    if let Some(slot) = state.pgn_clipboard.lock().unwrap().take() {
        let _ = fs::remove_file(&slot.path);
    }
}

pub fn read_app_clipboard(state: &tauri::State<'_, crate::AppState>) -> Option<String> {
    let slot = state.pgn_clipboard.lock().unwrap().clone()?;
    fs::read_to_string(&slot.path).ok()
}

#[tauri::command]
pub async fn clipboard_list(app: tauri::AppHandle) -> Result<tauri::ipc::Response, CommandError> {
    let app_path = ensure_app_clipboard_path(&app)?;
    let dto: ClipboardDbDto =
        tauri::async_runtime::spawn_blocking(move || -> Result<ClipboardDbDto, CommandError> {
            let system_text = read_os_clipboard_blocking();
            // Read-only inspection: parse the clipboard text in memory instead of
            // round-tripping it through a snapshot file.
            let system_db = PgnDatabase::from_text(&system_text).map_err(cmd_error)?;
            let system = build_source(&system_text, &system_db);
            drop(system_db);

            let app = if app_path.exists() {
                match PgnDatabase::open(&app_path) {
                    Ok(db) => {
                        let text = std::fs::read_to_string(&app_path).unwrap_or_default();
                        build_source(&text, &db)
                    }
                    Err(e) => ClipboardSourceDto {
                        status: "parse_error".into(),
                        games: Vec::new(),
                        errors: Vec::new(),
                        error: Some(e.to_string()),
                    },
                }
            } else {
                ClipboardSourceDto {
                    status: "empty".into(),
                    games: Vec::new(),
                    errors: Vec::new(),
                    error: None,
                }
            };

            Ok(ClipboardDbDto { system, app })
        })
        .await
        .map_err(task_panicked)??;

    let json = serde_json::to_string(&dto).map_err(|e| {
        CommandError::new(
            "serialization_error",
            format!("Failed to serialize games: {e}"),
        )
    })?;
    Ok(tauri::ipc::Response::new(json))
}

#[tauri::command]
pub async fn clipboard_system_list() -> Result<tauri::ipc::Response, CommandError> {
    let dto: ClipboardSourceDto =
        tauri::async_runtime::spawn_blocking(move || -> Result<ClipboardSourceDto, CommandError> {
            let system_text = read_os_clipboard_blocking();
            let system_db = PgnDatabase::from_text(&system_text).map_err(cmd_error)?;
            Ok(build_source(&system_text, &system_db))
        })
        .await
        .map_err(task_panicked)??;

    let json = serde_json::to_string(&dto).map_err(|e| {
        CommandError::new(
            "serialization_error",
            format!("Failed to serialize games: {e}"),
        )
    })?;
    Ok(tauri::ipc::Response::new(json))
}

#[tauri::command]
pub async fn clipboard_load_game(
    pane: String,
    game_id: u32,
    app: tauri::AppHandle,
) -> Result<chess_browser_core::GameViewData, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        if pane == PANE_APP {
            let db = open_app_clipboard(&app)?;
            return db.load_game_view(game_id).map_err(cmd_error);
        }
        let text = read_os_clipboard_blocking();
        // Read-only: parse the clipboard text in memory, no snapshot file.
        let db = PgnDatabase::from_text(&text).map_err(cmd_error)?;
        db.load_game_view(game_id).map_err(cmd_error)
    })
    .await
    .map_err(task_panicked)?
}

#[tauri::command]
pub async fn clipboard_save_game(
    pane: String,
    game_id: u32,
    req: crate::dto::SaveGameRequest,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<ClipboardWriteBackDto, CommandError> {
    if pane == PANE_APP {
        tauri::async_runtime::spawn_blocking({
            let app = app.clone();
            move || {
                let mut db = open_app_clipboard(&app)?;
                apply_pgn_save(&mut db, game_id, req)
            }
        })
        .await
        .map_err(task_panicked)??;
        *state.pgn_clipboard.lock().unwrap() = Some(PgnClipboardSlot {
            path: ensure_app_clipboard_path(&app)?,
        });
        emit_clipboard_changed(&app, PANE_APP);
        let _ = app.emit(
            "games-changed",
            GamesChangedDto {
                path: app_clipboard_path_str(&app)?,
            },
        );
        return Ok(ClipboardWriteBackDto {
            write_back_failed: false,
        });
    }

    let new_text = tauri::async_runtime::spawn_blocking({
        let app = app.clone();
        move || {
            let text = read_os_clipboard_blocking();
            let (mut db, snapshot) = open_system_pane(&app, &text)?;
            let result = apply_pgn_save(&mut db, game_id, req).and_then(|()| {
                std::fs::read_to_string(&snapshot).map_err(|e| {
                    CommandError::new(
                        "io_error",
                        format!("Failed to read clipboard snapshot: {e}"),
                    )
                })
            });
            let _ = fs::remove_file(&snapshot);
            result
        }
    })
    .await
    .map_err(task_panicked)??;

    let write_back_failed = system_write_back(&state, &app, &new_text).await?;
    emit_clipboard_changed(&app, PANE_SYSTEM);
    Ok(ClipboardWriteBackDto { write_back_failed })
}

#[tauri::command]
pub async fn clipboard_create_game(
    pane: String,
    req: crate::dto::CreateGameRequest,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<u32, CommandError> {
    if pane == PANE_APP {
        let result = tauri::async_runtime::spawn_blocking({
            let app = app.clone();
            move || {
                let mut db = open_app_clipboard(&app)?;
                let annotations = chess_browser_core::AnnotatedGame {
                    initial_comment: req.initial_comment,
                    initial_tags: req.initial_tags,
                    moves: req.annotations,
                };
                db.create_game(&req.initial_fen, &req.tags.into_tags(), &annotations)
                    .map_err(cmd_error)
            }
        })
        .await
        .map_err(task_panicked)??;
        *state.pgn_clipboard.lock().unwrap() = Some(PgnClipboardSlot {
            path: ensure_app_clipboard_path(&app)?,
        });
        emit_clipboard_changed(&app, PANE_APP);
        let _ = app.emit(
            "games-changed",
            GamesChangedDto {
                path: app_clipboard_path_str(&app)?,
            },
        );
        return Ok(result);
    }

    let (id, new_text) = tauri::async_runtime::spawn_blocking({
        let app = app.clone();
        move || {
            let text = read_os_clipboard_blocking();
            let (mut db, snapshot) = open_system_pane(&app, &text)?;
            let annotations = chess_browser_core::AnnotatedGame {
                initial_comment: req.initial_comment,
                initial_tags: req.initial_tags,
                moves: req.annotations,
            };
            let id = db
                .create_game(&req.initial_fen, &req.tags.into_tags(), &annotations)
                .map_err(cmd_error)?;
            let new_text = std::fs::read_to_string(&snapshot).map_err(|e| {
                CommandError::new(
                    "io_error",
                    format!("Failed to read clipboard snapshot: {e}"),
                )
            })?;
            let _ = fs::remove_file(&snapshot);
            Ok::<(u32, String), CommandError>((id, new_text))
        }
    })
    .await
    .map_err(task_panicked)??;

    let _ = system_write_back(&state, &app, &new_text).await?;
    emit_clipboard_changed(&app, PANE_SYSTEM);
    Ok(id)
}

#[tauri::command]
pub async fn clipboard_delete_games(
    pane: String,
    ids: Vec<u32>,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<u32, CommandError> {
    let total = ids.len() as u32;
    if pane == PANE_APP {
        let count = tauri::async_runtime::spawn_blocking({
            let app = app.clone();
            move || -> Result<u32, CommandError> {
                let mut db = open_app_clipboard(&app)?;
                let total = ids.len() as u32;
                delete_descending(&mut db, &ids).map_err(cmd_error)?;
                Ok(total)
            }
        })
        .await
        .map_err(task_panicked)??;
        *state.pgn_clipboard.lock().unwrap() = Some(PgnClipboardSlot {
            path: ensure_app_clipboard_path(&app)?,
        });
        emit_clipboard_changed(&app, PANE_APP);
        let _ = app.emit(
            "games-changed",
            GamesChangedDto {
                path: app_clipboard_path_str(&app)?,
            },
        );
        return Ok(count);
    }

    let new_text = tauri::async_runtime::spawn_blocking({
        let app = app.clone();
        move || {
            let text = read_os_clipboard_blocking();
            let (mut db, snapshot) = open_system_pane(&app, &text)?;
            delete_descending(&mut db, &ids).map_err(cmd_error)?;
            let new_text = std::fs::read_to_string(&snapshot).map_err(|e| {
                CommandError::new(
                    "io_error",
                    format!("Failed to read clipboard snapshot: {e}"),
                )
            })?;
            let _ = fs::remove_file(&snapshot);
            Ok::<String, CommandError>(new_text)
        }
    })
    .await
    .map_err(task_panicked)??;

    let _ = system_write_back(&state, &app, &new_text).await?;
    emit_clipboard_changed(&app, PANE_SYSTEM);
    Ok(total)
}

#[tauri::command]
pub async fn clipboard_move(
    source_pane: String,
    ids: Vec<u32>,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<ClipboardMoveDto, CommandError> {
    let moved = ids.len() as u32;
    if moved == 0 {
        return Ok(ClipboardMoveDto {
            moved: 0,
            write_back_failed: false,
        });
    }

    if source_pane == PANE_SYSTEM {
        let (captured, new_text) = tauri::async_runtime::spawn_blocking({
            let app = app.clone();
            move || {
                let text = read_os_clipboard_blocking();
                let (mut db, snapshot) = open_system_pane(&app, &text)?;
                let captured = db.raw_games_text(&ids);
                delete_descending(&mut db, &ids).map_err(cmd_error)?;
                let new_text = std::fs::read_to_string(&snapshot).map_err(|e| {
                    CommandError::new(
                        "io_error",
                        format!("Failed to read clipboard snapshot: {e}"),
                    )
                })?;
                let _ = fs::remove_file(&snapshot);
                Ok::<(String, String), CommandError>((captured.join("\n\n"), new_text))
            }
        })
        .await
        .map_err(task_panicked)??;

        append_to_app_clipboard(&state, &app, &captured)?;
        let write_back_failed = system_write_back(&state, &app, &new_text).await?;
        emit_clipboard_changed(&app, PANE_SYSTEM);
        let _ = app.emit(
            "games-changed",
            GamesChangedDto {
                path: app_clipboard_path_str(&app)?,
            },
        );
        return Ok(ClipboardMoveDto {
            moved,
            write_back_failed,
        });
    }

    let (captured, ids) = tauri::async_runtime::spawn_blocking({
        let app = app.clone();
        move || {
            let db = open_app_clipboard(&app)?;
            let captured = db.raw_games_text(&ids);
            Ok::<(String, Vec<u32>), CommandError>((captured.join("\n\n"), ids))
        }
    })
    .await
    .map_err(task_panicked)??;

    let new_text = tauri::async_runtime::spawn_blocking(move || {
        let current = read_os_clipboard_blocking();
        let joined = if current.trim().is_empty() {
            captured.clone()
        } else {
            format!("{current}\n\n{captured}")
        };
        Ok::<String, CommandError>(joined)
    })
    .await
    .map_err(task_panicked)??;

    let write_back_failed = system_write_back(&state, &app, &new_text).await?;
    if !write_back_failed {
        tauri::async_runtime::spawn_blocking({
            let app = app.clone();
            move || {
                let mut db = open_app_clipboard(&app)?;
                delete_descending(&mut db, &ids).map_err(cmd_error)?;
                Ok::<(), CommandError>(())
            }
        })
        .await
        .map_err(task_panicked)??;
        *state.pgn_clipboard.lock().unwrap() = Some(PgnClipboardSlot {
            path: ensure_app_clipboard_path(&app)?,
        });
    }
    emit_clipboard_changed(&app, PANE_APP);
    let _ = app.emit(
        "games-changed",
        GamesChangedDto {
            path: app_clipboard_path_str(&app)?,
        },
    );
    Ok(ClipboardMoveDto {
        moved,
        write_back_failed,
    })
}

#[tauri::command]
pub async fn clipboard_copy_game(
    pane: String,
    game_id: u32,
    req: crate::dto::CopyGameRequest,
    app: tauri::AppHandle,
) -> Result<String, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let raw_tags: Vec<(String, String)> = if pane == PANE_APP {
            open_app_clipboard(&app)?
                .get_game_edit(game_id)
                .map(|edit| edit.raw_tags)
                .unwrap_or_default()
        } else {
            let text = read_os_clipboard_blocking();
            // Read-only: parse the clipboard text in memory, no snapshot file.
            let db = PgnDatabase::from_text(&text).map_err(cmd_error)?;
            db.get_game_edit(game_id)
                .map(|edit| edit.raw_tags)
                .unwrap_or_default()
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
    .map_err(task_panicked)?
}
