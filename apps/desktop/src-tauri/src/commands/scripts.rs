//! Script Studio: interpreter discovery and Python/shell script runs.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use azimuth_engine::scripts::{self, ScriptRunRequest, ScriptRunResult, ScriptRuntime};
use serde_json::json;
use tauri::State;

use super::blocking;
use crate::error::CommandResult;
use crate::state::AppState;

#[tauri::command]
pub async fn detect_script_runtimes() -> CommandResult<Vec<ScriptRuntime>> {
    blocking(|| Ok(scripts::detect_script_runtimes())).await
}

/// Run a script and wait for it (bounded by `request.timeout_secs`).
#[tauri::command]
pub async fn run_local_script(
    state: State<'_, AppState>,
    request: ScriptRunRequest,
) -> CommandResult<ScriptRunResult> {
    let ws = state.workspace.clone();
    blocking(move || scripts::run_local_script(&ws, request, Arc::new(AtomicBool::new(false))))
        .await
}

/// Run a script as a cancellable background job; returns the job id. The
/// `ScriptRunResult` becomes the job `result`; stdout/stderr tails are logged.
#[tauri::command]
pub fn start_script_job(
    state: State<'_, AppState>,
    request: ScriptRunRequest,
) -> CommandResult<String> {
    let ws = state.workspace.clone();
    let title = match (&request.file_path, &request.code) {
        (Some(p), None) => format!(
            "Script {}",
            p.file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_default()
        ),
        _ => format!("{:?} script", request.language),
    };
    let metadata = json!({ "language": request.language, "write_access": request.write_access });
    let handle = state
        .jobs
        .spawn_job("script", title, metadata, move |ctx| {
            ctx.set_progress(0.0, "Running script");
            let result = scripts::run_local_script(&ws, request, ctx.cancel_token())?;
            if result.cancelled {
                return Err(azimuth_engine::EngineError::Cancelled);
            }
            for line in result
                .stdout
                .lines()
                .rev()
                .take(50)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
            {
                ctx.info(line.to_string());
            }
            for line in result
                .stderr
                .lines()
                .rev()
                .take(50)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
            {
                ctx.warn(line.to_string());
            }
            ctx.info(format!(
                "Exited with {} in {} ms{}",
                result
                    .exit_code
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "no code".into()),
                result.duration_ms,
                if result.timed_out { " (timed out)" } else { "" }
            ));
            Ok(serde_json::to_value(&result)?)
        })?;
    Ok(handle.id)
}
