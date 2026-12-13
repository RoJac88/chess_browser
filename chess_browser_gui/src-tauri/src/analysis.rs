//! Engine game analysis as a background task.
//!
//! Two targets share one job:
//!
//! * **window** — the live buffer of one game window (any source, unsaved
//!   included). Nothing is persisted: the finished [`GameAnalysis`] is sent
//!   back via [`GameAnalysisReady`] and the window merges it into its tree as
//!   an undoable edit, then the user saves as usual.
//! * **stored** — games selected in a database pane (chess_browser or PGN).
//!   Each game is merged into its stored annotations and saved as soon as it
//!   is analysed; open windows on that game merge the same analysis.
//!
//! All analysis tasks share the [`ANALYSIS_LANE`] lane, so a single engine
//! process runs at a time; queued analyses wait their turn. Cancellation is
//! cooperative and prompt: the engine is told to `stop` within
//! ~50 ms, the process is always shut down, and a stored batch keeps every
//! game saved so far (each save is atomic) while the game in progress is
//! left untouched.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use chess_browser_core::config::EngineConfig;
use chess_browser_core::game_analysis::{
    analyze_game, apply_game_analysis, opening_report, AnalysisError, AnalysisOptions,
    DatabaseReference, EngineSearcher, GameAnalysis, OpeningReport,
};
use chess_browser_core::uci::UciEngine;
use chess_browser_core::{
    annotation::annotated_from_ucis, BookIndexState, CbdbGameId, Database, GameTags,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri_specta::Event;

use crate::dto::{GameSelectorDto, TaskDto, TaskPayloadDto};
use crate::error::{cmd_error, task_panicked, CommandError};
use crate::tasks::{TaskContext, TaskJob, TASK_CANCELLED};
use crate::AppState;

/// Task kind id shown in the tasks pane and matched by the frontend.
pub const ANALYSIS_TASK_KIND: &str = "engine-analysis";
/// Global serialization lane of analysis tasks: one engine at a time.
const ANALYSIS_LANE: &str = "\u{0}engine-analysis";
/// MultiPV used for every analysed position (best + runner-up, needed to
/// recognise only moves).
const ANALYSIS_MULTI_PV: &str = "2";
/// Progress units per game: `current / PROGRESS_UNITS` = games finished.
const PROGRESS_UNITS: u64 = 1000;

// ---------------------------------------------------------------------------
// Wire types
// ---------------------------------------------------------------------------

/// What to analyse.
#[derive(Deserialize, specta::Type, Clone)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AnalysisTargetDto {
    /// A game window's current buffer.
    #[serde(rename_all = "camelCase")]
    Window {
        label: String,
        /// Shown as the task target ("Carlsen – Anand").
        title: String,
        initial_fen: String,
        /// Mainline UCI moves.
        moves: Vec<String>,
        /// Source of the window's game, when it is a stored game: excludes
        /// the game itself when the source is also the reference database.
        db_path: Option<String>,
        game_id: Option<u32>,
    },
    /// Games stored in a chess_browser or PGN database.
    #[serde(rename_all = "camelCase")]
    Stored {
        db_path: String,
        db_name: String,
        selector: GameSelectorDto,
    },
}

/// One finished game analysis, broadcast to every window. Windows apply it
/// when `window_label` is theirs, or when `db_path`/`game_id` is the game
/// they show (`saved`: the database already holds the merged result).
#[derive(Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GameAnalysisReadyDto {
    #[specta(type = specta_typescript::Number)]
    pub task_id: u64,
    pub window_label: Option<String>,
    pub db_path: Option<String>,
    pub game_id: Option<u32>,
    pub saved: bool,
    pub analysis: GameAnalysis,
}

#[derive(Serialize, Deserialize, Clone, specta::Type, tauri_specta::Event)]
pub struct GameAnalysisReady(pub GameAnalysisReadyDto);

/// Merge request from a game window: its current buffer plus the analysis.
#[derive(Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ApplyAnalysisRequest {
    pub initial_fen: String,
    pub initial_comment: Option<String>,
    #[serde(default)]
    pub initial_tags: Vec<chess_browser_core::CommentTag>,
    pub annotations: Vec<chess_browser_core::AnnotatedMove>,
    pub analysis: GameAnalysis,
}

