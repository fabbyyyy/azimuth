//! SQL identifier/literal helpers, DuckDB value conversion, catalog lookups
//! and tabular file readers shared by every engine module.
//!
//! Every identifier that reaches generated SQL goes through [`quote_ident`] and
//! every user-supplied string literal goes through [`quote_literal`] (or is bound
//! as a prepared-statement parameter), so names containing quotes, spaces or
//! other special characters can never break out of their SQL position.

use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

use calamine::{open_workbook_auto, Data, Reader};
use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use duckdb::arrow::datatypes::{DataType, TimeUnit as ArrowTimeUnit};
use duckdb::types::{TimeUnit, Value, ValueRef};
use duckdb::{params, Connection, Params};
use rust_xlsxwriter::{Color, Format, FormatBorder, Worksheet, XlsxError};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::error::{EngineError, EngineResult};

/// Prefix of every internal metadata table.
pub const INTERNAL_PREFIX: &str = "_azimuth_";
/// Maximum number of data rows in one Excel worksheet (excluding the header).
pub const EXCEL_MAX_DATA_ROWS: usize = 1_048_575;
/// Maximum number of columns in one Excel worksheet.
pub const EXCEL_MAX_COLS: usize = 16_384;
/// Maximum characters in one Excel cell.
pub const EXCEL_MAX_CELL_CHARS: usize = 32_767;

// ---------------------------------------------------------------------------
// Identifiers & literals
// ---------------------------------------------------------------------------

/// Quote a SQL identifier for DuckDB: wraps in `"` and doubles embedded `"`.
pub fn quote_ident(ident: &str) -> String {
    let mut out = String::with_capacity(ident.len() + 2);
    out.push('"');
    for ch in ident.chars() {
        if ch == '"' {
            out.push('"');
        }
        if ch != '\0' {
            out.push(ch);
        }
    }
    out.push('"');
    out
}

/// Quote a SQL string literal: wraps in `'` and doubles embedded `'`.
pub fn quote_literal(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('\'');
    for ch in value.chars() {
        if ch == '\'' {
            out.push('\'');
        }
        if ch != '\0' {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

/// Quote a filesystem path as a SQL string literal.
pub fn quote_path(path: &Path) -> String {
    quote_literal(&path.to_string_lossy())
}

/// Reduce arbitrary text to a conservative identifier (`[A-Za-z0-9_]`, no
/// leading digit, never empty).
pub fn sanitize_identifier(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut last_us = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            last_us = false;
        } else if !last_us {
            out.push('_');
            last_us = true;
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    let mut out = if trimmed.is_empty() {
        "table".to_string()
    } else {
        trimmed
    };
    if out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert_str(0, "t_");
    }
    out
}

/// Table name for an MO, optionally suffixed by a snapshot tag
/// (`ENodeBFunction` + `2024-05-01` → `ENodeBFunction__2024_05_01`).
pub fn sanitize_table_name(mo_name: &str, snapshot_tag: Option<&str>) -> String {
    // Leading underscores are stripped, so the result can never collide with
    // the internal `_azimuth_*` tables.
    let mut name = sanitize_identifier(mo_name);
    if let Some(tag) = snapshot_tag.map(str::trim).filter(|t| !t.is_empty()) {
        let tag = sanitize_identifier(tag);
        let tag = tag.strip_prefix("t_").unwrap_or(&tag).to_string();
        name.push_str("__");
        name.push_str(&tag);
    }
    name
}

/// True for Azimuth's internal metadata tables.
pub fn is_internal_table(name: &str) -> bool {
    name.to_ascii_lowercase().starts_with(INTERNAL_PREFIX)
}

/// Validate a user table name (non-empty, not internal, no NUL).
pub fn validate_table_name(name: &str) -> EngineResult<()> {
    if name.trim().is_empty() {
        return Err(EngineError::InvalidInput(
            "table name cannot be empty".into(),
        ));
    }
    if name.contains('\0') {
        return Err(EngineError::InvalidInput(
            "table name cannot contain NUL characters".into(),
        ));
    }
    if is_internal_table(name) {
        return Err(EngineError::InvalidInput(format!(
            "'{name}' is reserved for Azimuth internal tables"
        )));
    }
    Ok(())
}

/// New random id.
pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Current UTC time as a naive timestamp (DuckDB `TIMESTAMP`).
pub fn now_naive() -> NaiveDateTime {
    Utc::now().naive_utc()
}

/// Naive UTC timestamp → `DateTime<Utc>`.
pub fn utc(dt: NaiveDateTime) -> DateTime<Utc> {
    DateTime::from_naive_utc_and_offset(dt, Utc)
}

/// Milliseconds elapsed since `start`.
pub fn elapsed_ms(start: std::time::Instant) -> u64 {
    start.elapsed().as_millis().min(u128::from(u64::MAX)) as u64
}

/// Strip trailing whitespace and semicolons from a SQL statement.
pub fn trim_sql(sql: &str) -> &str {
    sql.trim()
        .trim_end_matches(|c: char| c == ';' || c.is_whitespace())
}

/// Format a finite `f64` as a SQL numeric literal.
pub fn number_literal(v: f64) -> EngineResult<String> {
    if !v.is_finite() {
        return Err(EngineError::InvalidInput(format!(
            "'{v}' is not a finite number"
        )));
    }
    Ok(format!("{v:?}"))
}

/// Parse a number accepting a decimal comma (`"19,43"`).
pub fn parse_number(raw: &str) -> Option<f64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let v = s.parse::<f64>().ok().or_else(|| {
        if s.contains(',') && !s.contains('.') && s.matches(',').count() == 1 {
            s.replace(',', ".").parse::<f64>().ok()
        } else {
            None
        }
    })?;
    v.is_finite().then_some(v)
}

// ---------------------------------------------------------------------------
// Value conversion
// ---------------------------------------------------------------------------

fn micros_to_string(unit: TimeUnit, value: i64) -> String {
    let micros = unit.to_micros(value);
    match DateTime::from_timestamp_micros(micros) {
        Some(dt) => {
            let naive = dt.naive_utc();
            if naive.and_utc().timestamp_subsec_micros() == 0 {
                naive.format("%Y-%m-%d %H:%M:%S").to_string()
            } else {
                naive.format("%Y-%m-%d %H:%M:%S%.6f").to_string()
            }
        }
        None => micros.to_string(),
    }
}

fn time_to_string(unit: TimeUnit, value: i64) -> String {
    let micros = unit.to_micros(value);
    let secs = micros.div_euclid(1_000_000);
    let sub = micros.rem_euclid(1_000_000);
    match NaiveTime::from_num_seconds_from_midnight_opt(secs as u32, (sub * 1000) as u32) {
        Some(t) if sub == 0 => t.format("%H:%M:%S").to_string(),
        Some(t) => t.format("%H:%M:%S%.6f").to_string(),
        None => micros.to_string(),
    }
}

fn date_to_string(days: i32) -> String {
    NaiveDate::from_ymd_opt(1970, 1, 1)
        .and_then(|epoch| epoch.checked_add_signed(chrono::Duration::days(i64::from(days))))
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| days.to_string())
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2 + 2);
    s.push_str("\\x");
    for b in bytes {
        s.push_str(&format!("{b:02X}"));
    }
    s
}

