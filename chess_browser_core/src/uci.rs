//! UCI chess-engine client, decoupled from any UI layer.
//!
//! Owns the engine subprocess (spawn/handshake/quit), maps app-level engine
//! settings onto `setoption` messages, and drives long-running analysis with
//! multipv aggregation, SAN conversion and the stop-at-max-depth policy.
//! Updates are delivered to the caller through the [`AnalysisSink`] callback,
//! so both the GUI and future CLI frontends can consume the same stream.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{mpsc, Mutex as AsyncMutex};
use vampirc_uci::parse_one;
use vampirc_uci::uci::{UciFen, UciInfoAttribute, UciMessage, UciOptionConfig, UciTimeControl};
use vampirc_uci::Serializable;

use crate::config::EngineConfig;

/// Maximum time to wait for `uciok` during the handshake.
const UCIOK_TIMEOUT: Duration = Duration::from_secs(10);
/// Maximum time to wait for `readyok` during the handshake.
const READYOK_TIMEOUT: Duration = Duration::from_secs(5);
/// Maximum time to wait for `bestmove` after sending `stop`.
const STOP_TIMEOUT: Duration = Duration::from_secs(5);
/// Minimum interval between analysis snapshots emitted without a new depth.
const INFO_EMIT_INTERVAL: Duration = Duration::from_millis(300);
/// How often a bounded [`UciEngine::search`] checks its cancel flag.
const SEARCH_CANCEL_POLL: Duration = Duration::from_millis(50);

// ---------------------------------------------------------------------------
// Engine process plumbing
// ---------------------------------------------------------------------------

pub struct EngineProcess {
    child: Arc<AsyncMutex<Child>>,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl EngineProcess {
    pub fn spawn(path: &str) -> Result<Self, String> {
        // Win32 CREATE_NO_WINDOW flag for `CreateProcess`: prevents the
        // brief conhost flash when a GUI (no-console) parent spawns the
        // console-subsystem Stockfish binary.
        #[cfg(windows)]
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let mut cmd = Command::new(path);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            // Never leak an engine: dropping the last handle (e.g. a
            // panicking analysis task) kills the process.
            .kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        let mut child = cmd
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
            child: Arc::new(AsyncMutex::new(child)),
            stdin,
            stdout: BufReader::new(stdout),
        })
    }

    pub async fn send(&mut self, message: &UciMessage) -> Result<(), String> {
        send_raw(&mut self.stdin, message).await
    }

    pub async fn read_line(&mut self) -> Result<Option<String>, String> {
        read_line(&mut self.stdout).await
    }

    /// Performs the `uci`/`isready` handshake, returning the engine identity
    /// and its announced options.
    pub async fn handshake(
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

    /// Sends `quit`, kills the process and reaps it.
    pub async fn quit(&mut self) {
        let _ = self.send(&UciMessage::Quit).await;
        let mut child = self.child.lock().await;
        let _ = child.kill().await;
        let _ = child.wait().await;
    }

    /// Shared handle for hard-killing the engine from outside this client.
    pub fn child(&self) -> Arc<AsyncMutex<Child>> {
        Arc::clone(&self.child)
    }
}

