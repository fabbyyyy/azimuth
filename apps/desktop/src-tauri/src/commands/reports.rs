//! Reports & dashboards.

use std::path::PathBuf;

use azimuth_engine::reports::{
    self, Report, ReportCategory, ReportInput, ReportRunResult, DEFAULT_REPORT_ROWS,
};
use azimuth_engine::sql_studio::SqlExportFormat;
use azimuth_engine::ExportSummary;
use tauri::State;

use super::blocking;
use crate::error::CommandResult;
use crate::state::AppState;

#[tauri::command]
pub async fn list_report_categories(
    state: State<'_, AppState>,
) -> CommandResult<Vec<ReportCategory>> {
    let ws = state.workspace.clone();
    blocking(move || reports::list_categories(&ws)).await
}

#[tauri::command]
pub async fn create_report_category(
    state: State<'_, AppState>,
    name: String,
    parent_id: Option<String>,
) -> CommandResult<ReportCategory> {
    let ws = state.workspace.clone();
    blocking(move || reports::create_category(&ws, &name, parent_id.as_deref())).await
}

#[tauri::command]
pub async fn rename_report_category(
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> CommandResult<()> {
    let ws = state.workspace.clone();
    blocking(move || reports::rename_category(&ws, &id, &name)).await
}

#[tauri::command]
pub async fn delete_report_category(state: State<'_, AppState>, id: String) -> CommandResult<()> {
    let ws = state.workspace.clone();
    blocking(move || reports::delete_category(&ws, &id)).await
}

#[tauri::command]
pub async fn list_reports(
    state: State<'_, AppState>,
    category_id: Option<String>,
) -> CommandResult<Vec<Report>> {
    let ws = state.workspace.clone();
    blocking(move || reports::list_reports(&ws, category_id.as_deref())).await
}

#[tauri::command]
pub async fn get_report(state: State<'_, AppState>, id: String) -> CommandResult<Report> {
    let ws = state.workspace.clone();
    blocking(move || reports::get_report(&ws, &id)).await
}

#[tauri::command]
pub async fn create_report(
    state: State<'_, AppState>,
    input: ReportInput,
) -> CommandResult<Report> {
    let ws = state.workspace.clone();
    blocking(move || reports::create_report(&ws, input)).await
}

#[tauri::command]
pub async fn update_report(
    state: State<'_, AppState>,
    id: String,
    input: ReportInput,
) -> CommandResult<Report> {
    let ws = state.workspace.clone();
    blocking(move || reports::update_report(&ws, &id, input)).await
}

#[tauri::command]
pub async fn delete_report(state: State<'_, AppState>, id: String) -> CommandResult<()> {
    let ws = state.workspace.clone();
    blocking(move || reports::delete_report(&ws, &id)).await
}

#[tauri::command]
pub async fn run_report(
    state: State<'_, AppState>,
    id: String,
    max_rows: Option<usize>,
) -> CommandResult<ReportRunResult> {
    let ws = state.workspace.clone();
    blocking(move || reports::run_report(&ws, &id, max_rows.unwrap_or(DEFAULT_REPORT_ROWS))).await
}

#[tauri::command]
pub async fn export_report(
    state: State<'_, AppState>,
    id: String,
    output_path: PathBuf,
    format: SqlExportFormat,
) -> CommandResult<ExportSummary> {
    let ws = state.workspace.clone();
    blocking(move || reports::export_report(&ws, &id, &output_path, format)).await
}
