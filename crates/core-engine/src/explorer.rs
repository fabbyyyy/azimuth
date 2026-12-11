//! Data Explorer: table catalog, schema, paginated/filtered/sorted pages and
//! CSV/XLSX exports.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::time::Instant;

use chrono::{DateTime, Utc};
use duckdb::{params, params_from_iter, Connection};
use rust_xlsxwriter::Workbook;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::error::{EngineError, EngineResult};
use crate::ingest::datasets_on;
pub use crate::sql_util::ColumnInfo;
use crate::sql_util::{
    ensure_parent_dir, header_format, is_internal_table, is_numeric_type, is_temporal_type,
    json_to_text, parse_number, query_count, query_to_json, quote_ident, require_column,
    require_table, table_columns, write_header_row, write_json_cell, xlsx_err, ExportSummary,
    EXCEL_MAX_COLS, EXCEL_MAX_DATA_ROWS,
};
use crate::workspace::WorkspaceManager;

/// Maximum rows returned by one [`query_table_page`] call.
pub const MAX_PAGE_SIZE: u64 = 5000;
/// Default page size.
pub const DEFAULT_PAGE_SIZE: u64 = 100;

/// A user table or view with catalog metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TableSummary {
    pub name: String,
    /// `table` or `view`.
    pub table_type: String,
    pub row_count: i64,
    pub column_count: i64,
    pub mo_name: Option<String>,
    pub vendor: Option<String>,
    pub snapshot_tag: Option<String>,
    pub imported_at: Option<DateTime<Utc>>,
}

/// Sort direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortDirection {
    #[default]
    Asc,
    Desc,
}

impl SortDirection {
    pub fn sql(&self) -> &'static str {
        match self {
            Self::Asc => "ASC",
            Self::Desc => "DESC",
        }
    }
}

/// One sort key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SortSpec {
    pub column: String,
    #[serde(default)]
    pub direction: SortDirection,
}

/// Column filter operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilterOp {
    Contains,
    Eq,
    Neq,
    StartsWith,
    Gt,
    Lt,
    Gte,
    Lte,
    IsNull,
    NotNull,
}

/// A per-column filter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnFilter {
    pub column: String,
    pub op: FilterOp,
    #[serde(default)]
    pub value: Option<String>,
}

/// A page request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TablePageRequest {
    pub table_name: String,
    pub offset: u64,
    pub limit: u64,
    pub sort: Vec<SortSpec>,
    pub filters: Vec<ColumnFilter>,
    pub global_search: Option<String>,
}

impl Default for TablePageRequest {
    fn default() -> Self {
        Self {
            table_name: String::new(),
            offset: 0,
            limit: DEFAULT_PAGE_SIZE,
            sort: Vec::new(),
            filters: Vec::new(),
            global_search: None,
        }
    }
}

/// A page of rows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TablePageResponse {
    pub table_name: String,
    pub columns: Vec<ColumnInfo>,
    pub rows: Vec<Vec<Json>>,
    pub total_rows: i64,
    pub filtered_rows: i64,
    pub offset: u64,
    pub limit: u64,
    pub duration_ms: u64,
}

/// Export request (filters/sort as in the explorer).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TableExportRequest {
    pub table_name: String,
    pub sort: Vec<SortSpec>,
    pub filters: Vec<ColumnFilter>,
    pub global_search: Option<String>,
    /// Subset/order of columns (all when empty).
    pub columns: Vec<String>,
    /// CSV delimiter (default `,`).
    pub delimiter: Option<char>,
    /// Write a UTF-8 BOM (CSV) for Excel compatibility.
    pub include_bom: bool,
    /// Optional cap on exported rows.
    pub max_rows: Option<u64>,
}

/// User tables and views (excluding `_azimuth_*`) with row/column counts.
pub fn list_tables(ws: &WorkspaceManager) -> EngineResult<Vec<TableSummary>> {
    ws.with_conn(|conn| list_tables_on(conn))
}

