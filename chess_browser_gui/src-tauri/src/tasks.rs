//! Background task system: a process-wide registry of long-running
//! operations (imports, maintenance, bulk edits) with progress reporting,
//! cooperative cancellation and per-database serialization.
//!
//! Lifecycle: `AwaitingConfirmation` → `Queued` → `Running` → terminal.
//! Tasks targeting the same database run one at a time (a FIFO lane per
//! path); different databases run concurrently. Progress and state changes
//! are broadcast to every window as `task-updated` events carrying the full
//! [`TaskDto`] snapshot, so no window needs to poll.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};

use crate::dto::{
    CompactionResultDto, GameSelectorDto, GamesChangedDto, MigrationResultDto, TaskDto,
    TaskPayloadDto, TaskProgressDto, TaskStatusDto, TaskTransferSourceDto, TransferSourceDto,
    VerifyFileDto, VerifyReportDto,
};
use crate::error::CommandError;
use crate::AppState;

/// Broadcast whenever any task's snapshot changes (state or progress).
pub const TASK_UPDATED_EVENT: &str = "task-updated";
/// Broadcast on the main window when exit is blocked by running tasks.
pub const APP_CLOSE_REQUESTED_EVENT: &str = "app-close-requested";

/// Sentinel error workers return when they observe cancellation; finalized
/// as [`TaskStatusDto::Cancelled`] rather than `Failed`.
pub const TASK_CANCELLED: &str = "__cancelled__";

/// Minimum interval between two `task-updated` emissions for the same task
/// when only its progress changed. State changes always emit immediately.
const PROGRESS_EMIT_INTERVAL_MS: u128 = 120;

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn tail_name(path: &str) -> String {
    path.split(['/', '\\'])
        .next_back()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
        .to_string()
}

// ---------------------------------------------------------------------------
// Records
// ---------------------------------------------------------------------------

/// Interior-mutable snapshot of one task. Shared between the registry, the
/// worker thread and command handlers.
pub(crate) struct TaskShared {
    id: u64,
    kind: String,
    title: String,
    target_path: Option<String>,
    target_name: String,
    cancellable: bool,
    created_at: u64,
    auto_confirm_deadline: Option<u64>,
    payload: Option<TaskPayloadDto>,
    /// Shared with core APIs (`set_rebuild_cancel`, vacuum interrupts, ...)
    /// so every cancellation path observes the same flag.
    cancel: Arc<AtomicBool>,
    status: Mutex<TaskStatusDto>,
    started_at: Mutex<Option<u64>>,
    ended_at: Mutex<Option<u64>>,
    progress: Mutex<Option<TaskProgressDto>>,
    result: Mutex<Option<Value>>,
    error: Mutex<Option<String>>,
    last_emit: Mutex<Option<Instant>>,
    last_message: Mutex<String>,
}

impl TaskShared {
    fn status(&self) -> TaskStatusDto {
        *self.status.lock().unwrap()
    }

    fn set_status(&self, status: TaskStatusDto) {
        *self.status.lock().unwrap() = status;
    }

    /// Updates the progress snapshot and reports whether an event emission
    /// is due (immediately on message changes, otherwise rate-limited).
    fn set_progress(&self, current: u64, total: Option<u64>, message: String) -> bool {
        let message_changed = {
            let mut last = self.last_message.lock().unwrap();
            let changed = *last != message;
            if changed {
                *last = message.clone();
            }
            changed
        };
        let mut guard = self.progress.lock().unwrap();
        match guard.as_mut() {
            Some(progress) => {
                progress.current = current;
                progress.total = total;
                progress.message = message;
            }
            None => {
                *guard = Some(TaskProgressDto {
                    current,
                    total,
                    message,
                });
            }
        }
        drop(guard);
        if message_changed {
            return true;
        }
        let mut last_emit = self.last_emit.lock().unwrap();
        let due = last_emit
            .map(|last| last.elapsed().as_millis() >= PROGRESS_EMIT_INTERVAL_MS)
            .unwrap_or(true);
        if due {
            *last_emit = Some(Instant::now());
        }
        due
    }
}

fn snapshot(shared: &TaskShared) -> TaskDto {
    TaskDto {
        id: shared.id,
        kind: shared.kind.clone(),
        title: shared.title.clone(),
        target_path: shared.target_path.clone(),
        target_name: shared.target_name.clone(),
        status: shared.status(),
        cancellable: shared.cancellable,
        created_at: shared.created_at,
        started_at: *shared.started_at.lock().unwrap(),
        ended_at: *shared.ended_at.lock().unwrap(),
        auto_confirm_deadline: shared.auto_confirm_deadline,
        payload: shared.payload.clone(),
        progress: shared.progress.lock().unwrap().clone(),
        result: shared.result.lock().unwrap().clone(),
        error: shared.error.lock().unwrap().clone(),
    }
}

fn emit_task(app: &AppHandle, shared: &TaskShared) {
    let _ = app.emit(TASK_UPDATED_EVENT, snapshot(shared));
}

/// Reports progress through a task record from a `'static` context (e.g. a
/// core observer closure): updates the snapshot and emits when due.
fn report_from_static(
    app: &AppHandle,
    shared: &Arc<TaskShared>,
    current: u64,
    total: Option<u64>,
    message: String,
) {
    if shared.set_progress(current, total, message) {
        emit_task(app, shared);
    }
}

// ---------------------------------------------------------------------------
// Jobs
// ---------------------------------------------------------------------------

/// The operation a task runs once confirmed/started. Kept out of the
/// serialized snapshot; only the display payload crosses IPC.
#[derive(Clone)]
enum TaskJob {
    ImportPgn {
        db_path: String,
        pgn_paths: Vec<String>,
    },
    GameTransfer(GameTransferParams),
    Maintenance(MaintenanceKind, String),
    BulkEdit(BulkEditKind, String, Box<GameSelectorDto>),
}

