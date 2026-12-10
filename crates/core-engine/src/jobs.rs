//! Background job runner with progress broadcast and cooperative cancellation.

use std::collections::HashMap;
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::{Duration, Instant};

use azimuth_parsers::{ParseCancelToken, ParseProgress};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::runtime::Handle;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::error::{EngineError, EngineResult};
use crate::workspace::WorkspaceManager;

/// Default capacity of the event broadcast channel.
pub const EVENT_CHANNEL_CAPACITY: usize = 1024;
/// Maximum log lines kept per job.
pub const MAX_LOG_LINES: usize = 2000;
/// Default minimum interval between two `Progress` events of the same job.
pub const DEFAULT_PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

/// Lifecycle state of a job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Pending,
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    /// Completed, failed or cancelled.
    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

impl std::str::FromStr for JobStatus {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "pending" => Self::Pending,
            "running" => Self::Running,
            "completed" => Self::Completed,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            other => return Err(format!("unknown job status '{other}'")),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

/// One line of a job's log.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogLine {
    pub ts: DateTime<Utc>,
    pub level: LogLevel,
    pub message: String,
}

/// Full state of a job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobInfo {
    pub id: String,
    pub job_type: String,
    pub title: String,
    pub status: JobStatus,
    /// 0..=100
    pub progress: f64,
    pub message: Option<String>,
    pub current_file: Option<String>,
    pub processed_items: u64,
    pub total_items: Option<u64>,
    pub processed_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed_mb_s: f64,
    pub elapsed_ms: u64,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub cancel_requested: bool,
    pub error: Option<String>,
    pub result: Option<Value>,
    pub metadata: Value,
    pub logs: Vec<LogLine>,
}

impl JobInfo {
    fn new(id: String, job_type: String, title: String, metadata: Value) -> Self {
        Self {
            id,
            job_type,
            title,
            status: JobStatus::Pending,
            progress: 0.0,
            message: None,
            current_file: None,
            processed_items: 0,
            total_items: None,
            processed_bytes: 0,
            total_bytes: None,
            speed_mb_s: 0.0,
            elapsed_ms: 0,
            created_at: Utc::now(),
            started_at: None,
            finished_at: None,
            cancel_requested: false,
            error: None,
            result: None,
            metadata,
            logs: Vec::new(),
        }
    }

