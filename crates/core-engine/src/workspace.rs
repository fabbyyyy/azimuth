//! App-level metadata and the active project's DuckDB connection.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use azimuth_parsers::{OutputConfig, OutputPreset, VendorFormat};
use chrono::{DateTime, NaiveDateTime, Utc};
use duckdb::{params, Connection, OptionalExt};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{EngineError, EngineResult};
use crate::jobs::{JobInfo, JobStatus, LogLine};
use crate::schema::{SCHEMA_SQL, SCHEMA_VERSION};

/// File name of the app metadata document inside the config dir.
pub const METADATA_FILE: &str = "azimuth.json";
/// Maximum number of remembered recent projects.
pub const MAX_RECENT_PROJECTS: usize = 25;
/// Project database file extension.
pub const PROJECT_EXTENSION: &str = "duckdb";
const BUILTIN_PREFIX: &str = "builtin:";

/// Default config directory: `$AZIMUTH_HOME`, else `<platform data dir>/azimuth`,
/// else `~/.azimuth`.
pub fn default_config_dir() -> PathBuf {
    if let Some(home) = std::env::var_os("AZIMUTH_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(home);
    }
    if let Some(data) = dirs::data_dir() {
        return data.join("azimuth");
    }
    dirs::home_dir()
        .map(|h| h.join(".azimuth"))
        .unwrap_or_else(|| PathBuf::from(".azimuth"))
}

/// A project remembered in the recent list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecentProject {
    pub name: String,
    pub path: PathBuf,
    pub last_opened_at: DateTime<Utc>,
    /// Whether the file still exists (computed when listing).
    #[serde(default)]
    pub exists: bool,
}

/// A named output preset (built-in or user-saved).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedOutputPreset {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub builtin: bool,
    pub config: OutputConfig,
    #[serde(default)]
    pub created_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub updated_at: Option<DateTime<Utc>>,
}

impl SavedOutputPreset {
    fn from_builtin(p: OutputPreset) -> Self {
        Self {
            id: format!("{BUILTIN_PREFIX}{}", p.id()),
            name: p.label().to_string(),
            description: None,
            builtin: true,
            config: p.to_config(),
            created_at: None,
            updated_at: None,
        }
    }
}

/// User preferences persisted in the metadata document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UserPreferences {
    /// `system`, `light` or `dark`.
    pub theme: String,
    pub default_output_dir: Option<PathBuf>,
    pub default_vendor: VendorFormat,
    /// Id of the preset preselected in Parse & Import.
    pub default_preset_id: Option<String>,
    /// Free-form settings for UI modules.
    pub extra: BTreeMap<String, serde_json::Value>,
}

impl Default for UserPreferences {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            default_output_dir: None,
            default_vendor: VendorFormat::Auto,
            default_preset_id: None,
            extra: BTreeMap::new(),
        }
    }
}

/// Everything persisted in `azimuth.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppMetadata {
    pub version: u32,
    pub recent_projects: Vec<RecentProject>,
    pub output_presets: Vec<SavedOutputPreset>,
    pub preferences: UserPreferences,
}

impl Default for AppMetadata {
    fn default() -> Self {
        Self {
            version: 1,
            recent_projects: Vec::new(),
            output_presets: Vec::new(),
            preferences: UserPreferences::default(),
        }
    }
}

/// Information about the open project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectInfo {
    pub name: String,
    pub path: PathBuf,
    pub created_at: Option<DateTime<Utc>>,
    pub opened_at: DateTime<Utc>,
    /// Size of the database file (plus WAL) in bytes.
    pub size_bytes: u64,
    pub schema_version: i64,
    /// True while the connection is released for an external process.
    pub suspended: bool,
}

#[derive(Default)]
struct ProjectSlot {
    info: Option<ProjectInfo>,
    conn: Option<Connection>,
    /// Incremented on every open/close so stale resume guards are ignored.
    session: u64,
    suspended: bool,
}

