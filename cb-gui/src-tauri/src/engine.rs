use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chess_browser_core::BoardState;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::mpsc;
use tokio::sync::Mutex as AsyncMutex;
use vampirc_uci::parse_one;
use vampirc_uci::uci::{UciFen, UciInfoAttribute, UciMessage, UciOptionConfig, UciTimeControl};
use vampirc_uci::Serializable;

use crate::dto::{EngineConfig, EngineHandshakeDto, EngineInfoDto, EngineLineDto, UciOptionDto};

const UCIOK_TIMEOUT: Duration = Duration::from_secs(10);
const READYOK_TIMEOUT: Duration = Duration::from_secs(5);
const STOP_TIMEOUT: Duration = Duration::from_secs(5);
const INFO_EMIT_INTERVAL: Duration = Duration::from_millis(300);

struct EngineProcess {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl EngineProcess {
    fn spawn(path: &str) -> Result<Self, String> {
        let mut child = Command::new(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Failed to launch engine at {}: {}", path, e))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "Engine stdin unavailable".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Engine stdout unavailable".to_string())?;
        Ok(Self {
            child,
            stdin,
            stdout: BufReader::new(stdout),
        })
    }

    async fn send(&mut self, message: &UciMessage) -> Result<(), String> {
        self.stdin
            .write_all(message.serialize().as_bytes())
            .await
            .map_err(|e| format!("Failed to write to engine: {}", e))?;
        self.stdin
            .write_all(b"\n")
            .await
            .map_err(|e| format!("Failed to write to engine: {}", e))?;
        self.stdin
            .flush()
            .await
            .map_err(|e| format!("Failed to write to engine: {}", e))
    }

    async fn read_line(&mut self) -> Result<Option<String>, String> {
        loop {
            let mut line = String::new();
            let read = self
                .stdout
                .read_line(&mut line)
                .await
                .map_err(|e| format!("Failed to read from engine: {}", e))?;
            if read == 0 {
                return Ok(None);
            }
            let trimmed = line.trim_end().to_string();
            if !trimmed.is_empty() {
                return Ok(Some(trimmed));
            }
        }
    }

    async fn handshake(
        &mut self,
    ) -> Result<(Option<String>, Option<String>, Vec<UciOptionConfig>), String> {
        self.send(&UciMessage::Uci).await?;

        let startup = tokio::time::timeout(UCIOK_TIMEOUT, self.wait_until_uciok())
            .await
            .map_err(|_| {
                "Handshake timed out - the engine did not respond to \"uci\".".to_string()
            })??;
        let (name, author, options) = collect_startup(startup);

        self.send(&UciMessage::IsReady).await?;
        tokio::time::timeout(READYOK_TIMEOUT, self.wait_until_ready())
            .await
            .map_err(|_| "Handshake timed out - the engine did not become ready.".to_string())??;

        Ok((name, author, options))
    }

    async fn wait_until_uciok(&mut self) -> Result<Vec<String>, String> {
        let mut lines = Vec::new();
        loop {
            let line = self
                .read_line()
                .await?
                .ok_or_else(|| "Engine exited during handshake.".to_string())?;
            if matches!(parse_one(&line), UciMessage::UciOk) {
                return Ok(lines);
            }
            lines.push(line);
        }
    }

    async fn wait_until_ready(&mut self) -> Result<(), String> {
        loop {
            let line = self
                .read_line()
                .await?
                .ok_or_else(|| "Engine exited before becoming ready.".to_string())?;
            if matches!(parse_one(&line), UciMessage::ReadyOk) {
                return Ok(());
            }
        }
    }

    async fn quit(&mut self) {
        let _ = self.send(&UciMessage::Quit).await;
        let _ = self.child.kill().await;
        let _ = self.child.wait().await;
    }