// ---------------------------------------------------------------------------
// Job
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum StoredKind {
    ChessBrowser,
    Pgn,
}

#[derive(Clone)]
enum JobTarget {
    Window {
        label: String,
        initial_fen: String,
        moves: Vec<String>,
        source: Option<(String, u32)>,
    },
    Stored {
        db_path: String,
        kind: StoredKind,
        game_ids: Vec<u32>,
    },
}

#[derive(Clone)]
pub struct GameAnalysisJob {
    engine: EngineConfig,
    depth: u32,
    target: JobTarget,
}

/// The analysed game as loaded from its source.
struct GameInput {
    initial_fen: String,
    moves: Vec<String>,
}

fn load_stored_input(
    app: &tauri::AppHandle,
    db_path: &str,
    kind: StoredKind,
    id: u32,
) -> Result<Option<GameInput>, String> {
    use tauri::Manager;
    match kind {
        StoredKind::ChessBrowser => {
            let db = Database::open_reader(Path::new(db_path).to_path_buf())
                .map_err(|e| e.to_string())?;
            Ok(db.get_game(CbdbGameId(id)).map_err(|e| e.to_string())?.map(|g| GameInput {
                initial_fen: g.initial_fen,
                moves: g.moves,
            }))
        }
        StoredKind::Pgn => app
            .state::<AppState>()
            .pgn_sessions
            .with(db_path, |db| {
                Ok(db.get_game(id).map(|g| GameInput {
                    initial_fen: g.initial_fen,
                    moves: g.moves,
                }))
            })
            .map_err(|e| e.to_string()),
    }
}

/// Merges `analysis` into the stored game and saves it. Uses the game's
/// annotations as they are *now*, so nothing edited meanwhile is lost.
fn save_stored_analysis(
    app: &tauri::AppHandle,
    db_path: &str,
    kind: StoredKind,
    id: u32,
    analysis: &GameAnalysis,
) -> Result<(), String> {
    use tauri::Manager;
    match kind {
        StoredKind::ChessBrowser => {
            let mut db = Database::open_writer(Path::new(db_path).to_path_buf())
                .map_err(|e| e.to_string())?;
            let game = db
                .get_game(CbdbGameId(id))
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("Game #{id} no longer exists"))?;
            let current = match db.get_game_annotations(CbdbGameId(id)).map_err(|e| e.to_string())? {
                Some(annotations) => annotations,
                None => annotated_from_ucis(&game.initial_fen, &game.moves).map_err(|e| e.to_string())?,
            };
            let merged = apply_game_analysis(&current, &game.initial_fen, analysis)
                .map_err(|e| e.to_string())?;
            let custom_tags = db.custom_tags(CbdbGameId(id)).map_err(|e| e.to_string())?;
            db.save_game_with_initial_fen(CbdbGameId(id), &game.tags, &custom_tags, &merged, "")
                .map_err(|e| e.to_string())
        }
        StoredKind::Pgn => {
            let state = app.state::<AppState>();
            state
                .pgn_sessions
                .with(db_path, |db| {
                    let info = db.get_game(id).ok_or_else(|| {
                        chess_browser_core::ChessBrowserError::Other(format!("Game #{id} no longer exists"))
                    })?;
                    let mut edit = db.get_game_edit(id).ok_or_else(|| {
                        chess_browser_core::ChessBrowserError::Other(format!("Game #{id} no longer exists"))
                    })?;
                    edit.annotations = apply_game_analysis(&edit.annotations, &info.initial_fen, analysis)?;
                    db.save_game(id, &edit)
                })
                .map_err(|e| e.to_string())?;
            state.entity_cache.drop_paths(&[db_path.to_string()]);
            Ok(())
        }
    }
}

