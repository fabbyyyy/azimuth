//! TelecomLib parameter library.

use std::path::PathBuf;

use azimuth_engine::telecomlib::{
    self, AutoGenSummary, ExportFormat, TelecomLibColumnMap, TelecomLibEntry, TelecomLibFilter,
    TelecomLibImportSummary, TelecomLibPage,
};
use azimuth_engine::ExportSummary;
use serde::Serialize;
use tauri::State;

use super::blocking;
use crate::error::CommandResult;
use crate::state::AppState;

/// Distinct values for the filter dropdowns.
#[derive(Debug, Serialize)]
pub struct TelecomLibFacets {
    pub vendors: Vec<String>,
    pub technologies: Vec<String>,
    pub mo_names: Vec<String>,
}

#[tauri::command]
pub async fn search_telecomlib(
    state: State<'_, AppState>,
    filter: Option<TelecomLibFilter>,
) -> CommandResult<TelecomLibPage> {
    let ws = state.workspace.clone();
    blocking(move || telecomlib::search_telecomlib(&ws, filter.unwrap_or_default())).await
}

#[tauri::command]
pub async fn telecomlib_facets(state: State<'_, AppState>) -> CommandResult<TelecomLibFacets> {
    let ws = state.workspace.clone();
    let (vendors, technologies, mo_names) =
        blocking(move || telecomlib::telecomlib_facets(&ws)).await?;
    Ok(TelecomLibFacets {
        vendors,
        technologies,
        mo_names,
    })
}

#[tauri::command]
pub async fn get_telecomlib_parameter(
    state: State<'_, AppState>,
    id: String,
) -> CommandResult<TelecomLibEntry> {
    let ws = state.workspace.clone();
    blocking(move || telecomlib::get_parameter(&ws, &id)).await
}

/// Insert (empty `id`) or update a parameter.
#[tauri::command]
pub async fn upsert_telecomlib_parameter(
    state: State<'_, AppState>,
    entry: TelecomLibEntry,
) -> CommandResult<TelecomLibEntry> {
    let ws = state.workspace.clone();
    blocking(move || telecomlib::upsert_parameter(&ws, entry)).await
}

#[tauri::command]
pub async fn delete_telecomlib_parameter(
    state: State<'_, AppState>,
    id: String,
) -> CommandResult<bool> {
    let ws = state.workspace.clone();
    blocking(move || telecomlib::delete_parameter(&ws, &id)).await
}

/// Remove every entry (or only those of `source`, e.g. `auto-generated`).
#[tauri::command]
pub async fn clear_telecomlib(
    state: State<'_, AppState>,
    source: Option<String>,
) -> CommandResult<u64> {
    let ws = state.workspace.clone();
    blocking(move || telecomlib::clear_telecomlib(&ws, source.as_deref())).await
}

#[tauri::command]
pub async fn import_telecomlib_file(
    state: State<'_, AppState>,
    path: PathBuf,
    mapping: Option<TelecomLibColumnMap>,
) -> CommandResult<TelecomLibImportSummary> {
    let ws = state.workspace.clone();
    blocking(move || telecomlib::import_telecomlib_file(&ws, &path, mapping)).await
}

#[tauri::command]
pub async fn autogenerate_telecomlib(
    state: State<'_, AppState>,
    vendor: Option<String>,
    technology: Option<String>,
) -> CommandResult<AutoGenSummary> {
    let ws = state.workspace.clone();
    blocking(move || {
        telecomlib::autogenerate_telecomlib(&ws, vendor.as_deref(), technology.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn export_telecomlib(
    state: State<'_, AppState>,
    path: PathBuf,
    format: ExportFormat,
) -> CommandResult<ExportSummary> {
    let ws = state.workspace.clone();
    blocking(move || telecomlib::export_telecomlib(&ws, &path, format)).await
}