fn f64_json(v: f64) -> Json {
    serde_json::Number::from_f64(v)
        .map(Json::Number)
        .unwrap_or_else(|| Json::String(v.to_string()))
}

fn i128_json(v: i128) -> Json {
    if let Ok(i) = i64::try_from(v) {
        Json::from(i)
    } else {
        Json::String(v.to_string())
    }
}

fn u128_json(v: u128) -> Json {
    if let Ok(i) = u64::try_from(v) {
        Json::from(i)
    } else {
        Json::String(v.to_string())
    }
}

/// Convert an owned DuckDB [`Value`] into JSON without panicking.
///
/// Dates/timestamps become ISO-like strings, huge integers outside the JSON
/// safe range become strings, blobs become `\x..` hex, lists/arrays become
/// arrays, structs become objects and maps become `[{key, value}]` arrays.
pub fn value_to_json(value: &Value) -> Json {
    match value {
        Value::Null => Json::Null,
        Value::Boolean(b) => Json::Bool(*b),
        Value::TinyInt(v) => Json::from(*v),
        Value::SmallInt(v) => Json::from(*v),
        Value::Int(v) => Json::from(*v),
        Value::BigInt(v) => Json::from(*v),
        Value::HugeInt(v) => i128_json(*v),
        Value::UHugeInt(v) => u128_json(*v),
        Value::UTinyInt(v) => Json::from(*v),
        Value::USmallInt(v) => Json::from(*v),
        Value::UInt(v) => Json::from(*v),
        Value::UBigInt(v) => Json::from(*v),
        Value::Float(v) => f64_json(f64::from(*v)),
        Value::Double(v) => f64_json(*v),
        Value::Decimal(d) => {
            let s = d.to_string();
            match s.parse::<f64>() {
                Ok(f) if f.is_finite() && s.len() <= 17 => f64_json(f),
                _ => Json::String(s),
            }
        }
        Value::Timestamp(unit, v) => Json::String(micros_to_string(*unit, *v)),
        Value::Text(s) => Json::String(s.clone()),
        Value::Blob(b) | Value::Geometry(b) => Json::String(hex(b)),
        Value::Date32(d) => Json::String(date_to_string(*d)),
        Value::Time64(unit, v) => Json::String(time_to_string(*unit, *v)),
        Value::Interval {
            months,
            days,
            nanos,
        } => Json::String(format!("{months} months {days} days {} us", nanos / 1000)),
        Value::List(items) | Value::Array(items) => {
            Json::Array(items.iter().map(value_to_json).collect())
        }
        Value::Enum(s) => Json::String(s.clone()),
        Value::Struct(map) => {
            let mut obj = serde_json::Map::new();
            for (k, v) in map.iter() {
                obj.insert(k.clone(), value_to_json(v));
            }
            Json::Object(obj)
        }
        Value::Map(map) => Json::Array(
            map.iter()
                .map(|(k, v)| serde_json::json!({ "key": value_to_json(k), "value": value_to_json(v) }))
                .collect(),
        ),
        Value::Union(inner) => value_to_json(inner),
        #[allow(unreachable_patterns)]
        other => Json::String(format!("{other:?}")),
    }
}

/// Convert a borrowed DuckDB [`ValueRef`] into JSON (see [`value_to_json`]).
pub fn value_ref_to_json(value: ValueRef<'_>) -> Json {
    match value {
        ValueRef::Null => Json::Null,
        ValueRef::Boolean(b) => Json::Bool(b),
        ValueRef::BigInt(v) => Json::from(v),
        ValueRef::Int(v) => Json::from(v),
        ValueRef::Double(v) => f64_json(v),
        ValueRef::Text(bytes) => Json::String(String::from_utf8_lossy(bytes).into_owned()),
        ValueRef::Blob(bytes) => Json::String(hex(bytes)),
        ValueRef::Date32(d) => Json::String(date_to_string(d)),
        ValueRef::Timestamp(unit, v) => Json::String(micros_to_string(unit, v)),
        other => value_to_json(&other.to_owned()),
    }
}