/// Decrements the workspace's active-lease counter when dropped.
#[derive(Debug)]
struct LeaseGuard {
    active: Arc<AtomicUsize>,
}

impl Drop for LeaseGuard {
    fn drop(&mut self) {
        self.active.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A connection pinned to the active project for background work (parse /
/// ingest). While any lease is alive the workspace refuses to close, switch
/// or suspend the project, since the cloned connection keeps the DuckDB file
/// (and its OS lock) open.
///
/// Dereferences to [`Connection`]. The lease is released when dropped (the
/// connection is dropped before the counter is decremented).
pub struct ConnectionLease {
    // Field order matters: `conn` is dropped before `guard`.
    conn: Connection,
    guard: Option<LeaseGuard>,
}

impl std::fmt::Debug for ConnectionLease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectionLease")
            .field("tracked", &self.guard.is_some())
            .finish()
    }
}

impl ConnectionLease {
    /// Wrap a connection that is not tracked by any workspace (e.g. a scratch
    /// in-memory database).
    pub fn untracked(conn: Connection) -> Self {
        Self { conn, guard: None }
    }

    /// Whether this lease is counted by a [`WorkspaceManager`].
    pub fn is_tracked(&self) -> bool {
        self.guard.is_some()
    }
}

impl std::ops::Deref for ConnectionLease {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        &self.conn
    }
}

impl std::ops::DerefMut for ConnectionLease {
    fn deref_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }
}

/// Owns app metadata and the active project connection.
///
/// All DuckDB access goes through [`WorkspaceManager::with_conn`], which
/// serializes use of the single connection behind a mutex. Background loads
/// use a [`ConnectionLease`] from [`WorkspaceManager::lease_connection`].
pub struct WorkspaceManager {
    config_dir: PathBuf,
    metadata: Mutex<AppMetadata>,
    project: Mutex<ProjectSlot>,
    active_leases: Arc<AtomicUsize>,
}

impl std::fmt::Debug for WorkspaceManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkspaceManager")
            .field("config_dir", &self.config_dir)
            .field("active_project", &self.get_active_project().map(|p| p.path))
            .finish()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn to_naive(dt: &DateTime<Utc>) -> NaiveDateTime {
    dt.naive_utc()
}

fn from_naive(dt: NaiveDateTime) -> DateTime<Utc> {
    DateTime::from_naive_utc_and_offset(dt, Utc)
}

fn file_size_with_wal(path: &Path) -> u64 {
    let main = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let mut wal = path.as_os_str().to_owned();
    wal.push(".wal");
    main + fs::metadata(PathBuf::from(wal))
        .map(|m| m.len())
        .unwrap_or(0)
}

/// Append `.duckdb` unless the path already has that extension.
fn normalize_project_path(path: &Path) -> PathBuf {
    let has_ext = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(PROJECT_EXTENSION));
    if has_ext {
        path.to_path_buf()
    } else {
        let mut s = path.as_os_str().to_owned();
        s.push(".");
        s.push(PROJECT_EXTENSION);
        PathBuf::from(s)
    }
}

fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Open a project database and run idempotent schema initialization.
fn open_connection(path: &Path) -> EngineResult<Connection> {
    let conn = Connection::open(path)?;
    init_schema(&conn)?;
    Ok(conn)
}

/// Create internal tables (idempotent) and seed `_azimuth_meta`.
pub fn init_schema(conn: &Connection) -> EngineResult<()> {
    conn.execute_batch(SCHEMA_SQL)?;
    conn.execute(
        "INSERT OR IGNORE INTO _azimuth_meta (key, value) VALUES ('schema_version', ?)",
        params![SCHEMA_VERSION.to_string()],
    )?;
    conn.execute(
        "INSERT OR IGNORE INTO _azimuth_meta (key, value) VALUES ('created_at', ?)",
        params![Utc::now().to_rfc3339()],
    )?;
    conn.execute(
        "INSERT OR IGNORE INTO _azimuth_meta (key, value) VALUES ('engine_version', ?)",
        params![crate::VERSION],
    )?;
    Ok(())
}