#[derive(Clone)]
pub struct GameTransferParams {
    pub sources: Vec<TransferSourceDto>,
    pub destination_kind: String,
    pub destination_path: String,
    pub destination_pane: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MaintenanceKind {
    Verify { deep: bool },
    Migrate,
    Compact,
    Vacuum,
    Reindex,
    /// Forced single-pass rebuild of both board-search indexes, for
    /// databases whose indexes were never built (opening explorer).
    BuildIndexes,
    /// Forced rebuild of only the exact position index.
    BuildPositions,
    /// Forced rebuild of only the mask index.
    BuildMask,
    Purge,
}

impl MaintenanceKind {
    /// `(kind id, title, cancellable)`
    fn spec(self) -> (&'static str, &'static str, bool) {
        match self {
            MaintenanceKind::Verify { deep } => (
                if deep { "verify-deep" } else { "verify" },
                if deep {
                    "Deep verification"
                } else {
                    "Verify database"
                },
                true,
            ),
            MaintenanceKind::Migrate => ("migrate", "Format upgrade", true),
            MaintenanceKind::Compact => ("compact", "Compact indexes", true),
            MaintenanceKind::Vacuum => ("vacuum", "Vacuum database", true),
            MaintenanceKind::Reindex => ("reindex", "Rebuild indexes", true),
            MaintenanceKind::BuildIndexes => ("build-indexes", "Build position indexes", true),
            MaintenanceKind::BuildPositions => {
                ("build-positions", "Build position index", true)
            }
            MaintenanceKind::BuildMask => ("build-mask", "Build mask index", true),
            MaintenanceKind::Purge => ("purge", "Purge deleted games", true),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BulkEditKind {
    DeleteGames,
    RestoreGames,
}

impl BulkEditKind {
    fn spec(self) -> (&'static str, &'static str) {
        match self {
            BulkEditKind::DeleteGames => ("delete-games", "Delete games"),
            BulkEditKind::RestoreGames => ("restore-games", "Restore games"),
        }
    }
}

// ---------------------------------------------------------------------------
// Worker context
// ---------------------------------------------------------------------------

/// Handed to task workers: cancellation checks plus throttled progress
/// reporting that updates the shared record and notifies the frontend.
pub struct TaskContext {
    app: AppHandle,
    shared: Arc<TaskShared>,
}

impl TaskContext {
    pub fn cancelled(&self) -> bool {
        self.shared.cancel.load(Ordering::Relaxed)
    }

    /// Returns the sentinel cancellation error when the task was aborted.
    pub fn ensure_active(&self) -> Result<(), String> {
        if self.cancelled() {
            Err(TASK_CANCELLED.to_string())
        } else {
            Ok(())
        }
    }

    /// The task's cancel flag for plumbing into core APIs.
    pub fn cancel_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.shared.cancel)
    }

    pub fn report(&self, current: u64, total: Option<u64>, message: impl Into<String>) {
        if self.shared.set_progress(current, total, message.into()) {
            emit_task(&self.app, &self.shared);
        }
    }

    pub fn report_indeterminate(&self, message: impl Into<String>) {
        self.report(0, None, message);
    }

    pub fn emit_changed(&self, path: &str) {
        let _ = self.app.emit(
            "games-changed",
            GamesChangedDto {
                path: path.to_string(),
            },
        );
    }

    pub fn bump_generation(&self) {
        self.app.state::<AppState>().bump_generation();
    }

    /// Cheap handle clone for workers that need to emit events or reach
    /// managed state from their own helpers.
    pub fn app_handle(&self) -> AppHandle {
        self.app.clone()
    }

    /// Snapshot record clone for `'static` observer closures.
    pub(crate) fn shared(&self) -> Arc<TaskShared> {
        Arc::clone(&self.shared)
    }
}

// ---------------------------------------------------------------------------
// Registry
// ---------------------------------------------------------------------------

struct TaskState {
    tasks: BTreeMap<u64, Arc<TaskShared>>,
    jobs: HashMap<u64, TaskJob>,
    /// FIFO of queued task ids keyed by lane (= target db path).
    lanes: HashMap<String, VecDeque<u64>>,
}

#[derive(Clone)]
pub struct TaskManager {
    inner: Arc<TaskManagerInner>,
}

struct TaskManagerInner {
    seq: AtomicU64,
    state: Mutex<TaskState>,
}

impl Default for TaskManager {
    fn default() -> Self {
        Self::new()
    }
}

impl TaskManager {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(TaskManagerInner {
                seq: AtomicU64::new(1),
                state: Mutex::new(TaskState {
                    tasks: BTreeMap::new(),
                    jobs: HashMap::new(),
                    lanes: HashMap::new(),
                }),
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, TaskState> {
        self.inner.state.lock().unwrap()
    }

    /// Registers a new task in the given initial status. `Queued` tasks are
    /// placed on their lane; `AwaitingConfirmation` tasks are not.
    // 17 call sites (incl. tests) pass display metadata positionally; a param
    // struct would add construction noise without reducing complexity.
    #[allow(clippy::too_many_arguments)]
    fn register(
        &self,
        job: TaskJob,
        kind: &str,
        title: &str,
        target_path: Option<String>,
        target_name: String,
        cancellable: bool,
        payload: Option<TaskPayloadDto>,
        auto_confirm_deadline: Option<u64>,
        status: TaskStatusDto,
    ) -> Arc<TaskShared> {
        let id = self.inner.seq.fetch_add(1, Ordering::Relaxed);
        let shared = Arc::new(TaskShared {
            id,
            kind: kind.to_string(),
            title: title.to_string(),
            target_path: target_path.clone(),
            target_name,
            cancellable,
            created_at: now_ms(),
            auto_confirm_deadline,
            payload,
            cancel: Arc::new(AtomicBool::new(false)),
            status: Mutex::new(status),
            started_at: Mutex::new(None),
            ended_at: Mutex::new(None),
            progress: Mutex::new(None),
            result: Mutex::new(None),
            error: Mutex::new(None),
            last_emit: Mutex::new(None),
            last_message: Mutex::new(String::new()),
        });
        let mut st = self.lock();
        if status == TaskStatusDto::Queued {
            let lane = lane_key(&target_path);
            st.lanes.entry(lane).or_default().push_back(id);
        }
        st.tasks.insert(id, Arc::clone(&shared));
        st.jobs.insert(id, job);
        shared
    }

    /// Moves an awaiting-confirmation task into the queue. Errors when the
    /// task was already started or removed.
    fn begin_start(&self, id: u64) -> Result<Arc<TaskShared>, String> {
        let mut st = self.lock();
        let shared = st
            .tasks
            .get(&id)
            .cloned()
            .ok_or_else(|| "Task not found".to_string())?;
        if shared.status() != TaskStatusDto::AwaitingConfirmation {
            return Err("This task has already been started".to_string());
        }
        shared.set_status(TaskStatusDto::Queued);
        let lane = lane_key(&shared.target_path);
        st.lanes.entry(lane).or_default().push_back(id);
        Ok(shared)
    }

    fn cancel(&self, id: u64) -> Result<Arc<TaskShared>, String> {
        let st = self.lock();
        let shared = st
            .tasks
            .get(&id)
            .cloned()
            .ok_or_else(|| "Task not found".to_string())?;
        if !shared.cancellable {
            return Err("This task cannot be cancelled".to_string());
        }
        shared.cancel.store(true, Ordering::Relaxed);
        match shared.status() {
            TaskStatusDto::AwaitingConfirmation | TaskStatusDto::Queued => {
                shared.set_status(TaskStatusDto::Cancelled);
                *shared.ended_at.lock().unwrap() = Some(now_ms());
                *shared.error.lock().unwrap() = Some("Cancelled before start".to_string());
            }
            TaskStatusDto::Running => {
                shared.set_status(TaskStatusDto::Cancelling);
            }
            _ => {}
        }
        Ok(shared)
    }

    fn remove(&self, id: u64) -> Result<TaskDto, String> {
        let mut st = self.lock();
        let shared = st
            .tasks
            .get(&id)
            .cloned()
            .ok_or_else(|| "Task not found".to_string())?;
        if !shared.status().is_terminal() {
            return Err("Only finished tasks can be removed".to_string());
        }
        st.tasks.remove(&id);
        st.jobs.remove(&id);
        Ok(snapshot(&shared))
    }

    fn clear_finished(&self) -> usize {
        let mut st = self.lock();
        let finished: Vec<u64> = st
            .tasks
            .values()
            .filter(|t| t.status().is_terminal())
            .map(|t| t.id)
            .collect();
        for id in &finished {
            st.tasks.remove(id);
            st.jobs.remove(id);
        }
        finished.len()
    }

    fn list(&self) -> Vec<TaskDto> {
        let st = self.lock();
        st.tasks.values().rev().map(|t| snapshot(t)).collect()
    }

    /// True while any non-terminal task exists (used by the exit guard).
    pub fn has_active(&self) -> bool {
        let st = self.lock();
        st.tasks.values().any(|t| !t.status().is_terminal())
    }

    /// True while any non-terminal task targets `path`.
    pub fn is_busy(&self, path: &str) -> bool {
        let st = self.lock();
        st.tasks
            .values()
            .any(|t| t.target_path.as_deref() == Some(path) && !t.status().is_terminal())
    }

    /// Collects queue heads whose lanes are free. Pure (no side effects), so
    /// tests can exercise scheduling without a Tauri runtime.
    fn dequeue_launchable(st: &mut TaskState) -> Vec<(u64, TaskJob)> {
        let paths: Vec<String> = st.lanes.keys().cloned().collect();
        let mut launches = Vec::new();
        for path in paths {
            loop {
                let head = st.lanes.get(&path).and_then(|q| q.front().copied());
                let Some(head) = head else {
                    st.lanes.remove(&path);
                    break;
                };
                match st.tasks.get(&head) {
                    Some(task) if task.status() == TaskStatusDto::Queued => {}
                    // Removed or cancelled while queued: skip over it.
                    _ => {
                        st.lanes.get_mut(&path).unwrap().pop_front();
                        continue;
                    }
                }
                let busy = st.tasks.values().any(|t| {
                    t.target_path.as_deref() == Some(path.as_str())
                        && matches!(
                            t.status(),
                            TaskStatusDto::Running | TaskStatusDto::Cancelling
                        )
                });
                if busy {
                    break;
                }
                st.lanes.get_mut(&path).unwrap().pop_front();
                if let Some(job) = st.jobs.remove(&head) {
                    launches.push((head, job));
                }
                break;
            }
        }
        launches
    }

    /// Starts every queued task whose lane is free.
    fn pump(&self, app: &AppHandle) {
        let launches = {
            let mut st = self.lock();
            Self::dequeue_launchable(&mut st)
        };
        for (id, job) in launches {
            self.launch(app.clone(), id, job);
        }
    }

    fn launch(&self, app: AppHandle, id: u64, job: TaskJob) {
        let shared = {
            let st = self.lock();
            match st.tasks.get(&id) {
                Some(s) => Arc::clone(s),
                None => return,
            }
        };
        shared.set_status(TaskStatusDto::Running);
        *shared.started_at.lock().unwrap() = Some(now_ms());
        emit_task(&app, &shared);

        let manager = self.clone();
        let work = build_worker(job);

        tauri::async_runtime::spawn_blocking(move || {
            let ctx = TaskContext {
                app: app.clone(),
                shared: Arc::clone(&shared),
            };
            let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| work(&ctx)));
            let result = match outcome {
                Ok(result) => result,
                Err(_) => Err("The operation failed unexpectedly".to_string()),
            };
            manager.finalize(&ctx.app, &shared, result);
            manager.pump(&ctx.app);
        });
    }

