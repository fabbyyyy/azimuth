//! Tauri commands exposed to the frontend.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use azimuth_engine::duckdb::Connection;
use azimuth_engine::schema::INTERNAL_TABLES;
use azimuth_engine::{
    EngineError, JobInfo, ProgressUpdate, ProjectInfo, RecentProject, SavedOutputPreset,
    WorkspaceManager,
};
use azimuth_parsers::{DataDomain, OutputConfig, VendorFormat};
use serde::Serialize;
use serde_json::json;
use tauri::State;

use crate::error::{CommandError, CommandResult};
use crate::state::AppState;

/// Max log lines returned per historical job in `list_jobs`.
const HISTORY_LOG_LINES: usize = 200;
/// Max persisted jobs merged into `list_jobs`.
const HISTORY_LIMIT: usize = 100;

/// Run blocking engine work off the async runtime threads.
async fn blocking<T, F>(f: F) -> CommandResult<T>
where
    F: FnOnce() -> Result<T, EngineError> + Send + 'static,
    T: Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| CommandError::Task(e.to_string()))?
        .map_err(CommandError::from)
}

#[derive(Debug, Serialize)]
pub struct VendorFormatInfo {
    id: &'static str,
    label: &'static str,
    vendor: Option<&'static str>,
    domain: Option<DataDomain>,
}

#[derive(Debug, Serialize)]
pub struct AppInfo {
    name: &'static str,
    version: &'static str,
    engine_version: &'static str,
    parsers_version: &'static str,
    tauri_version: &'static str,
    os: &'static str,
    arch: &'static str,
    config_dir: PathBuf,
    vendor_formats: Vec<VendorFormatInfo>,
}

#[tauri::command]
pub fn get_app_info(state: State<'_, AppState>) -> AppInfo {
    AppInfo {
        name: "Azimuth",
        version: env!("CARGO_PKG_VERSION"),
        engine_version: azimuth_engine::VERSION,
        parsers_version: azimuth_parsers::VERSION,
        tauri_version: tauri::VERSION,
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        config_dir: state.workspace.config_dir().to_path_buf(),
        vendor_formats: VendorFormat::ALL
            .iter()
            .map(|f| VendorFormatInfo {
                id: f.id(),
                label: f.label(),
                vendor: f.vendor(),
                domain: f.domain(),
            })
            .collect(),
    }
}

// ---------------------------------------------------------------------------
// Projects
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn list_projects(state: State<'_, AppState>) -> Vec<RecentProject> {
    state.workspace.list_recent_projects()
}

#[tauri::command]
pub fn get_active_project(state: State<'_, AppState>) -> Option<ProjectInfo> {
    state.workspace.get_active_project()
}

#[tauri::command]
pub async fn create_project(
    state: State<'_, AppState>,
    path: String,
    name: Option<String>,
) -> CommandResult<ProjectInfo> {
    let ws = state.workspace.clone();
    blocking(move || ws.create_project(PathBuf::from(path), name.as_deref())).await
}

#[tauri::command]
pub async fn open_project(state: State<'_, AppState>, path: String) -> CommandResult<ProjectInfo> {
    let ws = state.workspace.clone();
    blocking(move || ws.open_project(PathBuf::from(path))).await
}

#[tauri::command]
pub async fn close_project(state: State<'_, AppState>) -> CommandResult<()> {
    let ws = state.workspace.clone();
    blocking(move || ws.close_project()).await
}

#[tauri::command]
pub fn remove_recent_project(
    state: State<'_, AppState>,
    path: String,
) -> CommandResult<Vec<RecentProject>> {
    state.workspace.remove_recent_project(PathBuf::from(path))?;
    Ok(state.workspace.list_recent_projects())
}

// ---------------------------------------------------------------------------
// Jobs
// ---------------------------------------------------------------------------

/// Live jobs from memory plus recent history persisted in the active project.
#[tauri::command]
pub async fn list_jobs(state: State<'_, AppState>) -> CommandResult<Vec<JobInfo>> {
    let mut jobs = state.jobs.list_jobs();
    let ws = state.workspace.clone();
    let history = blocking(move || {
        if ws.get_active_project().is_none() || ws.is_suspended() {
            return Ok(Vec::new());
        }
        ws.list_job_history(HISTORY_LIMIT)
    })
    .await
    .unwrap_or_else(|e| {
        tracing::warn!("could not load job history: {e}");
        Vec::new()
    });

    let live: HashSet<String> = jobs.iter().map(|j| j.id.clone()).collect();
    jobs.extend(
        history
            .into_iter()
            .filter(|j| !live.contains(&j.id))
            .map(|mut j| {
                let excess = j.logs.len().saturating_sub(HISTORY_LOG_LINES);
                j.logs.drain(..excess);
                j
            }),
    );
    jobs.sort_by_key(|j| std::cmp::Reverse(j.created_at));
    Ok(jobs)
}

