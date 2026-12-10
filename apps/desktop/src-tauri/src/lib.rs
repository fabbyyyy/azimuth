//! Azimuth desktop backend: Tauri v2 shell around `azimuth-engine`.

mod commands;
mod error;
mod state;

use std::sync::Arc;

use azimuth_engine::{JobManager, WorkspaceManager};
use tauri::{Emitter, Manager};
use tokio::sync::broadcast::error::RecvError;

pub use state::AppState;

/// Frontend event name carrying [`azimuth_engine::JobEvent`] payloads.
pub const JOB_EVENT: &str = "azimuth://job-event";

fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_env("AZIMUTH_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    init_tracing();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_shell::init())
        .setup(|app| {
            let workspace = Arc::new(WorkspaceManager::with_default_dir()?);
            let jobs = JobManager::with_runtime(tauri::async_runtime::handle().inner().clone());
            jobs.set_workspace(Some(workspace.clone()));

            // Forward every job event to the frontend.
            let mut rx = jobs.subscribe();
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    match rx.recv().await {
                        Ok(event) => {
                            if let Err(e) = handle.emit(JOB_EVENT, &event) {
                                tracing::warn!("failed to emit job event: {e}");
                            }
                        }
                        Err(RecvError::Lagged(skipped)) => {
                            tracing::warn!("job event forwarder lagged; skipped {skipped} events");
                        }
                        Err(RecvError::Closed) => break,
                    }
                }
            });

            tracing::info!(config_dir = %workspace.config_dir().display(), "Azimuth started");
            app.manage(AppState { workspace, jobs });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_app_info,
            commands::list_projects,
            commands::get_active_project,
            commands::create_project,
            commands::open_project,
            commands::close_project,
            commands::remove_recent_project,
            commands::list_jobs,
            commands::cancel_job,
            commands::clear_finished_jobs,
            commands::start_self_test_job,
            commands::list_output_presets,
            commands::save_output_preset,
            commands::delete_output_preset,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Azimuth");
}
