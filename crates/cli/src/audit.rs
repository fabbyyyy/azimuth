//! `azimuth audit`: baseline rule audit and snapshot diff.

use std::path::PathBuf;

use azimuth_engine::baseline::{
    create_baseline_set, delete_baseline_set, export_baseline_audit_xlsx,
    export_snapshot_diff_xlsx, import_baseline_rules_file, run_baseline_audit, run_snapshot_diff,
    BaselineAuditRequest, RuleStatus, SnapshotDiffRequest,
};
use clap::{Args, Subcommand};
use serde_json::json;

use crate::util::{absolute, fmt_count, print_json, print_table, short_path, Project};

/// Discrepancy / change lines printed in human output.
const SAMPLE_LINES: usize = 20;

#[derive(Debug, Args)]
pub struct AuditArgs {
    #[command(subcommand)]
    pub command: AuditCommand,
}

#[derive(Debug, Subcommand)]
pub enum AuditCommand {
    /// Check loaded MO tables against a baseline rule file (CSV/XLSX).
    Baseline(BaselineArgs),
    /// Compare two snapshot tables row by row and cell by cell.
    Diff(DiffArgs),
}

#[derive(Debug, Args)]
pub struct BaselineArgs {
    /// Project `.duckdb` database.
    pub db: PathBuf,
    /// Rule file with mo_name, param_name, operator, expected_value, severity columns.
    #[arg(long)]
    pub rules: PathBuf,
    /// Audit the MO tables of this snapshot tag.
    #[arg(long)]
    pub snapshot: Option<String>,
    /// Key columns identifying rows in discrepancies (auto-detected by default).
    #[arg(long = "key", value_delimiter = ',')]
    pub keys: Vec<String>,
    /// Maximum discrepancy rows collected.
    #[arg(long)]
    pub max_discrepancies: Option<usize>,
    /// Write the Excel report here.
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Keep the imported rule set in the project instead of removing it afterwards.
    #[arg(long)]
    pub keep_rules: bool,
}

#[derive(Debug, Args)]
pub struct DiffArgs {
    /// Project `.duckdb` database.
    pub db: PathBuf,
    /// Older snapshot table.
    #[arg(long)]
    pub left: String,
    /// Newer snapshot table.
    #[arg(long)]
    pub right: String,
    /// Join key columns (auto-detected by default; repeatable or comma-separated).
    #[arg(long = "key", value_delimiter = ',')]
    pub keys: Vec<String>,
    /// Columns to compare (all shared columns by default).
    #[arg(long = "compare", value_delimiter = ',')]
    pub compare: Vec<String>,
    /// Columns to ignore.
    #[arg(long = "ignore", value_delimiter = ',')]
    pub ignore: Vec<String>,
    /// Cap on detail rows returned (each of added/removed/changed).
    #[arg(long)]
    pub max_rows: Option<usize>,
    /// Write the Excel report here.
    #[arg(short, long)]
    pub output: Option<PathBuf>,
}

pub fn run_audit(args: AuditArgs, json_out: bool) -> anyhow::Result<()> {
    match args.command {
        AuditCommand::Baseline(a) => baseline(a, json_out),
        AuditCommand::Diff(a) => diff(a, json_out),
    }
}

