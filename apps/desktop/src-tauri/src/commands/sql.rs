//! SQL Studio and the visual query builder.

use std::path::PathBuf;

use azimuth_engine::sql_studio::{
    self, AutocompleteSchema, QueryHistoryEntry, SqlExportFormat, SqlQueryResult,
    VisualQueryResult, VisualQuerySpec, DEFAULT_MAX_ROWS,
};
use azimuth_engine::ExportSummary;
use tauri::State;

use super::blocking;
use crate::error::CommandResult;
use crate::state::AppState;

/// Default number of history entries returned.
const DEFAULT_HISTORY: usize = 200;

#[tauri::command]
pub async fn execute_sql(
    state: State<'_, AppState>,
    sql: String,
    max_rows: Option<usize>,
) -> CommandResult<SqlQueryResult> {
    let ws = state.workspace.clone();
    blocking(move || sql_studio::execute_sql(&ws, &sql, max_rows.unwrap_or(DEFAULT_MAX_ROWS))).await
}

#[tauri::command]
pub async fn list_query_history(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> CommandResult<Vec<QueryHistoryEntry>> {
    let ws = state.workspace.clone();
    blocking(move || sql_studio::list_query_history(&ws, limit.unwrap_or(DEFAULT_HISTORY))).await
}

#[tauri::command]
pub async fn clear_query_history(state: State<'_, AppState>) -> CommandResult<u64> {
    let ws = state.workspace.clone();
    blocking(move || sql_studio::clear_query_history(&ws)).await
}

#[tauri::command]
pub async fn get_autocomplete_schema(
    state: State<'_, AppState>,
) -> CommandResult<AutocompleteSchema> {
    let ws = state.workspace.clone();
    blocking(move || sql_studio::get_autocomplete_schema(&ws)).await
}

/// Generate the SQL for a visual query (no execution).
#[tauri::command]
pub fn build_visual_query(spec: VisualQuerySpec) -> CommandResult<String> {
    Ok(sql_studio::build_visual_query(&spec)?)
}

#[tauri::command]
pub async fn run_visual_query(
    state: State<'_, AppState>,
    spec: VisualQuerySpec,
    max_rows: Option<usize>,
) -> CommandResult<VisualQueryResult> {
    let ws = state.workspace.clone();
    blocking(move || sql_studio::run_visual_query(&ws, &spec, max_rows.unwrap_or(DEFAULT_MAX_ROWS)))
        .await
}

#[tauri::command]
pub async fn export_sql_result(
    state: State<'_, AppState>,
    sql: String,
    output_path: PathBuf,
    format: SqlExportFormat,
) -> CommandResult<ExportSummary> {
    let ws = state.workspace.clone();
    blocking(move || sql_studio::export_sql_result(&ws, &sql, &output_path, format)).await
}
