//! Script Studio: run local Python / shell scripts against the project
//! database with timeout, cooperative cancellation and output capture.
//!
//! While a script runs the DuckDB file is released through
//! [`WorkspaceManager::suspend_for_external`], so the script can open
//! `AZIMUTH_DB_PATH` without hitting the file lock; the connection is reopened
//! afterwards even if the run fails or panics.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::error::{EngineError, EngineResult};
use crate::sql_util::{elapsed_ms, new_id};
use crate::workspace::WorkspaceManager;

/// Default script timeout.
pub const DEFAULT_TIMEOUT_SECS: u64 = 120;
/// Maximum captured bytes per stream.
pub const MAX_OUTPUT_BYTES: usize = 8 * 1024 * 1024;

/// Script language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScriptLanguage {
    #[default]
    Python,
    Shell,
}

impl ScriptLanguage {
    fn extension(&self) -> &'static str {
        match self {
            Self::Python => "py",
            Self::Shell => "sh",
        }
    }
}

/// An interpreter found on this machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptRuntime {
    /// Command name (`python3`, `python`, `sh`).
    pub name: String,
    pub language: ScriptLanguage,
    pub path: Option<PathBuf>,
    pub available: bool,
    pub version: Option<String>,
    /// Whether `import duckdb` works (Python only).
    pub duckdb_installed: bool,
    pub duckdb_version: Option<String>,
}

/// Script execution request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScriptRunRequest {
    pub language: ScriptLanguage,
    /// Inline source (written to a temp file).
    pub code: Option<String>,
    /// Existing script file (used when `code` is empty).
    pub file_path: Option<PathBuf>,
    pub args: Vec<String>,
    /// Interpreter override (command name or path).
    pub interpreter: Option<String>,
    /// The script intends to write to the project database.
    pub write_access: bool,
    /// Timeout in seconds (default 120).
    pub timeout_secs: Option<u64>,
    /// Extra environment variables.
    pub env: BTreeMap<String, String>,
    pub working_dir: Option<PathBuf>,
}

impl Default for ScriptRunRequest {
    fn default() -> Self {
        Self {
            language: ScriptLanguage::Python,
            code: None,
            file_path: None,
            args: Vec::new(),
            interpreter: None,
            write_access: false,
            timeout_secs: None,
            env: BTreeMap::new(),
            working_dir: None,
        }
    }
}

/// Outcome of a script run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptRunResult {
    pub interpreter: String,
    pub exit_code: Option<i32>,
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
    pub duration_ms: u64,
    pub timed_out: bool,
    pub cancelled: bool,
    /// The project database was released for the script.
    pub db_released: bool,
    pub db_path: Option<PathBuf>,
}

/// Locate an executable on `PATH` (or accept an existing path).
pub fn find_executable(name: &str) -> Option<PathBuf> {
    let p = Path::new(name);
    if p.components().count() > 1 {
        return p.is_file().then(|| p.to_path_buf());
    }
    let path = std::env::var_os("PATH")?;
    let exts: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.BAT;.CMD".into())
            .split(';')
            .map(|s| s.to_ascii_lowercase())
            .collect()
    } else {
        vec![String::new()]
    };
    for dir in std::env::split_paths(&path) {
        for ext in &exts {
            let cand = dir.join(format!("{name}{ext}"));
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn run_capture(program: &Path, args: &[&str], timeout: Duration) -> Option<(bool, String, String)> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let out = child.stdout.take().map(|s| reader_thread(s, 64 * 1024));
    let err = child.stderr.take().map(|s| reader_thread(s, 64 * 1024));
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) if start.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => thread::sleep(Duration::from_millis(10)),
            Err(_) => break None,
        }
    }?;
    let so = out
        .and_then(|h| h.join().ok())
        .map(|(s, _)| s)
        .unwrap_or_default();
    let se = err
        .and_then(|h| h.join().ok())
        .map(|(s, _)| s)
        .unwrap_or_default();
    Some((status.success(), so, se))
}

fn first_line(a: &str, b: &str) -> Option<String> {
    a.lines()
        .chain(b.lines())
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(String::from)
}