fn baseline(a: BaselineArgs, json_out: bool) -> anyhow::Result<()> {
    let project = Project::open(&a.db)?;
    let ws = &project.ws;
    let name = format!(
        "{} ({})",
        short_path(&a.rules),
        chrono::Utc::now().format("%Y-%m-%d %H:%M:%S%.3f UTC")
    );
    let set = create_baseline_set(
        ws,
        &name,
        None,
        Some("Imported by `azimuth audit baseline`"),
    )?;
    let outcome = (|| {
        let import = import_baseline_rules_file(ws, &set.id, &a.rules)?;
        if import.imported == 0 {
            anyhow::bail!(
                "no valid rules in {}{}",
                a.rules.display(),
                import
                    .errors
                    .first()
                    .map(|e| format!(" ({e})"))
                    .unwrap_or_default()
            );
        }
        let report = run_baseline_audit(
            ws,
            BaselineAuditRequest {
                set_id: set.id.clone(),
                snapshot_tag: a.snapshot.clone(),
                key_columns: a.keys.clone(),
                max_discrepancies: a.max_discrepancies,
                ..Default::default()
            },
        )?;
        Ok((import, report))
    })();
    if !a.keep_rules {
        if let Err(e) = delete_baseline_set(ws, &set.id) {
            tracing::warn!("could not remove temporary rule set: {e}");
        }
    }
    let (import, report) = outcome?;
    if let Some(out) = &a.output {
        export_baseline_audit_xlsx(&report, out)?;
    }

    if json_out {
        return print_json(&json!({
            "rules_import": import,
            "report": report,
            "report_path": a.output.as_deref().map(absolute),
        }));
    }
    let s = &report.summary;
    println!(
        "Baseline audit — {} rule(s) imported{}, snapshot {}\n",
        import.imported,
        if import.skipped > 0 {
            format!(" ({} skipped)", import.skipped)
        } else {
            String::new()
        },
        report.snapshot_tag.as_deref().unwrap_or("(latest)")
    );
    println!(
        "  rules        {} total · {} passed · {} failed · {} skipped ({} missing MO)",
        s.total_rules, s.passed_rules, s.failed_rules, s.skipped_rules, s.missing_mo_rules
    );
    println!(
        "  discrepancies {} · critical {} · warning {} · info {}  ({} rows checked)\n",
        fmt_count(s.total_discrepancies),
        s.discrepancies_by_severity.critical,
        s.discrepancies_by_severity.warning,
        s.discrepancies_by_severity.info,
        fmt_count(s.total_checked_rows)
    );
    let rows: Vec<Vec<String>> = s
        .per_mo
        .iter()
        .map(|m| {
            vec![
                m.mo_name.clone(),
                m.table_name.clone().unwrap_or_else(|| "(missing)".into()),
                m.rules.to_string(),
                m.passed.to_string(),
                m.failed.to_string(),
                m.skipped.to_string(),
                fmt_count(m.discrepancies),
            ]
        })
        .collect();
    print_table(
        &[
            "MO",
            "TABLE",
            "RULES",
            "PASS",
            "FAIL",
            "SKIP",
            "DISCREPANCIES",
        ],
        &rows,
    );
    let failed: Vec<Vec<String>> = report
        .rule_results
        .iter()
        .filter(|r| r.status != RuleStatus::Passed)
        .map(|r| {
            vec![
                format!("{:?}", r.status).to_lowercase(),
                r.severity.clone(),
                format!("{}.{}", r.mo_name, r.param_name),
                format!(
                    "{} {}",
                    r.operator,
                    r.expected_value.clone().unwrap_or_default()
                ),
                format!("{}/{}", r.failed_rows, r.checked_rows),
                r.message.clone().unwrap_or_default(),
            ]
        })
        .collect();
    if !failed.is_empty() {
        println!("\nRules not passing:");
        print_table(
            &[
                "STATUS",
                "SEVERITY",
                "PARAMETER",
                "EXPECTED",
                "FAILED",
                "NOTE",
            ],
            &failed,
        );
    }
    if !report.discrepancies.is_empty() {
        println!("\nDiscrepancies (first {SAMPLE_LINES}):");
        let rows: Vec<Vec<String>> = report
            .discrepancies
            .iter()
            .take(SAMPLE_LINES)
            .map(|d| {
                vec![
                    d.severity.clone(),
                    d.key_id.clone(),
                    format!("{}.{}", d.mo_name, d.param_name),
                    d.actual_value.clone().unwrap_or_else(|| "NULL".into()),
                    format!(
                        "{} {}",
                        d.operator,
                        d.expected_value.clone().unwrap_or_default()
                    ),
                ]
            })
            .collect();
        print_table(
            &["SEVERITY", "KEY", "PARAMETER", "ACTUAL", "EXPECTED"],
            &rows,
        );
    }
    if let Some(out) = &a.output {
        println!("\nReport written to {}", absolute(out).display());
    }
    Ok(())
}

fn diff(a: DiffArgs, json_out: bool) -> anyhow::Result<()> {
    let project = Project::open(&a.db)?;
    let report = run_snapshot_diff(
        &project.ws,
        SnapshotDiffRequest {
            left_table: a.left.clone(),
            right_table: a.right.clone(),
            key_columns: a.keys,
            compare_columns: a.compare,
            ignore_columns: a.ignore,
            max_rows: a.max_rows,
        },
    )?;
    if let Some(out) = &a.output {
        export_snapshot_diff_xlsx(&report, out)?;
    }
    if json_out {
        return print_json(&json!({
            "report": report,
            "report_path": a.output.as_deref().map(absolute),
        }));
    }
    println!(
        "Snapshot diff {} → {} (key: {})\n",
        report.left_table,
        report.right_table,
        report.key_columns.join(", ")
    );
    println!(
        "  rows      {} → {}",
        fmt_count(report.left_row_count),
        fmt_count(report.right_row_count)
    );
    println!(
        "  added {} · removed {} · changed {} · unchanged {} · {} cell change(s)",
        fmt_count(report.added_count),
        fmt_count(report.removed_count),
        fmt_count(report.changed_count),
        fmt_count(report.unchanged_count),
        fmt_count(report.cell_change_count)
    );
    if !report.left_only_columns.is_empty() {
        println!(
            "  columns only in left:  {}",
            report.left_only_columns.join(", ")
        );
    }
    if !report.right_only_columns.is_empty() {
        println!(
            "  columns only in right: {}",
            report.right_only_columns.join(", ")
        );
    }
    let changed: Vec<Vec<String>> = report
        .column_changes
        .iter()
        .filter(|c| c.changed > 0)
        .map(|c| vec![c.column.clone(), fmt_count(c.changed)])
        .collect();
    if !changed.is_empty() {
        println!("\nChanged columns:");
        print_table(&["COLUMN", "CHANGED ROWS"], &changed);
    }
    if !report.cell_changes.is_empty() {
        println!("\nCell changes (first {SAMPLE_LINES}):");
        let rows: Vec<Vec<String>> = report
            .cell_changes
            .iter()
            .take(SAMPLE_LINES)
            .map(|c| {
                vec![
                    c.key.clone(),
                    c.column.clone(),
                    c.left_value.clone().unwrap_or_else(|| "NULL".into()),
                    c.right_value.clone().unwrap_or_else(|| "NULL".into()),
                ]
            })
            .collect();
        print_table(&["KEY", "COLUMN", "LEFT", "RIGHT"], &rows);
    }
    if let Some(out) = &a.output {
        println!("\nReport written to {}", absolute(out).display());
    }
    Ok(())
}