/// Opening report from the configured reference database, when there is a
/// usable one. Failures never fail the analysis: they come back as a note.
/// The reader is dropped before returning, so a later save into the same
/// database never waits on our own shared lock.
fn reference_report(
    reference_path: Option<&str>,
    input: &GameInput,
    source: Option<(&str, u32)>,
    cancel: &AtomicBool,
) -> Result<Option<OpeningReport>, String> {
    let Some(path) = reference_path else {
        return Ok(None);
    };
    let db = Database::open_reader(Path::new(path).to_path_buf())
        .map_err(|e| format!("Reference database unavailable: {e}"))?;
    let status = db.book_index_status().map_err(|e| e.to_string())?;
    if status.state == BookIndexState::Missing {
        return Err("The reference database has no position index yet; opening notes were skipped.".into());
    }
    let exclude = source.and_then(|(db_path, id)| (db_path == path).then_some(id));
    let mut reference = DatabaseReference::new(&db, exclude, Some(cancel)).map_err(|e| e.to_string())?;
    opening_report(&input.initial_fen, &input.moves, &mut reference).map_err(|e| match e {
        chess_browser_core::ChessBrowserError::Cancelled => TASK_CANCELLED.to_string(),
        other => format!("Opening lookup failed: {other}"),
    })
}

fn analysis_error(e: AnalysisError) -> String {
    match e {
        AnalysisError::Cancelled => TASK_CANCELLED.to_string(),
        AnalysisError::Failed(message) => format!("Engine error: {message}"),
    }
}

/// Starts the engine for an analysis run: handshake, the user's settings,
/// then the analysis MultiPV.
async fn start_engine(config: &EngineConfig) -> Result<UciEngine, String> {
    let mut engine = UciEngine::launch(&config.path).await?;
    engine.configure(config).await?;
    if engine.supports_multi_pv() {
        engine.set_option("MultiPV", ANALYSIS_MULTI_PV).await?;
    }
    Ok(engine)
}

fn emit_ready(ctx: &TaskContext, dto: GameAnalysisReadyDto) {
    let _ = GameAnalysisReady(dto).emit(&ctx.app_handle());
}

/// Task worker (runs on a blocking thread; drives the async engine I/O with
/// `block_on`).
pub(crate) fn run_game_analysis(job: GameAnalysisJob, ctx: &TaskContext) -> Result<Value, String> {
    let cancel = ctx.cancel_flag();
    let reference_path = chess_browser_core::config::load_config().reference_database;
    tauri::async_runtime::block_on(async {
        ctx.report_indeterminate("Starting engine…");
        let mut engine = start_engine(&job.engine).await?;
        let child = engine.child();
        let task_id = ctx.task_id();
        {
            use tauri::Manager;
            ctx.app_handle()
                .state::<AppState>()
                .analysis_engines
                .lock()
                .unwrap()
                .insert(task_id, Arc::clone(&child));
        }
        let result = run_targets(&job, ctx, &mut engine, &cancel, reference_path.as_deref()).await;
        // Always shut the engine down, whatever happened above.
        engine.quit().await;
        {
            use tauri::Manager;
            ctx.app_handle()
                .state::<AppState>()
                .analysis_engines
                .lock()
                .unwrap()
                .remove(&task_id);
        }
        result
    })
}

async fn analyse_one(
    engine: &mut UciEngine,
    cancel: &AtomicBool,
    job: &GameAnalysisJob,
    input: &GameInput,
    opening: Option<OpeningReport>,
    mut on_progress: impl FnMut(u32, u32),
) -> Result<GameAnalysis, String> {
    engine.new_game().await.map_err(|e| format!("Engine error: {e}"))?;
    let name = job.engine.name.clone();
    let mut searcher = EngineSearcher { engine, cancel };
    analyze_game(
        &mut searcher,
        &input.initial_fen,
        &input.moves,
        AnalysisOptions::with_depth(job.depth),
        &name,
        opening,
        &mut on_progress,
    )
    .await
    .map_err(analysis_error)
}