/// Render a JSON cell as plain text (CSV/Excel/KML output).
pub fn json_to_text(value: &Json) -> String {
    match value {
        Json::Null => String::new(),
        Json::Bool(b) => b.to_string(),
        Json::Number(n) => n.to_string(),
        Json::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Convert a JSON cell into an optional string (`null` → `None`).
pub fn json_to_opt_text(value: &Json) -> Option<String> {
    match value {
        Json::Null => None,
        other => Some(json_to_text(other)),
    }
}

/// DuckDB-style type name for an Arrow result column type.
pub fn arrow_type_name(dt: &DataType) -> String {
    match dt {
        DataType::Null => "NULL".into(),
        DataType::Boolean => "BOOLEAN".into(),
        DataType::Int8 => "TINYINT".into(),
        DataType::Int16 => "SMALLINT".into(),
        DataType::Int32 => "INTEGER".into(),
        DataType::Int64 => "BIGINT".into(),
        DataType::UInt8 => "UTINYINT".into(),
        DataType::UInt16 => "USMALLINT".into(),
        DataType::UInt32 => "UINTEGER".into(),
        DataType::UInt64 => "UBIGINT".into(),
        DataType::Float16 | DataType::Float32 => "FLOAT".into(),
        DataType::Float64 => "DOUBLE".into(),
        DataType::Decimal128(p, s) | DataType::Decimal256(p, s) => format!("DECIMAL({p},{s})"),
        DataType::Utf8 | DataType::LargeUtf8 | DataType::Utf8View => "VARCHAR".into(),
        DataType::Binary
        | DataType::LargeBinary
        | DataType::BinaryView
        | DataType::FixedSizeBinary(_) => "BLOB".into(),
        DataType::Date32 | DataType::Date64 => "DATE".into(),
        DataType::Timestamp(_, Some(_)) => "TIMESTAMP WITH TIME ZONE".into(),
        DataType::Timestamp(_, None) => "TIMESTAMP".into(),
        DataType::Time32(_) | DataType::Time64(ArrowTimeUnit::Microsecond) => "TIME".into(),
        DataType::Time64(_) => "TIME".into(),
        DataType::Interval(_) | DataType::Duration(_) => "INTERVAL".into(),
        DataType::List(f) | DataType::LargeList(f) | DataType::ListView(f) => {
            format!("{}[]", arrow_type_name(f.data_type()))
        }
        DataType::FixedSizeList(f, n) => format!("{}[{n}]", arrow_type_name(f.data_type())),
        DataType::Struct(_) => "STRUCT".into(),
        DataType::Map(_, _) => "MAP".into(),
        DataType::Union(_, _) => "UNION".into(),
        DataType::Dictionary(_, v) => {
            if matches!(v.as_ref(), DataType::Utf8 | DataType::LargeUtf8) {
                "ENUM".into()
            } else {
                arrow_type_name(v)
            }
        }
        other => other.to_string().to_uppercase(),
    }
}

/// True for DuckDB numeric type names.
pub fn is_numeric_type(data_type: &str) -> bool {
    let t = data_type.to_ascii_uppercase();
    [
        "TINYINT",
        "SMALLINT",
        "INTEGER",
        "BIGINT",
        "HUGEINT",
        "UTINYINT",
        "USMALLINT",
        "UINTEGER",
        "UBIGINT",
        "UHUGEINT",
        "FLOAT",
        "DOUBLE",
        "DECIMAL",
        "REAL",
        "INT",
    ]
    .iter()
    .any(|n| t == *n || t.starts_with(&format!("{n}(")) || (t.starts_with(n) && t.len() == n.len()))
}

/// True for DuckDB date/time type names.
pub fn is_temporal_type(data_type: &str) -> bool {
    let t = data_type.to_ascii_uppercase();
    t.starts_with("DATE") || t.starts_with("TIMESTAMP") || t.starts_with("TIME")
}

// ---------------------------------------------------------------------------
// Query execution helpers
// ---------------------------------------------------------------------------

/// Name and DuckDB type of a result column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnMeta {
    pub name: String,
    pub data_type: String,
}

/// Result rows of a query converted to JSON.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct QueryOutput {
    pub columns: Vec<ColumnMeta>,
    pub rows: Vec<Vec<Json>>,
    /// More rows were available than `max_rows`.
    pub truncated: bool,
}

/// Run a query and collect up to `max_rows` rows (all rows when `None`).
pub fn query_to_json<P: Params>(
    conn: &Connection,
    sql: &str,
    params: P,
    max_rows: Option<usize>,
) -> EngineResult<QueryOutput> {
    let mut stmt = conn.prepare(sql)?;
    let mut rows = stmt.query(params)?;
    let columns = {
        let st = rows
            .as_ref()
            .ok_or_else(|| EngineError::Other("statement not executed".into()))?;
        let n = st.column_count();
        (0..n)
            .map(|i| ColumnMeta {
                name: st
                    .column_name(i)
                    .cloned()
                    .unwrap_or_else(|_| format!("col{i}")),
                data_type: arrow_type_name(&st.column_type(i)),
            })
            .collect::<Vec<_>>()
    };
    let ncols = columns.len();
    let mut out = Vec::new();
    let mut truncated = false;
    while let Some(row) = rows.next()? {
        if let Some(max) = max_rows {
            if out.len() >= max {
                truncated = true;
                break;
            }
        }
        let mut values = Vec::with_capacity(ncols);
        for i in 0..ncols {
            let v = row
                .get::<_, Value>(i)
                .map(|v| value_to_json(&v))
                .unwrap_or(Json::Null);
            values.push(v);
        }
        out.push(values);
    }
    Ok(QueryOutput {
        columns,
        rows: out,
        truncated,
    })
}

