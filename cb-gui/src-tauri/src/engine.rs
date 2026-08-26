use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use chess_browser_core::config::EngineConfig;
use chess_browser_core::uci::{AnalysisCommand, AnalysisLimits, AnalysisSink, UciEngine, UciInfo};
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
pub fn engine_stop(
    label: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<(), CommandError> {
    kill_engine(&state.engine_tasks, &label);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_name_from_path_falls_back_to_basename() {
        assert_eq!(engine_name_from_path("/usr/bin/stockfish"), "stockfish");
        assert_eq!(engine_name_from_path("stockfish"), "stockfish");
    }
}
