use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use chess_browser_core::config::{self, ConfigPatch, EngineConfig, EngineSettings};
use chess_browser_core::uci::{AnalysisCommand, AnalysisLimits, AnalysisSink, UciEngine, UciInfo};
use tauri::Emitter;
use tokio::sync::mpsc;
use tokio::sync::Mutex as AsyncMutex;

use crate::dto::{EngineHandshakeDto, EngineInfoDto, EngineLineDto, UciOptionDto};
use crate::error::CommandError;

pub fn engine_name_from_path(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn engine_handshake(path: String) -> Result<EngineHandshakeDto, CommandError> {
    let mut process = UciEngine::spawn(&path)?;
    let result = process.handshake().await;
    process.quit().await;
    result?;
    Ok(EngineHandshakeDto {
        name: process
            .name()
            .map(str::to_string)
            .unwrap_or_else(|| engine_name_from_path(&path)),
        author: process.author().map(str::to_string),
        options: process.options().iter().map(UciOptionDto::from).collect(),
    })
}

// ---------------------------------------------------------------------------
// Long-lived analysis: one engine process per game window.
// ---------------------------------------------------------------------------

static NEXT_TASK_ID: AtomicU64 = AtomicU64::new(1);

pub struct EngineEntry {
    pub task_id: u64,
    pub tx: mpsc::Sender<AnalysisCommand>,
    pub child: Arc<AsyncMutex<tokio::process::Child>>,
}

pub type EngineTasks = Arc<Mutex<HashMap<String, EngineEntry>>>;

/// Forwards core analysis snapshots into the Tauri IPC channel, preserving
/// the exact DTO shapes and event cadence the frontend already receives.
struct ChannelSink {
    channel: tauri::ipc::Channel<EngineInfoDto>,
}

impl AnalysisSink for ChannelSink {
    fn update(&mut self, info: UciInfo) {
        let _ = self.channel.send(to_info_dto(info));
    }
}

fn to_info_dto(info: UciInfo) -> EngineInfoDto {
    EngineInfoDto {
        fen: info.fen,
        depth: info.depth,
        max_depth_reached: info.max_depth_reached,
        nps: info.nps,
        supports_multi_pv: info.supports_multi_pv,
        lines: info
            .lines
            .into_iter()
            .map(|line| EngineLineDto {
                pv: line.pv,
                uci_pv: line.uci_pv,
                score_cp: line.score_cp,
                score_mate: line.score_mate,
            })
            .collect(),
        status: info.status.as_str().to_string(),
    }
}

/// Identifies one spawned analysis task inside the registry, so a finishing
/// task only removes its own entry (a newer task may reuse the label).
struct EngineTaskContext {
    registry: EngineTasks,
    label: String,
    task_id: u64,
}

async fn run_engine_task(
    mut engine: UciEngine,
    ctx: EngineTaskContext,
    initial_fen: String,
    limits: AnalysisLimits,
    supports_multi_pv: bool,
    on_info: tauri::ipc::Channel<EngineInfoDto>,
    mut rx: mpsc::Receiver<AnalysisCommand>,
) {
    let mut sink = ChannelSink { channel: on_info };
    engine
        .run_analysis(initial_fen, limits, supports_multi_pv, &mut sink, &mut rx)
        .await;

    engine.quit().await;

    let mut guard = ctx.registry.lock().unwrap();
    if let Some(entry) = guard.get(&ctx.label) {
        if entry.task_id == ctx.task_id {
            guard.remove(&ctx.label);
        }
    }
}

fn kill_child(child: &Arc<AsyncMutex<tokio::process::Child>>) {
    let child = Arc::clone(child);
    tauri::async_runtime::spawn(async move {
        let mut child = child.lock().await;
        let _ = child.kill().await;
        let _ = child.wait().await;
    });
}

pub fn kill_engine(registry: &EngineTasks, label: &str) {
    if let Some(entry) = registry.lock().unwrap().remove(label) {
        let _ = entry.tx.try_send(AnalysisCommand::Quit);
        kill_child(&entry.child);
    }
}

pub fn kill_all_engines(registry: &EngineTasks) {
    let entries: Vec<EngineEntry> = registry
        .lock()
        .unwrap()
        .drain()
        .map(|(_, entry)| entry)
        .collect();
    for entry in entries {
        let _ = entry.tx.try_send(AnalysisCommand::Quit);
        kill_child(&entry.child);
    }
}

#[tauri::command]
#[specta::specta]
pub async fn engine_start(
    label: String,
    config: EngineConfig,
    fen: String,
    max_depth: u32,
    stop_at_max_depth: bool,
    on_info: tauri::ipc::Channel<EngineInfoDto>,
    state: tauri::State<'_, crate::AppState>,
) -> Result<(), CommandError> {
    if let Some(entry) = state.engine_tasks.lock().unwrap().remove(&label) {
        let _ = entry.tx.try_send(AnalysisCommand::Quit);
        kill_child(&entry.child);
    }

    let limits = AnalysisLimits {
        movetime_ms: None,
        max_depth,
        stop_at_max_depth,
    };

    let mut engine = UciEngine::spawn(&config.path)?;
    engine.handshake().await?;
    let supports_multi_pv = engine.supports_multi_pv();
    engine.configure(&config).await?;
    engine.set_position(&fen).await?;
    engine.go(&limits).await?;

    let child = engine.child();
    let (tx, rx) = mpsc::channel(16);
    let task_id = NEXT_TASK_ID.fetch_add(1, Ordering::SeqCst);
    let ctx = EngineTaskContext {
        registry: Arc::clone(&state.engine_tasks),
        label: label.clone(),
        task_id,
    };

    tauri::async_runtime::spawn(run_engine_task(
        engine,
        ctx,
        fen,
        limits,
        supports_multi_pv,
        on_info,
        rx,
    ));

    state
        .engine_tasks
        .lock()
        .unwrap()
        .insert(label, EngineEntry { task_id, tx, child });
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn engine_set_position(
    label: String,
    fen: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<(), CommandError> {
    let tx = state
        .engine_tasks
        .lock()
        .unwrap()
        .get(&label)
        .map(|entry| entry.tx.clone());
    if let Some(tx) = tx {
        tx.send(AnalysisCommand::SetPosition { fen })
            .await
            .map_err(|e| CommandError::new("error", format!("Engine is not running: {e}")))?;
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn engine_pause(
    label: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<(), CommandError> {
    let tx = state
        .engine_tasks
        .lock()
        .unwrap()
        .get(&label)
        .map(|entry| entry.tx.clone());
    if let Some(tx) = tx {
        tx.send(AnalysisCommand::Pause)
            .await
            .map_err(|e| CommandError::new("error", format!("Engine is not running: {e}")))?;
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn engine_continue(
    label: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<(), CommandError> {
    let tx = state
        .engine_tasks
        .lock()
        .unwrap()
        .get(&label)
        .map(|entry| entry.tx.clone());
    if let Some(tx) = tx {
        tx.send(AnalysisCommand::Continue)
            .await
            .map_err(|e| CommandError::new("error", format!("Engine is not running: {e}")))?;
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn engine_stop(
    label: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<(), CommandError> {
    kill_engine(&state.engine_tasks, &label);
    Ok(())
}

// ---------------------------------------------------------------------------
// Autodetect Stockfish on startup (non-blocking)
// ---------------------------------------------------------------------------

/// Official Windows builds from stockfishchess.org/download, fastest first.
/// Each basename matches the exe inside its `stockfish-windows-*.zip`
/// (`stockfish/<basename>.exe`). Incompatible builds fail the UCI handshake
/// probe and fall through, so fastest-first picks the best usable build.
// Allowed on non-Windows builds where only the test below references it.
#[cfg_attr(not(windows), allow(dead_code))]
const STOCKFISH_WINDOWS_EXE_NAMES: [&str; 9] = [
    "stockfish.exe",
    "stockfish-windows-x86-64-avx512icl.exe",
    "stockfish-windows-x86-64-vnni512.exe",
    "stockfish-windows-x86-64-avx512.exe",
    "stockfish-windows-x86-64-avxvnni.exe",
    "stockfish-windows-x86-64-bmi2.exe",
    "stockfish-windows-x86-64-avx2.exe",
    "stockfish-windows-x86-64-sse41-popcnt.exe",
    "stockfish-windows-x86-64.exe",
];

pub fn stockfish_candidates() -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut push = |path: String| {
        if seen.insert(path.clone()) {
            out.push(path);
        }
    };

    // PATH via `which` (handles PATHEXT on Windows).
    #[cfg(not(windows))]
    for name in ["stockfish", "stockfish.exe"] {
        if let Ok(iter) = which::which_all(name) {
            for found in iter {
                push(found.to_string_lossy().into_owned());
            }
        }
        if let Ok(single) = which::which(name) {
            push(single.to_string_lossy().into_owned());
        }
    }

    #[cfg(target_os = "linux")]
    {
        for path in [
            "/usr/bin/stockfish",
            "/usr/local/bin/stockfish",
            "/usr/games/stockfish",
            "/snap/bin/stockfish",
        ] {
            push(path.to_string());
        }
    }

    #[cfg(target_os = "macos")]
    {
        for path in [
            "/opt/homebrew/bin/stockfish",
            "/usr/local/bin/stockfish",
            "/Applications/Stockfish.app/Contents/MacOS/stockfish",
        ] {
            push(path.to_string());
        }
    }

    #[cfg(windows)]
    {
        // PATH first, covering every official exe name.
        for name in STOCKFISH_WINDOWS_EXE_NAMES {
            if let Ok(iter) = which::which_all(name) {
                for found in iter {
                    push(found.to_string_lossy().into_owned());
                }
            }
            if let Ok(single) = which::which(name) {
                push(single.to_string_lossy().into_owned());
            }
        }

        // Fixed install dirs x every official exe name.
        let mut dirs: Vec<String> = vec![
            r"C:\Program Files\stockfish".to_string(),
            r"C:\Program Files (x86)\stockfish".to_string(),
        ];
        if let Ok(pf) = std::env::var("ProgramFiles") {
            dirs.push(format!("{pf}\\stockfish"));
            dirs.push(format!("{pf}\\stockfish (x86)"));
        }
        if let Ok(pfx86) = std::env::var("ProgramFiles(x86)") {
            dirs.push(format!("{pfx86}\\stockfish"));
        }
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            dirs.push(format!("{local}\\Programs\\stockfish"));
        }
        // Extracted official zips: Extract All preserves the `stockfish/`
        // subfolder, but users may also flatten the exe one level up.
        if let Ok(profile) = std::env::var("USERPROFILE") {
            dirs.push(format!("{profile}\\Downloads\\stockfish"));
            dirs.push(format!("{profile}\\Downloads"));
        }
        for dir in &dirs {
            for exe in STOCKFISH_WINDOWS_EXE_NAMES {
                push(format!("{dir}\\{exe}"));
            }
        }
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        for path in ["/usr/bin/stockfish", "/usr/local/bin/stockfish"] {
            push(path.to_string());
        }
    }

    out
}

async fn probe_first_successful(candidates: &[String]) -> Option<(String, String)> {
    for path in candidates {
        let mut engine = match UciEngine::spawn(path) {
            Ok(e) => e,
            Err(_) => continue,
        };
        let ok = engine.handshake().await.is_ok();
        let name = if ok {
            engine
                .name()
                .map(str::to_string)
                .unwrap_or_else(|| engine_name_from_path(path))
        } else {
            engine.quit().await;
            continue;
        };
        engine.quit().await;
        return Some((path.clone(), name));
    }
    None
}

#[tauri::command]
#[specta::specta]
pub async fn autodetect_stockfish(
    app: tauri::AppHandle,
) -> Result<Option<EngineConfig>, CommandError> {
    // Fast re-check under fresh config snapshot; respects opt-out and non-empty.
    let cfg = config::load_config();
    if cfg.disable_stockfish_autodetect == Some(true) {
        return Ok(None);
    }
    if cfg.engines.as_ref().is_some_and(|engines| !engines.is_empty()) {
        return Ok(None);
    }

    let candidates = stockfish_candidates();
    let Some((path, name)) = probe_first_successful(&candidates).await else {
        return Ok(None);
    };

    // Re-check after potentially long probe to avoid races (two windows).
    let mut fresh = config::load_config();
    if fresh.disable_stockfish_autodetect == Some(true) {
        return Ok(None);
    }
    if fresh.engines.as_ref().is_some_and(|engines| !engines.is_empty()) {
        return Ok(None);
    }

    let engine = EngineConfig {
        name: name.clone(),
        path: path.clone(),
        settings: EngineSettings::default(),
        advanced: HashMap::new(),
    };
    fresh.engines = Some(vec![engine.clone()]);
    config::write_config_file(&fresh)?;
    let _ = app.emit(
        "config-changed",
        ConfigPatch {
            engines: Some(vec![engine.clone()]),
            ..ConfigPatch::default()
        },
    );
    Ok(Some(engine))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_name_from_path_falls_back_to_basename() {
        assert_eq!(engine_name_from_path("/usr/bin/stockfish"), "stockfish");
        assert_eq!(engine_name_from_path("stockfish"), "stockfish");
    }

    #[test]
    fn stockfish_candidates_are_deduped() {
        let candidates = stockfish_candidates();
        let set: HashSet<_> = candidates.iter().collect();
        assert_eq!(candidates.len(), set.len(), "candidates must be deduped");
    }

    #[test]
    fn stockfish_windows_exe_names_cover_official_builds() {
        // Basenames verified against the 8 `stockfish-windows-*.zip` files
        // from stockfishchess.org/download (exe at `stockfish/<name>.exe`).
        let expected = [
            "stockfish.exe",
            "stockfish-windows-x86-64-avx512icl.exe",
            "stockfish-windows-x86-64-vnni512.exe",
            "stockfish-windows-x86-64-avx512.exe",
            "stockfish-windows-x86-64-avxvnni.exe",
            "stockfish-windows-x86-64-bmi2.exe",
            "stockfish-windows-x86-64-avx2.exe",
            "stockfish-windows-x86-64-sse41-popcnt.exe",
            "stockfish-windows-x86-64.exe",
        ];
        assert_eq!(STOCKFISH_WINDOWS_EXE_NAMES, expected);
        // Fastest-first so the handshake probe picks the best usable build.
        let pos = |name: &str| {
            STOCKFISH_WINDOWS_EXE_NAMES
                .iter()
                .position(|n| *n == name)
                .unwrap()
        };
        assert!(
            pos("stockfish-windows-x86-64-avx512icl.exe")
                < pos("stockfish-windows-x86-64-avx2.exe")
        );
        assert!(pos("stockfish-windows-x86-64-avx2.exe") < pos("stockfish-windows-x86-64.exe"));
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn stockfish_candidates_include_common_linux_paths() {
        // On this Linux CI host, fixed fallbacks must be present regardless of PATH.
        let candidates = stockfish_candidates();
        for expected in ["/usr/bin/stockfish", "/usr/local/bin/stockfish"] {
            assert!(
                candidates.contains(&expected.to_string()),
                "missing expected candidate {expected}"
            );
        }
    }
}