async fn send_raw(stdin: &mut ChildStdin, message: &UciMessage) -> Result<(), String> {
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

/// Extracts `(name, author, options)` from the lines an engine printed before
/// `uciok`. The first `id` line wins; later ones are ignored.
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

/// Maps app-level engine settings onto the `setoption` messages sent at
/// startup, in a fixed order followed by any advanced overrides.
pub fn build_option_messages(config: &EngineConfig) -> Vec<UciMessage> {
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

// ---------------------------------------------------------------------------
// Analysis model
// ---------------------------------------------------------------------------

/// Aggregated state of one multipv line of the current search.
#[derive(Clone, Debug, Default)]
pub struct LineAggregate {
    pub score_cp: Option<i32>,
    pub score_mate: Option<i32>,
    pub pv: Vec<String>,
}

/// Folds one `info` message into the aggregation state. Returns true when a
/// new best depth was reached.
pub fn handle_info(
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
    if let Some(d) = depth
        && d > *best_depth
    {
        *best_depth = d;
        depth_changed = true;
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

/// The depth cap counts as reached once the best depth meets or exceeds it
/// (`max_depth <= 0` behaves as 1).
pub fn depth_reached(best_depth: u32, max_depth: u32) -> bool {
    best_depth >= max_depth.max(1)
}

/// Converts a pv of UCI moves into SAN by replaying them from `fen`; on an
/// invalid position or move, the moves decoded so far are returned.
pub fn pv_to_san(fen: &str, uci_moves: &[String]) -> Vec<String> {
    let mut board = match crate::BoardState::new(Some(fen)) {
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

fn black_to_move(fen: &str) -> bool {
    fen.split_whitespace().nth(1) == Some("b")
}

/// Renders the aggregated lines for `fen`: sorted by multipv index, pv
/// converted to SAN, scores oriented white-positive (engine scores are
/// relative to the side to move).
pub fn build_lines(lines: &HashMap<u16, LineAggregate>, fen: &str) -> Vec<UciLine> {
    let mut indexes: Vec<&u16> = lines.keys().collect();
    indexes.sort();
    let invert = black_to_move(fen);
    indexes
        .iter()
        .map(|idx| {
            let agg = &lines[idx];
            UciLine {
                pv: pv_to_san(fen, &agg.pv),
                uci_pv: agg.pv.clone(),
                score_cp: agg.score_cp.map(|v| if invert { -v } else { v }),
                score_mate: agg.score_mate.map(|v| if invert { -v } else { v }),
            }
        })
        .collect()
}

/// One analysis line as reported to the sink: SAN pv, raw UCI pv and
/// white-positive scores.
#[derive(Clone, Debug)]
pub struct UciLine {
    pub pv: Vec<String>,
    pub uci_pv: Vec<String>,
    pub score_cp: Option<i32>,
    pub score_mate: Option<i32>,
}

/// Final state of one bounded [`UciEngine::search`].
#[derive(Clone, Debug)]
pub struct SearchResult {
    /// Deepest completed depth the engine reported.
    pub depth: u32,
    /// Lines sorted by multipv index (best first), white-positive scores.
    pub lines: Vec<UciLine>,
}

/// Why a bounded search did not produce a result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchError {
    /// The caller's cancel flag was raised; the engine was stopped.
    Cancelled,
    /// The engine failed (exited, unreadable output, write error).
    Failed(String),
}

impl std::fmt::Display for SearchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SearchError::Cancelled => f.write_str("The search was cancelled."),
            SearchError::Failed(message) => f.write_str(message),
        }
    }
}

/// True for `info` lines whose score is only a search bound (aspiration
/// window fail-high/fail-low): their score is not the line's value.
fn is_bound_info(attrs: &[UciInfoAttribute]) -> bool {
    attrs.iter().any(|attr| {
        matches!(
            attr,
            UciInfoAttribute::Score { lower_bound: Some(true), .. }
                | UciInfoAttribute::Score { upper_bound: Some(true), .. }
        )
    })
}

/// Lifecycle of the analysis session, mirrored verbatim in UI status strings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnalysisStatus {
    Searching,
    Paused,
    Stopped,
}

impl AnalysisStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            AnalysisStatus::Searching => "searching",
            AnalysisStatus::Paused => "paused",
            AnalysisStatus::Stopped => "stopped",
        }
    }
}

/// Snapshot of an analysis session, carrying everything a frontend needs to
/// refresh its engine panel.
#[derive(Clone, Debug)]
pub struct UciInfo {
    pub fen: String,
    pub depth: u32,
    pub max_depth_reached: bool,
    pub nps: u64,
    pub supports_multi_pv: bool,
    pub lines: Vec<UciLine>,
    pub status: AnalysisStatus,
}

/// Receives every analysis snapshot emitted by [`UciEngine::run_analysis`].
/// Implementations must be cheap; they run inline on the analysis task.
/// `Send` is required because sessions are typically spawned onto an async
/// runtime worker.
pub trait AnalysisSink: Send {
    fn update(&mut self, info: UciInfo);
}