    fn decompose(self) -> (Child, ChildStdin, BufReader<ChildStdout>) {
        (self.child, self.stdin, self.stdout)
    }
}

pub fn collect_startup(
    lines: impl IntoIterator<Item = String>,
) -> (Option<String>, Option<String>, Vec<UciOptionConfig>) {
    let mut name = None;
    let mut author = None;
    let mut options = Vec::new();
    for line in lines {
        match parse_one(&line) {
            UciMessage::Id {
                name: id_name,
                author: id_author,
            } => {
                if name.is_none() {
                    name = id_name;
                }
                if author.is_none() {
                    author = id_author;
                }
            }
            UciMessage::Option(option) => options.push(option),
            _ => {}
        }
    }
    (name, author, options)
}

fn engine_name_from_path(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

#[tauri::command]
pub async fn engine_handshake(path: String) -> Result<EngineHandshakeDto, String> {
    let mut process = EngineProcess::spawn(&path)?;
    let result = process.handshake().await;
    process.quit().await;
    let (name, author, options) = result?;
    Ok(EngineHandshakeDto {
        name: name.unwrap_or_else(|| engine_name_from_path(&path)),
        author,
        options: options.iter().map(UciOptionDto::from).collect(),
    })
}

// ---------------------------------------------------------------------------
// Long-lived analysis: one engine process per game window.
// ---------------------------------------------------------------------------

static NEXT_TASK_ID: AtomicU64 = AtomicU64::new(1);

pub enum EngineCommand {
    SetPosition { fen: String },
    Pause,
    Continue,
    Quit,
}

pub struct EngineEntry {
    pub task_id: u64,
    pub tx: mpsc::Sender<EngineCommand>,
    pub child: Arc<AsyncMutex<Child>>,
}

pub type EngineTasks = Arc<Mutex<HashMap<String, EngineEntry>>>;

#[derive(Clone, Default)]
struct LineAggregate {
    score_cp: Option<i32>,
    score_mate: Option<i32>,
    pv: Vec<String>,
}

fn build_option_messages(config: &EngineConfig) -> Vec<UciMessage> {
    let mut out: Vec<UciMessage> = Vec::new();
    let mut set = |name: &str, value: String| {
        out.push(UciMessage::SetOption {
            name: name.to_string(),
            value: Some(value),
        });
    };
    set("Threads", config.settings.threads.to_string());
    set("Hash", config.settings.hash.to_string());
    set("MultiPV", config.settings.multi_pv.to_string());
    set("Move Overhead", config.settings.move_overhead.to_string());
    set("Ponder", config.settings.ponder.to_string());
    set("OwnBook", config.settings.own_book.to_string());
    set(
        "UCI_LimitStrength",
        config.settings.limit_strength.to_string(),
    );
    for (name, value) in &config.advanced {
        let value = match value {
            serde_json::Value::Bool(b) => b.to_string(),
            serde_json::Value::Number(n) => n.to_string(),
            serde_json::Value::String(s) => s.clone(),
            _ => continue,
        };
        set(name, value);
    }
    out
}

fn handle_info(
    lines: &mut HashMap<u16, LineAggregate>,
    best_depth: &mut u32,
    nps: &mut u64,
    attrs: &[UciInfoAttribute],
) -> bool {
    let mut depth = None;
    let mut pv_index = 1u16;
    let mut score_cp = None;
    let mut score_mate = None;
    let mut pv: Option<Vec<String>> = None;

    for attr in attrs {
        match attr {
            UciInfoAttribute::Depth(d) => depth = Some(*d as u32),
            UciInfoAttribute::MultiPv(m) => pv_index = *m,
            UciInfoAttribute::Score { cp, mate, .. } => {
                score_cp = *cp;
                score_mate = mate.map(|m| m as i32);
            }
            UciInfoAttribute::Nps(n) => *nps = *n,
            UciInfoAttribute::Pv(moves) => {
                pv = Some(moves.iter().map(|m| m.to_string()).collect());
            }
            _ => {}
        }
    }

    let mut depth_changed = false;
    if let Some(d) = depth {
        if d > *best_depth {
            *best_depth = d;
            depth_changed = true;
        }
    }
    if let Some(pv) = pv {
        lines.insert(
            pv_index,
            LineAggregate {
                score_cp,
                score_mate,
                pv,
            },
        );
    }
    depth_changed
}

fn depth_reached(best_depth: u32, max_depth: u32) -> bool {
    best_depth >= max_depth.max(1)
}

fn pv_to_san(fen: &str, uci_moves: &[String]) -> Vec<String> {
    let mut board = match BoardState::new(Some(fen)) {
        Ok(board) => board,
        Err(_) => return uci_moves.to_vec(),
    };
    let mut out = Vec::with_capacity(uci_moves.len());
    for mv in uci_moves {
        match board.try_move(mv) {
            Ok(result) => out.push(result.san),
            Err(_) => break,
        }
    }
    out
}

fn build_lines_dto(lines: &HashMap<u16, LineAggregate>, fen: &str) -> Vec<EngineLineDto> {
    let mut indexes: Vec<&u16> = lines.keys().collect();
    indexes.sort();
    let invert = fen.split_whitespace().nth(1) == Some("b");
    indexes
        .iter()
        .map(|idx| {
            let agg = &lines[idx];
            EngineLineDto {
                pv: pv_to_san(fen, &agg.pv),
                uci_pv: agg.pv.clone(),
                score_cp: agg.score_cp.map(|v| if invert { -v } else { v }),
                score_mate: agg.score_mate.map(|v| if invert { -v } else { v }),
            }
        })
        .collect()
}

// Flat args mirror the UCI info stream fields; grouping them into a struct
// would not reduce complexity at the five call sites.
#[allow(clippy::too_many_arguments)]
fn emit_info(
    channel: &tauri::ipc::Channel<EngineInfoDto>,
    fen: &str,
    depth: u32,
    max_depth_reached: bool,
    nps: u64,
    supports_multi_pv: bool,
    lines: &HashMap<u16, LineAggregate>,
    status: &str,
) {
    let _ = channel.send(EngineInfoDto {
        fen: fen.to_string(),
        depth,
        max_depth_reached,
        nps,
        supports_multi_pv,
        lines: build_lines_dto(lines, fen),
        status: status.to_string(),
    });
}

async fn analysis_send(stdin: &AsyncMutex<ChildStdin>, message: &UciMessage) -> Result<(), String> {
    let mut stdin = stdin.lock().await;
    stdin
        .write_all(message.serialize().as_bytes())
        .await
        .map_err(|e| format!("Failed to write to engine: {}", e))?;
    stdin
        .write_all(b"\n")
        .await
        .map_err(|e| format!("Failed to write to engine: {}", e))?;
    stdin
        .flush()
        .await
        .map_err(|e| format!("Failed to write to engine: {}", e))
}

async fn read_line(stdout: &mut BufReader<ChildStdout>) -> Result<Option<String>, String> {
    loop {
        let mut line = String::new();
        let read = stdout
            .read_line(&mut line)
            .await
            .map_err(|e| format!("Failed to read from engine: {}", e))?;
        if read == 0 {
            return Ok(None);
        }
        let trimmed = line.trim_end().to_string();
        if !trimmed.is_empty() {
            return Ok(Some(trimmed));
        }
    }
}

async fn drain_until_bestmove(stdout: &mut BufReader<ChildStdout>) -> Result<(), String> {
    let result = tokio::time::timeout(STOP_TIMEOUT, async {
        loop {
            let line = read_line(stdout).await?;
            match line {
                Some(raw) => {
                    if matches!(parse_one(&raw), UciMessage::BestMove { .. }) {
                        return Ok(());
                    }
                }
                None => return Err("Engine exited while stopping.".to_string()),
            }
        }
    })
    .await;
    match result {
        Ok(inner) => inner,
        Err(_) => Err("Timed out waiting for the engine to stop.".to_string()),
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_engine_task(
    mut stdout: BufReader<ChildStdout>,
    stdin: Arc<AsyncMutex<ChildStdin>>,
    child: Arc<AsyncMutex<Child>>,
    initial_fen: String,
    max_depth: u32,
    stop_at_max_depth: bool,
    supports_multi_pv: bool,
    on_info: tauri::ipc::Channel<EngineInfoDto>,
    mut rx: mpsc::Receiver<EngineCommand>,
    registry: EngineTasks,
    label: String,
    task_id: u64,
) {
    let max_depth = max_depth.max(1);
    let mut fen = initial_fen;
    let mut unlimited = false;
    let mut searching = true;
    let mut stop_requested = false;
    let mut best_depth = 0u32;
    let mut max_depth_reached = false;
    let mut nps = 0u64;
    let mut lines: HashMap<u16, LineAggregate> = HashMap::new();
    let mut last_emit = std::time::Instant::now();

    emit_info(
        &on_info,
        &fen,
        0,
        false,
        0,
        supports_multi_pv,
        &lines,
        "searching",
    );

    loop {
        tokio::select! {
            biased;
            cmd = rx.recv() => {
                match cmd {
                    Some(EngineCommand::SetPosition { fen: new_fen }) => {
                        if searching {
                            let _ = analysis_send(&stdin, &UciMessage::Stop).await;
                            let _ = drain_until_bestmove(&mut stdout).await;
                        }
                        fen = new_fen;
                        unlimited = false;
                        searching = true;
                        stop_requested = false;
                        best_depth = 0;
                        max_depth_reached = false;
                        nps = 0;
                        lines.clear();
                        last_emit = std::time::Instant::now();
                        let _ = analysis_send(
                            &stdin,
                            &UciMessage::Position {
                                startpos: false,
                                fen: Some(UciFen(fen.clone())),
                                moves: vec![],
                            },
                        )
                        .await;
                        let _ = analysis_send(
                            &stdin,
                            &UciMessage::Go {
                                time_control: Some(UciTimeControl::Infinite),
                                search_control: None,
                            },
                        )
                        .await;
                        emit_info(
                            &on_info,
                            &fen,
                            0,
                            false,
                            0,
                            supports_multi_pv,
                            &lines,
                            "searching",
                        );
                    }
                    Some(EngineCommand::Pause) => {
                        if searching && !stop_requested {
                            let _ = analysis_send(&stdin, &UciMessage::Stop).await;
                            stop_requested = true;
                        }
                    }
                    Some(EngineCommand::Continue) => {
                        unlimited = true;
                        if !searching {
                            let _ = analysis_send(
                                &stdin,
                                &UciMessage::Go {
                                    time_control: Some(UciTimeControl::Infinite),
                                    search_control: None,
                                },
                            )
                            .await;
                            searching = true;
                            emit_info(
                                &on_info,
                                &fen,
                                best_depth,
                                max_depth_reached,
                                nps,
                                supports_multi_pv,
                                &lines,
                                "searching",
                            );
                        }
                    }
                    Some(EngineCommand::Quit) | None => break,
                }
            }
            line = read_line(&mut stdout) => {
                match line {
                    Ok(Some(raw)) => {
                        match parse_one(&raw) {
                            UciMessage::BestMove { .. } => {
                                if searching && stop_requested {
                                    searching = false;
                                    stop_requested = false;
                                    emit_info(
                                        &on_info,
                                        &fen,
                                        best_depth,
                                        max_depth_reached,
                                        nps,
                                        supports_multi_pv,
                                        &lines,
                                        "paused",
                                    );
                                }
                            }
                            UciMessage::Info(attrs) => {
                                let depth_changed =
                                    handle_info(&mut lines, &mut best_depth, &mut nps, &attrs);
                                if depth_reached(best_depth, max_depth) {
                                    max_depth_reached = true;
                                }
                                if stop_at_max_depth
                                    && !unlimited
                                    && searching
                                    && !stop_requested
                                    && max_depth_reached
                                {
                                    let _ = analysis_send(&stdin, &UciMessage::Stop).await;
                                    stop_requested = true;
                                }
                                let now = std::time::Instant::now();
                                if searching
                                    && (depth_changed
                                        || now.duration_since(last_emit) >= INFO_EMIT_INTERVAL)
                                {
                                    last_emit = now;
                                    emit_info(
                                        &on_info,
                                        &fen,
                                        best_depth,
                                        max_depth_reached,
                                        nps,
                                        supports_multi_pv,
                                        &lines,
                                        "searching",
                                    );
                                }
                            }
                            _ => {}
                        }
                    }
                    Ok(None) | Err(_) => {
                        let _ = on_info.send(EngineInfoDto {
                            fen: fen.clone(),
                            depth: best_depth,
                            max_depth_reached,
                            nps,
                            supports_multi_pv,
                            lines: build_lines_dto(&lines, &fen),
                            status: "stopped".into(),
                        });
                        break;
                    }
                }
            }
        }
    }

    let _ = analysis_send(&stdin, &UciMessage::Quit).await;
    let mut child = child.lock().await;
    let _ = child.kill().await;
    let _ = child.wait().await;

    let mut guard = registry.lock().unwrap();
    if let Some(entry) = guard.get(&label) {
        if entry.task_id == task_id {
            guard.remove(&label);
        }
    }
}

fn kill_child(child: &Arc<AsyncMutex<Child>>) {
    let child = Arc::clone(child);
    tauri::async_runtime::spawn(async move {
        let mut child = child.lock().await;
        let _ = child.kill().await;
        let _ = child.wait().await;
    });
}

pub fn kill_engine(registry: &EngineTasks, label: &str) {
    if let Some(entry) = registry.lock().unwrap().remove(label) {
        let _ = entry.tx.try_send(EngineCommand::Quit);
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
        let _ = entry.tx.try_send(EngineCommand::Quit);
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
) -> Result<(), String> {
    if let Some(entry) = state.engine_tasks.lock().unwrap().remove(&label) {
        let _ = entry.tx.try_send(EngineCommand::Quit);
        kill_child(&entry.child);
    }

    let mut process = EngineProcess::spawn(&config.path)?;
    let (_, _, options) = process.handshake().await?;
    let supports_multi_pv = options
        .iter()
        .any(|option| option.get_name().eq_ignore_ascii_case("MultiPV"));
    for message in build_option_messages(&config) {
        process.send(&message).await?;
    }
    process.send(&UciMessage::UciNewGame).await?;
    process
        .send(&UciMessage::Position {
            startpos: false,
            fen: Some(UciFen(fen.clone())),
            moves: vec![],
        })
        .await?;
    process
        .send(&UciMessage::Go {
            time_control: Some(UciTimeControl::Infinite),
            search_control: None,
        })
        .await?;

    let (child, stdin, stdout) = process.decompose();
    let child = Arc::new(AsyncMutex::new(child));
    let stdin = Arc::new(AsyncMutex::new(stdin));
    let (tx, rx) = mpsc::channel(16);
    let task_id = NEXT_TASK_ID.fetch_add(1, Ordering::SeqCst);
    let registry = Arc::clone(&state.engine_tasks);

    tauri::async_runtime::spawn(run_engine_task(
        stdout,
        Arc::clone(&stdin),
        Arc::clone(&child),
        fen,
        max_depth,
        stop_at_max_depth,
        supports_multi_pv,
        on_info,
        rx,
        Arc::clone(&registry),
        label.clone(),
        task_id,
    ));

    registry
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
) -> Result<(), String> {
    let tx = state
        .engine_tasks
        .lock()
        .unwrap()
        .get(&label)
        .map(|entry| entry.tx.clone());
    if let Some(tx) = tx {
        tx.send(EngineCommand::SetPosition { fen })
            .await
            .map_err(|e| format!("Engine is not running: {}", e))?;
    }
    Ok(())
}

#[tauri::command]
pub async fn engine_pause(
    label: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<(), String> {
    let tx = state
        .engine_tasks
        .lock()
        .unwrap()
        .get(&label)
        .map(|entry| entry.tx.clone());
    if let Some(tx) = tx {
        tx.send(EngineCommand::Pause)
            .await
            .map_err(|e| format!("Engine is not running: {}", e))?;
    }
    Ok(())
}

#[tauri::command]
pub async fn engine_continue(
    label: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<(), String> {
    let tx = state
        .engine_tasks
        .lock()
        .unwrap()
        .get(&label)
        .map(|entry| entry.tx.clone());
    if let Some(tx) = tx {
        tx.send(EngineCommand::Continue)
            .await
            .map_err(|e| format!("Engine is not running: {}", e))?;
    }
    Ok(())
}

#[tauri::command]
pub fn engine_stop(label: String, state: tauri::State<'_, crate::AppState>) -> Result<(), String> {
    kill_engine(&state.engine_tasks, &label);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use vampirc_uci::uci::{UciMove, UciSquare};

    const STOCKFISH_STARTUP: &str = "\
Stockfish 18 by the Stockfish developers (see AUTHORS file)
id name Stockfish 18
id author the Stockfish developers (see AUTHORS file)

option name Debug Log File type string default <empty>
option name NumaPolicy type string default auto
option name Threads type spin default 1 min 1 max 1024
option name Hash type spin default 16 min 1 max 33554432
option name Clear Hash type button
option name Ponder type check default false
option name MultiPV type spin default 1 min 1 max 256
option name Skill Level type spin default 20 min 0 max 20
option name Move Overhead type spin default 10 min 0 max 5000
option name UCI_Chess960 type check default false
uciok";

    #[test]
    fn collect_startup_extracts_identity_and_options() {
        let (name, author, options) =
            collect_startup(STOCKFISH_STARTUP.lines().map(str::to_string));
        assert_eq!(name.as_deref(), Some("Stockfish 18"));
        assert_eq!(
            author.as_deref(),
            Some("the Stockfish developers (see AUTHORS file)")
        );
        assert_eq!(options.len(), 10);
        assert_eq!(options[0].get_name(), "Debug Log File");
        assert_eq!(options[0].get_type_str(), "string");
        assert_eq!(options[1].get_name(), "NumaPolicy");
        assert_eq!(options[2].get_type_str(), "spin");
        assert_eq!(options[2].get_name(), "Threads");
        assert_eq!(options[4].get_type_str(), "button");
        assert_eq!(options[5].get_type_str(), "check");
    }

    #[test]
    fn collect_startup_parses_combo_variants() {
        let line = "option name Style type combo default Solid var Solid var Normal var Risky";
        let (_, _, options) = collect_startup(vec![line.to_string()]);
        assert_eq!(options.len(), 1);
        match &options[0] {
            UciOptionConfig::Combo { default, var, .. } => {
                assert_eq!(default.as_deref(), Some("Solid"));
                assert_eq!(var, &["Solid", "Normal", "Risky"]);
            }
            other => panic!("expected combo option, got {:?}", other),
        }
    }

    #[test]
    fn collect_startup_keeps_first_id() {
        let lines = vec![
            "id name Engine A".to_string(),
            "id author First Author".to_string(),
            "id name Engine B".to_string(),
        ];
        let (name, author, _) = collect_startup(lines);
        assert_eq!(name.as_deref(), Some("Engine A"));
        assert_eq!(author.as_deref(), Some("First Author"));
    }

    #[test]
    fn engine_name_from_path_falls_back_to_basename() {
        assert_eq!(engine_name_from_path("/usr/bin/stockfish"), "stockfish");
        assert_eq!(engine_name_from_path("stockfish"), "stockfish");
    }

    #[test]
    fn build_option_messages_applies_settings_and_advanced() {
        use std::collections::HashMap;

        let mut advanced = HashMap::new();
        advanced.insert("Skill Level".to_string(), serde_json::json!(5));
        advanced.insert("UCI_ShowWDL".to_string(), serde_json::json!(true));
        let config = EngineConfig {
            name: "Engine".into(),
            path: "/bin/engine".into(),
            settings: crate::dto::EngineSettings {
                threads: 4,
                hash: 64,
                multi_pv: 2,
                move_overhead: 10,
                ponder: false,
                own_book: true,
                limit_strength: false,
            },
            advanced,
        };

        let rendered: Vec<String> = build_option_messages(&config)
            .iter()
            .map(|message| message.serialize())
            .collect();
        assert_eq!(rendered[0], "setoption name Threads value 4");
        assert_eq!(rendered[1], "setoption name Hash value 64");
        assert_eq!(rendered[2], "setoption name MultiPV value 2");
        assert_eq!(rendered[3], "setoption name Move Overhead value 10");
        assert_eq!(rendered[4], "setoption name Ponder value false");
        assert_eq!(rendered[5], "setoption name OwnBook value true");
        assert_eq!(rendered[6], "setoption name UCI_LimitStrength value false");
        assert!(rendered.contains(&"setoption name Skill Level value 5".into()));
        assert!(rendered.contains(&"setoption name UCI_ShowWDL value true".into()));
    }

    #[test]
    fn handle_info_aggregates_depth_score_and_pv() {
        let mut lines = HashMap::new();
        let mut best_depth = 0u32;
        let mut nps = 0u64;
        let attrs = vec![
            UciInfoAttribute::Depth(18),
            UciInfoAttribute::MultiPv(1),
            UciInfoAttribute::Score {
                cp: Some(32),
                mate: None,
                lower_bound: None,
                upper_bound: None,
            },
            UciInfoAttribute::Nps(1_234_567),
            UciInfoAttribute::Pv(vec![UciMove::from_to(
                UciSquare::from('e', 2),
                UciSquare::from('e', 4),
            )]),
        ];

        let changed = handle_info(&mut lines, &mut best_depth, &mut nps, &attrs);
        assert!(changed);
        assert_eq!(best_depth, 18);
        assert_eq!(nps, 1_234_567);

        let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let dto = build_lines_dto(&lines, fen);
        assert_eq!(dto.len(), 1);
        assert_eq!(dto[0].score_cp, Some(32));
        assert_eq!(dto[0].pv, vec!["e4"]);
        assert_eq!(dto[0].uci_pv, vec!["e2e4"]);
    }

    #[test]
    fn handle_info_keeps_depth_best_so_far() {
        let mut lines = HashMap::new();
        let mut best_depth = 0u32;
        let mut nps = 0u64;
        let attrs = vec![UciInfoAttribute::Depth(5)];
        handle_info(&mut lines, &mut best_depth, &mut nps, &attrs);
        assert_eq!(best_depth, 5);
        let attrs = vec![UciInfoAttribute::Depth(7)];
        let changed = handle_info(&mut lines, &mut best_depth, &mut nps, &attrs);
        assert!(changed);
        assert_eq!(best_depth, 7);
        let attrs = vec![UciInfoAttribute::Depth(4)];
        let changed = handle_info(&mut lines, &mut best_depth, &mut nps, &attrs);
        assert!(!changed);
        assert_eq!(best_depth, 7);
    }

    #[test]
    fn depth_reached_uses_a_positive_max_depth() {
        assert!(!depth_reached(17, 18));
        assert!(depth_reached(18, 18));
        assert!(depth_reached(19, 18));
        assert!(depth_reached(1, 0));
    }

    #[test]
    fn pv_to_san_converts_uci_line() {
        let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let san = pv_to_san(fen, &["e2e4".into(), "e7e5".into(), "g1f3".into()]);
        assert_eq!(san, vec!["e4", "e5", "Nf3"]);
    }

    #[test]
    fn pv_to_san_converts_standard_castling_uci() {
        let fen = "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1";
        assert_eq!(pv_to_san(fen, &["e1g1".into()]), vec!["O-O"]);
        assert_eq!(pv_to_san(fen, &["e1c1".into()]), vec!["O-O-O"]);
    }

    #[test]
    fn build_lines_dto_inverts_scores_when_black_to_move() {
        let mut lines = HashMap::new();
        lines.insert(
            1,
            LineAggregate {
                score_cp: Some(32),
                score_mate: Some(-5),
                pv: vec!["e7e5".into()],
            },
        );
        let black_fen = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
        let dto = build_lines_dto(&lines, black_fen);
        assert_eq!(dto[0].score_cp, Some(-32));
        assert_eq!(dto[0].score_mate, Some(5));

        let white_fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let dto = build_lines_dto(&lines, white_fen);
        assert_eq!(dto[0].score_cp, Some(32));
        assert_eq!(dto[0].score_mate, Some(-5));
    }
}