/// Stream every row of a query to `f` as JSON values (low memory exports).
pub fn for_each_row<P: Params>(
    conn: &Connection,
    sql: &str,
    params: P,
    mut on_header: impl FnMut(&[ColumnMeta]) -> EngineResult<()>,
    mut on_row: impl FnMut(Vec<Json>) -> EngineResult<bool>,
) -> EngineResult<u64> {
    let mut stmt = conn.prepare(sql)?;
    let mut rows = stmt.query(params)?;
    let columns = {
        let st = rows
            .as_ref()
            .ok_or_else(|| EngineError::Other("statement not executed".into()))?;
        (0..st.column_count())
            .map(|i| ColumnMeta {
                name: st
                    .column_name(i)
                    .cloned()
                    .unwrap_or_else(|_| format!("col{i}")),
                data_type: arrow_type_name(&st.column_type(i)),
            })
            .collect::<Vec<_>>()
    };
    on_header(&columns)?;
    let mut n = 0u64;
    while let Some(row) = rows.next()? {
        let values = (0..columns.len())
            .map(|i| {
                row.get::<_, Value>(i)
                    .map(|v| value_to_json(&v))
                    .unwrap_or(Json::Null)
            })
            .collect();
        n += 1;
        if !on_row(values)? {
            break;
        }
    }
    Ok(n)
}

/// Single `BIGINT` scalar.
pub fn query_count<P: Params>(conn: &Connection, sql: &str, params: P) -> EngineResult<i64> {
    Ok(conn.query_row(sql, params, |r| r.get::<_, i64>(0))?)
}

/// A column of a table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnInfo {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    /// 0-based position.
    pub ordinal: i64,
}

/// Whether a table or view exists in the `main` schema (exact name).
pub fn table_exists(conn: &Connection, name: &str) -> EngineResult<bool> {
    Ok(query_count(
        conn,
        "SELECT count(*) FROM information_schema.tables
          WHERE table_schema = 'main' AND table_name = ?",
        params![name],
    )? > 0)
}

/// Resolve a table name case-insensitively to its exact catalog spelling.
pub fn resolve_table_name(conn: &Connection, name: &str) -> EngineResult<Option<String>> {
    if table_exists(conn, name)? {
        return Ok(Some(name.to_string()));
    }
    let mut stmt = conn.prepare(
        "SELECT table_name FROM information_schema.tables
          WHERE table_schema = 'main' AND lower(table_name) = lower(?)
          ORDER BY table_name LIMIT 1",
    )?;
    let mut rows = stmt.query(params![name])?;
    Ok(match rows.next()? {
        Some(r) => Some(r.get::<_, String>(0)?),
        None => None,
    })
}

/// Columns of a table or view, in order.
pub fn table_columns(conn: &Connection, table: &str) -> EngineResult<Vec<ColumnInfo>> {
    let mut stmt = conn.prepare(
        "SELECT column_name, data_type, is_nullable, ordinal_position
           FROM information_schema.columns
          WHERE table_schema = 'main' AND table_name = ?
          ORDER BY ordinal_position",
    )?;
    let rows = stmt.query_map(params![table], |r| {
        Ok(ColumnInfo {
            name: r.get::<_, String>(0)?,
            data_type: r.get::<_, String>(1)?,
            nullable: r.get::<_, String>(2)?.eq_ignore_ascii_case("YES"),
            ordinal: r.get::<_, i64>(3)? - 1,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// Columns of an existing user table, or [`EngineError::InvalidInput`].
pub fn require_table(conn: &Connection, table: &str) -> EngineResult<Vec<ColumnInfo>> {
    if !table_exists(conn, table)? {
        return Err(EngineError::InvalidInput(format!(
            "table '{table}' does not exist"
        )));
    }
    table_columns(conn, table)
}

/// Find a column by exact name, then case-insensitively.
pub fn find_column<'a>(columns: &'a [ColumnInfo], name: &str) -> Option<&'a ColumnInfo> {
    columns
        .iter()
        .find(|c| c.name == name)
        .or_else(|| columns.iter().find(|c| c.name.eq_ignore_ascii_case(name)))
}

/// Find a column or fail with a descriptive error.
pub fn require_column<'a>(
    columns: &'a [ColumnInfo],
    name: &str,
    table: &str,
) -> EngineResult<&'a ColumnInfo> {
    find_column(columns, name).ok_or_else(|| {
        EngineError::InvalidInput(format!("column '{name}' does not exist in '{table}'"))
    })
}

/// Detect the most likely row key columns of an MO table
/// (`DN`, `FDN`, `MO_ID`, … or `MECONTEXT` + `ID`).
pub fn detect_key_columns(columns: &[ColumnInfo]) -> Vec<String> {
    let norm = |s: &str| {
        s.chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase()
    };
    let find = |cands: &[&str]| -> Option<String> {
        for cand in cands {
            if let Some(c) = columns.iter().find(|c| norm(&c.name) == *cand) {
                return Some(c.name.clone());
            }
        }
        None
    };
    if let Some(dn) = find(&[
        "dn",
        "fdn",
        "distinguishedname",
        "modn",
        "ldn",
        "moid",
        "objectid",
    ]) {
        return vec![dn];
    }
    let context = find(&[
        "mecontext",
        "nename",
        "ne",
        "managedelement",
        "sitename",
        "site",
        "bsc",
        "rnc",
    ]);
    let id = find(&["id", "moname", "cellname", "cell", "localcellid", "cellid"]);
    match (context, id) {
        (Some(c), Some(i)) if c != i => vec![c, i],
        (None, Some(i)) => vec![i],
        (Some(c), None) => vec![c],
        _ => columns
            .iter()
            .find(|c| {
                let n = norm(&c.name);
                n.ends_with("id") || n.ends_with("name")
            })
            .or_else(|| columns.first())
            .map(|c| vec![c.name.clone()])
            .unwrap_or_default(),
    }
}

/// `concat_ws('|', CAST(alias."k1" AS VARCHAR), ...)` key expression.
pub fn key_expr(alias: Option<&str>, keys: &[String]) -> String {
    if keys.is_empty() {
        return "''".into();
    }
    let parts: Vec<String> = keys
        .iter()
        .map(|k| match alias {
            Some(a) => format!("coalesce(CAST({a}.{} AS VARCHAR), '')", quote_ident(k)),
            None => format!("coalesce(CAST({} AS VARCHAR), '')", quote_ident(k)),
        })
        .collect();
    if parts.len() == 1 {
        parts[0].clone()
    } else {
        format!("concat_ws('|', {})", parts.join(", "))
    }
}

/// Result of a file export.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportSummary {
    pub path: PathBuf,
    pub format: String,
    pub rows_written: u64,
    pub bytes: u64,
    pub truncated: bool,
    pub duration_ms: u64,
}