impl<F: FnMut(UciInfo) + Send> AnalysisSink for F {
    fn update(&mut self, info: UciInfo) {
        self(info)
    }
}

/// Commands driving a running analysis session.
#[derive(Debug)]
pub enum AnalysisCommand {
    SetPosition { fen: String },
    Pause,
    Continue,
    Quit,
}

/// Search constraints for one session.
#[derive(Clone, Copy, Debug, Default)]
pub struct AnalysisLimits {
    /// Fixed time per search; `None` means no time limit.
    pub movetime_ms: Option<u64>,
    /// Depth cap surfaced via `max_depth_reached`; also the automatic-stop
    /// threshold when [`Self::stop_at_max_depth`] is set.
    pub max_depth: u32,
    /// Stop the search automatically once `max_depth` is reached.
    pub stop_at_max_depth: bool,
}

/// Multipv aggregation state of one session, reset on every new position.
pub struct AnalysisState {
    max_depth: u32,
    lines: HashMap<u16, LineAggregate>,
    best_depth: u32,
    max_depth_reached: bool,
    nps: u64,
}

impl AnalysisState {
    pub fn new(max_depth: u32) -> Self {
        Self {
            max_depth,
            lines: HashMap::new(),
            best_depth: 0,
            max_depth_reached: false,
            nps: 0,
        }
    }

    /// Clears all search progress for a fresh position.
    pub fn reset(&mut self) {
        self.lines.clear();
        self.best_depth = 0;
        self.max_depth_reached = false;
        self.nps = 0;
    }

    /// Folds an `info` message in, updating the max-depth-reached flag.
    /// Returns true when a new best depth was reached.
    pub fn ingest_info(&mut self, attrs: &[UciInfoAttribute]) -> bool {
        let depth_changed =
            handle_info(&mut self.lines, &mut self.best_depth, &mut self.nps, attrs);
        if depth_reached(self.best_depth, self.max_depth) {
            self.max_depth_reached = true;
        }
        depth_changed
    }

    pub fn best_depth(&self) -> u32 {
        self.best_depth
    }

    pub fn max_depth_reached(&self) -> bool {
        self.max_depth_reached
    }

    /// Builds the reportable snapshot for the given position and status.
    pub fn snapshot(&self, fen: &str, supports_multi_pv: bool, status: AnalysisStatus) -> UciInfo {
        UciInfo {
            fen: fen.to_string(),
            depth: self.best_depth,
            max_depth_reached: self.max_depth_reached,
            nps: self.nps,
            supports_multi_pv,
            lines: build_lines(&self.lines, fen),
            status,
        }
    }
}

fn emit_snapshot(
    sink: &mut dyn AnalysisSink,
    state: &AnalysisState,
    fen: &str,
    supports_multi_pv: bool,
    status: AnalysisStatus,
) {
    sink.update(state.snapshot(fen, supports_multi_pv, status));
}

// ---------------------------------------------------------------------------
// High-level client
// ---------------------------------------------------------------------------

/// Async UCI client wrapping an engine process: launch + handshake, option
/// setup, position/go/stop control and the long-running analysis loop.
pub struct UciEngine {
    process: EngineProcess,
    name: Option<String>,
    author: Option<String>,
    options: Vec<UciOptionConfig>,
}

impl UciEngine {
    /// Spawns the engine binary without handshaking.
    pub fn spawn(path: &str) -> Result<Self, String> {
        Ok(Self {
            process: EngineProcess::spawn(path)?,
            name: None,
            author: None,
            options: Vec::new(),
        })
    }

    /// Performs the UCI handshake, recording identity and options.
    pub async fn handshake(&mut self) -> Result<(), String> {
        let (name, author, options) = self.process.handshake().await?;
        self.name = name;
        self.author = author;
        self.options = options;
        Ok(())
    }

    /// Spawns the engine and completes the handshake in one step.
    pub async fn launch(path: &str) -> Result<Self, String> {
        let mut engine = Self::spawn(path)?;
        engine.handshake().await?;
        Ok(engine)
    }

    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    pub fn author(&self) -> Option<&str> {
        self.author.as_deref()
    }