    /// JSON stored in `_azimuth_jobs.metadata_json`: user metadata plus run stats.
    pub(crate) fn persisted_metadata(&self) -> Value {
        json!({
            "metadata": self.metadata,
            "result": self.result,
            "error": self.error,
            "stats": {
                "current_file": self.current_file,
                "processed_items": self.processed_items,
                "total_items": self.total_items,
                "processed_bytes": self.processed_bytes,
                "total_bytes": self.total_bytes,
                "speed_mb_s": self.speed_mb_s,
                "elapsed_ms": self.elapsed_ms,
                "created_at": self.created_at,
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn from_persisted(
        id: String,
        job_type: String,
        title: String,
        status: JobStatus,
        progress: f64,
        message: Option<String>,
        logs: Vec<LogLine>,
        started_at: Option<DateTime<Utc>>,
        finished_at: Option<DateTime<Utc>>,
        persisted: Value,
    ) -> Self {
        let stats = &persisted["stats"];
        let created_at = stats["created_at"]
            .as_str()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|d| d.with_timezone(&Utc))
            .or(started_at)
            .unwrap_or_else(Utc::now);
        let error = persisted["error"].as_str().map(String::from);
        Self {
            id,
            job_type,
            title,
            status,
            progress,
            message,
            current_file: stats["current_file"].as_str().map(String::from),
            processed_items: stats["processed_items"].as_u64().unwrap_or(0),
            total_items: stats["total_items"].as_u64(),
            processed_bytes: stats["processed_bytes"].as_u64().unwrap_or(0),
            total_bytes: stats["total_bytes"].as_u64(),
            speed_mb_s: stats["speed_mb_s"].as_f64().unwrap_or(0.0),
            elapsed_ms: stats["elapsed_ms"].as_u64().unwrap_or(0),
            created_at,
            started_at,
            finished_at,
            cancel_requested: status == JobStatus::Cancelled,
            error,
            result: persisted.get("result").cloned().filter(|v| !v.is_null()),
            metadata: persisted.get("metadata").cloned().unwrap_or(Value::Null),
            logs,
        }
    }
}

/// What changed in a [`JobEvent`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobEventKind {
    Created,
    Started,
    Progress,
    Log,
    CancelRequested,
    Completed,
    Failed,
    Cancelled,
}

/// Live update broadcast to subscribers (e.g. forwarded to the desktop UI).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobEvent {
    pub kind: JobEventKind,
    pub job_id: String,
    pub job_type: String,
    pub title: String,
    pub status: JobStatus,
    pub progress: f64,
    pub message: Option<String>,
    pub current_file: Option<String>,
    pub processed_items: u64,
    pub total_items: Option<u64>,
    pub processed_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed_mb_s: f64,
    pub elapsed_ms: u64,
    /// Log line appended with this event, if any.
    pub log: Option<LogLine>,
    pub error: Option<String>,
    pub timestamp: DateTime<Utc>,
}

impl JobEvent {
    fn from_info(kind: JobEventKind, info: &JobInfo, log: Option<LogLine>) -> Self {
        Self {
            kind,
            job_id: info.id.clone(),
            job_type: info.job_type.clone(),
            title: info.title.clone(),
            status: info.status,
            progress: info.progress,
            message: info.message.clone(),
            current_file: info.current_file.clone(),
            processed_items: info.processed_items,
            total_items: info.total_items,
            processed_bytes: info.processed_bytes,
            total_bytes: info.total_bytes,
            speed_mb_s: info.speed_mb_s,
            elapsed_ms: info.elapsed_ms,
            log,
            error: info.error.clone(),
            timestamp: Utc::now(),
        }
    }
}

/// Partial progress update; `None` fields are left unchanged.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProgressUpdate {
    /// Explicit percentage (0..=100). Derived from bytes/items when omitted.
    pub progress: Option<f64>,
    pub message: Option<String>,
    pub current_file: Option<String>,
    pub processed_items: Option<u64>,
    pub total_items: Option<u64>,
    pub processed_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
}

struct JobEntry {
    info: JobInfo,
    cancel: Arc<AtomicBool>,
    started: Option<Instant>,
    last_progress_emit: Option<Instant>,
}

impl JobEntry {
    fn refresh_timing(&mut self) {
        if let Some(start) = self.started {
            let elapsed = start.elapsed();
            self.info.elapsed_ms = elapsed.as_millis() as u64;
            let secs = elapsed.as_secs_f64();
            self.info.speed_mb_s = if secs > 0.0 {
                self.info.processed_bytes as f64 / 1_048_576.0 / secs
            } else {
                0.0
            };
        }
    }

    fn push_log(&mut self, level: LogLevel, message: String) -> LogLine {
        let line = LogLine {
            ts: Utc::now(),
            level,
            message,
        };
        self.info.logs.push(line.clone());
        if self.info.logs.len() > MAX_LOG_LINES {
            let excess = self.info.logs.len() - MAX_LOG_LINES;
            self.info.logs.drain(..excess);
        }
        line
    }
}

struct Inner {
    jobs: Mutex<HashMap<String, JobEntry>>,
    tx: broadcast::Sender<JobEvent>,
    workspace: RwLock<Option<Arc<WorkspaceManager>>>,
    runtime: Option<Handle>,
    progress_interval: Duration,
}

/// Runs background jobs and tracks their state. Cheap to clone.
#[derive(Clone)]
pub struct JobManager {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for JobManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JobManager")
            .field("jobs", &self.lock_jobs().len())
            .finish()
    }
}