impl ExportSummary {
    pub(crate) fn new(
        path: &Path,
        format: &str,
        rows_written: u64,
        truncated: bool,
        start: std::time::Instant,
    ) -> Self {
        Self {
            path: path.to_path_buf(),
            format: format.into(),
            rows_written,
            bytes: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
            truncated,
            duration_ms: elapsed_ms(start),
        }
    }
}

/// Create the parent directory of an output file.
pub fn ensure_parent_dir(path: &Path) -> EngineResult<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|e| EngineError::io(parent, e))?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Excel writing helpers
// ---------------------------------------------------------------------------

pub(crate) fn xlsx_err(e: XlsxError) -> EngineError {
    EngineError::Other(format!("Excel write error: {e}"))
}

/// Bold white-on-blue header format with a thin border.
pub fn header_format() -> Format {
    Format::new()
        .set_bold()
        .set_font_color(Color::White)
        .set_background_color(Color::RGB(0x1F4E78))
        .set_border(FormatBorder::Thin)
}

/// Bold label format used in summary sheets.
pub fn label_format() -> Format {
    Format::new().set_bold()
}

/// Make a valid, unique Excel sheet name (≤31 chars, no `[]:*?/\`, no
/// control chars, never starting/ending with `'` or a blank).
pub fn excel_sheet_name(raw: &str, used: &mut HashSet<String>) -> String {
    // Trim after every truncation: a cut can expose a trailing `'` or space.
    let finish = |s: String| -> String {
        let t = s.trim_matches([' ', '\'']);
        if t.is_empty() {
            "Sheet".to_string()
        } else {
            t.to_string()
        }
    };
    let mut base: String = raw
        .chars()
        .map(|c| match c {
            '[' | ']' | ':' | '*' | '?' | '/' | '\\' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    base = finish(base);
    if base.eq_ignore_ascii_case("history") {
        base.push('_');
    }
    let truncate = |s: &str, n: usize| s.chars().take(n).collect::<String>();
    let mut candidate = finish(truncate(&base, 31));
    let mut i = 2;
    while used.contains(&candidate.to_lowercase()) {
        let suffix = format!("_{i}");
        let head = finish(truncate(&base, 31 - suffix.chars().count()));
        candidate = format!("{head}{suffix}");
        i += 1;
    }
    used.insert(candidate.to_lowercase());
    candidate
}

/// Write a header row (styled) at row 0.
pub fn write_header_row(ws: &mut Worksheet, headers: &[String], fmt: &Format) -> EngineResult<()> {
    for (c, h) in headers.iter().enumerate().take(EXCEL_MAX_COLS) {
        ws.write_string_with_format(0, c as u16, truncate_cell(h), fmt)
            .map_err(xlsx_err)?;
    }
    Ok(())
}

fn truncate_cell(s: &str) -> String {
    if s.chars().count() > EXCEL_MAX_CELL_CHARS {
        s.chars().take(EXCEL_MAX_CELL_CHARS).collect()
    } else {
        s.to_string()
    }
}

/// Write one JSON cell with the most natural Excel type.
pub fn write_json_cell(ws: &mut Worksheet, row: u32, col: u16, value: &Json) -> EngineResult<()> {
    match value {
        Json::Null => {}
        Json::Bool(b) => {
            ws.write_boolean(row, col, *b).map_err(xlsx_err)?;
        }
        Json::Number(n) => match n.as_f64() {
            Some(f) if f.is_finite() && (n.is_f64() || f.abs() < 1e15) => {
                ws.write_number(row, col, f).map_err(xlsx_err)?;
            }
            _ => {
                ws.write_string(row, col, n.to_string()).map_err(xlsx_err)?;
            }
        },
        Json::String(s) => {
            ws.write_string(row, col, truncate_cell(s))
                .map_err(xlsx_err)?;
        }
        other => {
            ws.write_string(row, col, truncate_cell(&other.to_string()))
                .map_err(xlsx_err)?;
        }
    }
    Ok(())
}

/// Write a string cell (truncated to Excel's cell limit).
pub fn write_text_cell(ws: &mut Worksheet, row: u32, col: u16, value: &str) -> EngineResult<()> {
    if !value.is_empty() {
        ws.write_string(row, col, truncate_cell(value))
            .map_err(xlsx_err)?;
    }
    Ok(())
}

/// Freeze the header row, add an auto-filter and fit column widths.
pub fn finish_table_sheet(ws: &mut Worksheet, rows: u32, cols: u16) -> EngineResult<()> {
    if cols == 0 {
        return Ok(());
    }
    ws.set_freeze_panes(1, 0).map_err(xlsx_err)?;
    ws.autofilter(0, 0, rows, cols - 1).map_err(xlsx_err)?;
    ws.set_autofit_max_width(400);
    ws.autofit();
    Ok(())
}

/// Write a JSON result grid (header + rows) to a worksheet.
pub fn write_json_table_sheet(
    ws: &mut Worksheet,
    headers: &[String],
    rows: &[Vec<Json>],
) -> EngineResult<(u64, bool)> {
    let fmt = header_format();
    write_header_row(ws, headers, &fmt)?;
    let mut written = 0u64;
    let truncated = rows.len() > EXCEL_MAX_DATA_ROWS;
    for (r, row) in rows.iter().take(EXCEL_MAX_DATA_ROWS).enumerate() {
        for (c, v) in row.iter().enumerate().take(EXCEL_MAX_COLS) {
            write_json_cell(ws, (r + 1) as u32, c as u16, v)?;
        }
        written += 1;
    }
    finish_table_sheet(ws, written as u32, headers.len().min(EXCEL_MAX_COLS) as u16)?;
    Ok((written, truncated))
}

// ---------------------------------------------------------------------------
// Tabular file reading (CSV/TSV/TXT/XLSX/XLS)
// ---------------------------------------------------------------------------

/// Kind of tabular file, inferred from the extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TabularFileKind {
    Delimited,
    Excel,
}

/// Classify a path by extension.
pub fn tabular_kind(path: &Path) -> EngineResult<TabularFileKind> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "csv" | "tsv" | "txt" | "tab" | "dat" | "" => Ok(TabularFileKind::Delimited),
        "xlsx" | "xlsm" | "xls" | "xlsb" | "ods" => Ok(TabularFileKind::Excel),
        other => Err(EngineError::InvalidInput(format!(
            "unsupported file type '.{other}' (expected csv, tsv, txt, xlsx or xls)"
        ))),
    }
}

