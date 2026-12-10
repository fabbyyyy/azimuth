//! Baseline audit rule sets and snapshot diff.

use std::path::PathBuf;

use azimuth_engine::baseline::{
    self, BaselineAuditReport, BaselineAuditRequest, BaselineRule, BaselineSet, RuleImportSummary,
    SnapshotDiffReport, SnapshotDiffRequest,
};
use tauri::State;

use super::blocking;
use crate::error::CommandResult;
use crate::state::AppState;

#[tauri::command]
pub async fn list_baseline_sets(state: State<'_, AppState>) -> CommandResult<Vec<BaselineSet>> {
    let ws = state.workspace.clone();
    blocking(move || baseline::list_baseline_sets(&ws)).await
}

#[tauri::command]
pub async fn create_baseline_set(
    state: State<'_, AppState>,
    name: String,
    vendor: Option<String>,
    description: Option<String>,
) -> CommandResult<BaselineSet> {
    let ws = state.workspace.clone();
    blocking(move || {
        baseline::create_baseline_set(&ws, &name, vendor.as_deref(), description.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn delete_baseline_set(state: State<'_, AppState>, id: String) -> CommandResult<()> {
    let ws = state.workspace.clone();
    blocking(move || baseline::delete_baseline_set(&ws, &id)).await
}

#[tauri::command]
pub async fn list_baseline_rules(
    state: State<'_, AppState>,
    set_id: String,
) -> CommandResult<Vec<BaselineRule>> {
    let ws = state.workspace.clone();
    blocking(move || baseline::list_baseline_rules(&ws, &set_id)).await
}

/// Insert (empty `id`) or update a rule.
#[tauri::command]
pub async fn upsert_baseline_rule(
    state: State<'_, AppState>,
    rule: BaselineRule,
) -> CommandResult<BaselineRule> {
    let ws = state.workspace.clone();
    blocking(move || baseline::upsert_baseline_rule(&ws, rule)).await
}

#[tauri::command]
pub async fn delete_baseline_rule(state: State<'_, AppState>, id: String) -> CommandResult<()> {
    let ws = state.workspace.clone();
    blocking(move || baseline::delete_baseline_rule(&ws, &id)).await
}

#[tauri::command]
pub async fn import_baseline_rules_file(
    state: State<'_, AppState>,
    set_id: String,
    path: PathBuf,
) -> CommandResult<RuleImportSummary> {
    let ws = state.workspace.clone();
    blocking(move || baseline::import_baseline_rules_file(&ws, &set_id, &path)).await
}

#[tauri::command]
pub async fn run_baseline_audit(
    state: State<'_, AppState>,
    request: BaselineAuditRequest,
) -> CommandResult<BaselineAuditReport> {
    let ws = state.workspace.clone();
    blocking(move || baseline::run_baseline_audit(&ws, request)).await
}

/// Write the audit report workbook; returns `output_path`.
#[tauri::command]
pub async fn export_baseline_audit_xlsx(
    report: BaselineAuditReport,
    output_path: PathBuf,
) -> CommandResult<PathBuf> {
    blocking(move || {
        baseline::export_baseline_audit_xlsx(&report, &output_path)?;
        Ok(output_path)
    })
    .await
}

#[tauri::command]
pub async fn run_snapshot_diff(
    state: State<'_, AppState>,
    request: SnapshotDiffRequest,
) -> CommandResult<SnapshotDiffReport> {
    let ws = state.workspace.clone();
    blocking(move || baseline::run_snapshot_diff(&ws, request)).await
}

/// Write the diff report workbook; returns `output_path`.
#[tauri::command]
pub async fn export_snapshot_diff_xlsx(
    report: SnapshotDiffReport,
    output_path: PathBuf,
) -> CommandResult<PathBuf> {
    blocking(move || {
        baseline::export_snapshot_diff_xlsx(&report, &output_path)?;
        Ok(output_path)
    })
    .await
}
