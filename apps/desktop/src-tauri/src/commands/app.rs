//! App info, projects, output presets and preferences.

use std::path::PathBuf;

use azimuth_engine::parsers::{DataDomain, OutputConfig, OutputPreset, VendorFormat};
use azimuth_engine::{ProjectInfo, RecentProject, SavedOutputPreset, UserPreferences};
use serde::Serialize;
use tauri::State;

use super::blocking;
use crate::error::CommandResult;
use crate::state::AppState;
use azimuth_engine::EngineError;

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

// ---------------------------------------------------------------------------
// Filesystem
// ---------------------------------------------------------------------------

/// Reveal a file (selected) or open a directory in the OS file manager.
#[tauri::command]
pub async fn reveal_path(path: PathBuf) -> CommandResult<()> {
    blocking(move || reveal_path_blocking(&path)).await
}

fn reveal_path_blocking(path: &std::path::Path) -> Result<(), EngineError> {
    if !path.exists() {
        return Err(EngineError::InvalidInput(format!(
            "cannot reveal '{}': path does not exist",
            path.display()
        )));
    }
    let mut cmd = reveal_command(path, path.is_dir());
    let status = cmd.status().map_err(|source| EngineError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    // Windows Explorer returns exit code 1 even on success, so only treat a
    // non-zero status as failure elsewhere.
    if !status.success() && !cfg!(target_os = "windows") {
        return Err(EngineError::InvalidInput(format!(
            "file manager failed to reveal '{}' ({status})",
            path.display()
        )));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn reveal_command(path: &std::path::Path, is_dir: bool) -> std::process::Command {
    let mut cmd = std::process::Command::new("open");
    if !is_dir {
        cmd.arg("-R");
    }
    cmd.arg(path);
    cmd
}

#[cfg(target_os = "windows")]
fn reveal_command(path: &std::path::Path, is_dir: bool) -> std::process::Command {
    let mut cmd = std::process::Command::new("explorer");
    if is_dir {
        cmd.arg(path);
    } else {
        let mut arg = std::ffi::OsString::from("/select,");
        arg.push(path.as_os_str());
        cmd.arg(arg);
    }
    cmd
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn reveal_command(path: &std::path::Path, is_dir: bool) -> std::process::Command {
    let target = if is_dir {
        path
    } else {
        path.parent().unwrap_or(path)
    };
    let mut cmd = std::process::Command::new("xdg-open");
    cmd.arg(target);
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reveal_path_rejects_missing_path() {
        let missing = std::env::temp_dir().join("azimuth-reveal-does-not-exist-9f3a");
        let err = reveal_path_blocking(&missing).unwrap_err().to_string();
        assert!(err.contains("does not exist"), "{err}");
    }

    #[test]
    fn reveal_command_targets_file_or_dir() {
        let dir = std::env::temp_dir();
        let file = dir.join("x.csv");
        let file_cmd = reveal_command(&file, false);
        let dir_cmd = reveal_command(&dir, true);
        let args = |c: &std::process::Command| {
            c.get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        if cfg!(target_os = "macos") {
            assert_eq!(
                args(&file_cmd),
                vec!["-R".to_string(), file.display().to_string()]
            );
            assert_eq!(args(&dir_cmd), vec![dir.display().to_string()]);
        } else if cfg!(target_os = "windows") {
            assert!(args(&file_cmd)[0].starts_with("/select,"));
        } else {
            assert_eq!(args(&file_cmd), vec![dir.display().to_string()]);
        }
    }
}
