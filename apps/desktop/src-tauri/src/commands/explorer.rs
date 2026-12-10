//! Data Explorer: table catalog, paginated pages, distinct values, exports.

use std::path::PathBuf;

use azimuth_engine::explorer::{
    self, TableExportRequest, TablePageRequest, TablePageResponse, TableSummary,
};
use azimuth_engine::{ColumnInfo, ExportSummary};
use serde::Serialize;
use serde_json::Value;
use tauri::State;

use super::blocking;
use crate::error::CommandResult;
use crate::state::AppState;

#[tauri::command]
pub async fn list_tables(state: State<'_, AppState>) -> CommandResult<Vec<TableSummary>> {
    let ws = state.workspace.clone();
    blocking(move || explorer::list_tables(&ws)).await
}

#[tauri::command]
pub async fn get_table_schema(
    state: State<'_, AppState>,
    table_name: String,
) -> CommandResult<Vec<ColumnInfo>> {
    let ws = state.workspace.clone();
    blocking(move || explorer::get_table_schema(&ws, &table_name)).await
}

#[tauri::command]
pub async fn query_table_page(
    state: State<'_, AppState>,
    request: TablePageRequest,
) -> CommandResult<TablePageResponse> {
    let ws = state.workspace.clone();
    blocking(move || explorer::query_table_page(&ws, request)).await
}

/// One distinct value and its frequency.
#[derive(Debug, Serialize)]
pub struct DistinctValue {
    pub value: Value,
    pub count: i64,
}

#[tauri::command]
pub async fn column_distinct_values(
    state: State<'_, AppState>,
    table_name: String,
    column: String,
    limit: Option<usize>,
) -> CommandResult<Vec<DistinctValue>> {
    let ws = state.workspace.clone();
    let values = blocking(move || {
        explorer::column_distinct_values(&ws, &table_name, &column, limit.unwrap_or(100))
    })
    .await?;
    Ok(values
        .into_iter()
        .map(|(value, count)| DistinctValue { value, count })
        .collect())
}

#[tauri::command]
pub async fn export_table_csv(
    state: State<'_, AppState>,
    request: TableExportRequest,
    output_path: PathBuf,
) -> CommandResult<ExportSummary> {
    let ws = state.workspace.clone();
    blocking(move || explorer::export_table_to_csv(&ws, request, &output_path)).await
}

#[tauri::command]
pub async fn export_table_xlsx(
    state: State<'_, AppState>,
    request: TableExportRequest,
    output_path: PathBuf,
) -> CommandResult<ExportSummary> {
    let ws = state.workspace.clone();
    blocking(move || explorer::export_table_to_xlsx(&ws, request, &output_path)).await
}
