//! SQL Studio: arbitrary SQL execution with history, autocomplete metadata,
//! a visual query builder and result exports.

use std::collections::HashSet;
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;
use std::time::Instant;

use chrono::{DateTime, NaiveDateTime, Utc};
use duckdb::{params, Connection};
use rust_xlsxwriter::Workbook;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::error::{EngineError, EngineResult};
use crate::explorer::SortDirection;
use crate::sql_util::{
    elapsed_ms, ensure_parent_dir, excel_sheet_name, json_to_text, new_id, now_naive, query_count,
    query_to_json, quote_ident, quote_literal, quote_path, trim_sql, utc, write_json_table_sheet,
    xlsx_err, ColumnMeta, ExportSummary,
};
use crate::workspace::WorkspaceManager;

/// Default row cap for interactive queries.
pub const DEFAULT_MAX_ROWS: usize = 10_000;
/// Maximum characters of SQL stored per history entry.
const HISTORY_SQL_MAX: usize = 100_000;

/// Result column (name + DuckDB type).
pub type SqlColumn = ColumnMeta;

/// Result of [`execute_sql`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SqlQueryResult {
    pub sql: String,
    /// First keyword of the statement (`SELECT`, `CREATE`, `INSERT`, ...).
    pub statement_kind: String,
    pub columns: Vec<SqlColumn>,
    pub rows: Vec<Vec<Json>>,
    pub row_count: usize,
    pub truncated: bool,
    /// Rows changed by `INSERT`/`UPDATE`/`DELETE`.
    pub affected_rows: Option<i64>,
    pub duration_ms: u64,
}

/// One entry of `_azimuth_query_history`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueryHistoryEntry {
    pub id: String,
    pub sql_text: String,
    pub executed_at: DateTime<Utc>,
    pub duration_ms: Option<i64>,
    pub row_count: Option<i64>,
    /// `ok` or `error`.
    pub status: String,
    pub error_msg: Option<String>,
}

/// Leading keyword of a SQL statement, skipping comments, whitespace and `(`.
pub fn statement_kind(sql: &str) -> String {
    let mut s = sql.trim_start();
    loop {
        if let Some(rest) = s.strip_prefix("--") {
            s = rest
                .split_once('\n')
                .map(|(_, r)| r)
                .unwrap_or("")
                .trim_start();
        } else if let Some(rest) = s.strip_prefix("/*") {
            s = rest
                .split_once("*/")
                .map(|(_, r)| r)
                .unwrap_or("")
                .trim_start();
        } else if let Some(rest) = s.strip_prefix('(') {
            s = rest.trim_start();
        } else {
            break;
        }
    }
    let word: String = s.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    let upper = word.to_ascii_uppercase();
    match upper.as_str() {
        "WITH" | "FROM" | "VALUES" | "TABLE" => "SELECT".into(),
        "" => "UNKNOWN".into(),
        _ => upper,
    }
}

fn run_statement(conn: &Connection, sql: &str, max_rows: usize) -> EngineResult<SqlQueryResult> {
    let start = Instant::now();
    let sql_clean = trim_sql(sql);
    if sql_clean.is_empty() {
        return Err(EngineError::InvalidInput("SQL statement is empty".into()));
    }
    let kind = statement_kind(sql_clean);
    let out = match query_to_json(conn, sql_clean, [], Some(max_rows)) {
        Ok(out) => out,
        Err(EngineError::DuckDb(e)) if is_multi_statement_error(&e.to_string()) => {
            // Scripts with several statements: run all, report the last kind.
            conn.execute_batch(sql_clean)?;
            return Ok(SqlQueryResult {
                sql: sql.to_string(),
                statement_kind: kind,
                columns: Vec::new(),
                rows: Vec::new(),
                row_count: 0,
                truncated: false,
                affected_rows: None,
                duration_ms: elapsed_ms(start),
            });
        }
        Err(e) => return Err(e),
    };
    let affected_rows = if matches!(kind.as_str(), "INSERT" | "UPDATE" | "DELETE" | "MERGE")
        && out.columns.len() == 1
        && out.columns[0].name.eq_ignore_ascii_case("count")
    {
        out.rows
            .first()
            .and_then(|r| r.first())
            .and_then(Json::as_i64)
    } else {
        None
    };
    Ok(SqlQueryResult {
        sql: sql.to_string(),
        statement_kind: kind,
        row_count: out.rows.len(),
        columns: out.columns,
        rows: out.rows,
        truncated: out.truncated,
        affected_rows,
        duration_ms: elapsed_ms(start),
    })
}