pub(crate) fn list_tables_on(conn: &Connection) -> EngineResult<Vec<TableSummary>> {
    let catalog: HashMap<String, crate::ingest::DatasetInfo> = datasets_on(conn)?
        .into_iter()
        .map(|d| (d.table_name.clone(), d))
        .collect();
    let mut stmt = conn.prepare(
        "SELECT t.table_name, t.table_type,
                (SELECT count(*) FROM information_schema.columns c
                  WHERE c.table_schema = 'main' AND c.table_name = t.table_name)
           FROM information_schema.tables t
          WHERE t.table_schema = 'main'
          ORDER BY lower(t.table_name)",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })?;
    let mut out = Vec::new();
    for r in rows {
        let (name, ttype, ncols) = r?;
        if is_internal_table(&name) {
            continue;
        }
        let row_count = query_count(
            conn,
            &format!("SELECT count(*) FROM {}", quote_ident(&name)),
            [],
        )?;
        let ds = catalog.get(&name);
        out.push(TableSummary {
            table_type: if ttype.eq_ignore_ascii_case("VIEW") {
                "view"
            } else {
                "table"
            }
            .into(),
            row_count,
            column_count: ncols,
            mo_name: ds.map(|d| d.mo_name.clone()),
            vendor: ds.and_then(|d| d.vendor.clone()),
            snapshot_tag: ds.and_then(|d| d.snapshot_tag.clone()),
            imported_at: ds.map(|d| d.imported_at),
            name,
        });
    }
    Ok(out)
}

/// Columns of a table.
pub fn get_table_schema(ws: &WorkspaceManager, table_name: &str) -> EngineResult<Vec<ColumnInfo>> {
    ws.with_conn(|conn| require_table(conn, table_name))
}

fn text_expr(col: &str) -> String {
    format!("CAST({} AS VARCHAR)", quote_ident(col))
}

/// Build a parameterized `WHERE` clause (without the keyword) from filters and
/// a global search. Returns an empty string when there is nothing to filter.
pub fn build_filter_clause(
    columns: &[ColumnInfo],
    table: &str,
    filters: &[ColumnFilter],
    global_search: Option<&str>,
) -> EngineResult<(String, Vec<String>)> {
    let mut preds: Vec<String> = Vec::new();
    let mut binds: Vec<String> = Vec::new();
    for f in filters {
        let col = require_column(columns, &f.column, table)?;
        let ident = quote_ident(&col.name);
        let value = f.value.clone().unwrap_or_default();
        let need_value = !matches!(f.op, FilterOp::IsNull | FilterOp::NotNull);
        if need_value && f.value.is_none() {
            return Err(EngineError::InvalidInput(format!(
                "filter on '{}' requires a value",
                f.column
            )));
        }
        match f.op {
            FilterOp::IsNull => preds.push(format!("{ident} IS NULL")),
            FilterOp::NotNull => preds.push(format!("{ident} IS NOT NULL")),
            FilterOp::Contains => {
                preds.push(format!(
                    "contains(lower({}), lower(?))",
                    text_expr(&col.name)
                ));
                binds.push(value);
            }
            FilterOp::StartsWith => {
                preds.push(format!(
                    "starts_with(lower({}), lower(?))",
                    text_expr(&col.name)
                ));
                binds.push(value);
            }
            FilterOp::Eq | FilterOp::Neq => {
                let neg = f.op == FilterOp::Neq;
                let op = if neg { "IS DISTINCT FROM" } else { "=" };
                match parse_number(&value).filter(|_| is_numeric_type(&col.data_type)) {
                    Some(n) => {
                        // Bind the normalised number: `TRY_CAST('19,43' AS
                        // DOUBLE)` is NULL, so decimal-comma input never matched.
                        preds.push(format!("{ident} {op} TRY_CAST(? AS DOUBLE)"));
                        binds.push(n.to_string());
                    }
                    None => {
                        preds.push(format!("{} {op} ?", text_expr(&col.name)));
                        binds.push(value);
                    }
                }
            }
            FilterOp::Gt | FilterOp::Lt | FilterOp::Gte | FilterOp::Lte => {
                let op = match f.op {
                    FilterOp::Gt => ">",
                    FilterOp::Lt => "<",
                    FilterOp::Gte => ">=",
                    _ => "<=",
                };
                if let Some(n) = parse_number(&value) {
                    if is_numeric_type(&col.data_type) {
                        preds.push(format!("{ident} {op} TRY_CAST(? AS DOUBLE)"));
                    } else {
                        preds.push(format!(
                            "TRY_CAST({} AS DOUBLE) {op} TRY_CAST(? AS DOUBLE)",
                            text_expr(&col.name)
                        ));
                    }
                    binds.push(n.to_string());
                } else if is_temporal_type(&col.data_type) {
                    preds.push(format!("{ident} {op} TRY_CAST(? AS TIMESTAMP)"));
                    binds.push(value);
                } else {
                    preds.push(format!("{} {op} ?", text_expr(&col.name)));
                    binds.push(value);
                }
            }
        }
    }
    if let Some(search) = global_search.map(str::trim).filter(|s| !s.is_empty()) {
        if !columns.is_empty() {
            let needle = search.to_lowercase();
            let ors: Vec<String> = columns
                .iter()
                .map(|c| {
                    binds.push(needle.clone());
                    format!("contains(lower({}), ?)", text_expr(&c.name))
                })
                .collect();
            preds.push(format!("({})", ors.join(" OR ")));
        }
    }
    Ok((preds.join(" AND "), binds))
}

/// Build an `ORDER BY` clause body (empty when no sort).
pub fn build_order_clause(
    columns: &[ColumnInfo],
    table: &str,
    sort: &[SortSpec],
) -> EngineResult<String> {
    let mut parts = Vec::new();
    for s in sort {
        let col = require_column(columns, &s.column, table)?;
        parts.push(format!(
            "{} {} NULLS LAST",
            quote_ident(&col.name),
            s.direction.sql()
        ));
    }
    Ok(parts.join(", "))
}

fn assemble_select(table: &str, select_cols: &str, where_sql: &str, order_sql: &str) -> String {
    let mut sql = format!("SELECT {select_cols} FROM {}", quote_ident(table));
    if !where_sql.is_empty() {
        sql.push_str(" WHERE ");
        sql.push_str(where_sql);
    }
    if !order_sql.is_empty() {
        sql.push_str(" ORDER BY ");
        sql.push_str(order_sql);
    }
    sql
}

/// One page of a table with filters, sorting and global search.
pub fn query_table_page(
    ws: &WorkspaceManager,
    req: TablePageRequest,
) -> EngineResult<TablePageResponse> {
    let start = Instant::now();
    let limit = if req.limit == 0 {
        DEFAULT_PAGE_SIZE
    } else {
        req.limit.min(MAX_PAGE_SIZE)
    };
    ws.with_conn(|conn| {
        let columns = require_table(conn, &req.table_name)?;
        let (where_sql, binds) = build_filter_clause(
            &columns,
            &req.table_name,
            &req.filters,
            req.global_search.as_deref(),
        )?;
        let order_sql = build_order_clause(&columns, &req.table_name, &req.sort)?;
        let total_rows = query_count(
            conn,
            &format!("SELECT count(*) FROM {}", quote_ident(&req.table_name)),
            [],
        )?;
        let filtered_rows = if where_sql.is_empty() {
            total_rows
        } else {
            query_count(
                conn,
                &format!(
                    "SELECT count(*) FROM {} WHERE {where_sql}",
                    quote_ident(&req.table_name)
                ),
                params_from_iter(binds.iter()),
            )?
        };
        let mut sql = assemble_select(&req.table_name, "*", &where_sql, &order_sql);
        sql.push_str(&format!(" LIMIT {limit} OFFSET {}", req.offset));
        let out = query_to_json(conn, &sql, params_from_iter(binds.iter()), None)?;
        Ok(TablePageResponse {
            table_name: req.table_name.clone(),
            columns,
            rows: out.rows,
            total_rows,
            filtered_rows,
            offset: req.offset,
            limit,
            duration_ms: crate::sql_util::elapsed_ms(start),
        })
    })
}

/// Resolve the export SELECT and its bind values.
/// SQL, binds and headers of an export. With `max_rows = Some(m)` the query
/// fetches `m + 1` rows so callers can tell whether the cap truncated output.
fn export_query(
    conn: &Connection,
    req: &TableExportRequest,
) -> EngineResult<(String, Vec<String>, Vec<String>)> {
    let columns = require_table(conn, &req.table_name)?;
    let (where_sql, binds) = build_filter_clause(
        &columns,
        &req.table_name,
        &req.filters,
        req.global_search.as_deref(),
    )?;
    let order_sql = build_order_clause(&columns, &req.table_name, &req.sort)?;
    let selected: Vec<String> = if req.columns.is_empty() {
        columns.iter().map(|c| c.name.clone()).collect()
    } else {
        req.columns
            .iter()
            .map(|c| require_column(&columns, c, &req.table_name).map(|c| c.name.clone()))
            .collect::<EngineResult<_>>()?
    };
    let select_cols = selected
        .iter()
        .map(|c| quote_ident(c))
        .collect::<Vec<_>>()
        .join(", ");
    let mut sql = assemble_select(&req.table_name, &select_cols, &where_sql, &order_sql);
    if let Some(m) = req.max_rows {
        sql.push_str(&format!(" LIMIT {}", m.saturating_add(1)));
    }
    Ok((sql, binds, selected))
}

/// Export the filtered/sorted table to CSV.
pub fn export_table_to_csv(
    ws: &WorkspaceManager,
    req: TableExportRequest,
    output_path: &Path,
) -> EngineResult<ExportSummary> {
    let start = Instant::now();
    let delim = req.delimiter.unwrap_or(',');
    if !delim.is_ascii() {
        return Err(EngineError::InvalidInput(
            "CSV delimiter must be ASCII".into(),
        ));
    }
    ensure_parent_dir(output_path)?;
    ws.with_conn(|conn| {
        let (sql, binds, headers) = export_query(conn, &req)?;
        let file = File::create(output_path).map_err(|e| EngineError::io(output_path, e))?;
        let mut buf = BufWriter::new(file);
        if req.include_bom {
            buf.write_all(b"\xEF\xBB\xBF")
                .map_err(|e| EngineError::io(output_path, e))?;
        }
        let mut w = csv::WriterBuilder::new()
            .delimiter(delim as u8)
            .from_writer(buf);
        let csv_err = |e: csv::Error| EngineError::Other(format!("CSV write error: {e}"));
        w.write_record(&headers).map_err(csv_err)?;
        let mut n = 0u64;
        let mut truncated = false;
        let mut stmt = conn.prepare(&sql)?;
        let mut rows = stmt.query(params_from_iter(binds.iter()))?;
        let ncols = headers.len();
        while let Some(row) = rows.next()? {
            if req.max_rows.is_some_and(|m| n >= m) {
                truncated = true;
                break;
            }
            let rec: Vec<String> = (0..ncols)
                .map(|i| {
                    row.get::<_, duckdb::types::Value>(i)
                        .map(|v| json_to_text(&crate::sql_util::value_to_json(&v)))
                        .unwrap_or_default()
                })
                .collect();
            w.write_record(&rec).map_err(csv_err)?;
            n += 1;
        }
        w.flush().map_err(|e| EngineError::io(output_path, e))?;
        drop(w);
        Ok(ExportSummary::new(output_path, "csv", n, truncated, start))
    })
}

/// Export the filtered/sorted table to a styled XLSX sheet.
pub fn export_table_to_xlsx(
    ws: &WorkspaceManager,
    req: TableExportRequest,
    output_path: &Path,
) -> EngineResult<ExportSummary> {
    let start = Instant::now();
    ensure_parent_dir(output_path)?;
    ws.with_conn(|conn| {
        let (sql, binds, headers) = export_query(conn, &req)?;
        if headers.len() > EXCEL_MAX_COLS {
            return Err(EngineError::InvalidInput(format!(
                "Excel supports at most {EXCEL_MAX_COLS} columns"
            )));
        }
        let mut wb = Workbook::new();
        let sheet_name = {
            let mut used = std::collections::HashSet::new();
            crate::sql_util::excel_sheet_name(&req.table_name, &mut used)
        };
        let ws_sheet = wb.add_worksheet();
        ws_sheet.set_name(&sheet_name).map_err(xlsx_err)?;
        write_header_row(ws_sheet, &headers, &header_format())?;
        let mut stmt = conn.prepare(&sql)?;
        let mut rows = stmt.query(params_from_iter(binds.iter()))?;
        let mut n = 0u64;
        let mut truncated = false;
        while let Some(row) = rows.next()? {
            if n as usize >= EXCEL_MAX_DATA_ROWS || req.max_rows.is_some_and(|m| n >= m) {
                truncated = true;
                break;
            }
            for c in 0..headers.len() {
                let v = row
                    .get::<_, duckdb::types::Value>(c)
                    .map(|v| crate::sql_util::value_to_json(&v))
                    .unwrap_or(Json::Null);
                write_json_cell(ws_sheet, (n + 1) as u32, c as u16, &v)?;
            }
            n += 1;
        }
        crate::sql_util::finish_table_sheet(ws_sheet, n as u32, headers.len() as u16)?;
        wb.save(output_path).map_err(xlsx_err)?;
        Ok(ExportSummary::new(output_path, "xlsx", n, truncated, start))
    })
}

/// Distinct values of a column (for filter dropdowns), most frequent first.
pub fn column_distinct_values(
    ws: &WorkspaceManager,
    table_name: &str,
    column: &str,
    limit: usize,
) -> EngineResult<Vec<(Json, i64)>> {
    ws.with_conn(|conn| {
        let cols = table_columns(conn, table_name)?;
        if cols.is_empty() {
            return Err(EngineError::InvalidInput(format!(
                "table '{table_name}' does not exist"
            )));
        }
        let col = require_column(&cols, column, table_name)?;
        let sql = format!(
            "SELECT {c}, count(*) AS n FROM {t} GROUP BY 1 ORDER BY n DESC, 1 NULLS LAST LIMIT ?",
            c = quote_ident(&col.name),
            t = quote_ident(table_name)
        );
        let out = query_to_json(conn, &sql, params![limit.max(1) as i64], None)?;
        Ok(out
            .rows
            .into_iter()
            .map(|mut r| {
                let n = r.pop().and_then(|v| v.as_i64()).unwrap_or(0);
                (r.pop().unwrap_or(Json::Null), n)
            })
            .collect())
    })
}
