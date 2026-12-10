//! Fast data ingestion into the project database and the `_azimuth_datasets`
//! catalog.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use chrono::{DateTime, NaiveDateTime, Utc};
use duckdb::{appender_params_from_iter, params, Connection};
use serde::{Deserialize, Serialize};

use crate::error::{EngineError, EngineResult};
use crate::sql_util::{
    elapsed_ms, ensure_parent_dir, new_id, now_naive, query_count, quote_ident, quote_literal,
    quote_path, require_table, table_columns, table_exists, utc, validate_table_name,
    ExportSummary,
};
use crate::workspace::WorkspaceManager;

/// Options for [`import_csv_to_table`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CsvImportOptions {
    /// Field delimiter; sniffed by DuckDB when `None`.
    pub delimiter: Option<char>,
    /// First row contains column names.
    pub header: bool,
    /// Let DuckDB infer column types. When `false` the dialect (delimiter,
    /// quoting, header) is still sniffed but every column is loaded as `VARCHAR`.
    pub auto_detect: bool,
    /// Replace the table (`true`) or append to it (`false`).
    pub replace: bool,
    pub snapshot_tag: Option<String>,
    pub vendor: Option<String>,
    /// MO name recorded in the catalog (defaults to the table name).
    pub mo_name: Option<String>,
}

impl Default for CsvImportOptions {
    fn default() -> Self {
        Self {
            delimiter: None,
            header: true,
            auto_detect: true,
            replace: true,
            snapshot_tag: None,
            vendor: None,
            mo_name: None,
        }
    }
}

/// A row of `_azimuth_datasets`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DatasetInfo {
    pub id: String,
    pub table_name: String,
    pub mo_name: String,
    pub vendor: Option<String>,
    pub snapshot_tag: Option<String>,
    pub row_count: i64,
    pub column_count: i64,
    pub source_files: Vec<String>,
    pub imported_at: DateTime<Utc>,
    /// Whether the underlying table still exists.
    pub table_exists: bool,
}

/// Outcome of an import.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportSummary {
    pub table_name: String,
    /// Rows added by this import.
    pub rows_imported: u64,
    /// Rows in the table after the import.
    pub total_rows: u64,
    pub column_count: u64,
    pub replaced: bool,
    pub duration_ms: u64,
    pub dataset: DatasetInfo,
}

/// Datasets grouped by snapshot tag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapshotInfo {
    /// `None` groups datasets imported without a tag.
    pub snapshot_tag: Option<String>,
    pub dataset_count: u64,
    pub total_rows: i64,
    pub table_names: Vec<String>,
    pub mo_names: Vec<String>,
    pub vendors: Vec<String>,
    pub last_imported_at: DateTime<Utc>,
}