fn read_meta(conn: &Connection, key: &str) -> EngineResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT value FROM _azimuth_meta WHERE key = ?",
            params![key],
            |r| r.get::<_, String>(0),
        )
        .optional()?)
}

fn close_connection(conn: Connection) {
    if let Err(e) = conn.execute_batch("CHECKPOINT") {
        tracing::warn!("checkpoint before close failed: {e}");
    }
    if let Err((_, e)) = conn.close() {
        tracing::warn!("closing DuckDB connection failed: {e}");
    }
}

impl WorkspaceManager {
    /// Create a manager rooted at `config_dir` (created if missing).
    pub fn new(config_dir: impl Into<PathBuf>) -> EngineResult<Self> {
        let config_dir = config_dir.into();
        fs::create_dir_all(&config_dir).map_err(|e| EngineError::io(&config_dir, e))?;
        let metadata = Self::load_metadata(&config_dir)?;
        Ok(Self {
            config_dir,
            metadata: Mutex::new(metadata),
            project: Mutex::new(ProjectSlot::default()),
            active_leases: Arc::new(AtomicUsize::new(0)),
        })
    }

    /// Create a manager in [`default_config_dir`].
    pub fn with_default_dir() -> EngineResult<Self> {
        Self::new(default_config_dir())
    }

    pub fn config_dir(&self) -> &Path {
        &self.config_dir
    }

    pub fn metadata_path(&self) -> PathBuf {
        self.config_dir.join(METADATA_FILE)
    }