    pub fn options(&self) -> &[UciOptionConfig] {
        &self.options
    }

    /// True when the engine announced a MultiPV option.
    pub fn supports_multi_pv(&self) -> bool {
        self.options
            .iter()
            .any(|option| option.get_name().eq_ignore_ascii_case("MultiPV"))
    }

    /// Shared handle allowing callers to hard-kill the engine.
    pub fn child(&self) -> Arc<AsyncMutex<Child>> {
        self.process.child()
    }

    /// Sends `setoption` messages for the app-level settings, then
    /// `ucinewgame`.
    pub async fn configure(&mut self, config: &EngineConfig) -> Result<(), String> {
        for message in build_option_messages(config) {
            self.process.send(&message).await?;
        }
        self.process.send(&UciMessage::UciNewGame).await
    }

    /// Sets up the position from a FEN, with no move history.
    pub async fn set_position(&mut self, fen: &str) -> Result<(), String> {
        self.send_position(fen).await
    }

    async fn send_position(&mut self, fen: &str) -> Result<(), String> {
        self.process
            .send(&UciMessage::Position {
                startpos: false,
                fen: Some(UciFen(fen.to_string())),
                moves: vec![],
            })
            .await
    }

    fn go_message(limits: &AnalysisLimits) -> UciMessage {
        // vampirc models time controls with chrono's signed Duration.
        let time_control = match limits.movetime_ms {
            Some(ms) => UciTimeControl::MoveTime(vampirc_uci::Duration::milliseconds(
                ms.min(i64::MAX as u64) as i64,
            )),
            None => UciTimeControl::Infinite,
        };
        UciMessage::Go {
            time_control: Some(time_control),
            search_control: None,
        }
    }

    /// Starts (or restarts) a search under the given limits. Depth caps are
    /// enforced by the stop-at-max-depth policy inside [`Self::run_analysis`].
    pub async fn go(&mut self, limits: &AnalysisLimits) -> Result<(), String> {
        self.process.send(&Self::go_message(limits)).await
    }

    /// Sends `stop` without waiting for `bestmove`.
    pub async fn send_stop(&mut self) -> Result<(), String> {
        self.process.send(&UciMessage::Stop).await
    }

    /// Sends `stop` and waits (bounded) for `bestmove`.
    pub async fn stop(&mut self) -> Result<(), String> {
        self.send_stop().await?;
        let EngineProcess { stdout, .. } = &mut self.process;
        drain_until_bestmove(stdout).await
    }

    /// Reads and parses the next engine message; `None` on EOF.
    pub async fn next_message(&mut self) -> Result<Option<UciMessage>, String> {
        match self.process.read_line().await? {
            Some(raw) => Ok(Some(parse_one(&raw))),
            None => Ok(None),
        }
    }

    /// Sends `quit`, kills the process and reaps it.
    pub async fn quit(&mut self) {
        self.process.quit().await;
    }

    /// Sends one `setoption` message.
    pub async fn set_option(&mut self, name: &str, value: &str) -> Result<(), String> {
        self.process
            .send(&UciMessage::SetOption {
                name: name.to_string(),
                value: Some(value.to_string()),
            })
            .await
    }

    /// Starts a fresh game (`ucinewgame`) and waits for `readyok`, so the
    /// next search does not reuse hash entries from an unrelated game.
    pub async fn new_game(&mut self) -> Result<(), String> {
        self.process.send(&UciMessage::UciNewGame).await?;
        self.process.send(&UciMessage::IsReady).await?;
        tokio::time::timeout(READYOK_TIMEOUT, self.process.wait_until_ready())
            .await
            .map_err(|_| "The engine did not become ready.".to_string())?
    }