/// Guess the delimiter of a delimited text sample (`,` `;` tab `|` or space).
pub fn detect_delimiter(sample: &str) -> char {
    let lines: Vec<&str> = sample
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| !l.trim().is_empty())
        .take(20)
        .collect();
    if lines.is_empty() {
        return ',';
    }
    let mut best = (',', 0usize, false);
    for cand in [',', ';', '\t', '|'] {
        let counts: Vec<usize> = lines
            .iter()
            .map(|l| count_outside_quotes(l, cand))
            .collect();
        let first = counts[0];
        if first == 0 {
            continue;
        }
        let consistent = counts.iter().all(|&c| c == first);
        let better = match (consistent, best.2) {
            (true, false) => true,
            (false, true) => false,
            _ => first > best.1,
        };
        if better {
            best = (cand, first, consistent);
        }
    }
    if best.1 == 0 && lines[0].contains(' ') {
        return ' ';
    }
    best.0
}

fn count_outside_quotes(line: &str, delim: char) -> usize {
    let mut in_q = false;
    let mut n = 0;
    for ch in line.chars() {
        if ch == '"' {
            in_q = !in_q;
        } else if ch == delim && !in_q {
            n += 1;
        }
    }
    n
}

/// Read the first `max_bytes` of a file as (lossy) UTF-8 text without a BOM.
pub fn read_text_sample(path: &Path, max_bytes: usize) -> EngineResult<String> {
    let f = File::open(path).map_err(|e| EngineError::io(path, e))?;
    let mut buf = Vec::with_capacity(max_bytes.min(1 << 20));
    f.take(max_bytes as u64)
        .read_to_end(&mut buf)
        .map_err(|e| EngineError::io(path, e))?;
    let text = String::from_utf8_lossy(&buf).into_owned();
    Ok(text.strip_prefix('\u{feff}').unwrap_or(&text).to_string())
}

/// Parse a delimiter option string (`auto`, `,`, `;`, `\t`/`tab`, ` `/`space`, `|`).
pub fn parse_delimiter_option(raw: Option<&str>) -> EngineResult<Option<char>> {
    let Some(raw) = raw else { return Ok(None) };
    let lower = raw.to_ascii_lowercase();
    Ok(match lower.as_str() {
        "" | "auto" => None,
        "\\t" | "tab" | "\t" => Some('\t'),
        " " | "space" => Some(' '),
        "comma" => Some(','),
        "semicolon" => Some(';'),
        "pipe" => Some('|'),
        _ => {
            let mut chars = raw.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if c.is_ascii() => Some(c),
                _ => {
                    return Err(EngineError::InvalidInput(format!(
                        "unsupported delimiter '{raw}'"
                    )))
                }
            }
        }
    })
}

fn csv_reader(path: &Path, delimiter: char) -> EngineResult<csv::Reader<Box<dyn Read>>> {
    if !delimiter.is_ascii() {
        return Err(EngineError::InvalidInput(format!(
            "delimiter '{delimiter}' must be a single ASCII character"
        )));
    }
    let file = File::open(path).map_err(|e| EngineError::io(path, e))?;
    let mut reader = BufReader::new(file);
    // Skip a UTF-8 BOM.
    let has_bom = reader
        .fill_buf()
        .map(|b| b.starts_with(&[0xEF, 0xBB, 0xBF]))
        .map_err(|e| EngineError::io(path, e))?;
    if has_bom {
        reader.consume(3);
    }
    let boxed: Box<dyn Read> = Box::new(reader);
    Ok(csv::ReaderBuilder::new()
        .delimiter(delimiter as u8)
        .has_headers(false)
        .flexible(true)
        .trim(csv::Trim::None)
        .from_reader(boxed))
}