impl Default for JobManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Handle to a spawned job.
#[derive(Debug)]
pub struct JobHandle {
    pub id: String,
    join: JoinHandle<JobInfo>,
}

impl JobHandle {
    /// Wait for the job to reach a terminal state and return its final info.
    pub async fn wait(self) -> EngineResult<JobInfo> {
        self.join
            .await
            .map_err(|e| EngineError::Other(format!("job task failed: {e}")))
    }
}

/// Passed to job closures to report progress, log and observe cancellation.
#[derive(Clone)]
pub struct JobContext {
    id: String,
    cancel: Arc<AtomicBool>,
    manager: JobManager,
}

impl JobContext {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// `Err(Cancelled)` once cancellation was requested.
    pub fn check_cancelled(&self) -> EngineResult<()> {
        if self.is_cancelled() {
            Err(EngineError::Cancelled)
        } else {
            Ok(())
        }
    }

    /// Token to hand to a [`azimuth_parsers::TelecomParser`].
    pub fn cancel_token(&self) -> ParseCancelToken {
        self.cancel.clone()
    }

    pub fn update(&self, update: ProgressUpdate) {
        self.manager.apply_progress(&self.id, update);
    }

    pub fn set_progress(&self, progress: f64, message: impl Into<String>) {
        self.update(ProgressUpdate {
            progress: Some(progress),
            message: Some(message.into()),
            ..Default::default()
        });
    }

    /// Bridge parser progress into job progress.
    pub fn report_parse_progress(&self, p: &ParseProgress) {
        self.update(ProgressUpdate {
            progress: Some(p.percent()),
            message: p.message.clone(),
            current_file: p.current_file.as_ref().map(|f| f.display().to_string()),
            processed_items: Some(p.files_done as u64),
            total_items: Some(p.files_total as u64),
            processed_bytes: Some(p.bytes_done),
            total_bytes: (p.bytes_total > 0).then_some(p.bytes_total),
        });
    }

    pub fn log(&self, level: LogLevel, message: impl Into<String>) {
        self.manager.append_log(&self.id, level, message.into());
    }

    pub fn debug(&self, message: impl Into<String>) {
        self.log(LogLevel::Debug, message);
    }

    pub fn info(&self, message: impl Into<String>) {
        self.log(LogLevel::Info, message);
    }

    pub fn warn(&self, message: impl Into<String>) {
        self.log(LogLevel::Warn, message);
    }

    pub fn error(&self, message: impl Into<String>) {
        self.log(LogLevel::Error, message);
    }

    /// Set a key in the job's metadata object.
    pub fn set_metadata(&self, key: impl Into<String>, value: Value) {
        let mut jobs = self.manager.lock_jobs();
        if let Some(entry) = jobs.get_mut(&self.id) {
            if !entry.info.metadata.is_object() {
                entry.info.metadata = json!({});
            }
            entry.info.metadata[key.into()] = value;
        }
    }
}

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".to_string()
    }
}

impl JobManager {
    /// Create a manager. Captures the current Tokio runtime if called inside one.
    pub fn new() -> Self {
        Self::build(Handle::try_current().ok(), DEFAULT_PROGRESS_INTERVAL)
    }

    /// Create a manager bound to an explicit runtime handle.
    pub fn with_runtime(handle: Handle) -> Self {
        Self::build(Some(handle), DEFAULT_PROGRESS_INTERVAL)
    }

    fn build(runtime: Option<Handle>, progress_interval: Duration) -> Self {
        let (tx, _) = broadcast::channel(EVENT_CHANNEL_CAPACITY);
        Self {
            inner: Arc::new(Inner {
                jobs: Mutex::new(HashMap::new()),
                tx,
                workspace: RwLock::new(None),
                runtime,
                progress_interval,
            }),
        }
    }

    /// Change the throttle interval for `Progress` events (0 = emit every update).
    pub fn with_progress_interval(self, interval: Duration) -> Self {
        let runtime = self.inner.runtime.clone();
        let ws = self.workspace();
        let m = Self::build(runtime, interval);
        m.set_workspace(ws);
        m
    }