fn clean(s: Option<&str>) -> Option<String> {
    s.map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

/// Insert or refresh the catalog entry of `table_name` (counts recomputed).
///
/// When `append_sources` is true the source file list is merged with the
/// existing entry; otherwise it is replaced.
pub fn register_dataset(
    conn: &Connection,
    table_name: &str,
    mo_name: &str,
    vendor: Option<&str>,
    snapshot_tag: Option<&str>,
    source_files: &[String],
    append_sources: bool,
) -> EngineResult<DatasetInfo> {
    let row_count = query_count(
        conn,
        &format!("SELECT count(*) FROM {}", quote_ident(table_name)),
        [],
    )?;
    let column_count = table_columns(conn, table_name)?.len() as i64;
    let existing: Option<(String, String)> = {
        let mut stmt = conn
            .prepare("SELECT id, source_files_json FROM _azimuth_datasets WHERE table_name = ?")?;
        let mut rows = stmt.query(params![table_name])?;
        match rows.next()? {
            Some(r) => Some((r.get(0)?, r.get(1)?)),
            None => None,
        }
    };
    let mut sources: Vec<String> = Vec::new();
    let id = match &existing {
        Some((id, json)) => {
            if append_sources {
                sources = serde_json::from_str(json).unwrap_or_default();
            }
            id.clone()
        }
        None => new_id(),
    };
    for s in source_files {
        if !sources.contains(s) {
            sources.push(s.clone());
        }
    }
    let now = now_naive();
    conn.execute(
        "DELETE FROM _azimuth_datasets WHERE table_name = ?",
        params![table_name],
    )?;
    conn.execute(
        "INSERT INTO _azimuth_datasets
           (id, table_name, mo_name, vendor, snapshot_tag, row_count, column_count, source_files_json, imported_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        params![
            id,
            table_name,
            mo_name,
            clean(vendor),
            clean(snapshot_tag),
            row_count,
            column_count,
            serde_json::to_string(&sources)?,
            now,
        ],
    )?;
    Ok(DatasetInfo {
        id,
        table_name: table_name.to_string(),
        mo_name: mo_name.to_string(),
        vendor: clean(vendor),
        snapshot_tag: clean(snapshot_tag),
        row_count,
        column_count,
        source_files: sources,
        imported_at: utc(now),
        table_exists: true,
    })
}

fn summary(
    conn: &Connection,
    table_name: &str,
    before: i64,
    replaced: bool,
    start: Instant,
    dataset: DatasetInfo,
) -> EngineResult<ImportSummary> {
    let total = query_count(
        conn,
        &format!("SELECT count(*) FROM {}", quote_ident(table_name)),
        [],
    )?;
    Ok(ImportSummary {
        table_name: table_name.to_string(),
        rows_imported: (total - before).max(0) as u64,
        total_rows: total.max(0) as u64,
        column_count: dataset.column_count.max(0) as u64,
        replaced,
        duration_ms: elapsed_ms(start),
        dataset,
    })
}

fn require_file(path: &Path) -> EngineResult<()> {
    if path.is_file() {
        Ok(())
    } else {
        Err(EngineError::io(
            path,
            std::io::Error::new(std::io::ErrorKind::NotFound, "file not found"),
        ))
    }
}

fn row_count_or_zero(conn: &Connection, table: &str) -> EngineResult<i64> {
    if table_exists(conn, table)? {
        query_count(
            conn,
            &format!("SELECT count(*) FROM {}", quote_ident(table)),
            [],
        )
    } else {
        Ok(0)
    }
}

/// Import a delimited text file with DuckDB's `read_csv`.
pub fn import_csv_to_table(
    ws: &WorkspaceManager,
    path: &Path,
    table_name: &str,
    options: CsvImportOptions,
) -> EngineResult<ImportSummary> {
    validate_table_name(table_name)?;
    require_file(path)?;
    let start = Instant::now();
    let mut args = vec![quote_path(path)];
    if let Some(d) = options.delimiter {
        if !d.is_ascii() {
            return Err(EngineError::InvalidInput(format!(
                "delimiter '{d}' must be a single ASCII character"
            )));
        }
        args.push(format!("delim = {}", quote_literal(&d.to_string())));
    }
    args.push(format!("header = {}", options.header));
    args.push("auto_detect = true".into());
    if !options.auto_detect {
        args.push("all_varchar = true".into());
    }
    let source = format!("read_csv({})", args.join(", "));
    let mo_name = clean(options.mo_name.as_deref()).unwrap_or_else(|| table_name.to_string());
    let file = path.to_string_lossy().into_owned();

    ws.with_conn(|conn| {
        let exists = table_exists(conn, table_name)?;
        let append = exists && !options.replace;
        let before = if append {
            row_count_or_zero(conn, table_name)?
        } else {
            0
        };
        let tx = conn.transaction()?;
        let sql = if append {
            format!(
                "INSERT INTO {} BY NAME SELECT * FROM {source}",
                quote_ident(table_name)
            )
        } else {
            format!(
                "CREATE OR REPLACE TABLE {} AS SELECT * FROM {source}",
                quote_ident(table_name)
            )
        };
        tx.execute_batch(&sql)?;
        let ds = register_dataset(
            &tx,
            table_name,
            &mo_name,
            options.vendor.as_deref(),
            options.snapshot_tag.as_deref(),
            &[file],
            append,
        )?;
        tx.commit()?;
        summary(conn, table_name, before, !append, start, ds)
    })
}

/// Import a Parquet file (replaces the table).
pub fn import_parquet_to_table(
    ws: &WorkspaceManager,
    path: &Path,
    table_name: &str,
    mo_name: Option<&str>,
    vendor: Option<&str>,
    snapshot_tag: Option<&str>,
) -> EngineResult<ImportSummary> {
    validate_table_name(table_name)?;
    require_file(path)?;
    let start = Instant::now();
    let mo_name = clean(mo_name).unwrap_or_else(|| table_name.to_string());
    let file = path.to_string_lossy().into_owned();
    ws.with_conn(|conn| {
        let tx = conn.transaction()?;
        tx.execute_batch(&format!(
            "CREATE OR REPLACE TABLE {} AS SELECT * FROM read_parquet({})",
            quote_ident(table_name),
            quote_path(path)
        ))?;
        let ds = register_dataset(
            &tx,
            table_name,
            &mo_name,
            vendor,
            snapshot_tag,
            &[file],
            false,
        )?;
        tx.commit()?;
        summary(conn, table_name, 0, true, start, ds)
    })
}

/// Make column names unique (case-insensitive) and non-empty.
fn unique_columns(columns: &[String]) -> Vec<String> {
    crate::sql_util::dedupe_headers(columns.to_vec())
}

/// Stream string rows into a `VARCHAR` table with DuckDB's native `Appender`.
///
/// With `replace = false` and an existing table, missing columns are added as
/// `VARCHAR` and rows are appended by column name.
#[allow(clippy::too_many_arguments)]
pub fn import_rows_batch(
    ws: &WorkspaceManager,
    table_name: &str,
    mo_name: &str,
    vendor: Option<&str>,
    snapshot_tag: Option<&str>,
    columns: &[String],
    rows: &[Vec<Option<String>>],
    replace: bool,
) -> EngineResult<ImportSummary> {
    validate_table_name(table_name)?;
    if columns.is_empty() {
        return Err(EngineError::InvalidInput(
            "at least one column is required".into(),
        ));
    }
    for (i, row) in rows.iter().enumerate() {
        if row.len() > columns.len() {
            return Err(EngineError::InvalidInput(format!(
                "row {} has {} values but only {} columns were declared",
                i + 1,
                row.len(),
                columns.len()
            )));
        }
    }
    let start = Instant::now();
    let cols = unique_columns(columns);
    let mo_name = clean(Some(mo_name)).unwrap_or_else(|| table_name.to_string());

    ws.with_conn(|conn| {
        let exists = table_exists(conn, table_name)?;
        let append = exists && !replace;
        let before = if append {
            row_count_or_zero(conn, table_name)?
        } else {
            0
        };
        let tx = conn.transaction()?;
        if append {
            let existing: HashSet<String> = table_columns(&tx, table_name)?
                .into_iter()
                .map(|c| c.name.to_lowercase())
                .collect();
            for c in &cols {
                if !existing.contains(&c.to_lowercase()) {
                    tx.execute_batch(&format!(
                        "ALTER TABLE {} ADD COLUMN {} VARCHAR",
                        quote_ident(table_name),
                        quote_ident(c)
                    ))?;
                }
            }
        } else {
            let defs: Vec<String> = cols
                .iter()
                .map(|c| format!("{} VARCHAR", quote_ident(c)))
                .collect();
            tx.execute_batch(&format!(
                "CREATE OR REPLACE TABLE {} ({})",
                quote_ident(table_name),
                defs.join(", ")
            ))?;
        }
        {
            // Map declared columns onto the table's exact spelling.
            let table_cols = table_columns(&tx, table_name)?;
            let exact: Vec<String> = cols
                .iter()
                .map(|c| {
                    table_cols
                        .iter()
                        .find(|t| t.name.eq_ignore_ascii_case(c))
                        .map(|t| t.name.clone())
                        .unwrap_or_else(|| c.clone())
                })
                .collect();
            let refs: Vec<&str> = exact.iter().map(String::as_str).collect();
            let mut app = tx.appender_with_columns(table_name, &refs)?;
            let width = cols.len();
            for row in rows {
                app.append_row(appender_params_from_iter(
                    (0..width).map(|i| row.get(i).and_then(|v| v.as_deref())),
                ))?;
            }
            app.flush()?;
        }
        let ds = register_dataset(&tx, table_name, &mo_name, vendor, snapshot_tag, &[], append)?;
        tx.commit()?;
        summary(conn, table_name, before, !append, start, ds)
    })
}

/// Export a table with `COPY ... TO ... (FORMAT PARQUET, COMPRESSION ZSTD)`.
pub fn export_table_to_parquet(
    ws: &WorkspaceManager,
    table_name: &str,
    output_path: &Path,
) -> EngineResult<ExportSummary> {
    let start = Instant::now();
    ensure_parent_dir(output_path)?;
    ws.with_conn(|conn| {
        require_table(conn, table_name)?;
        let rows = query_count(
            conn,
            &format!("SELECT count(*) FROM {}", quote_ident(table_name)),
            [],
        )?;
        conn.execute_batch(&format!(
            "COPY {} TO {} (FORMAT PARQUET, COMPRESSION ZSTD)",
            quote_ident(table_name),
            quote_path(output_path)
        ))?;
        Ok(ExportSummary::new(
            output_path,
            "parquet",
            rows.max(0) as u64,
            false,
            start,
        ))
    })
}

fn read_datasets(conn: &Connection) -> EngineResult<Vec<DatasetInfo>> {
    let existing: HashSet<String> = {
        let mut stmt = conn.prepare(
            "SELECT table_name FROM information_schema.tables WHERE table_schema = 'main'",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect::<Result<_, _>>()?
    };
    let mut stmt = conn.prepare(
        "SELECT id, table_name, mo_name, vendor, snapshot_tag, row_count, column_count,
                source_files_json, imported_at
           FROM _azimuth_datasets
          ORDER BY imported_at DESC, table_name",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, Option<String>>(4)?,
            r.get::<_, i64>(5)?,
            r.get::<_, i64>(6)?,
            r.get::<_, String>(7)?,
            r.get::<_, NaiveDateTime>(8)?,
        ))
    })?;
    let mut out = Vec::new();
    for r in rows {
        let (id, table_name, mo_name, vendor, snapshot_tag, row_count, column_count, src, at) = r?;
        out.push(DatasetInfo {
            table_exists: existing.contains(&table_name),
            id,
            table_name,
            mo_name,
            vendor,
            snapshot_tag,
            row_count,
            column_count,
            source_files: serde_json::from_str(&src).unwrap_or_default(),
            imported_at: utc(at),
        });
    }
    Ok(out)
}