/// Resolve the delimiter for a delimited file (explicit, by extension or sniffed).
pub fn resolve_delimiter(path: &Path, delimiter: Option<char>) -> EngineResult<char> {
    if let Some(d) = delimiter {
        return Ok(d);
    }
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if ext == "tsv" || ext == "tab" {
        return Ok('\t');
    }
    Ok(detect_delimiter(&read_text_sample(path, 64 * 1024)?))
}

fn record_to_strings(rec: &csv::ByteRecord) -> Vec<String> {
    rec.iter()
        .map(|f| String::from_utf8_lossy(f).into_owned())
        .collect()
}

/// Make header names unique and non-empty (`col_3`, `name_2`).
pub fn dedupe_headers(raw: Vec<String>) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    raw.into_iter()
        .enumerate()
        .map(|(i, h)| {
            let base = h.trim().to_string();
            let base = if base.is_empty() {
                format!("col_{}", i + 1)
            } else {
                base
            };
            let mut name = base.clone();
            let mut n = 2;
            while !seen.insert(name.to_lowercase()) {
                name = format!("{base}_{n}");
                n += 1;
            }
            name
        })
        .collect()
}

/// Convert an Excel serial date to a naive timestamp.
fn excel_serial_to_datetime(serial: f64) -> Option<NaiveDateTime> {
    if !serial.is_finite() || !(0.0..2_958_466.0).contains(&serial) {
        return None;
    }
    let base = NaiveDate::from_ymd_opt(1899, 12, 30)?.and_hms_opt(0, 0, 0)?;
    let millis = (serial * 86_400_000.0).round() as i64;
    base.checked_add_signed(chrono::Duration::milliseconds(millis))
}

/// Render a calamine cell as text (integers without `.0`, dates as ISO).
pub fn excel_cell_to_string(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::String(s) => s.clone(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => {
            if f.fract() == 0.0 && f.abs() < 1e15 {
                format!("{}", *f as i64)
            } else {
                f.to_string()
            }
        }
        Data::Bool(b) => b.to_string(),
        Data::DateTime(dt) => match excel_serial_to_datetime(dt.as_f64()) {
            Some(n) if n.time() == NaiveTime::MIN => n.format("%Y-%m-%d").to_string(),
            Some(n) => n.format("%Y-%m-%d %H:%M:%S").to_string(),
            None => dt.as_f64().to_string(),
        },
        Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone(),
        Data::Error(e) => format!("#{e:?}"),
    }
}

/// Fully parsed tabular content.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TabularData {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub sheet: Option<String>,
    pub delimiter: Option<char>,
}

/// Read a CSV/TSV/TXT (first row = header) or one Excel sheet as strings.
///
/// `max_rows` limits the number of data rows read.
pub fn read_tabular_file(
    path: &Path,
    delimiter: Option<char>,
    sheet: Option<&str>,
    max_rows: Option<usize>,
) -> EngineResult<TabularData> {
    if !path.is_file() {
        return Err(EngineError::io(
            path,
            std::io::Error::new(std::io::ErrorKind::NotFound, "file not found"),
        ));
    }
    match tabular_kind(path)? {
        TabularFileKind::Delimited => {
            let delim = resolve_delimiter(path, delimiter)?;
            let mut rdr = csv_reader(path, delim)?;
            let mut rec = csv::ByteRecord::new();
            let mut headers = Vec::new();
            let mut rows = Vec::new();
            let mut first = true;
            loop {
                let more = rdr
                    .read_byte_record(&mut rec)
                    .map_err(|e| EngineError::InvalidInput(format!("CSV parse error: {e}")))?;
                if !more {
                    break;
                }
                let vals = record_to_strings(&rec);
                if first {
                    headers = vals;
                    first = false;
                    continue;
                }
                if vals.iter().all(|v| v.trim().is_empty()) {
                    continue;
                }
                rows.push(vals);
                if max_rows.is_some_and(|m| rows.len() >= m) {
                    break;
                }
            }
            Ok(TabularData {
                headers: dedupe_headers(headers),
                rows,
                sheet: None,
                delimiter: Some(delim),
            })
        }
        TabularFileKind::Excel => {
            let mut wb = open_workbook_auto(path)
                .map_err(|e| EngineError::InvalidInput(format!("cannot open workbook: {e}")))?;
            let names = wb.sheet_names();
            let sheet_name = match sheet {
                Some(s) => names
                    .iter()
                    .find(|n| n.as_str() == s)
                    .or_else(|| names.iter().find(|n| n.eq_ignore_ascii_case(s)))
                    .cloned()
                    .ok_or_else(|| {
                        EngineError::InvalidInput(format!("sheet '{s}' not found in workbook"))
                    })?,
                None => names
                    .first()
                    .cloned()
                    .ok_or_else(|| EngineError::InvalidInput("workbook has no sheets".into()))?,
            };
            let range = wb
                .worksheet_range(&sheet_name)
                .map_err(|e| EngineError::InvalidInput(format!("cannot read sheet: {e}")))?;
            let mut iter = range.rows();
            let headers = iter
                .next()
                .map(|r| r.iter().map(excel_cell_to_string).collect())
                .unwrap_or_default();
            let mut rows = Vec::new();
            for r in iter {
                let vals: Vec<String> = r.iter().map(excel_cell_to_string).collect();
                if vals.iter().all(|v| v.trim().is_empty()) {
                    continue;
                }
                rows.push(vals);
                if max_rows.is_some_and(|m| rows.len() >= m) {
                    break;
                }
            }
            Ok(TabularData {
                headers: dedupe_headers(headers),
                rows,
                sheet: Some(sheet_name),
                delimiter: None,
            })
        }
    }
}