fn is_multi_statement_error(msg: &str) -> bool {
    let m = msg.to_ascii_lowercase();
    m.contains("multiple statements") || m.contains("more than one statement")
}

/// Run SQL without recording history (used by reports and builders).
pub(crate) fn run_sql_on(
    conn: &Connection,
    sql: &str,
    max_rows: usize,
) -> EngineResult<SqlQueryResult> {
    run_statement(conn, sql, max_rows)
}

fn log_history(
    conn: &Connection,
    sql: &str,
    duration_ms: u64,
    row_count: Option<i64>,
    error: Option<&str>,
) {
    let text: String = sql.chars().take(HISTORY_SQL_MAX).collect();
    let res = conn.execute(
        "INSERT INTO _azimuth_query_history (id, sql_text, executed_at, duration_ms, row_count, status, error_msg)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
        params![
            new_id(),
            text,
            now_naive(),
            duration_ms as i64,
            row_count,
            if error.is_some() { "error" } else { "ok" },
            error,
        ],
    );
    if let Err(e) = res {
        tracing::warn!("failed to record query history: {e}");
    }
}

/// Execute arbitrary DuckDB SQL, returning up to `max_rows` rows, and record
/// the execution (success or error) in `_azimuth_query_history`.
pub fn execute_sql(
    ws: &WorkspaceManager,
    sql: &str,
    max_rows: usize,
) -> EngineResult<SqlQueryResult> {
    let max_rows = if max_rows == 0 {
        DEFAULT_MAX_ROWS
    } else {
        max_rows
    };
    ws.with_conn(|conn| {
        let start = Instant::now();
        match run_statement(conn, sql, max_rows) {
            Ok(res) => {
                let count = res.affected_rows.unwrap_or(res.row_count as i64);
                log_history(conn, sql, res.duration_ms, Some(count), None);
                Ok(res)
            }
            Err(e) => {
                log_history(conn, sql, elapsed_ms(start), None, Some(&e.to_string()));
                Err(e)
            }
        }
    })
}

