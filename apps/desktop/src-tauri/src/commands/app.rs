//! App info, projects, output presets and preferences.

use std::path::PathBuf;

use azimuth_engine::parsers::{DataDomain, OutputConfig, OutputPreset, VendorFormat};
use azimuth_engine::{ProjectInfo, RecentProject, SavedOutputPreset, UserPreferences};
use serde::Serialize;
use tauri::State;

use super::blocking;
use crate::error::CommandResult;
use crate::state::AppState;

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
        parsers_version: azimuth_engine::parsers::VERSION,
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

/// A built-in output preset with its full configuration.
#[derive(Debug, Serialize)]
pub struct BuiltinPreset {
    id: &'static str,
    label: &'static str,
    preset: OutputPreset,
    config: OutputConfig,
}

#[tauri::command]
pub fn get_builtin_presets() -> Vec<BuiltinPreset> {
    OutputPreset::ALL
        .iter()
        .map(|p| BuiltinPreset {
            id: p.id(),
            label: p.label(),
            preset: *p,
            config: p.to_config(),
        })
        .collect()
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
    path: PathBuf,
    name: Option<String>,
) -> CommandResult<ProjectInfo> {
    let ws = state.workspace.clone();
    blocking(move || ws.create_project(path, name.as_deref())).await
}

#[tauri::command]
pub async fn open_project(state: State<'_, AppState>, path: PathBuf) -> CommandResult<ProjectInfo> {
    let ws = state.workspace.clone();
    blocking(move || ws.open_project(path)).await
}

#[tauri::command]
pub async fn close_project(state: State<'_, AppState>) -> CommandResult<()> {
    let ws = state.workspace.clone();
    blocking(move || ws.close_project()).await
}

#[tauri::command]
pub fn remove_recent_project(
    state: State<'_, AppState>,
    path: PathBuf,
) -> CommandResult<Vec<RecentProject>> {
    state.workspace.remove_recent_project(path)?;
    Ok(state.workspace.list_recent_projects())
}

// ---------------------------------------------------------------------------
// Output presets & preferences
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

#[tauri::command]
pub fn get_preferences(state: State<'_, AppState>) -> UserPreferences {
    state.workspace.preferences()
}

#[tauri::command]
pub fn update_preferences(
    state: State<'_, AppState>,
    preferences: UserPreferences,
) -> CommandResult<UserPreferences> {
    Ok(state.workspace.update_preferences(preferences)?)
}