/// Header preview of a tabular file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileHeaderPreview {
    pub path: PathBuf,
    pub file_kind: TabularFileKind,
    /// Delimiter used for text files.
    pub delimiter: Option<String>,
    /// All sheet names (Excel only).
    pub sheet_names: Vec<String>,
    /// Sheet the preview was taken from (Excel only).
    pub sheet: Option<String>,
    pub columns: Vec<String>,
    /// First (up to) 5 data rows.
    pub preview_rows: Vec<Vec<String>>,
}

/// Number of data rows returned by [`inspect_file_headers`].
pub const PREVIEW_ROWS: usize = 5;

/// Column names, first 5 rows and (Excel) sheet names of a tabular file.
pub fn inspect_file_headers(
    path: &Path,
    delimiter: Option<char>,
    sheet: Option<&str>,
) -> EngineResult<FileHeaderPreview> {
    let kind = tabular_kind(path)?;
    let sheet_names = if kind == TabularFileKind::Excel {
        if !path.is_file() {
            return Err(EngineError::io(
                path,
                std::io::Error::new(std::io::ErrorKind::NotFound, "file not found"),
            ));
        }
        open_workbook_auto(path)
            .map_err(|e| EngineError::InvalidInput(format!("cannot open workbook: {e}")))?
            .sheet_names()
    } else {
        Vec::new()
    };
    let data = read_tabular_file(path, delimiter, sheet, Some(PREVIEW_ROWS))?;
    let ncols = data.headers.len();
    Ok(FileHeaderPreview {
        path: path.to_path_buf(),
        file_kind: kind,
        delimiter: data.delimiter.map(|d| d.to_string()),
        sheet_names,
        sheet: data.sheet,
        columns: data.headers,
        preview_rows: data
            .rows
            .into_iter()
            .map(|mut r| {
                r.resize(ncols.max(r.len()), String::new());
                r
            })
            .collect(),
    })
}

/// Normalize a header for fuzzy matching (lowercase alphanumerics only).
pub fn normalize_header(h: &str) -> String {
    h.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase()
}

/// Find the first header matching any normalized candidate.
pub fn find_header(headers: &[String], candidates: &[&str]) -> Option<String> {
    for cand in candidates {
        if let Some(h) = headers.iter().find(|h| normalize_header(h) == *cand) {
            return Some(h.clone());
        }
    }
    None
}

/// Index of a header (exact, then case-insensitive, then normalized).
pub fn header_index(headers: &[String], name: &str) -> Option<usize> {
    headers
        .iter()
        .position(|h| h == name)
        .or_else(|| headers.iter().position(|h| h.eq_ignore_ascii_case(name)))
        .or_else(|| {
            let n = normalize_header(name);
            headers.iter().position(|h| normalize_header(h) == n)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting() {
        assert_eq!(quote_ident("a\"b"), "\"a\"\"b\"");
        assert_eq!(quote_literal("it's"), "'it''s'");
        assert_eq!(sanitize_identifier("  9 cells/LTE "), "t_9_cells_LTE");
        assert_eq!(
            sanitize_table_name("EUtranCellFDD", Some("2024-05-01")),
            "EUtranCellFDD__2024_05_01"
        );
        assert_eq!(sanitize_table_name("_azimuth_jobs", None), "azimuth_jobs");
        assert!(!is_internal_table(&sanitize_table_name(
            "_azimuth_jobs",
            Some("x")
        )));
    }

    #[test]
    fn delimiter_detection() {
        assert_eq!(detect_delimiter("a;b;c\n1;2;3\n"), ';');
        assert_eq!(detect_delimiter("a\tb\n1\t2\n"), '\t');
        assert_eq!(detect_delimiter("a,b\n\"x,y\",2\n"), ',');
        assert_eq!(detect_delimiter("a b c\n1 2 3"), ' ');
    }

    #[test]
    fn sheet_names_are_unique() {
        let mut used = HashSet::new();
        let a = excel_sheet_name("a/very:long*sheet?name[that]exceeds thirty-one", &mut used);
        let b = excel_sheet_name("a/very:long*sheet?name[that]exceeds thirty-one", &mut used);
        assert!(a.chars().count() <= 31 && b.chars().count() <= 31);
        assert_ne!(a, b);
    }

    #[test]
    fn sheet_names_trim_after_truncation_and_drop_controls() {
        let mut used = HashSet::new();
        // Apostrophe lands exactly at char 31 after truncation.
        let name = format!("{}'abc", "x".repeat(30));
        assert_eq!(excel_sheet_name(&name, &mut used), "x".repeat(30));
        assert_eq!(excel_sheet_name(" 'foo' ", &mut used), "foo");
        assert_eq!(excel_sheet_name("a\tb\nc", &mut used), "a_b_c");
        assert_eq!(excel_sheet_name("''", &mut used), "Sheet");
        // Duplicate whose suffixed (29-char) head would end in `'`.
        let dup = format!("{}'yyy", "z".repeat(28));
        assert_eq!(
            excel_sheet_name(&dup, &mut used),
            format!("{}'yy", "z".repeat(28))
        );
        assert_eq!(
            excel_sheet_name(&dup, &mut used),
            format!("{}_2", "z".repeat(28))
        );
    }
}