/// Most recent history entries (newest first).
pub fn list_query_history(
    ws: &WorkspaceManager,
    limit: usize,
) -> EngineResult<Vec<QueryHistoryEntry>> {
    ws.with_conn(|conn| {
        let mut stmt = conn.prepare(
            "SELECT id, sql_text, executed_at, duration_ms, row_count, status, error_msg
               FROM _azimuth_query_history
              ORDER BY executed_at DESC, id
              LIMIT ?",
        )?;
        let rows = stmt.query_map(params![limit.max(1) as i64], |r| {
            Ok(QueryHistoryEntry {
                id: r.get(0)?,
                sql_text: r.get(1)?,
                executed_at: utc(r.get::<_, NaiveDateTime>(2)?),
                duration_ms: r.get(3)?,
                row_count: r.get(4)?,
                status: r.get(5)?,
                error_msg: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
}

/// Delete all history entries; returns how many were removed.
pub fn clear_query_history(ws: &WorkspaceManager) -> EngineResult<u64> {
    ws.with_conn(|conn| Ok(conn.execute("DELETE FROM _azimuth_query_history", [])? as u64))
}

// ---------------------------------------------------------------------------
// Autocomplete
// ---------------------------------------------------------------------------

/// A column for autocomplete.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutocompleteColumn {
    pub name: String,
    pub data_type: String,
}

/// A table/view for autocomplete.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutocompleteTable {
    pub name: String,
    /// `table` or `view`.
    pub kind: String,
    pub internal: bool,
    pub columns: Vec<AutocompleteColumn>,
}

/// Everything CodeMirror needs for schema-aware completion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutocompleteSchema {
    pub tables: Vec<AutocompleteTable>,
    pub keywords: Vec<String>,
    pub functions: Vec<String>,
}

/// Tables/views with columns, DuckDB keywords and function names.
pub fn get_autocomplete_schema(ws: &WorkspaceManager) -> EngineResult<AutocompleteSchema> {
    ws.with_conn(|conn| {
        let mut tables: Vec<AutocompleteTable> = Vec::new();
        {
            let mut stmt = conn.prepare(
                "SELECT t.table_name, t.table_type, c.column_name, c.data_type
                   FROM information_schema.tables t
                   LEFT JOIN information_schema.columns c
                     ON c.table_schema = t.table_schema AND c.table_name = t.table_name
                  WHERE t.table_schema = 'main'
                  ORDER BY t.table_name, c.ordinal_position",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            })?;
            for r in rows {
                let (t, ty, c, dt) = r?;
                if tables.last().map(|l| l.name != t).unwrap_or(true) {
                    tables.push(AutocompleteTable {
                        internal: crate::sql_util::is_internal_table(&t),
                        name: t,
                        kind: if ty.eq_ignore_ascii_case("VIEW") { "view" } else { "table" }.into(),
                        columns: Vec::new(),
                    });
                }
                if let (Some(c), Some(dt), Some(last)) = (c, dt, tables.last_mut()) {
                    last.columns.push(AutocompleteColumn { name: c, data_type: dt });
                }
            }
        }
        let keywords = {
            let mut stmt = conn.prepare("SELECT DISTINCT upper(keyword_name) FROM duckdb_keywords() ORDER BY 1")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        let functions = {
            let mut stmt = conn.prepare(
                "SELECT DISTINCT function_name FROM duckdb_functions()
                  WHERE function_type IN ('scalar', 'aggregate', 'table', 'macro', 'table_macro', 'window')
                    AND NOT starts_with(function_name, '__')
                  ORDER BY 1",
            )?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        Ok(AutocompleteSchema { tables, keywords, functions })
    })
}

// ---------------------------------------------------------------------------
// Visual query builder
// ---------------------------------------------------------------------------

/// Join type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum JoinType {
    #[default]
    Inner,
    Left,
    Right,
    Full,
}

impl JoinType {
    fn sql(&self) -> &'static str {
        match self {
            Self::Inner => "INNER JOIN",
            Self::Left => "LEFT JOIN",
            Self::Right => "RIGHT JOIN",
            Self::Full => "FULL OUTER JOIN",
        }
    }
}

/// A join on equality of one column pair.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisualJoin {
    #[serde(default)]
    pub join_type: JoinType,
    /// Table being joined.
    pub table: String,
    /// Table owning `left_col` (defaults to the base table).
    #[serde(default)]
    pub left_table: Option<String>,
    pub left_col: String,
    pub right_col: String,
}

/// Aggregate function.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AggregateFn {
    Count,
    Sum,
    Avg,
    Min,
    Max,
    CountDistinct,
}

/// A selected column (optionally aggregated).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisualSelectColumn {
    #[serde(default)]
    pub table: Option<String>,
    /// Column name, or `*` (only valid alone or with `COUNT`).
    pub column: String,
    #[serde(default)]
    pub aggregate: Option<AggregateFn>,
    #[serde(default)]
    pub alias: Option<String>,
}

/// Filter operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VisualFilterOp {
    #[serde(rename = "=")]
    Eq,
    #[serde(rename = "!=")]
    Neq,
    #[serde(rename = ">")]
    Gt,
    #[serde(rename = ">=")]
    Gte,
    #[serde(rename = "<")]
    Lt,
    #[serde(rename = "<=")]
    Lte,
    #[serde(rename = "LIKE")]
    Like,
    #[serde(rename = "IN")]
    In,
    #[serde(rename = "IS NULL")]
    IsNull,
    #[serde(rename = "IS NOT NULL")]
    IsNotNull,
}

/// A `WHERE` condition (ANDed together).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisualFilter {
    #[serde(default)]
    pub table: Option<String>,
    pub column: String,
    pub op: VisualFilterOp,
    #[serde(default)]
    pub value: Option<String>,
    /// Values for `IN` (falls back to splitting `value` on `,`/`;`).
    #[serde(default)]
    pub values: Vec<String>,
}

/// A column reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnRef {
    #[serde(default)]
    pub table: Option<String>,
    pub column: String,
}