fn probe_runtime(name: &str, language: ScriptLanguage) -> ScriptRuntime {
    let mut rt = ScriptRuntime {
        name: name.to_string(),
        language,
        path: find_executable(name),
        available: false,
        version: None,
        duckdb_installed: false,
        duckdb_version: None,
    };
    let Some(path) = rt.path.clone() else {
        return rt;
    };
    let timeout = Duration::from_secs(10);
    match language {
        ScriptLanguage::Python => {
            if let Some((ok, so, se)) = run_capture(&path, &["--version"], timeout) {
                rt.available = ok;
                rt.version =
                    first_line(&so, &se).map(|v| v.trim_start_matches("Python ").to_string());
            }
            if rt.available {
                if let Some((ok, so, _)) = run_capture(
                    &path,
                    &["-c", "import duckdb; print(duckdb.__version__)"],
                    timeout,
                ) {
                    rt.duckdb_installed = ok;
                    rt.duckdb_version = if ok { first_line(&so, "") } else { None };
                }
            }
        }
        ScriptLanguage::Shell => {
            if let Some((ok, _, _)) = run_capture(&path, &["-c", "exit 0"], timeout) {
                rt.available = ok;
            }
            if rt.available {
                rt.version = run_capture(&path, &["--version"], timeout)
                    .filter(|(ok, _, _)| *ok)
                    .and_then(|(_, so, se)| first_line(&so, &se));
            }
        }
    }
    rt
}

/// Probe `python3`, `python` and `sh`.
pub fn detect_script_runtimes() -> Vec<ScriptRuntime> {
    vec![
        probe_runtime("python3", ScriptLanguage::Python),
        probe_runtime("python", ScriptLanguage::Python),
        probe_runtime("sh", ScriptLanguage::Shell),
    ]
}

fn reader_thread<R: Read + Send + 'static>(
    mut r: R,
    cap: usize,
) -> thread::JoinHandle<(String, bool)> {
    thread::spawn(move || {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 8192];
        let mut truncated = false;
        loop {
            match r.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let room = cap.saturating_sub(buf.len());
                    if room < n {
                        truncated = true;
                    }
                    buf.extend_from_slice(&chunk[..n.min(room)]);
                }
            }
        }
        (String::from_utf8_lossy(&buf).into_owned(), truncated)
    })
}

fn resolve_interpreter(req: &ScriptRunRequest) -> EngineResult<PathBuf> {
    if let Some(i) = req
        .interpreter
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return find_executable(i)
            .ok_or_else(|| EngineError::InvalidInput(format!("interpreter '{i}' not found")));
    }
    let candidates: &[&str] = match req.language {
        ScriptLanguage::Python => &["python3", "python"],
        ScriptLanguage::Shell => &["sh", "bash"],
    };
    candidates
        .iter()
        .find_map(|c| find_executable(c))
        .ok_or_else(|| {
            EngineError::InvalidInput(format!("no {:?} interpreter found on PATH", req.language))
        })
}

/// Removes the temp script on drop.
struct TempScript(Option<PathBuf>);