    /// Runs one bounded `go depth N` search on `fen` and returns the final
    /// multipv lines (white-positive scores, SAN and UCI pv), sorted by
    /// multipv index. Bound-only (`lowerbound`/`upperbound`) infos are
    /// ignored so the reported scores are exact.
    ///
    /// `cancel` is polled every [`SEARCH_CANCEL_POLL`]; once set, the search
    /// is stopped (`stop` + bounded wait for `bestmove`) and
    /// [`SearchError::Cancelled`] is returned, leaving the engine idle and
    /// reusable. Reads go through a cancel-safe line stream, so polling
    /// never drops a partially read engine line.
    pub async fn search(
        &mut self,
        fen: &str,
        depth: u32,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<SearchResult, SearchError> {
        use std::sync::atomic::Ordering;

        let depth = depth.clamp(1, u32::from(u8::MAX));
        self.send_position(fen).await.map_err(SearchError::Failed)?;
        self.process
            .send(&UciMessage::Go {
                time_control: None,
                search_control: Some(vampirc_uci::uci::UciSearchControl::depth(depth as u8)),
            })
            .await
            .map_err(SearchError::Failed)?;

        let mut lines: HashMap<u16, LineAggregate> = HashMap::new();
        let mut best_depth = 0u32;
        let mut nps = 0u64;
        let EngineProcess { stdin, stdout, .. } = &mut self.process;
        let mut stream = (&mut *stdout).lines();
        let mut poll = tokio::time::interval(SEARCH_CANCEL_POLL);
        poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                line = stream.next_line() => {
                    let raw = match line {
                        Ok(Some(raw)) => raw,
                        Ok(None) => {
                            return Err(SearchError::Failed(
                                "The engine exited during the search.".into(),
                            ))
                        }
                        Err(e) => {
                            return Err(SearchError::Failed(format!(
                                "Failed to read from engine: {e}"
                            )))
                        }
                    };
                    match parse_one(raw.trim_end()) {
                        UciMessage::BestMove { .. } => break,
                        UciMessage::Info(attrs) if !is_bound_info(&attrs) => {
                            handle_info(&mut lines, &mut best_depth, &mut nps, &attrs);
                        }
                        _ => {}
                    }
                }
                _ = poll.tick() => {
                    if cancel.load(Ordering::Relaxed) {
                        let _ = send_raw(stdin, &UciMessage::Stop).await;
                        let _ = tokio::time::timeout(STOP_TIMEOUT, async {
                            while let Ok(Some(raw)) = stream.next_line().await {
                                if matches!(parse_one(raw.trim_end()), UciMessage::BestMove { .. }) {
                                    break;
                                }
                            }
                        })
                        .await;
                        return Err(SearchError::Cancelled);
                    }
                }
            }
        }
        Ok(SearchResult {
            depth: best_depth,
            lines: build_lines(&lines, fen),
        })
    }

    /// Drives a long-lived analysis session: pumps engine output into
    /// multipv aggregation, forwards snapshots to `sink` (on depth change or
    /// every [`INFO_EMIT_INTERVAL`]), applies the stop-at-max-depth policy and
    /// reacts to commands until [`AnalysisCommand::Quit`] or a closed channel.
    /// A dead engine emits one final `Stopped` snapshot. Does not terminate
    /// the process; call [`Self::quit`] afterwards.
    pub async fn run_analysis(
        &mut self,
        initial_fen: String,
        limits: AnalysisLimits,
        supports_multi_pv: bool,
        sink: &mut dyn AnalysisSink,
        rx: &mut mpsc::Receiver<AnalysisCommand>,
    ) {
        let stop_at_max_depth = limits.stop_at_max_depth;
        let mut state = AnalysisState::new(limits.max_depth);
        let mut fen = initial_fen;
        let mut unlimited = false;
        let mut searching = true;
        let mut stop_requested = false;
        let mut last_emit = std::time::Instant::now();

        // Split the process fields so command handling can write to stdin
        // while the polled read future still borrows stdout.
        let EngineProcess { stdin, stdout, .. } = &mut self.process;

        emit_snapshot(sink, &state, &fen, supports_multi_pv, AnalysisStatus::Searching);

        loop {
            tokio::select! {
                biased;
                cmd = rx.recv() => {
                    match cmd {
                        Some(AnalysisCommand::SetPosition { fen: new_fen }) => {
                            if searching {
                                let _ = send_raw(stdin, &UciMessage::Stop).await;
                                let _ = drain_until_bestmove(stdout).await;
                            }
                            fen = new_fen;
                            unlimited = false;
                            searching = true;
                            stop_requested = false;
                            state.reset();
                            last_emit = std::time::Instant::now();
                            let _ = send_position_raw(stdin, &fen).await;
                            let _ = send_raw(stdin, &Self::go_message(&limits)).await;
                            emit_snapshot(sink, &state, &fen, supports_multi_pv, AnalysisStatus::Searching);
                        }
                        Some(AnalysisCommand::Pause) => {
                            if searching && !stop_requested {
                                let _ = send_raw(stdin, &UciMessage::Stop).await;
                                stop_requested = true;
                            }
                        }
                        Some(AnalysisCommand::Continue) => {
                            unlimited = true;
                            if !searching {
                                let _ = send_raw(stdin, &Self::go_message(&limits)).await;
                                searching = true;
                                emit_snapshot(sink, &state, &fen, supports_multi_pv, AnalysisStatus::Searching);
                            }
                        }
                        Some(AnalysisCommand::Quit) | None => break,
                    }
                }
                line = read_line(stdout) => {
                    match line {
                        Ok(Some(raw)) => {
                            match parse_one(&raw) {
                                UciMessage::BestMove { .. } => {
                                    if searching && stop_requested {
                                        searching = false;
                                        stop_requested = false;
                                        emit_snapshot(sink, &state, &fen, supports_multi_pv, AnalysisStatus::Paused);
                                    }
                                }
                                UciMessage::Info(attrs) => {
                                    let depth_changed = state.ingest_info(&attrs);
                                    if stop_at_max_depth
                                        && !unlimited
                                        && searching
                                        && !stop_requested
                                        && state.max_depth_reached()
                                    {
                                        let _ = send_raw(stdin, &UciMessage::Stop).await;
                                        stop_requested = true;
                                    }
                                    let now = std::time::Instant::now();
                                    if searching
                                        && (depth_changed
                                            || now.duration_since(last_emit) >= INFO_EMIT_INTERVAL)
                                    {
                                        last_emit = now;
                                        emit_snapshot(sink, &state, &fen, supports_multi_pv, AnalysisStatus::Searching);
                                    }
                                }
                                _ => {}
                            }
                        }
                        Ok(None) | Err(_) => {
                            emit_snapshot(sink, &state, &fen, supports_multi_pv, AnalysisStatus::Stopped);
                            break;
                        }
                    }
                }
            }
        }
    }
}