/// An `ORDER BY` key (column or select alias).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisualOrderBy {
    #[serde(default)]
    pub table: Option<String>,
    pub column: String,
    #[serde(default)]
    pub direction: SortDirection,
}

/// Visual query specification.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VisualQuerySpec {
    pub base_table: String,
    pub joins: Vec<VisualJoin>,
    /// Empty selects `*`.
    pub select_columns: Vec<VisualSelectColumn>,
    pub filters: Vec<VisualFilter>,
    pub group_by: Vec<ColumnRef>,
    pub order_by: Vec<VisualOrderBy>,
    pub limit: Option<u64>,
}

/// Generated SQL and its result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VisualQueryResult {
    pub sql: String,
    pub result: SqlQueryResult,
}

fn col_ref(table: Option<&str>, column: &str) -> EngineResult<String> {
    if column.trim().is_empty() {
        return Err(EngineError::InvalidInput(
            "column name cannot be empty".into(),
        ));
    }
    Ok(match table.filter(|t| !t.trim().is_empty()) {
        Some(t) => format!("{}.{}", quote_ident(t), quote_ident(column)),
        None => quote_ident(column),
    })
}

fn split_list(raw: &str) -> Vec<String> {
    raw.split([',', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

/// Generate properly quoted DuckDB SQL for a visual query.
pub fn build_visual_query(spec: &VisualQuerySpec) -> EngineResult<String> {
    if spec.base_table.trim().is_empty() {
        return Err(EngineError::InvalidInput("base table is required".into()));
    }
    // SELECT
    let mut select_parts = Vec::new();
    for sc in &spec.select_columns {
        let expr = if sc.column.trim() == "*" {
            match sc.aggregate {
                None => match &sc.table {
                    Some(t) if !t.trim().is_empty() => format!("{}.*", quote_ident(t)),
                    _ => "*".into(),
                },
                Some(AggregateFn::Count) => "COUNT(*)".into(),
                Some(other) => {
                    return Err(EngineError::InvalidInput(format!(
                        "{other:?} cannot be applied to '*'"
                    )))
                }
            }
        } else {
            let c = col_ref(sc.table.as_deref(), &sc.column)?;
            match sc.aggregate {
                None => c,
                Some(AggregateFn::Count) => format!("COUNT({c})"),
                Some(AggregateFn::Sum) => format!("SUM({c})"),
                Some(AggregateFn::Avg) => format!("AVG({c})"),
                Some(AggregateFn::Min) => format!("MIN({c})"),
                Some(AggregateFn::Max) => format!("MAX({c})"),
                Some(AggregateFn::CountDistinct) => format!("COUNT(DISTINCT {c})"),
            }
        };
        let alias = sc.alias.as_deref().map(str::trim).filter(|a| !a.is_empty());
        select_parts.push(match alias {
            Some(a) => format!("{expr} AS {}", quote_ident(a)),
            None => expr,
        });
    }
    let select = if select_parts.is_empty() {
        "*".to_string()
    } else {
        select_parts.join(", ")
    };
    let mut sql = format!("SELECT {select}\nFROM {}", quote_ident(&spec.base_table));

    // JOINs
    for j in &spec.joins {
        if j.table.trim().is_empty() {
            return Err(EngineError::InvalidInput("join table is required".into()));
        }
        let left_table = j
            .left_table
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or(&spec.base_table);
        sql.push_str(&format!(
            "\n{} {} ON {} = {}",
            j.join_type.sql(),
            quote_ident(&j.table),
            col_ref(Some(left_table), &j.left_col)?,
            col_ref(Some(&j.table), &j.right_col)?,
        ));
    }

    // WHERE
    let mut preds = Vec::new();
    for f in &spec.filters {
        let c = col_ref(f.table.as_deref(), &f.column)?;
        let value = || {
            f.value.as_deref().map(quote_literal).ok_or_else(|| {
                EngineError::InvalidInput(format!("filter on '{}' requires a value", f.column))
            })
        };
        preds.push(match f.op {
            VisualFilterOp::Eq => format!("{c} = {}", value()?),
            VisualFilterOp::Neq => format!("{c} <> {}", value()?),
            VisualFilterOp::Gt => format!("{c} > {}", value()?),
            VisualFilterOp::Gte => format!("{c} >= {}", value()?),
            VisualFilterOp::Lt => format!("{c} < {}", value()?),
            VisualFilterOp::Lte => format!("{c} <= {}", value()?),
            VisualFilterOp::Like => format!("CAST({c} AS VARCHAR) LIKE {}", value()?),
            VisualFilterOp::IsNull => format!("{c} IS NULL"),
            VisualFilterOp::IsNotNull => format!("{c} IS NOT NULL"),
            VisualFilterOp::In => {
                let vals = if f.values.is_empty() {
                    split_list(f.value.as_deref().unwrap_or(""))
                } else {
                    f.values.clone()
                };
                if vals.is_empty() {
                    return Err(EngineError::InvalidInput(format!(
                        "IN filter on '{}' requires at least one value",
                        f.column
                    )));
                }
                let list: Vec<String> = vals.iter().map(|v| quote_literal(v)).collect();
                format!("{c} IN ({})", list.join(", "))
            }
        });
    }
    if !preds.is_empty() {
        sql.push_str(&format!("\nWHERE {}", preds.join("\n  AND ")));
    }

    // GROUP BY
    if !spec.group_by.is_empty() {
        let g: Vec<String> = spec
            .group_by
            .iter()
            .map(|g| col_ref(g.table.as_deref(), &g.column))
            .collect::<EngineResult<_>>()?;
        sql.push_str(&format!("\nGROUP BY {}", g.join(", ")));
    }

    // ORDER BY
    if !spec.order_by.is_empty() {
        let aliases: HashSet<&str> = spec
            .select_columns
            .iter()
            .filter_map(|s| s.alias.as_deref())
            .collect();
        let o: Vec<String> = spec
            .order_by
            .iter()
            .map(|o| {
                let target = if o.table.is_none() && aliases.contains(o.column.as_str()) {
                    quote_ident(&o.column)
                } else {
                    col_ref(o.table.as_deref(), &o.column)?
                };
                Ok(format!("{target} {}", o.direction.sql()))
            })
            .collect::<EngineResult<_>>()?;
        sql.push_str(&format!("\nORDER BY {}", o.join(", ")));
    }

    if let Some(l) = spec.limit {
        sql.push_str(&format!("\nLIMIT {l}"));
    }
    Ok(sql)
}

/// Build and execute a visual query (recorded in history).
pub fn run_visual_query(
    ws: &WorkspaceManager,
    spec: &VisualQuerySpec,
    max_rows: usize,
) -> EngineResult<VisualQueryResult> {
    let sql = build_visual_query(spec)?;
    let result = execute_sql(ws, &sql, max_rows)?;
    Ok(VisualQueryResult { sql, result })
}

// ---------------------------------------------------------------------------
// Export
// ---------------------------------------------------------------------------

/// Export format of query results.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SqlExportFormat {
    Csv,
    Xlsx,
    Parquet,
    Json,
}

impl SqlExportFormat {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Xlsx => "xlsx",
            Self::Parquet => "parquet",
            Self::Json => "json",
        }
    }
}