impl Drop for TempScript {
    fn drop(&mut self) {
        if let Some(p) = self.0.take() {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Kill the child and its whole process tree (scripts may spawn sub-processes
/// that would otherwise keep the output pipes open).
fn kill_tree(child: &mut Child) {
    let pid = child.id();
    #[cfg(unix)]
    {
        // The child leads its own process group (see `spawn_script`).
        let _ = Command::new("kill")
            .args(["-KILL", &format!("-{pid}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
}

fn wait_child(
    child: &mut Child,
    timeout: Duration,
    cancel: &AtomicBool,
) -> EngineResult<(Option<i32>, bool, bool)> {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok((status.code(), false, false)),
            Ok(None) => {
                let cancelled = cancel.load(Ordering::Relaxed);
                let timed_out = start.elapsed() >= timeout;
                if cancelled || timed_out {
                    kill_tree(child);
                    let status = child.wait().ok();
                    return Ok((
                        status.and_then(|s| s.code()),
                        timed_out && !cancelled,
                        cancelled,
                    ));
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(e) => {
                return Err(EngineError::Other(format!(
                    "failed to wait for script: {e}"
                )))
            }
        }
    }
}

fn execute(
    req: &ScriptRunRequest,
    interpreter: &Path,
    script: &Path,
    db_path: Option<&Path>,
    project_name: Option<&str>,
    cancel: &AtomicBool,
) -> EngineResult<ScriptRunResult> {
    let start = Instant::now();
    let mut cmd = Command::new(interpreter);
    if req.language == ScriptLanguage::Python {
        cmd.arg("-u");
    }
    cmd.arg(script)
        .args(&req.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in &req.env {
        cmd.env(k, v);
    }
    if req.language == ScriptLanguage::Python {
        cmd.env("PYTHONIOENCODING", "utf-8");
    }
    if let Some(p) = db_path {
        cmd.env("AZIMUTH_DB_PATH", p);
    }
    if let Some(n) = project_name {
        cmd.env("AZIMUTH_PROJECT_NAME", n);
    }
    cmd.env(
        "AZIMUTH_WRITE_ACCESS",
        if req.write_access { "1" } else { "0" },
    );
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    if let Some(dir) = &req.working_dir {
        cmd.current_dir(dir);
    } else if let Some(parent) = db_path.and_then(Path::parent) {
        cmd.current_dir(parent);
    }
    let mut child = cmd.spawn().map_err(|e| {
        EngineError::Other(format!("failed to start {}: {e}", interpreter.display()))
    })?;
    let out = child
        .stdout
        .take()
        .map(|s| reader_thread(s, MAX_OUTPUT_BYTES));
    let err = child
        .stderr
        .take()
        .map(|s| reader_thread(s, MAX_OUTPUT_BYTES));
    let timeout = Duration::from_secs(req.timeout_secs.unwrap_or(DEFAULT_TIMEOUT_SECS).max(1));
    let (exit_code, timed_out, cancelled) = wait_child(&mut child, timeout, cancel)?;
    let (stdout, stdout_truncated) = out.and_then(|h| h.join().ok()).unwrap_or_default();
    let (stderr, stderr_truncated) = err.and_then(|h| h.join().ok()).unwrap_or_default();
    Ok(ScriptRunResult {
        interpreter: interpreter.to_string_lossy().into_owned(),
        success: exit_code == Some(0) && !timed_out && !cancelled,
        exit_code,
        stdout,
        stderr,
        stdout_truncated,
        stderr_truncated,
        duration_ms: elapsed_ms(start),
        timed_out,
        cancelled,
        db_released: db_path.is_some(),
        db_path: db_path.map(Path::to_path_buf),
    })
}

/// Run a script. When a project is open its database is released for the
/// duration of the run (scripts receive `AZIMUTH_DB_PATH` and
/// `AZIMUTH_PROJECT_NAME`) and reopened afterwards.
pub fn run_local_script(
    ws: &WorkspaceManager,
    req: ScriptRunRequest,
    cancel: Arc<AtomicBool>,
) -> EngineResult<ScriptRunResult> {
    let interpreter = resolve_interpreter(&req)?;
    let code = req.code.as_deref().filter(|c| !c.trim().is_empty());
    let (script, _guard) = match (code, &req.file_path) {
        (Some(code), _) => {
            let p = std::env::temp_dir().join(format!(
                "azimuth_script_{}.{}",
                new_id(),
                req.language.extension()
            ));
            std::fs::write(&p, code).map_err(|e| EngineError::io(&p, e))?;
            (p.clone(), TempScript(Some(p)))
        }
        (None, Some(path)) => {
            if !path.is_file() {
                return Err(EngineError::io(
                    path,
                    std::io::Error::new(std::io::ErrorKind::NotFound, "script not found"),
                ));
            }
            (path.clone(), TempScript(None))
        }
        (None, None) => {
            return Err(EngineError::InvalidInput(
                "provide script code or a file path".into(),
            ))
        }
    };
    if cancel.load(Ordering::Relaxed) {
        return Err(EngineError::Cancelled);
    }
    match ws.get_active_project() {
        Some(project) => {
            let name = project.name.clone();
            ws.suspend_for_external(|db_path| {
                execute(
                    &req,
                    &interpreter,
                    &script,
                    Some(db_path),
                    Some(&name),
                    &cancel,
                )
            })?
        }
        None => {
            if req.write_access {
                return Err(EngineError::NoActiveProject);
            }
            execute(&req, &interpreter, &script, None, None, &cancel)
        }
    }
}