    fn load_metadata(dir: &Path) -> EngineResult<AppMetadata> {
        let path = dir.join(METADATA_FILE);
        match fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<AppMetadata>(&text) {
                Ok(m) => Ok(m),
                Err(e) => {
                    // Keep a copy of the unreadable file rather than silently losing it.
                    let backup = dir.join(format!("{METADATA_FILE}.corrupt"));
                    tracing::warn!(
                        "metadata file unreadable ({e}); backing up to {}",
                        backup.display()
                    );
                    let _ = fs::copy(&path, &backup);
                    Ok(AppMetadata::default())
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(AppMetadata::default()),
            Err(e) => Err(EngineError::io(path, e)),
        }
    }

    /// Atomically write metadata (temp file + rename).
    fn persist_metadata(&self, meta: &AppMetadata) -> EngineResult<()> {
        let path = self.metadata_path();
        let tmp = self.config_dir.join(format!("{METADATA_FILE}.tmp"));
        let json = serde_json::to_vec_pretty(meta)?;
        fs::write(&tmp, json).map_err(|e| EngineError::io(&tmp, e))?;
        fs::rename(&tmp, &path).map_err(|e| EngineError::io(&path, e))?;
        Ok(())
    }

    fn update_metadata<R>(
        &self,
        f: impl FnOnce(&mut AppMetadata) -> EngineResult<R>,
    ) -> EngineResult<R> {
        let mut meta = lock(&self.metadata);
        let mut draft = meta.clone();
        let out = f(&mut draft)?;
        self.persist_metadata(&draft)?;
        *meta = draft;
        Ok(out)
    }

    /// Snapshot of the full metadata document.
    pub fn metadata(&self) -> AppMetadata {
        lock(&self.metadata).clone()
    }

    pub fn preferences(&self) -> UserPreferences {
        lock(&self.metadata).preferences.clone()
    }

    pub fn update_preferences(&self, prefs: UserPreferences) -> EngineResult<UserPreferences> {
        self.update_metadata(|m| {
            m.preferences = prefs.clone();
            Ok(prefs)
        })
    }

    // ------------------------------------------------------------------
    // Projects
    // ------------------------------------------------------------------

    /// Create a new project database at `path` (`.duckdb` appended if missing)
    /// and make it the active project.
    pub fn create_project(
        &self,
        path: impl AsRef<Path>,
        name: Option<&str>,
    ) -> EngineResult<ProjectInfo> {
        self.ensure_no_leases()?;
        let path = normalize_project_path(path.as_ref());
        if path.exists() {
            return Err(EngineError::ProjectExists(path));
        }
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).map_err(|e| EngineError::io(parent, e))?;
        }
        let name = name
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                path.file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Untitled".into())
            });
        let conn = open_connection(&path)?;
        conn.execute(
            "INSERT OR REPLACE INTO _azimuth_meta (key, value) VALUES ('project_name', ?)",
            params![name],
        )?;
        self.activate(path, conn)
    }

    /// Open an existing project database and make it active.
    pub fn open_project(&self, path: impl AsRef<Path>) -> EngineResult<ProjectInfo> {
        self.ensure_no_leases()?;
        let path = path.as_ref();
        if !path.is_file() {
            return Err(EngineError::ProjectNotFound(path.to_path_buf()));
        }
        let conn = open_connection(path)?;
        self.activate(path.to_path_buf(), conn)
    }

    fn activate(&self, path: PathBuf, conn: Connection) -> EngineResult<ProjectInfo> {
        let path = canonical(&path);
        let name = read_meta(&conn, "project_name")?.unwrap_or_else(|| {
            path.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Untitled".into())
        });
        let created_at = read_meta(&conn, "created_at")?
            .and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
            .map(|d| d.with_timezone(&Utc));
        let schema_version = read_meta(&conn, "schema_version")?
            .and_then(|s| s.parse().ok())
            .unwrap_or(SCHEMA_VERSION);
        let now = Utc::now();
        let info = ProjectInfo {
            name: name.clone(),
            path: path.clone(),
            created_at,
            opened_at: now,
            size_bytes: file_size_with_wal(&path),
            schema_version,
            suspended: false,
        };

        {
            let mut slot = lock(&self.project);
            if slot.suspended {
                drop(slot);
                close_connection(conn);
                return Err(EngineError::ConnectionSuspended);
            }
            if let Err(e) = self.ensure_no_leases() {
                drop(slot);
                close_connection(conn);
                return Err(e);
            }
            if let Some(old) = slot.conn.take() {
                close_connection(old);
            }
            slot.info = Some(info.clone());
            slot.conn = Some(conn);
            slot.session += 1;
        }

        self.update_metadata(|m| {
            m.recent_projects.retain(|r| canonical(&r.path) != path);
            m.recent_projects.insert(
                0,
                RecentProject {
                    name,
                    path: path.clone(),
                    last_opened_at: now,
                    exists: true,
                },
            );
            m.recent_projects.truncate(MAX_RECENT_PROJECTS);
            Ok(())
        })?;
        tracing::info!("opened project {}", path.display());
        Ok(info)
    }

    /// Close the active project (no-op when none is open).
    pub fn close_project(&self) -> EngineResult<()> {
        let mut slot = lock(&self.project);
        if slot.suspended {
            return Err(EngineError::ConnectionSuspended);
        }
        self.ensure_no_leases()?;
        if let Some(conn) = slot.conn.take() {
            close_connection(conn);
        }
        slot.info = None;
        slot.session += 1;
        Ok(())
    }

    /// Currently open project, with a refreshed file size.
    pub fn get_active_project(&self) -> Option<ProjectInfo> {
        let slot = lock(&self.project);
        slot.info.clone().map(|mut info| {
            info.size_bytes = file_size_with_wal(&info.path);
            info.suspended = slot.suspended;
            info
        })
    }

    /// Recent projects, most recent first, with `exists` refreshed.
    pub fn list_recent_projects(&self) -> Vec<RecentProject> {
        lock(&self.metadata)
            .recent_projects
            .iter()
            .cloned()
            .map(|mut r| {
                r.exists = r.path.is_file();
                r
            })
            .collect()
    }

    /// Forget a project in the recent list (the file is not touched).
    pub fn remove_recent_project(&self, path: impl AsRef<Path>) -> EngineResult<()> {
        let target = canonical(path.as_ref());
        self.update_metadata(|m| {
            m.recent_projects.retain(|r| canonical(&r.path) != target);
            Ok(())
        })
    }

    // ------------------------------------------------------------------
    // Connection access
    // ------------------------------------------------------------------

    /// Run `f` with exclusive access to the active project's connection.
    ///
    /// Reconnects lazily if the connection was dropped. Fails with
    /// [`EngineError::ConnectionSuspended`] while an external process holds the file.
    pub fn with_conn<R>(
        &self,
        f: impl FnOnce(&mut Connection) -> EngineResult<R>,
    ) -> EngineResult<R> {
        let mut slot = lock(&self.project);
        let path = match &slot.info {
            Some(info) => info.path.clone(),
            None => return Err(EngineError::NoActiveProject),
        };
        if slot.suspended {
            return Err(EngineError::ConnectionSuspended);
        }
        if slot.conn.is_none() {
            slot.conn = Some(open_connection(&path)?);
        }
        let conn = slot.conn.as_mut().expect("connection just ensured");
        f(conn)
    }

    /// Pin a cloned connection to the active project for background work.
    ///
    /// The lease is counted under the project lock, so close / switch /
    /// suspend either see it or happen strictly before it is taken.
    pub fn lease_connection(&self) -> EngineResult<ConnectionLease> {
        let mut slot = lock(&self.project);
        let path = match &slot.info {
            Some(info) => info.path.clone(),
            None => return Err(EngineError::NoActiveProject),
        };
        if slot.suspended {
            return Err(EngineError::ConnectionSuspended);
        }
        if slot.conn.is_none() {
            slot.conn = Some(open_connection(&path)?);
        }
        let conn = slot
            .conn
            .as_ref()
            .expect("connection just ensured")
            .try_clone()?;
        self.active_leases.fetch_add(1, Ordering::SeqCst);
        Ok(ConnectionLease {
            conn,
            guard: Some(LeaseGuard {
                active: self.active_leases.clone(),
            }),
        })
    }

    /// Number of live [`ConnectionLease`]s on the active project.
    pub fn active_leases(&self) -> usize {
        self.active_leases.load(Ordering::SeqCst)
    }

    fn ensure_no_leases(&self) -> EngineResult<()> {
        match self.active_leases() {
            0 => Ok(()),
            n => Err(EngineError::ProjectBusy(n)),
        }
    }

    /// Whether the connection is currently released for an external process.
    pub fn is_suspended(&self) -> bool {
        lock(&self.project).suspended
    }

    /// Release the DuckDB file (checkpoint + close) while `f` runs — e.g. a Python
    /// script that opens the same `.duckdb` — then reopen it.
    ///
    /// The connection is reopened even if `f` panics. Other callers receive
    /// [`EngineError::ConnectionSuspended`] in the meantime instead of blocking.
    pub fn suspend_for_external<F, R>(&self, f: F) -> EngineResult<R>
    where
        F: FnOnce(&Path) -> R,
    {
        let (path, session) = {
            let mut slot = lock(&self.project);
            let path = match &slot.info {
                Some(info) => info.path.clone(),
                None => return Err(EngineError::NoActiveProject),
            };
            if slot.suspended {
                return Err(EngineError::ConnectionSuspended);
            }
            self.ensure_no_leases()?;
            if let Some(conn) = slot.conn.take() {
                close_connection(conn);
            }
            slot.suspended = true;
            (path, slot.session)
        };

        let mut guard = ResumeGuard {
            ws: self,
            session,
            armed: true,
        };
        let out = f(&path);
        guard.armed = false;
        self.resume(session)?;
        Ok(out)
    }

    fn resume(&self, session: u64) -> EngineResult<()> {
        let mut slot = lock(&self.project);
        if slot.session != session {
            return Ok(());
        }
        slot.suspended = false;
        if let Some(info) = &slot.info {
            let path = info.path.clone();
            slot.conn = Some(open_connection(&path)?);
        }
        Ok(())
    }

    // ------------------------------------------------------------------
    // Output presets
    // ------------------------------------------------------------------

    /// Built-in presets followed by user-saved ones.
    pub fn list_output_presets(&self) -> Vec<SavedOutputPreset> {
        let mut out: Vec<SavedOutputPreset> = OutputPreset::ALL
            .iter()
            .copied()
            .map(SavedOutputPreset::from_builtin)
            .collect();
        out.extend(lock(&self.metadata).output_presets.iter().cloned());
        out
    }

    pub fn get_output_preset(&self, id: &str) -> EngineResult<SavedOutputPreset> {
        self.list_output_presets()
            .into_iter()
            .find(|p| p.id == id)
            .ok_or_else(|| EngineError::PresetNotFound(id.to_string()))
    }

    /// Save a custom preset. A preset with the same name (case-insensitive) is updated.
    pub fn save_output_preset(
        &self,
        name: &str,
        description: Option<&str>,
        config: OutputConfig,
    ) -> EngineResult<SavedOutputPreset> {
        let name = name.trim();
        if name.is_empty() {
            return Err(EngineError::InvalidInput(
                "preset name cannot be empty".into(),
            ));
        }
        config.validate()?;
        let description = description
            .map(str::trim)
            .filter(|d| !d.is_empty())
            .map(String::from);
        self.update_metadata(|m| {
            let now = Utc::now();
            if let Some(existing) = m
                .output_presets
                .iter_mut()
                .find(|p| p.name.eq_ignore_ascii_case(name))
            {
                existing.name = name.to_string();
                existing.description = description;
                existing.config = config;
                existing.updated_at = Some(now);
                return Ok(existing.clone());
            }
            let preset = SavedOutputPreset {
                id: Uuid::new_v4().to_string(),
                name: name.to_string(),
                description,
                builtin: false,
                config,
                created_at: Some(now),
                updated_at: Some(now),
            };
            m.output_presets.push(preset.clone());
            Ok(preset)
        })
    }

    pub fn delete_output_preset(&self, id: &str) -> EngineResult<()> {
        if id.starts_with(BUILTIN_PREFIX) {
            return Err(EngineError::InvalidInput(
                "built-in presets cannot be deleted".into(),
            ));
        }
        self.update_metadata(|m| {
            let before = m.output_presets.len();
            m.output_presets.retain(|p| p.id != id);
            if m.output_presets.len() == before {
                return Err(EngineError::PresetNotFound(id.to_string()));
            }
            if m.preferences.default_preset_id.as_deref() == Some(id) {
                m.preferences.default_preset_id = None;
            }
            Ok(())
        })
    }

    // ------------------------------------------------------------------
    // Jobs persistence
    // ------------------------------------------------------------------

    /// Upsert a job record into `_azimuth_jobs`.
    pub fn record_job(&self, job: &JobInfo) -> EngineResult<()> {
        let logs_json = serde_json::to_string(&job.logs)?;
        let metadata_json = serde_json::to_string(&job.persisted_metadata())?;
        let message = job.error.clone().or_else(|| job.message.clone());
        self.with_conn(|conn| {
            conn.execute(
                "INSERT OR REPLACE INTO _azimuth_jobs
                   (id, job_type, title, status, progress, message, logs_json, started_at, finished_at, metadata_json)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    job.id,
                    job.job_type,
                    job.title,
                    job.status.as_str(),
                    job.progress,
                    message,
                    logs_json,
                    job.started_at.as_ref().map(to_naive),
                    job.finished_at.as_ref().map(to_naive),
                    metadata_json,
                ],
            )?;
            Ok(())
        })
    }

    /// Most recent persisted jobs (newest first).
    pub fn list_job_history(&self, limit: usize) -> EngineResult<Vec<JobInfo>> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, job_type, title, status, progress, message, logs_json,
                        started_at, finished_at, metadata_json
                   FROM _azimuth_jobs
                  ORDER BY coalesce(finished_at, started_at) DESC NULLS LAST
                  LIMIT ?",
            )?;
            let rows = stmt.query_map(params![limit as i64], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, f64>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, Option<NaiveDateTime>>(7)?,
                    r.get::<_, Option<NaiveDateTime>>(8)?,
                    r.get::<_, String>(9)?,
                ))
            })?;
            let mut out = Vec::new();
            for row in rows {
                let (id, job_type, title, status, progress, message, logs, started, finished, meta) = row?;
                let logs: Vec<LogLine> = serde_json::from_str(&logs).unwrap_or_default();
                let meta: serde_json::Value = serde_json::from_str(&meta).unwrap_or_default();
                let status: JobStatus = status.parse().unwrap_or(JobStatus::Failed);
                out.push(JobInfo::from_persisted(
                    id,
                    job_type,
                    title,
                    status,
                    progress,
                    message,
                    logs,
                    started.map(from_naive),
                    finished.map(from_naive),
                    meta,
                ));
            }
            Ok(out)
        })
    }
}