    fn finalize(&self, app: &AppHandle, shared: &Arc<TaskShared>, result: Result<Value, String>) {
        let cancelled_flag = shared.cancel.load(Ordering::Relaxed);
        let cancelled_error = result
            .as_ref()
            .err()
            .is_some_and(|e| e == TASK_CANCELLED || e.to_lowercase().contains("cancel"));
        {
            let mut status = shared.status.lock().unwrap();
            match result {
                Ok(value) => {
                    *shared.result.lock().unwrap() = Some(value);
                    *status = TaskStatusDto::Completed;
                }
                Err(error) => {
                    *shared.error.lock().unwrap() = Some(if cancelled_error {
                        "The operation was cancelled.".to_string()
                    } else {
                        error
                    });
                    *status = if cancelled_flag || cancelled_error {
                        TaskStatusDto::Cancelled
                    } else {
                        TaskStatusDto::Failed
                    };
                }
            }
            *shared.ended_at.lock().unwrap() = Some(now_ms());
        }
        emit_task(app, shared);
    }
}

fn lane_key(target_path: &Option<String>) -> String {
    target_path.clone().unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Workers
// ---------------------------------------------------------------------------

type Worker = Box<dyn FnOnce(&TaskContext) -> Result<Value, String> + Send>;

fn import_phase_label(phase: &str) -> &'static str {
    match phase {
        "opening" => "Opening",
        "parsing" => "Parsing",
        "persisting" => "Writing games",
        _ => "Finishing",
    }
}

fn build_worker(job: TaskJob) -> Worker {
    match job {
        TaskJob::ImportPgn { db_path, pgn_paths } => Box::new(move |ctx| {
            let file_total = pgn_paths.len();
            let cancel = ctx.cancel_flag();
            let reports =
                crate::import::run_import(db_path.clone(), pgn_paths, Some(&cancel), |progress| {
                    let file_index = progress.file_index + 1;
                    let name = tail_name(&progress.file);
                    let message = format!(
                        "{} · {} ({file_index}/{file_total}) · {} added",
                        import_phase_label(&progress.phase),
                        name,
                        progress.games_added,
                    );
                    ctx.report(progress.completed_work, Some(progress.total_work), message);
                    ctx.ensure_active()
                })?;
            ctx.bump_generation();
            ctx.emit_changed(&db_path);
            serde_json::to_value(reports).map_err(|e| format!("Serialization failed: {e}"))
        }),
        TaskJob::GameTransfer(params) => Box::new(move |ctx| {
            let reports =
                crate::paste::run_game_transfer_job(&params, ctx).map_err(|e| e.to_string())?;
            serde_json::to_value(reports).map_err(|e| format!("Serialization failed: {e}"))
        }),
        TaskJob::Maintenance(kind, path) => Box::new(move |ctx| run_maintenance(kind, &path, ctx)),
        TaskJob::BulkEdit(kind, path, selector) => {
            Box::new(move |ctx| run_bulk_edit(kind, &path, *selector, ctx))
        }
    }
}

/// Adapts a [`chess_browser_core::OperationProgress`] stream to task progress
/// reporting for the `'static` observer closures core APIs require.
fn operation_observer(
    ctx: &TaskContext,
    prefix: &'static str,
) -> impl FnMut(chess_browser_core::OperationProgress) + use<> {
    let app = ctx.app_handle();
    let shared = ctx.shared();
    move |p: chess_browser_core::OperationProgress| {
        report_from_static(
            &app,
            &shared,
            p.current,
            p.total,
            format!("{prefix} · {}", p.message),
        );
    }
}

fn run_maintenance(kind: MaintenanceKind, path: &str, ctx: &TaskContext) -> Result<Value, String> {
    let cancel = ctx.cancel_flag();
    let ensure_active = || -> Result<(), String> {
        if cancel.load(Ordering::Relaxed) {
            Err(TASK_CANCELLED.to_string())
        } else {
            Ok(())
        }
    };
    match kind {
        MaintenanceKind::Verify { deep } => {
            let depth = if deep {
                chess_browser_core::VerifyDepth::Records
            } else {
                chess_browser_core::VerifyDepth::Payloads
            };
            let mut observer = operation_observer(ctx, "Verifying");
            let report = chess_browser_core::verify_database_with_observer(
                Path::new(path),
                depth,
                Some(&cancel),
                Some(&mut observer),
            )
            .map_err(|e| e.to_string())?;
            let dto = VerifyReportDto {
                files: report
                    .files
                    .into_iter()
                    .map(|f| VerifyFileDto {
                        path: f.path,
                        ok: f.ok,
                        problem: f.problem,
                    })
                    .collect(),
                records_checked: report.records_checked,
                idx_entries_checked: report.idx_entries_checked,
            };
            serde_json::to_value(dto).map_err(|e| format!("Serialization failed: {e}"))
        }
        MaintenanceKind::Migrate => {
            let mut observer = operation_observer(ctx, "Upgrading");
            let outcome = chess_browser_core::migrate_database_with_observer(
                Path::new(path),
                Some(&cancel),
                Some(&mut observer),
            )
            .map_err(|e| e.to_string())?;
            let dto = match outcome {
                chess_browser_core::MigrationOutcome::AlreadyCurrent { version } => {
                    MigrationResultDto {
                        migrated: false,
                        from_version: version,
                        report: None,
                    }
                }
                chess_browser_core::MigrationOutcome::Migrated(report) => MigrationResultDto {
                    migrated: true,
                    from_version: report.from_version,
                    report: Some(crate::dto::MigrationReportDto {
                        files_scanned: report.files_scanned,
                        game_records_rewritten: report.game_records_rewritten,
                        files_rewritten: report.files_rewritten,
                        bytes_written: report.bytes_written,
                    }),
                },
            };
            serde_json::to_value(dto).map_err(|e| format!("Serialization failed: {e}"))
        }
        MaintenanceKind::Compact => {
            ensure_active()?;
            ctx.report_indeterminate("Compacting indexes…");
            let mut observer = operation_observer(ctx, "Compacting");
            let report = crate::maintenance::open_writer(path)
                .map_err(|e| e.to_string())?
                .compact_indexes_with_progress(Some(&cancel), Some(&mut observer))
                .map_err(|e| e.to_string())?;
            let dto: CompactionResultDto = crate::maintenance::into_compaction_dto(report);
            serde_json::to_value(dto).map_err(|e| format!("Serialization failed: {e}"))
        }
        MaintenanceKind::Vacuum => {
            ensure_active()?;
            ctx.report_indeterminate("Reclaiming free space…");
            let reclaimed = crate::maintenance::open_writer(path)
                .map_err(|e| e.to_string())?
                .vacuum_with_cancel(Some(Arc::clone(&cancel)))
                .map_err(|e| e.to_string())?;
            serde_json::to_value(reclaimed).map_err(|e| format!("Serialization failed: {e}"))
        }
        MaintenanceKind::Reindex => {
            ensure_active()?;
            let rebuilt = run_reindex_task(path, ctx)?;
            serde_json::to_value(rebuilt).map_err(|e| format!("Serialization failed: {e}"))
        }
        MaintenanceKind::BuildIndexes => {
            ensure_active()?;
            let rebuilt = run_build_indexes_task(path, ctx)?;
            serde_json::to_value(rebuilt).map_err(|e| format!("Serialization failed: {e}"))
        }
        MaintenanceKind::BuildPositions => {
            ensure_active()?;
            let rebuilt = run_build_single_task(path, ctx, chess_browser_core::DbIndex::Positions)?;
            serde_json::to_value(rebuilt).map_err(|e| format!("Serialization failed: {e}"))
        }
        MaintenanceKind::BuildMask => {
            ensure_active()?;
            let rebuilt = run_build_single_task(path, ctx, chess_browser_core::DbIndex::Mask)?;
            serde_json::to_value(rebuilt).map_err(|e| format!("Serialization failed: {e}"))
        }
        MaintenanceKind::Purge => {
            ensure_active()?;
            ctx.report_indeterminate("Purging deleted games…");
            let mut db = crate::maintenance::open_writer(path).map_err(|e| e.to_string())?;
            db.set_rebuild_cancel(Arc::clone(&cancel));
            let app = ctx.app_handle();
            let shared = ctx.shared();
            db.set_rebuild_observer(Some(Box::new(move |progress| {
                report_from_static(
                    &app,
                    &shared,
                    progress.games_done,
                    Some(progress.games_total),
                    format!(
                        "Rebuilding indexes · {} / {} games",
                        progress.games_done, progress.games_total
                    ),
                );
                Ok(())
            })));
            let count = db.purge_deleted().map_err(|e| e.to_string())?;
            db.set_rebuild_observer(None);
            ctx.bump_generation();
            ctx.emit_changed(path);
            serde_json::to_value(count).map_err(|e| format!("Serialization failed: {e}"))
        }
    }
}

fn run_reindex_task(path: &str, ctx: &TaskContext) -> Result<Vec<String>, String> {
    let cancel = ctx.cancel_flag();
    let mut db = crate::maintenance::open_writer(path).map_err(|e| e.to_string())?;
    db.set_rebuild_cancel(cancel);
    let app = ctx.app_handle();
    let shared = ctx.shared();
    db.set_rebuild_observer(Some(Box::new(move |progress| {
        report_from_static(
            &app,
            &shared,
            progress.games_done,
            Some(progress.games_total),
            format!(
                "Rebuilding indexes · {} / {} games",
                progress.games_done, progress.games_total
            ),
        );
        Ok(())
    })));
    let outcome = db
        .reindex_dirty()
        .map_err(|e| e.to_string())
        .map(|targets| {
            targets
                .iter()
                .map(|t| t.directory_name().to_string())
                .collect::<Vec<_>>()
        });
    db.set_rebuild_observer(None);
    let rebuilt = outcome?;
    ctx.bump_generation();
    ctx.emit_changed(path);
    Ok(rebuilt)
}

fn run_build_single_task(
    path: &str,
    ctx: &TaskContext,
    index: chess_browser_core::DbIndex,
) -> Result<Vec<String>, String> {
    let cancel = ctx.cancel_flag();
    let mut db = crate::maintenance::open_writer(path).map_err(|e| e.to_string())?;
    db.set_rebuild_cancel(cancel);
    let app = ctx.app_handle();
    let shared = ctx.shared();
    db.set_rebuild_observer(Some(Box::new(move |progress| {
        report_from_static(
            &app,
            &shared,
            progress.games_done,
            Some(progress.games_total),
            format!(
                "Building {} index · {} / {} games",
                index.directory_name(),
                progress.games_done,
                progress.games_total
            ),
        );
        Ok(())
    })));
    let outcome = db
        .reindex_forced(index)
        .map_err(|e| e.to_string())
        .map(|_| vec![index.directory_name().to_string()]);
    db.set_rebuild_observer(None);
    let rebuilt = outcome?;
    ctx.bump_generation();
    ctx.emit_changed(path);
    Ok(rebuilt)
}

/// Forced single-pass rebuild of both board-search indexes (`build-indexes`
/// maintenance task): the Book tab's "Build indexes" action for databases
/// whose position index was never built. Progress mirrors the reindex task.
fn run_build_indexes_task(path: &str, ctx: &TaskContext) -> Result<Vec<String>, String> {
    let cancel = ctx.cancel_flag();
    let mut db = crate::maintenance::open_writer(path).map_err(|e| e.to_string())?;
    db.set_rebuild_cancel(cancel);
    let app = ctx.app_handle();
    let shared = ctx.shared();
    db.set_rebuild_observer(Some(Box::new(move |progress| {
        report_from_static(
            &app,
            &shared,
            progress.games_done,
            Some(progress.games_total),
            format!(
                "Building indexes · {} / {} games",
                progress.games_done, progress.games_total
            ),
        );
        Ok(())
    })));
    let outcome = db
        .reindex_forced_all()
        .map_err(|e| e.to_string())
        .map(|targets| {
            targets
                .iter()
                .map(|t| t.directory_name().to_string())
                .collect::<Vec<_>>()
        });
    db.set_rebuild_observer(None);
    let rebuilt = outcome?;
    ctx.bump_generation();
    ctx.emit_changed(path);
    Ok(rebuilt)
}

fn run_bulk_edit(
    kind: BulkEditKind,
    path: &str,
    selector: GameSelectorDto,
    ctx: &TaskContext,
) -> Result<Value, String> {
    use crate::games::apply_selection_deleted;
    let deleted = matches!(kind, BulkEditKind::DeleteGames);
    ctx.report_indeterminate(match kind {
        BulkEditKind::DeleteGames => "Deleting games…",
        BulkEditKind::RestoreGames => "Restoring games…",
    });
    let mut db = crate::maintenance::open_writer(path).map_err(|e| e.to_string())?;
    let count = apply_selection_deleted(&mut db, &selector, deleted).map_err(|e| e.to_string())?;
    ctx.bump_generation();
    ctx.emit_changed(path);
    serde_json::to_value(count).map_err(|e| format!("Serialization failed: {e}"))
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub async fn list_tasks(state: tauri::State<'_, AppState>) -> Result<Vec<TaskDto>, CommandError> {
    Ok(state.tasks.list())
}

#[tauri::command]
#[specta::specta]
pub async fn create_import_task(
    app: tauri::AppHandle,
    db_path: String,
    pgn_paths: Vec<String>,
    state: tauri::State<'_, AppState>,
) -> Result<TaskDto, CommandError> {
    if pgn_paths.is_empty() {
        return Err(CommandError::new("error", "No PGN files were selected"));
    }
    let files = pgn_paths.iter().map(|p| tail_name(p)).collect::<Vec<_>>();
    let shared = state.tasks.register(
        TaskJob::ImportPgn {
            db_path: db_path.clone(),
            pgn_paths,
        },
        "import-pgn",
        "Import PGN files",
        Some(db_path.clone()),
        tail_name(&db_path),
        true,
        Some(TaskPayloadDto::ImportPgn { files }),
        None,
        TaskStatusDto::AwaitingConfirmation,
    );
    let dto = snapshot(&shared);
    let _ = app.emit(TASK_UPDATED_EVENT, &dto);
    Ok(dto)
}

// Tauri commands keep flat parameters: each maps 1:1 to a frontend invoke()
// argument, so grouping them into a struct would change the IPC payload shape.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
#[specta::specta]
pub async fn create_game_transfer_task(
    app: tauri::AppHandle,
    sources: Vec<TransferSourceDto>,
    destination_kind: String,
    destination_path: String,
    destination_pane: Option<String>,
    destination_name: String,
    auto_confirm_ms: Option<u32>,
    state: tauri::State<'_, AppState>,
) -> Result<TaskDto, CommandError> {
    if sources.is_empty() {
        return Err(CommandError::new("error", "No games were selected"));
    }
    let summary = sources
        .iter()
        .map(|s| TaskTransferSourceDto {
            name: s.source_name.clone(),
            count: s.source_ids.len() as u32,
        })
        .collect();
    let target_path = if destination_kind == "clipboard" {
        None
    } else {
        Some(destination_path.clone())
    };
    let deadline = auto_confirm_ms.map(|ms| now_ms() + u64::from(ms));
    let shared = state.tasks.register(
        TaskJob::GameTransfer(GameTransferParams {
            sources,
            destination_kind: destination_kind.clone(),
            destination_path,
            destination_pane,
        }),
        "import-transfer",
        "Copy games",
        target_path,
        destination_name.clone(),
        true,
        Some(TaskPayloadDto::GameTransfer {
            sources: summary,
            destination_name,
            destination_kind,
        }),
        deadline,
        TaskStatusDto::AwaitingConfirmation,
    );
    let dto = snapshot(&shared);
    let _ = app.emit(TASK_UPDATED_EVENT, &dto);
    Ok(dto)
}

/// Registers a maintenance/bulk-edit task and starts it right away (it still
/// queues behind anything else targeting the same database).
fn register_and_start(
    manager: &TaskManager,
    app: &AppHandle,
    job: TaskJob,
    kind: &str,
    title: &str,
    path: String,
    cancellable: bool,
) -> TaskDto {
    let shared = manager.register(
        job,
        kind,
        title,
        Some(path.clone()),
        tail_name(&path),
        cancellable,
        None,
        None,
        TaskStatusDto::Queued,
    );
    // Publish the queued snapshot before pumping so concurrent windows see
    // the task even when its lane is busy and it cannot start yet.
    let dto = snapshot(&shared);
    let _ = app.emit(TASK_UPDATED_EVENT, &dto);
    manager.pump(app);
    snapshot(&shared)
}

#[tauri::command]
#[specta::specta]
pub async fn create_maintenance_task(
    app: tauri::AppHandle,
    kind: String,
    path: String,
    selector: Option<GameSelectorDto>,
    state: tauri::State<'_, AppState>,
) -> Result<TaskDto, CommandError> {
    let job = match kind.as_str() {
        "verify" => MaintenanceKind::Verify { deep: false },
        "verify-deep" => MaintenanceKind::Verify { deep: true },
        "migrate" => MaintenanceKind::Migrate,
        "compact" => MaintenanceKind::Compact,
        "vacuum" => MaintenanceKind::Vacuum,
        "reindex" => MaintenanceKind::Reindex,
        "build-indexes" => MaintenanceKind::BuildIndexes,
        "build-positions" => MaintenanceKind::BuildPositions,
        "build-mask" => MaintenanceKind::BuildMask,
        "purge" => MaintenanceKind::Purge,
        "delete-games" | "restore-games" => {
            let selector = selector
                .ok_or_else(|| CommandError::new("error", "A game selection is required"))?;
            let bulk = if kind == "delete-games" {
                BulkEditKind::DeleteGames
            } else {
                BulkEditKind::RestoreGames
            };
            let (kind_id, title) = bulk.spec();
            return Ok(register_and_start(
                &state.tasks,
                &app,
                TaskJob::BulkEdit(bulk, path.clone(), Box::new(selector)),
                kind_id,
                title,
                path,
                false,
            ));
        }
        other => {
            return Err(CommandError::new(
                "error",
                format!("Unknown maintenance operation: {other}"),
            ))
        }
    };
    let (kind_id, title, cancellable) = job.spec();
    Ok(register_and_start(
        &state.tasks,
        &app,
        TaskJob::Maintenance(job, path.clone()),
        kind_id,
        title,
        path,
        cancellable,
    ))
}

#[tauri::command]
#[specta::specta]
pub async fn start_task(
    app: tauri::AppHandle,
    id: u32,
    state: tauri::State<'_, AppState>,
) -> Result<TaskDto, CommandError> {
    let shared = state.tasks.begin_start(u64::from(id))?;
    let dto = snapshot(&shared);
    let _ = app.emit(TASK_UPDATED_EVENT, &dto);
    state.tasks.pump(&app);
    Ok(dto)
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_task(
    app: tauri::AppHandle,
    id: u32,
    state: tauri::State<'_, AppState>,
) -> Result<TaskDto, CommandError> {
    let shared = state.tasks.cancel(u64::from(id))?;
    let dto = snapshot(&shared);
    let _ = app.emit(TASK_UPDATED_EVENT, &dto);
    Ok(dto)
}

#[tauri::command]
#[specta::specta]
pub async fn remove_task(
    app: tauri::AppHandle,
    id: u32,
    state: tauri::State<'_, AppState>,
) -> Result<TaskDto, CommandError> {
    let dto = state.tasks.remove(u64::from(id))?;
    let _ = app.emit(TASK_UPDATED_EVENT, &dto);
    Ok(dto)
}

#[tauri::command]
#[specta::specta]
pub async fn clear_finished_tasks(state: tauri::State<'_, AppState>) -> Result<u32, CommandError> {
    Ok(state.tasks.clear_finished() as u32)
}

/// Called by the frontend after the user confirms quitting despite active
/// background tasks; allows the pending main-window close to proceed.
#[tauri::command]
#[specta::specta]
pub async fn request_exit(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, AppState>,
) -> Result<(), CommandError> {
    state.force_exit.store(true, Ordering::Relaxed);
    window.close().map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn import_job(db: &str) -> TaskJob {
        TaskJob::ImportPgn {
            db_path: db.to_string(),
            pgn_paths: vec!["a.pgn".into()],
        }
    }

    #[test]
    fn registered_import_awaits_confirmation_without_lane() {
        let mgr = TaskManager::new();
        let shared = mgr.register(
            import_job("/db/A"),
            "import-pgn",
            "Import PGN files",
            Some("/db/A".into()),
            "A".into(),
            true,
            None,
            None,
            TaskStatusDto::AwaitingConfirmation,
        );
        assert_eq!(shared.status(), TaskStatusDto::AwaitingConfirmation);
        assert!(mgr.list().len() == 1);
        // Nothing occupies the lane yet.
        let mut st = mgr.lock();
        assert!(st.lanes.is_empty());
        assert!(TaskManager::dequeue_launchable(&mut st).is_empty());
    }

    #[test]
    fn start_enqueues_and_preserves_fifo_order_per_lane() {
        let mgr = TaskManager::new();
        let first = mgr.register(
            import_job("/db/A"),
            "import-pgn",
            "t",
            Some("/db/A".into()),
            "A".into(),
            true,
            None,
            None,
            TaskStatusDto::AwaitingConfirmation,
        );
        let second = mgr.register(
            import_job("/db/A"),
            "import-pgn",
            "t",
            Some("/db/A".into()),
            "A".into(),
            true,
            None,
            None,
            TaskStatusDto::AwaitingConfirmation,
        );
        mgr.begin_start(first.id).unwrap();
        mgr.begin_start(second.id).unwrap();

        let mut st = mgr.lock();
        // Lane occupied by a running task would block; with none running the
        // first queued task is dequeued, the second stays behind it.
        let launches = TaskManager::dequeue_launchable(&mut st);
        assert_eq!(launches.len(), 1);
        assert_eq!(launches[0].0, first.id);
        assert_eq!(st.lanes.get("/db/A").map(|q| q.len()), Some(1));
    }

    #[test]
    fn different_databases_do_not_block_each_other() {
        let mgr = TaskManager::new();
        let a = mgr.register(
            import_job("/db/A"),
            "import-pgn",
            "t",
            Some("/db/A".into()),
            "A".into(),
            true,
            None,
            None,
            TaskStatusDto::AwaitingConfirmation,
        );
        let b = mgr.register(
            import_job("/db/B"),
            "import-pgn",
            "t",
            Some("/db/B".into()),
            "B".into(),
            true,
            None,
            None,
            TaskStatusDto::AwaitingConfirmation,
        );
        mgr.begin_start(a.id).unwrap();
        mgr.begin_start(b.id).unwrap();

        let mut st = mgr.lock();
        // Simulate A occupying its lane.
        a.set_status(TaskStatusDto::Running);
        let launches = TaskManager::dequeue_launchable(&mut st);
        assert_eq!(launches.len(), 1);
        assert_eq!(launches[0].0, b.id);
    }

    #[test]
    fn cancelling_queued_task_skips_it_in_lane() {
        let mgr = TaskManager::new();
        let first = mgr.register(
            import_job("/db/A"),
            "import-pgn",
            "t",
            Some("/db/A".into()),
            "A".into(),
            true,
            None,
            None,
            TaskStatusDto::AwaitingConfirmation,
        );
        let second = mgr.register(
            import_job("/db/A"),
            "import-pgn",
            "t",
            Some("/db/A".into()),
            "A".into(),
            true,
            None,
            None,
            TaskStatusDto::AwaitingConfirmation,
        );
        mgr.begin_start(first.id).unwrap();
        mgr.begin_start(second.id).unwrap();

        mgr.cancel(first.id).unwrap();
        assert_eq!(first.status(), TaskStatusDto::Cancelled);
        assert!(first.status().is_terminal());

        let mut st = mgr.lock();
        let launches = TaskManager::dequeue_launchable(&mut st);
        assert_eq!(launches.len(), 1);
        assert_eq!(launches[0].0, second.id);
    }

    #[test]
    fn non_cancellable_tasks_reject_cancellation() {
        let mgr = TaskManager::new();
        let shared = mgr.register(
            TaskJob::Maintenance(MaintenanceKind::Compact, "/db/A".into()),
            "compact",
            "Compact indexes",
            Some("/db/A".into()),
            "A".into(),
            false,
            None,
            None,
            TaskStatusDto::Queued,
        );
        assert!(mgr.cancel(shared.id).is_err());
    }

    #[test]
    fn remove_rejects_non_terminal_tasks() {
        let mgr = TaskManager::new();
        let shared = mgr.register(
            import_job("/db/A"),
            "import-pgn",
            "t",
            Some("/db/A".into()),
            "A".into(),
            true,
            None,
            None,
            TaskStatusDto::Running,
        );
        assert!(mgr.remove(shared.id).is_err());
        shared.set_status(TaskStatusDto::Completed);
        assert!(mgr.remove(shared.id).is_ok());
        assert!(mgr.list().is_empty());
    }

    #[test]
    fn clear_finished_keeps_active_tasks() {
        let mgr = TaskManager::new();
        let done = mgr.register(
            import_job("/db/A"),
            "import-pgn",
            "t",
            Some("/db/A".into()),
            "A".into(),
            true,
            None,
            None,
            TaskStatusDto::Completed,
        );
        let failed = mgr.register(
            import_job("/db/B"),
            "import-pgn",
            "t",
            Some("/db/B".into()),
            "B".into(),
            true,
            None,
            None,
            TaskStatusDto::Failed,
        );
        let running = mgr.register(
            import_job("/db/C"),
            "import-pgn",
            "t",
            Some("/db/C".into()),
            "C".into(),
            true,
            None,
            None,
            TaskStatusDto::Running,
        );
        assert_eq!(mgr.clear_finished(), 2);
        let ids: Vec<u64> = mgr.list().iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![running.id]);
        let _ = (done, failed);
    }

    #[test]
    fn busy_detection_targets_single_database() {
        let mgr = TaskManager::new();
        let shared = mgr.register(
            import_job("/db/A"),
            "import-pgn",
            "t",
            Some("/db/A".into()),
            "A".into(),
            true,
            None,
            None,
            TaskStatusDto::Running,
        );
        assert!(mgr.is_busy("/db/A"));
        assert!(!mgr.is_busy("/db/B"));
        assert!(mgr.has_active());
        shared.set_status(TaskStatusDto::Completed);
        assert!(!mgr.is_busy("/db/A"));
        assert!(!mgr.has_active());
    }

    #[test]
    fn snapshot_exposes_fields_and_terminal_states_serialize() {
        let mgr = TaskManager::new();
        let deadline = now_ms() + 15_000;
        let shared = mgr.register(
            import_job("/db/A"),
            "import-pgn",
            "Import PGN files",
            Some("/db/A".into()),
            "A.pgn".into(),
            true,
            Some(TaskPayloadDto::ImportPgn {
                files: vec!["a.pgn".into()],
            }),
            Some(deadline),
            TaskStatusDto::AwaitingConfirmation,
        );
        shared.set_status(TaskStatusDto::Running);
        shared.set_progress(3, Some(10), "Parsing · a.pgn (1/1)".to_string());

        let dto = snapshot(&shared);
        assert_eq!(dto.kind, "import-pgn");
        assert_eq!(dto.status, TaskStatusDto::Running);
        assert_eq!(dto.auto_confirm_deadline, Some(deadline));
        let json = serde_json::to_value(&dto).unwrap();
        assert_eq!(json["status"], "running");
        assert_eq!(json["payload"]["type"], "importPgn");
        assert_eq!(json["progress"]["total"], 10);
        assert_eq!(json["autoConfirmDeadline"], deadline);

        shared.set_status(TaskStatusDto::Cancelling);
        assert_eq!(
            serde_json::to_value(snapshot(&shared)).unwrap()["status"],
            "cancelling"
        );
    }
}