    /// Attach a workspace so terminal jobs are persisted into `_azimuth_jobs`.
    pub fn set_workspace(&self, workspace: Option<Arc<WorkspaceManager>>) {
        *self
            .inner
            .workspace
            .write()
            .unwrap_or_else(|e| e.into_inner()) = workspace;
    }

    pub fn workspace(&self) -> Option<Arc<WorkspaceManager>> {
        self.inner
            .workspace
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Receive every [`JobEvent`] emitted from now on.
    pub fn subscribe(&self) -> broadcast::Receiver<JobEvent> {
        self.inner.tx.subscribe()
    }

    fn lock_jobs(&self) -> MutexGuard<'_, HashMap<String, JobEntry>> {
        self.inner.jobs.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn emit(&self, event: JobEvent) {
        // No receivers is fine.
        let _ = self.inner.tx.send(event);
    }

    fn runtime_handle(&self) -> EngineResult<Handle> {
        Handle::try_current()
            .ok()
            .or_else(|| self.inner.runtime.clone())
            .ok_or(EngineError::NoRuntime)
    }

    fn register(&self, job_type: String, title: String, metadata: Value) -> JobContext {
        let id = Uuid::new_v4().to_string();
        let cancel = Arc::new(AtomicBool::new(false));
        let info = JobInfo::new(id.clone(), job_type, title, metadata);
        let event = JobEvent::from_info(JobEventKind::Created, &info, None);
        self.lock_jobs().insert(
            id.clone(),
            JobEntry {
                info,
                cancel: cancel.clone(),
                started: None,
                last_progress_emit: None,
            },
        );
        self.emit(event);
        JobContext {
            id,
            cancel,
            manager: self.clone(),
        }
    }

    fn mark_running(&self, id: &str) {
        let event = {
            let mut jobs = self.lock_jobs();
            let Some(entry) = jobs.get_mut(id) else {
                return;
            };
            entry.info.status = JobStatus::Running;
            entry.info.started_at = Some(Utc::now());
            entry.started = Some(Instant::now());
            let line = entry.push_log(LogLevel::Info, format!("Started: {}", entry.info.title));
            JobEvent::from_info(JobEventKind::Started, &entry.info, Some(line))
        };
        self.emit(event);
    }

    fn apply_progress(&self, id: &str, u: ProgressUpdate) {
        let event = {
            let mut jobs = self.lock_jobs();
            let Some(entry) = jobs.get_mut(id) else {
                return;
            };
            if entry.info.status.is_terminal() {
                return;
            }
            let file_changed =
                u.current_file.is_some() && u.current_file != entry.info.current_file;
            if let Some(m) = u.message {
                entry.info.message = Some(m);
            }
            if let Some(f) = u.current_file {
                entry.info.current_file = Some(f);
            }
            if let Some(v) = u.processed_items {
                entry.info.processed_items = v;
            }
            if let Some(v) = u.total_items {
                entry.info.total_items = Some(v);
            }
            if let Some(v) = u.processed_bytes {
                entry.info.processed_bytes = v;
            }
            if let Some(v) = u.total_bytes {
                entry.info.total_bytes = Some(v);
            }
            let derived = u.progress.or_else(|| {
                let i = &entry.info;
                match (i.total_bytes, i.total_items) {
                    (Some(t), _) if t > 0 => Some(i.processed_bytes as f64 / t as f64 * 100.0),
                    (_, Some(t)) if t > 0 => Some(i.processed_items as f64 / t as f64 * 100.0),
                    _ => None,
                }
            });
            if let Some(p) = derived {
                entry.info.progress = if p.is_finite() {
                    p.clamp(0.0, 100.0)
                } else {
                    0.0
                };
            }
            entry.refresh_timing();

            let due = entry
                .last_progress_emit
                .is_none_or(|t| t.elapsed() >= self.inner.progress_interval);
            if !(due || file_changed || entry.info.progress >= 100.0) {
                return;
            }
            entry.last_progress_emit = Some(Instant::now());
            JobEvent::from_info(JobEventKind::Progress, &entry.info, None)
        };
        self.emit(event);
    }

    fn append_log(&self, id: &str, level: LogLevel, message: String) {
        match level {
            LogLevel::Error => tracing::error!(job = id, "{message}"),
            LogLevel::Warn => tracing::warn!(job = id, "{message}"),
            LogLevel::Info => tracing::info!(job = id, "{message}"),
            LogLevel::Debug => tracing::debug!(job = id, "{message}"),
        }
        let event = {
            let mut jobs = self.lock_jobs();
            let Some(entry) = jobs.get_mut(id) else {
                return;
            };
            entry.refresh_timing();
            let line = entry.push_log(level, message);
            JobEvent::from_info(JobEventKind::Log, &entry.info, Some(line))
        };
        self.emit(event);
    }

    /// Move a job to its terminal state, emit the final event and return its info.
    fn finalize(&self, id: &str, outcome: EngineResult<Value>) -> Option<JobInfo> {
        let (event, info) = {
            let mut jobs = self.lock_jobs();
            let entry = jobs.get_mut(id)?;
            entry.refresh_timing();
            entry.info.finished_at = Some(Utc::now());
            let cancel_flag = entry.cancel.load(Ordering::Relaxed);
            let (kind, line) = match outcome {
                Ok(result) => {
                    entry.info.status = JobStatus::Completed;
                    entry.info.progress = 100.0;
                    entry.info.result = (!result.is_null()).then_some(result);
                    let line = entry.push_log(
                        LogLevel::Info,
                        format!("Completed in {:.2}s", entry.info.elapsed_ms as f64 / 1000.0),
                    );
                    (JobEventKind::Completed, line)
                }
                Err(e) if e.is_cancelled() || cancel_flag => {
                    entry.info.status = JobStatus::Cancelled;
                    let line = entry.push_log(LogLevel::Warn, "Cancelled".to_string());
                    (JobEventKind::Cancelled, line)
                }
                Err(e) => {
                    entry.info.status = JobStatus::Failed;
                    let msg = e.to_string();
                    entry.info.error = Some(msg.clone());
                    let line = entry.push_log(LogLevel::Error, format!("Failed: {msg}"));
                    (JobEventKind::Failed, line)
                }
            };
            (
                JobEvent::from_info(kind, &entry.info, Some(line)),
                entry.info.clone(),
            )
        };
        self.emit(event);
        Some(info)
    }

    fn persist(&self, info: &JobInfo) {
        let Some(ws) = self.workspace() else { return };
        if ws.get_active_project().is_none() {
            return;
        }
        if let Err(e) = ws.record_job(info) {
            tracing::warn!(job = info.id, "could not persist job record: {e}");
        }
    }

    /// Run a blocking job on the Tokio blocking pool.
    ///
    /// The closure receives a [`JobContext`]; returning `Err(EngineError::Cancelled)`
    /// (or any error after cancellation was requested) marks the job `Cancelled`.
    /// Panics are caught and reported as failures.
    pub fn spawn_job<F>(
        &self,
        job_type: impl Into<String>,
        title: impl Into<String>,
        metadata: Value,
        f: F,
    ) -> EngineResult<JobHandle>
    where
        F: FnOnce(&JobContext) -> EngineResult<Value> + Send + 'static,
    {
        let handle = self.runtime_handle()?;
        let ctx = self.register(job_type.into(), title.into(), metadata);
        let id = ctx.id.clone();
        let manager = self.clone();
        let join = handle.spawn_blocking(move || {
            let outcome = if ctx.is_cancelled() {
                Err(EngineError::Cancelled)
            } else {
                manager.mark_running(&ctx.id);
                std::panic::catch_unwind(AssertUnwindSafe(|| f(&ctx))).unwrap_or_else(|p| {
                    Err(EngineError::Other(format!(
                        "job panicked: {}",
                        panic_message(p)
                    )))
                })
            };
            let info = manager
                .finalize(&ctx.id, outcome)
                .expect("job entry exists until finalized");
            manager.persist(&info);
            info
        });
        Ok(JobHandle { id, join })
    }

    /// Run an async job on the Tokio runtime.
    pub fn spawn_async_job<F, Fut>(
        &self,
        job_type: impl Into<String>,
        title: impl Into<String>,
        metadata: Value,
        f: F,
    ) -> EngineResult<JobHandle>
    where
        F: FnOnce(JobContext) -> Fut + Send + 'static,
        Fut: Future<Output = EngineResult<Value>> + Send + 'static,
    {
        let handle = self.runtime_handle()?;
        let ctx = self.register(job_type.into(), title.into(), metadata);
        let id = ctx.id.clone();
        let manager = self.clone();
        let inner_handle = handle.clone();
        let join = handle.spawn(async move {
            let job_id = ctx.id.clone();
            let outcome = if ctx.is_cancelled() {
                Err(EngineError::Cancelled)
            } else {
                manager.mark_running(&job_id);
                // Run inside a nested task so panics surface as JoinErrors.
                match inner_handle.spawn(f(ctx)).await {
                    Ok(r) => r,
                    Err(e) if e.is_panic() => Err(EngineError::Other(format!(
                        "job panicked: {}",
                        panic_message(e.into_panic())
                    ))),
                    Err(e) => Err(EngineError::Other(format!("job task aborted: {e}"))),
                }
            };
            let info = manager
                .finalize(&job_id, outcome)
                .expect("job entry exists until finalized");
            let m = manager.clone();
            let persisted = info.clone();
            let _ = inner_handle
                .spawn_blocking(move || m.persist(&persisted))
                .await;
            info
        });
        Ok(JobHandle { id, join })
    }

    /// All jobs tracked in memory, newest first.
    pub fn list_jobs(&self) -> Vec<JobInfo> {
        let mut jobs: Vec<JobInfo> = self.lock_jobs().values().map(|e| e.info.clone()).collect();
        jobs.sort_by_key(|j| std::cmp::Reverse(j.created_at));
        jobs
    }

    pub fn get_job(&self, id: &str) -> EngineResult<JobInfo> {
        let mut jobs = self.lock_jobs();
        let entry = jobs
            .get_mut(id)
            .ok_or_else(|| EngineError::JobNotFound(id.to_string()))?;
        if !entry.info.status.is_terminal() {
            entry.refresh_timing();
        }
        Ok(entry.info.clone())
    }

    /// Request cooperative cancellation. Returns `false` if the job already finished.
    pub fn cancel_job(&self, id: &str) -> EngineResult<bool> {
        let event = {
            let mut jobs = self.lock_jobs();
            let entry = jobs
                .get_mut(id)
                .ok_or_else(|| EngineError::JobNotFound(id.to_string()))?;
            if entry.info.status.is_terminal() {
                return Ok(false);
            }
            if entry.info.cancel_requested {
                return Ok(true);
            }
            entry.cancel.store(true, Ordering::Relaxed);
            entry.info.cancel_requested = true;
            let line = entry.push_log(LogLevel::Warn, "Cancellation requested".to_string());
            JobEvent::from_info(JobEventKind::CancelRequested, &entry.info, Some(line))
        };
        self.emit(event);
        Ok(true)
    }

    /// Drop finished jobs from memory. Returns how many were removed.
    pub fn clear_finished(&self) -> usize {
        let mut jobs = self.lock_jobs();
        let before = jobs.len();
        jobs.retain(|_, e| !e.info.status.is_terminal());
        before - jobs.len()
    }

    /// Number of jobs that are pending or running.
    pub fn active_count(&self) -> usize {
        self.lock_jobs()
            .values()
            .filter(|e| !e.info.status.is_terminal())
            .count()
    }
}