impl Drop for WorkspaceManager {
    fn drop(&mut self) {
        let slot = self.project.get_mut().unwrap_or_else(|e| e.into_inner());
        if let Some(conn) = slot.conn.take() {
            close_connection(conn);
        }
    }
}

/// Reopens the connection if the external closure panics.
struct ResumeGuard<'a> {
    ws: &'a WorkspaceManager,
    session: u64,
    armed: bool,
}

impl Drop for ResumeGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            if let Err(e) = self.ws.resume(self.session) {
                tracing::error!("failed to reopen project after external process: {e}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_ws() -> (tempfile::TempDir, WorkspaceManager) {
        let dir = tempfile::tempdir().unwrap();
        let ws = WorkspaceManager::new(dir.path().join("cfg")).unwrap();
        ws.create_project(dir.path().join("p1"), None).unwrap();
        (dir, ws)
    }

    #[test]
    fn active_lease_blocks_suspend_close_and_switch() {
        let (dir, ws) = temp_ws();
        let other = dir.path().join("p2.duckdb");
        {
            // Make p2 exist so open_project has something to switch to.
            let conn = Connection::open(&other).unwrap();
            init_schema(&conn).unwrap();
        }

        let lease = ws.lease_connection().unwrap();
        assert!(lease.is_tracked());
        assert_eq!(ws.active_leases(), 1);
        lease
            .execute_batch("CREATE TABLE t AS SELECT 1 AS x")
            .unwrap();

        assert!(matches!(
            ws.suspend_for_external(|_| ()),
            Err(EngineError::ProjectBusy(1))
        ));
        assert!(!ws.is_suspended());
        assert!(matches!(
            ws.close_project(),
            Err(EngineError::ProjectBusy(1))
        ));
        assert!(matches!(
            ws.open_project(&other),
            Err(EngineError::ProjectBusy(1))
        ));
        assert!(matches!(
            ws.create_project(dir.path().join("p3"), None),
            Err(EngineError::ProjectBusy(1))
        ));
        assert!(!dir.path().join("p3.duckdb").exists());
        // The project is still active and usable.
        assert!(ws.get_active_project().unwrap().path.ends_with("p1.duckdb"));
        let n: i64 = ws
            .with_conn(|c| Ok(c.query_row("SELECT count(*) FROM t", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(n, 1);

        drop(lease);
        assert_eq!(ws.active_leases(), 0);
        assert!(ws.suspend_for_external(|_| 7).is_ok());
        ws.open_project(&other).unwrap();
        ws.close_project().unwrap();
        assert!(ws.get_active_project().is_none());
        assert!(matches!(
            ws.lease_connection(),
            Err(EngineError::NoActiveProject)
        ));
    }

    #[test]
    fn normalizes_extension() {
        assert_eq!(
            normalize_project_path(Path::new("/a/b")),
            PathBuf::from("/a/b.duckdb")
        );
        assert_eq!(
            normalize_project_path(Path::new("/a/b.DuckDB")),
            PathBuf::from("/a/b.DuckDB")
        );
        assert_eq!(
            normalize_project_path(Path::new("/a/b.v2")),
            PathBuf::from("/a/b.v2.duckdb")
        );
    }
}
