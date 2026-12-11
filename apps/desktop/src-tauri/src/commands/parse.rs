//! Parse & Import: format detection, inspection, background parse jobs,
//! CSV/Parquet imports and the dataset catalog.

use std::path::PathBuf;

use azimuth_engine::ingest::{self, CsvImportOptions, DatasetInfo, ImportSummary, SnapshotInfo};
use azimuth_engine::parsers::{
    new_cancel_token, InspectReport, ParsePhase, ParseProgress, ParseRequest, VendorFormat,
};
use azimuth_engine::sql_util::{self, FileHeaderPreview};
use azimuth_engine::{detect_inputs_format, inspect_inputs as engine_inspect, parse_and_ingest};
use serde::Serialize;
use serde_json::json;
use tauri::State;

use super::blocking;
use crate::error::CommandResult;
use crate::state::AppState;

/// Result of [`detect_format`].
#[derive(Debug, Serialize)]
pub struct FormatDetection {
    /// Dominant format, `None` when nothing was recognised.
    pub format: Option<VendorFormat>,
    pub label: Option<&'static str>,
    pub vendor: Option<&'static str>,
}

#[tauri::command]
pub async fn detect_format(inputs: Vec<PathBuf>) -> CommandResult<FormatDetection> {
    let format = blocking(move || detect_inputs_format(&inputs)).await?;
    Ok(FormatDetection {
        format,
        label: format.map(|f| f.label()),
        vendor: format.and_then(|f| f.vendor()),
    })
}

#[tauri::command]
pub async fn inspect_inputs(
    inputs: Vec<PathBuf>,
    vendor: Option<VendorFormat>,
) -> CommandResult<InspectReport> {
    blocking(move || engine_inspect(&inputs, vendor.unwrap_or_default(), &new_cancel_token())).await
}

/// Launch a background parse job; returns the job id. Progress, speed, logs
/// and the final `ParseSummary` (job `result` and `metadata.summary`) arrive
/// through `azimuth://job-event`. Cancel with `cancel_job`.
#[tauri::command]
pub fn start_parse_job(state: State<'_, AppState>, request: ParseRequest) -> CommandResult<String> {
    request
        .output
        .validate()
        .map_err(azimuth_engine::EngineError::from)?;
    let ws = state.workspace.clone();
    let n = request.inputs.len();
    let title = match request.inputs.first() {
        Some(first) if n == 1 => format!(
            "Parse {}",
            first
                .file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_else(|| first.display().to_string())
        ),
        _ => format!("Parse {n} inputs"),
    };
    let metadata = json!({
        "inputs": request.inputs,
        "output_dir": request.output_dir,
        "vendor": request.vendor,
        "format": request.output.format,
        "snapshot_tag": request.output.snapshot_tag,
    });
    let handle = state.jobs.spawn_job("parse", title, metadata, move |ctx| {
        ctx.info(format!(
            "Parsing {n} input(s) as {} → {:?}",
            request.vendor.label(),
            request.output.format
        ));
        let progress = |p: ParseProgress| {
            ctx.report_parse_progress(&p);
            if let Some(msg) = &p.message {
                if p.phase != ParsePhase::Parsing || p.current_file.is_none() {
                    ctx.info(msg.clone());
                } else {
                    ctx.debug(msg.clone());
                }
            }
        };
        let summary = parse_and_ingest(Some(&ws), &request, &progress, &ctx.cancel_token())?;
        for w in &summary.warnings {
            ctx.warn(w.clone());
        }
        ctx.info(format!(
            "Done: {} rows in {} MO(s) from {} file(s) ({:.1} MB/s)",
            summary.total_rows,
            summary.mos.len(),
            summary.files_processed,
            summary.throughput_mb_s()
        ));
        let value = serde_json::to_value(&summary)?;
        ctx.set_metadata("summary", value.clone());
        Ok(value)
    })?;
    Ok(handle.id)
}

#[tauri::command]
pub async fn import_csv_table(
    state: State<'_, AppState>,
    path: PathBuf,
    table_name: String,
    options: Option<CsvImportOptions>,
) -> CommandResult<ImportSummary> {
    let ws = state.workspace.clone();
    blocking(move || {
        ingest::import_csv_to_table(&ws, &path, &table_name, options.unwrap_or_default())
    })
    .await
}

#[tauri::command]
pub async fn import_parquet_table(
    state: State<'_, AppState>,
    path: PathBuf,
    table_name: String,
    mo_name: Option<String>,
    vendor: Option<String>,
    snapshot_tag: Option<String>,
) -> CommandResult<ImportSummary> {
    let ws = state.workspace.clone();
    blocking(move || {
        ingest::import_parquet_to_table(
            &ws,
            &path,
            &table_name,
            mo_name.as_deref(),
            vendor.as_deref(),
            snapshot_tag.as_deref(),
        )
    })
    .await
}

#[tauri::command]
pub async fn list_datasets(state: State<'_, AppState>) -> CommandResult<Vec<DatasetInfo>> {
    let ws = state.workspace.clone();
    blocking(move || ingest::list_datasets(&ws)).await
}

#[tauri::command]
pub async fn delete_dataset(
    state: State<'_, AppState>,
    table_name: String,
    drop_table: bool,
) -> CommandResult<bool> {
    let ws = state.workspace.clone();
    blocking(move || ingest::delete_dataset(&ws, &table_name, drop_table)).await
}

#[tauri::command]
pub async fn list_snapshots(state: State<'_, AppState>) -> CommandResult<Vec<SnapshotInfo>> {
    let ws = state.workspace.clone();
    blocking(move || ingest::list_snapshots(&ws)).await
}

#[tauri::command]
pub async fn inspect_file_headers(
    path: PathBuf,
    delimiter: Option<char>,
    sheet: Option<String>,
) -> CommandResult<FileHeaderPreview> {
    blocking(move || sql_util::inspect_file_headers(&path, delimiter, sheet.as_deref())).await
}
