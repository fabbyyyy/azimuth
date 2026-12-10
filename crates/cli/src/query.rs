//! `azimuth query`: run SQL against a project database.

use std::io::Write;
use std::path::PathBuf;

use azimuth_engine::sql_studio::{execute_sql, export_sql_result, SqlExportFormat};
use azimuth_engine::sql_util::json_to_text;
use clap::{Args, ValueEnum};

use crate::util::{absolute, fmt_bytes, fmt_count, print_json, print_table, Project};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum QueryFormat {
    Table,
    Csv,
    Json,
    Xlsx,
    Parquet,
}

#[derive(Debug, Args)]
pub struct QueryArgs {
    /// Project `.duckdb` database.
    pub db: PathBuf,
    /// SQL to execute.
    pub sql: String,
    /// Output format (xlsx/parquet require -o).
    #[arg(long, value_enum)]
    pub format: Option<QueryFormat>,
    /// Write the full result to this file instead of stdout.
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Maximum rows printed to stdout.
    #[arg(long, default_value_t = 1000)]
    pub limit: usize,
}

fn format_from_extension(path: &std::path::Path) -> Option<QueryFormat> {
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    match ext.as_str() {
        "csv" | "tsv" | "txt" => Some(QueryFormat::Csv),
        "json" => Some(QueryFormat::Json),
        "xlsx" => Some(QueryFormat::Xlsx),
        "parquet" => Some(QueryFormat::Parquet),
        _ => None,
    }
}

pub fn run_query(args: QueryArgs, json_out: bool) -> anyhow::Result<()> {
    let project = Project::open(&args.db)?;
    let format = args
        .format
        .or_else(|| args.output.as_deref().and_then(format_from_extension))
        .unwrap_or(if json_out {
            QueryFormat::Json
        } else {
            QueryFormat::Table
        });

    if let Some(out) = &args.output {
        let export = match format {
            QueryFormat::Csv | QueryFormat::Table => SqlExportFormat::Csv,
            QueryFormat::Json => SqlExportFormat::Json,
            QueryFormat::Xlsx => SqlExportFormat::Xlsx,
            QueryFormat::Parquet => SqlExportFormat::Parquet,
        };
        let s = export_sql_result(&project.ws, &args.sql, out, export)?;
        if json_out {
            return print_json(&s);
        }
        println!(
            "Wrote {} ({}, {}) — {} rows{} in {} ms",
            absolute(&s.path).display(),
            s.format,
            fmt_bytes(s.bytes),
            fmt_count(s.rows_written),
            if s.truncated { " (truncated)" } else { "" },
            s.duration_ms
        );
        return Ok(());
    }
    if matches!(format, QueryFormat::Xlsx | QueryFormat::Parquet) {
        anyhow::bail!("--format {format:?} requires -o/--output <file>");
    }

    let res = execute_sql(&project.ws, &args.sql, args.limit.max(1))?;
    match format {
        QueryFormat::Json => print_json(&res)?,
        QueryFormat::Csv => {
            let stdout = std::io::stdout();
            let mut w = csv::Writer::from_writer(stdout.lock());
            if !res.columns.is_empty() {
                w.write_record(res.columns.iter().map(|c| c.name.as_str()))?;
            }
            for row in &res.rows {
                w.write_record(row.iter().map(json_to_text))?;
            }
            w.flush()?;
        }
        QueryFormat::Table | QueryFormat::Xlsx | QueryFormat::Parquet => {
            if res.columns.is_empty() {
                match res.affected_rows {
                    Some(n) => println!(
                        "{} OK — {n} row(s) affected ({} ms)",
                        res.statement_kind, res.duration_ms
                    ),
                    None => println!("{} OK ({} ms)", res.statement_kind, res.duration_ms),
                }
                return Ok(());
            }
            let headers: Vec<String> = res.columns.iter().map(|c| c.name.clone()).collect();
            let rows: Vec<Vec<String>> = res
                .rows
                .iter()
                .map(|r| r.iter().map(json_to_text).collect())
                .collect();
            print_table(&headers, &rows);
            let mut out = std::io::stdout().lock();
            writeln!(
                out,
                "\n{} row(s){} in {} ms",
                fmt_count(res.row_count as u64),
                if res.truncated {
                    format!(" (limited to {}; use --limit)", args.limit)
                } else {
                    String::new()
                },
                res.duration_ms
            )?;
        }
    }
    Ok(())
}