/// Export a query result on an existing connection.
pub(crate) fn export_sql_on(
    conn: &Connection,
    sql: &str,
    output_path: &Path,
    format: SqlExportFormat,
    sheet_name: &str,
) -> EngineResult<ExportSummary> {
    let start = Instant::now();
    let inner = trim_sql(sql);
    if inner.is_empty() {
        return Err(EngineError::InvalidInput("SQL statement is empty".into()));
    }
    ensure_parent_dir(output_path)?;
    match format {
        SqlExportFormat::Csv | SqlExportFormat::Parquet | SqlExportFormat::Json => {
            // Newlines around `inner`: a trailing `-- comment` must not
            // swallow the closing parenthesis.
            let wrapped = format!("(\n{inner}\n)");
            let rows = query_count(conn, &format!("SELECT count(*) FROM {wrapped} AS _q"), [])?;
            let opts = match format {
                SqlExportFormat::Csv => "FORMAT CSV, HEADER true",
                SqlExportFormat::Parquet => "FORMAT PARQUET, COMPRESSION ZSTD",
                _ => "FORMAT JSON, ARRAY true",
            };
            conn.execute_batch(&format!(
                "COPY {wrapped} TO {} ({opts})",
                quote_path(output_path)
            ))?;
            Ok(ExportSummary::new(
                output_path,
                format.as_str(),
                rows.max(0) as u64,
                false,
                start,
            ))
        }
        SqlExportFormat::Xlsx => {
            let out = query_to_json(conn, inner, [], Some(crate::sql_util::EXCEL_MAX_DATA_ROWS))?;
            let mut wb = Workbook::new();
            let sheet = wb.add_worksheet();
            let mut used = HashSet::new();
            sheet
                .set_name(excel_sheet_name(sheet_name, &mut used))
                .map_err(xlsx_err)?;
            let headers: Vec<String> = out.columns.iter().map(|c| c.name.clone()).collect();
            let (n, _) = write_json_table_sheet(sheet, &headers, &out.rows)?;
            wb.save(output_path).map_err(xlsx_err)?;
            Ok(ExportSummary::new(
                output_path,
                "xlsx",
                n,
                out.truncated,
                start,
            ))
        }
    }
}