/// All catalog entries, newest first.
pub fn list_datasets(ws: &WorkspaceManager) -> EngineResult<Vec<DatasetInfo>> {
    ws.with_conn(|conn| read_datasets(conn))
}

/// Catalog entries usable from a borrowed connection.
pub(crate) fn datasets_on(conn: &Connection) -> EngineResult<Vec<DatasetInfo>> {
    read_datasets(conn)
}

/// Remove a catalog entry and optionally drop its table. Returns whether
/// anything was removed.
pub fn delete_dataset(
    ws: &WorkspaceManager,
    table_name: &str,
    drop_table: bool,
) -> EngineResult<bool> {
    validate_table_name(table_name)?;
    ws.with_conn(|conn| {
        let removed = conn.execute(
            "DELETE FROM _azimuth_datasets WHERE table_name = ?",
            params![table_name],
        )? > 0;
        let mut dropped = false;
        if drop_table && table_exists(conn, table_name)? {
            let is_view = query_count(
                conn,
                "SELECT count(*) FROM information_schema.tables
                  WHERE table_schema = 'main' AND table_name = ? AND table_type = 'VIEW'",
                params![table_name],
            )? > 0;
            let kind = if is_view { "VIEW" } else { "TABLE" };
            conn.execute_batch(&format!(
                "DROP {kind} IF EXISTS {}",
                quote_ident(table_name)
            ))?;
            dropped = true;
        }
        Ok(removed || dropped)
    })
}