#[tauri::command]
pub fn cancel_job(state: State<'_, AppState>, id: String) -> CommandResult<bool> {
    Ok(state.jobs.cancel_job(&id)?)
}

#[tauri::command]
pub fn clear_finished_jobs(state: State<'_, AppState>) -> usize {
    state.jobs.clear_finished()
}

/// Diagnostic job exercising DuckDB, progress events and cancellation end to end.
#[tauri::command]
pub fn start_self_test_job(state: State<'_, AppState>, rows: Option<u64>) -> CommandResult<String> {
    let total_rows = rows.unwrap_or(5_000_000).clamp(10_000, 100_000_000);
    let ws: Arc<WorkspaceManager> = state.workspace.clone();
    let handle = state.jobs.spawn_job(
        "self_test",
        "Engine self-test",
        json!({ "rows": total_rows }),
        move |ctx| {
            const CHUNKS: u64 = 20;
            const APPROX_ROW_BYTES: u64 = 24;

            ctx.set_progress(0.0, "Starting in-memory DuckDB");
            let conn = Connection::open_in_memory()?;
            let version: String = conn.query_row("SELECT version()", [], |r| r.get(0))?;
            ctx.info(format!("DuckDB {version} ready"));
            conn.execute_batch("CREATE TABLE synthetic_cells (id BIGINT, cell INTEGER, rsrp DOUBLE)")?;

            let chunk = total_rows.div_ceil(CHUNKS);
            let mut inserted = 0u64;
            while inserted < total_rows {
                ctx.check_cancelled()?;
                let n = chunk.min(total_rows - inserted);
                conn.execute(
                    "INSERT INTO synthetic_cells
                     SELECT i, (i % 997)::INTEGER, -140 + random() * 96
                       FROM range(?, ?) t(i)",
                    [inserted as i64, (inserted + n) as i64],
                )?;
                inserted += n;
                ctx.update(ProgressUpdate {
                    progress: Some(inserted as f64 / total_rows as f64 * 85.0),
                    message: Some(format!("Generated {inserted} synthetic rows")),
                    current_file: Some("memory://synthetic_cells".into()),
                    processed_items: Some(inserted),
                    total_items: Some(total_rows),
                    processed_bytes: Some(inserted * APPROX_ROW_BYTES),
                    total_bytes: Some(total_rows * APPROX_ROW_BYTES),
                });
            }

            ctx.check_cancelled()?;
            ctx.set_progress(90.0, "Aggregating per cell");
            let (cells, avg): (i64, f64) = conn.query_row(
                "SELECT count(*), avg(mean_rsrp) FROM (
                    SELECT cell, avg(rsrp) AS mean_rsrp FROM synthetic_cells GROUP BY cell)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            ctx.info(format!("Aggregated {cells} cells, mean RSRP {avg:.2} dBm"));

            let project_tables = if ws.get_active_project().is_some() && !ws.is_suspended() {
                let list = INTERNAL_TABLES
                    .iter()
                    .map(|t| format!("'{t}'"))
                    .collect::<Vec<_>>()
                    .join(",");
                let n: i64 = ws.with_conn(|c| {
                    Ok(c.query_row(
                        &format!(
                            "SELECT count(*) FROM information_schema.tables WHERE table_name IN ({list})"
                        ),
                        [],
                        |r| r.get(0),
                    )?)
                })?;
                ctx.info(format!(
                    "Project schema check: {n}/{} internal tables present",
                    INTERNAL_TABLES.len()
                ));
                Some(n)
            } else {
                ctx.info("No project open; skipped project schema check");
                None
            };

            Ok(json!({
                "duckdb_version": version,
                "rows": total_rows,
                "cells": cells,
                "mean_rsrp": avg,
                "project_internal_tables": project_tables,
            }))
        },
    )?;
    Ok(handle.id)
}

// ---------------------------------------------------------------------------
// Output presets
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn list_output_presets(state: State<'_, AppState>) -> Vec<SavedOutputPreset> {
    state.workspace.list_output_presets()
}

#[tauri::command]
pub fn save_output_preset(
    state: State<'_, AppState>,
    name: String,
    description: Option<String>,
    config: OutputConfig,
) -> CommandResult<SavedOutputPreset> {
    Ok(state
        .workspace
        .save_output_preset(&name, description.as_deref(), config)?)
}

#[tauri::command]
pub fn delete_output_preset(state: State<'_, AppState>, id: String) -> CommandResult<()> {
    Ok(state.workspace.delete_output_preset(&id)?)
}