async fn send_position_raw(stdin: &mut ChildStdin, fen: &str) -> Result<(), String> {
    send_raw(
        stdin,
        &UciMessage::Position {
            startpos: false,
            fen: Some(UciFen(fen.to_string())),
            moves: vec![],
        },
    )
    .await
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
    fn build_option_messages_applies_settings_and_advanced() {
        let mut advanced = HashMap::new();
        advanced.insert("Skill Level".to_string(), serde_json::json!(5));
        advanced.insert("UCI_ShowWDL".to_string(), serde_json::json!(true));
        let config = EngineConfig {
            name: "Engine".into(),
            path: "/bin/engine".into(),
            settings: crate::config::EngineSettings {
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
        let built = build_lines(&lines, fen);
        assert_eq!(built.len(), 1);
        assert_eq!(built[0].score_cp, Some(32));
        assert_eq!(built[0].pv, vec!["e4"]);
        assert_eq!(built[0].uci_pv, vec!["e2e4"]);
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
    fn build_lines_inverts_scores_when_black_to_move() {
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
        let built = build_lines(&lines, black_fen);
        assert_eq!(built[0].score_cp, Some(-32));
        assert_eq!(built[0].score_mate, Some(5));

        let white_fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let built = build_lines(&lines, white_fen);
        assert_eq!(built[0].score_cp, Some(32));
        assert_eq!(built[0].score_mate, Some(-5));
    }
}