async fn run_targets(
    job: &GameAnalysisJob,
    ctx: &TaskContext,
    engine: &mut UciEngine,
    cancel: &AtomicBool,
    reference_path: Option<&str>,
) -> Result<Value, String> {
    let mut reference_note: Option<String> = None;
    let mut opening_for = |input: &GameInput, source: Option<(&str, u32)>| -> Result<Option<OpeningReport>, String> {
        match reference_report(reference_path, input, source, cancel) {
            Ok(report) => Ok(report),
            Err(e) if e == TASK_CANCELLED => Err(e),
            Err(note) => {
                reference_note.get_or_insert(note);
                Ok(None)
            }
        }
    };

    match &job.target {
        JobTarget::Window {
            label,
            initial_fen,
            moves,
            source,
        } => {
            let input = GameInput {
                initial_fen: initial_fen.clone(),
                moves: moves.clone(),
            };
            ctx.report(0, Some(PROGRESS_UNITS), "Looking up the opening…");
            let opening = opening_for(&input, source.as_ref().map(|(p, id)| (p.as_str(), *id)))?;
            let analysis = analyse_one(engine, cancel, job, &input, opening, |done, total| {
                ctx.report(
                    u64::from(done) * PROGRESS_UNITS / u64::from(total.max(1)),
                    Some(PROGRESS_UNITS),
                    format!("Position {done}/{total}"),
                );
            })
            .await?;
            ctx.ensure_active()?;
            let summary = analysis.summary_line();
            emit_ready(
                ctx,
                GameAnalysisReadyDto {
                    task_id: ctx.task_id(),
                    window_label: Some(label.clone()),
                    db_path: None,
                    game_id: None,
                    saved: false,
                    analysis,
                },
            );
            Ok(json!({
                "analyzed": 1,
                "skipped": 0,
                "failed": [],
                "summary": summary,
                "referenceNote": reference_note,
            }))
        }
        JobTarget::Stored {
            db_path,
            kind,
            game_ids,
        } => {
            let total_games = game_ids.len() as u64;
            let units = total_games * PROGRESS_UNITS;
            let mut analyzed = 0u32;
            let mut skipped = 0u32;
            let mut failed: Vec<String> = Vec::new();
            let mut last_summary = None;
            for (index, &id) in game_ids.iter().enumerate() {
                ctx.ensure_active()?;
                let base = index as u64 * PROGRESS_UNITS;
                let label = format!("Game {}/{} (#{id})", index + 1, total_games);
                ctx.report(base, Some(units), format!("{label} · opening"));
                let Some(input) = load_stored_input(&ctx.app_handle(), db_path, *kind, id)? else {
                    skipped += 1;
                    continue;
                };
                if input.moves.is_empty() {
                    skipped += 1;
                    continue;
                }
                let source = (*kind == StoredKind::ChessBrowser).then_some((db_path.as_str(), id));
                let opening = opening_for(&input, source)?;
                let analysis = analyse_one(engine, cancel, job, &input, opening, |done, total| {
                    ctx.report(
                        base + u64::from(done) * PROGRESS_UNITS / u64::from(total.max(1)),
                        Some(units),
                        format!("{label} · position {done}/{total}"),
                    );
                })
                .await?;
                // A cancel that raced the last search must not save.
                ctx.ensure_active()?;
                match save_stored_analysis(&ctx.app_handle(), db_path, *kind, id, &analysis) {
                    Ok(()) => {
                        analyzed += 1;
                        ctx.bump_generation();
                        last_summary = Some(analysis.summary_line());
                        emit_ready(
                            ctx,
                            GameAnalysisReadyDto {
                                task_id: ctx.task_id(),
                                window_label: None,
                                db_path: Some(db_path.clone()),
                                game_id: Some(id),
                                saved: true,
                                analysis,
                            },
                        );
                    }
                    Err(e) => failed.push(format!("#{id}: {e}")),
                }
            }
            if analyzed > 0 {
                ctx.emit_changed(db_path);
            }
            Ok(json!({
                "analyzed": analyzed,
                "skipped": skipped,
                "failed": failed,
                "summary": if total_games == 1 { last_summary } else { None },
                "referenceNote": reference_note,
            }))
        }
    }
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

fn resolve_stored_ids(
    state: &AppState,
    db_path: &str,
    kind: StoredKind,
    selector: &GameSelectorDto,
) -> Result<Vec<u32>, CommandError> {
    match kind {
        StoredKind::Pgn => state
            .pgn_sessions
            .with(db_path, |db| crate::pgn::resolve_pgn_selector(db, selector))
            .map_err(cmd_error),
        StoredKind::ChessBrowser => {
            let mut db =
                Database::open_reader(Path::new(db_path).to_path_buf()).map_err(cmd_error)?;
            let ids = selector.to_core().resolve_ids(&mut db).map_err(cmd_error)?;
            let deleted = db.deleted_game_ids().map_err(cmd_error)?;
            Ok(ids
                .into_iter()
                .map(|id| id.0)
                .filter(|id| !deleted.contains(id))
                .collect())
        }
    }
}

/// Queues an engine analysis. It starts as soon as no other analysis is
/// running (one engine at a time); progress, cancellation and the result go
/// through the task system.
#[tauri::command]
#[specta::specta]
pub async fn create_game_analysis_task(
    app: tauri::AppHandle,
    engine: EngineConfig,
    depth: u32,
    target: AnalysisTargetDto,
    state: tauri::State<'_, AppState>,
) -> Result<TaskDto, CommandError> {
    if engine.path.trim().is_empty() {
        return Err(CommandError::new("error", "No engine is configured"));
    }
    let depth = depth.clamp(1, 60);
    let (job_target, title, target_path, target_name, window_label, db_path, game_ids) = match target {
        AnalysisTargetDto::Window {
            label,
            title,
            initial_fen,
            moves,
            db_path,
            game_id,
        } => {
            if moves.is_empty() {
                return Err(CommandError::new("error", "The game has no moves to analyze"));
            }
            let source = db_path.zip(game_id);
            (
                JobTarget::Window {
                    label: label.clone(),
                    initial_fen,
                    moves,
                    source,
                },
                "Analyze game".to_string(),
                None,
                title,
                Some(label),
                None,
                Vec::new(),
            )
        }
        AnalysisTargetDto::Stored {
            db_path,
            db_name,
            selector,
        } => {
            if chess_browser_core::is_chessbase_path(Path::new(&db_path)) {
                return Err(CommandError::new(
                    "read_only",
                    "ChessBase databases are read-only — open the game and analyze it in its window, or copy it to a writable database.",
                ));
            }
            let kind = if crate::pgn::is_pgn_path(&db_path) {
                StoredKind::Pgn
            } else {
                StoredKind::ChessBrowser
            };
            let resolve_path = db_path.clone();
            let ids = {
                let app = app.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    use tauri::Manager;
                    resolve_stored_ids(&app.state::<AppState>(), &resolve_path, kind, &selector)
                })
                .await
                .map_err(task_panicked)??
            };
            if ids.is_empty() {
                return Err(CommandError::new("error", "No games were selected"));
            }
            let title = if ids.len() == 1 {
                format!("Analyze game #{}", ids[0])
            } else {
                format!("Analyze {} games", ids.len())
            };
            (
                JobTarget::Stored {
                    db_path: db_path.clone(),
                    kind,
                    game_ids: ids.clone(),
                },
                title,
                Some(db_path.clone()),
                db_name,
                None,
                Some(db_path),
                ids,
            )
        }
    };
    let payload = TaskPayloadDto::GameAnalysis {
        engine_name: engine.name.clone(),
        depth,
        window_label,
        db_path,
        game_ids,
    };
    Ok(crate::tasks::register_and_start_in_lane(
        &state.tasks,
        &app,
        TaskJob::GameAnalysis(Box::new(GameAnalysisJob {
            engine,
            depth,
            target: job_target,
        })),
        ANALYSIS_TASK_KIND,
        &title,
        target_path,
        ANALYSIS_LANE,
        target_name,
        payload,
    ))
}

/// Merges a finished analysis into a game window's buffer and returns the
/// rebuilt view (tree, initial comment/tags; header tags are untouched by
/// the caller).
#[tauri::command]
#[specta::specta]
pub async fn apply_game_analysis_to_buffer(
    req: ApplyAnalysisRequest,
) -> Result<chess_browser_core::GameViewData, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let buffer = crate::dto::assemble_annotations(
            req.initial_comment,
            req.initial_tags,
            req.annotations,
        );
        let merged =
            apply_game_analysis(&buffer, &req.initial_fen, &req.analysis).map_err(cmd_error)?;
        let ucis: Vec<String> = merged.moves.iter().map(|m| m.uci.clone()).collect();
        chess_browser_core::build_game_view(
            0,
            req.initial_fen,
            &ucis,
            Some(&merged),
            &GameTags::default(),
            None,
        )
        .map_err(cmd_error)
    })
    .await
    .map_err(task_panicked)?
}
