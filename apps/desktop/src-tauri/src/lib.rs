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
            // Windows and Linux draw their own single-row titlebar in the webview.
            #[cfg(not(target_os = "macos"))]
            {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.set_decorations(false);
                }
            }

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
            // app
            commands::app::get_app_info,
            commands::app::get_builtin_presets,
            commands::app::list_projects,
            commands::app::get_active_project,
            commands::app::create_project,
            commands::app::open_project,
            commands::app::close_project,
            commands::app::remove_recent_project,
            commands::app::list_output_presets,
            commands::app::save_output_preset,
            commands::app::delete_output_preset,
            commands::app::get_preferences,
            commands::app::update_preferences,
            commands::app::reveal_path,
            // jobs
            commands::jobs::list_jobs,
            commands::jobs::get_job,
            commands::jobs::cancel_job,
            commands::jobs::clear_finished_jobs,
            commands::jobs::start_self_test_job,
            // parse
            commands::parse::detect_format,
            commands::parse::inspect_inputs,
            commands::parse::start_parse_job,
            commands::parse::import_csv_table,
            commands::parse::import_parquet_table,
            commands::parse::list_datasets,
            commands::parse::delete_dataset,
            commands::parse::list_snapshots,
            commands::parse::inspect_file_headers,
            // explorer
            commands::explorer::list_tables,
            commands::explorer::get_table_schema,
            commands::explorer::query_table_page,
            commands::explorer::column_distinct_values,
            commands::explorer::export_table_csv,
            commands::explorer::export_table_xlsx,
            // sql
            commands::sql::execute_sql,
            commands::sql::list_query_history,
            commands::sql::clear_query_history,
            commands::sql::get_autocomplete_schema,
            commands::sql::build_visual_query,
            commands::sql::run_visual_query,
            commands::sql::export_sql_result,
            // reports
            commands::reports::list_report_categories,
            commands::reports::create_report_category,
            commands::reports::rename_report_category,
            commands::reports::delete_report_category,
            commands::reports::list_reports,
            commands::reports::get_report,
            commands::reports::create_report,
            commands::reports::update_report,
            commands::reports::delete_report,
            commands::reports::run_report,
            commands::reports::export_report,
            // scripts
            commands::scripts::detect_script_runtimes,
            commands::scripts::run_local_script,
            commands::scripts::start_script_job,
            // telecomlib
            commands::telecomlib::search_telecomlib,
            commands::telecomlib::telecomlib_facets,
            commands::telecomlib::get_telecomlib_parameter,
            commands::telecomlib::upsert_telecomlib_parameter,
            commands::telecomlib::delete_telecomlib_parameter,
            commands::telecomlib::clear_telecomlib,
            commands::telecomlib::import_telecomlib_file,
            commands::telecomlib::autogenerate_telecomlib,
            commands::telecomlib::export_telecomlib,
            // baseline
            commands::baseline::list_baseline_sets,
            commands::baseline::create_baseline_set,
            commands::baseline::delete_baseline_set,
            commands::baseline::list_baseline_rules,
            commands::baseline::upsert_baseline_rule,
            commands::baseline::delete_baseline_rule,
            commands::baseline::import_baseline_rules_file,
            commands::baseline::run_baseline_audit,
            commands::baseline::export_baseline_audit_xlsx,
            commands::baseline::run_snapshot_diff,
            commands::baseline::export_snapshot_diff_xlsx,
            // gis
            commands::gis::load_gis_from_csv,
            commands::gis::load_gis_from_xlsx,
            commands::gis::load_gis_from_sql,
            commands::gis::list_gis_layers,
            commands::gis::save_gis_layer,
            commands::gis::load_gis_layer,
            commands::gis::delete_gis_layer,
            commands::gis::measure_geodesic,
            commands::gis::generate_kml_kmz,
            commands::gis::combine_csvs_to_excel,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Azimuth");
}