/// Datasets grouped by snapshot tag (most recent first).
pub fn list_snapshots(ws: &WorkspaceManager) -> EngineResult<Vec<SnapshotInfo>> {
    let datasets = list_datasets(ws)?;
    let mut groups: BTreeMap<Option<String>, SnapshotInfo> = BTreeMap::new();
    for d in datasets {
        let entry = groups
            .entry(d.snapshot_tag.clone())
            .or_insert_with(|| SnapshotInfo {
                snapshot_tag: d.snapshot_tag.clone(),
                dataset_count: 0,
                total_rows: 0,
                table_names: Vec::new(),
                mo_names: Vec::new(),
                vendors: Vec::new(),
                last_imported_at: d.imported_at,
            });
        entry.dataset_count += 1;
        entry.total_rows += d.row_count;
        entry.table_names.push(d.table_name.clone());
        if !entry.mo_names.contains(&d.mo_name) {
            entry.mo_names.push(d.mo_name.clone());
        }
        if let Some(v) = d.vendor {
            if !entry.vendors.contains(&v) {
                entry.vendors.push(v);
            }
        }
        if d.imported_at > entry.last_imported_at {
            entry.last_imported_at = d.imported_at;
        }
    }
    let mut out: Vec<SnapshotInfo> = groups.into_values().collect();
    for s in &mut out {
        s.table_names.sort();
        s.mo_names.sort();
        s.vendors.sort();
    }
    out.sort_by_key(|s| std::cmp::Reverse(s.last_imported_at));
    Ok(out)
}

/// Source path list helper for callers registering parser outputs.
pub fn path_strings(paths: &[PathBuf]) -> Vec<String> {
    paths
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}