/// Export the full result of `sql` to CSV, XLSX, Parquet or JSON.
pub fn export_sql_result(
    ws: &WorkspaceManager,
    sql: &str,
    output_path: &Path,
    format: SqlExportFormat,
) -> EngineResult<ExportSummary> {
    ws.with_conn(|conn| export_sql_on(conn, sql, output_path, format, "Query"))
}

/// Write a result grid to CSV (used for composite report sections).
pub(crate) fn write_csv_section<W: std::io::Write>(
    w: &mut csv::Writer<W>,
    title: Option<&str>,
    result: &SqlQueryResult,
) -> EngineResult<()> {
    let err = |e: csv::Error| EngineError::Other(format!("CSV write error: {e}"));
    if let Some(t) = title {
        w.write_record([t]).map_err(err)?;
    }
    w.write_record(result.columns.iter().map(|c| c.name.as_str()))
        .map_err(err)?;
    for row in &result.rows {
        w.write_record(row.iter().map(json_to_text)).map_err(err)?;
    }
    Ok(())
}

/// Open a flexible CSV writer at `path`.
pub(crate) fn csv_file_writer(path: &Path) -> EngineResult<csv::Writer<BufWriter<File>>> {
    let f = File::create(path).map_err(|e| EngineError::io(path, e))?;
    Ok(csv::WriterBuilder::new()
        .flexible(true)
        .from_writer(BufWriter::new(f)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_handles_trailing_line_comment() {
        let conn = Connection::open_in_memory().unwrap();
        let dir = tempfile::tempdir().unwrap();
        for (fmt, name) in [
            (SqlExportFormat::Csv, "q.csv"),
            (SqlExportFormat::Json, "q.json"),
            (SqlExportFormat::Parquet, "q.parquet"),
        ] {
            let out = dir.path().join(name);
            let sum = export_sql_on(
                &conn,
                "SELECT 1 AS x UNION ALL SELECT 2 -- trailing comment",
                &out,
                fmt,
                "Query",
            )
            .unwrap();
            assert_eq!(sum.rows_written, 2, "{name}");
            assert!(out.is_file());
        }
    }

    #[test]
    fn kinds() {
        assert_eq!(statement_kind("  -- hi\nselect 1"), "SELECT");
        assert_eq!(
            statement_kind("/* x */ WITH a AS (SELECT 1) SELECT * FROM a"),
            "SELECT"
        );
        assert_eq!(statement_kind("(SELECT 1)"), "SELECT");
        assert_eq!(statement_kind("create table x(a int)"), "CREATE");
    }

    #[test]
    fn visual_sql_is_quoted() {
        let spec = VisualQuerySpec {
            base_table: "cells\"x".into(),
            select_columns: vec![VisualSelectColumn {
                table: None,
                column: "name".into(),
                aggregate: None,
                alias: None,
            }],
            filters: vec![VisualFilter {
                table: None,
                column: "band".into(),
                op: VisualFilterOp::Eq,
                value: Some("x' OR 1=1 --".into()),
                values: vec![],
            }],
            ..Default::default()
        };
        let sql = build_visual_query(&spec).unwrap();
        assert!(sql.contains("FROM \"cells\"\"x\""));
        assert!(sql.contains("\"band\" = 'x'' OR 1=1 --'"));
    }
}
