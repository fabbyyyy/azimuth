//! TelecomLib: the project's parameter library (`_azimuth_telecomlib`).

use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use duckdb::{params, params_from_iter, Connection};
use rust_xlsxwriter::Workbook;
use serde::{Deserialize, Serialize};

use crate::error::{EngineError, EngineResult};
use crate::explorer::list_tables_on;
use crate::ingest::datasets_on;
use crate::sql_util::{
    elapsed_ms, ensure_parent_dir, find_header, header_format, header_index, is_numeric_type,
    new_id, query_count, quote_ident, read_tabular_file, table_columns, write_header_row,
    write_text_cell, xlsx_err, ExportSummary,
};
use crate::workspace::WorkspaceManager;

/// `source` value of auto-generated entries.
pub const AUTO_SOURCE: &str = "auto-generated";
/// Maximum entries per search page.
pub const MAX_PAGE: u64 = 5000;

/// A parameter definition.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TelecomLibEntry {
    /// Empty when creating.
    pub id: String,
    pub vendor: Option<String>,
    pub technology: Option<String>,
    pub mo_name: String,
    pub param_name: String,
    pub data_type: Option<String>,
    pub description: Option<String>,
    pub valid_range: Option<String>,
    pub default_value: Option<String>,
    pub sample_values: Option<String>,
    pub source: Option<String>,
}

/// Search criteria (all optional, ANDed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TelecomLibFilter {
    pub vendor: Option<String>,
    pub technology: Option<String>,
    pub mo_name: Option<String>,
    pub source: Option<String>,
    /// Case-insensitive text matched against MO, parameter and description.
    pub search: Option<String>,
    pub offset: u64,
    pub limit: u64,
}

impl Default for TelecomLibFilter {
    fn default() -> Self {
        Self {
            vendor: None,
            technology: None,
            mo_name: None,
            source: None,
            search: None,
            offset: 0,
            limit: 200,
        }
    }
}

/// A page of search results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelecomLibPage {
    pub entries: Vec<TelecomLibEntry>,
    pub total: i64,
    pub offset: u64,
    pub limit: u64,
}

/// Source header names for each field (auto-detected when `None`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TelecomLibColumnMap {
    pub vendor: Option<String>,
    pub technology: Option<String>,
    pub mo_name: Option<String>,
    pub param_name: Option<String>,
    pub data_type: Option<String>,
    pub description: Option<String>,
    pub valid_range: Option<String>,
    pub default_value: Option<String>,
}

impl TelecomLibColumnMap {
    /// Detect columns from header names.
    pub fn auto_detect(headers: &[String]) -> Self {
        Self {
            vendor: find_header(headers, &["vendor", "manufacturer", "oem"]),
            technology: find_header(headers, &["technology", "tech", "rat", "system"]),
            mo_name: find_header(
                headers,
                &[
                    "moname",
                    "mo",
                    "moclass",
                    "moc",
                    "managedobject",
                    "motype",
                    "object",
                    "class",
                    "table",
                ],
            ),
            param_name: find_header(
                headers,
                &[
                    "paramname",
                    "parameter",
                    "parametername",
                    "param",
                    "attribute",
                    "attributename",
                    "name",
                ],
            ),
            data_type: find_header(headers, &["datatype", "type", "paramtype"]),
            description: find_header(
                headers,
                &["description", "desc", "comment", "comments", "meaning"],
            ),
            valid_range: find_header(
                headers,
                &[
                    "validrange",
                    "range",
                    "allowedvalues",
                    "valuerange",
                    "values",
                ],
            ),
            default_value: find_header(headers, &["defaultvalue", "default", "recommendedvalue"]),
        }
    }

    /// Fill unset fields from auto-detection.
    fn merged(&self, headers: &[String]) -> Self {
        let auto = Self::auto_detect(headers);
        Self {
            vendor: self.vendor.clone().or(auto.vendor),
            technology: self.technology.clone().or(auto.technology),
            mo_name: self.mo_name.clone().or(auto.mo_name),
            param_name: self.param_name.clone().or(auto.param_name),
            data_type: self.data_type.clone().or(auto.data_type),
            description: self.description.clone().or(auto.description),
            valid_range: self.valid_range.clone().or(auto.valid_range),
            default_value: self.default_value.clone().or(auto.default_value),
        }
    }
}

/// Outcome of a file import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelecomLibImportSummary {
    pub total_rows: u64,
    pub inserted: u64,
    pub updated: u64,
    pub skipped: u64,
    pub mapping: TelecomLibColumnMap,
    pub duration_ms: u64,
}

/// Outcome of [`autogenerate_telecomlib`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoGenSummary {
    pub tables_scanned: u64,
    pub columns_scanned: u64,
    pub inserted: u64,
    pub updated: u64,
    pub tables: Vec<String>,
    pub duration_ms: u64,
}

/// Export format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Csv,
    Xlsx,
}

fn opt(s: Option<&str>) -> Option<String> {
    s.map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

const COLS: &str = "id, vendor, technology, mo_name, param_name, data_type, description, valid_range, default_value, sample_values, source";

fn map_entry(r: &duckdb::Row<'_>) -> duckdb::Result<TelecomLibEntry> {
    Ok(TelecomLibEntry {
        id: r.get(0)?,
        vendor: r.get(1)?,
        technology: r.get(2)?,
        mo_name: r.get(3)?,
        param_name: r.get(4)?,
        data_type: r.get(5)?,
        description: r.get(6)?,
        valid_range: r.get(7)?,
        default_value: r.get(8)?,
        sample_values: r.get(9)?,
        source: r.get(10)?,
    })
}

/// Natural key of an entry (case-insensitive).
fn key_of(vendor: Option<&str>, technology: Option<&str>, mo: &str, param: &str) -> String {
    format!(
        "{}\u{1}{}\u{1}{}\u{1}{}",
        vendor.unwrap_or("").trim().to_lowercase(),
        technology.unwrap_or("").trim().to_lowercase(),
        mo.trim().to_lowercase(),
        param.trim().to_lowercase()
    )
}

/// Existing entries by natural key → (id, source).
fn load_keys(conn: &Connection) -> EngineResult<HashMap<String, (String, Option<String>)>> {
    let mut stmt = conn.prepare(
        "SELECT id, vendor, technology, mo_name, param_name, source FROM _azimuth_telecomlib",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, Option<String>>(5)?,
        ))
    })?;
    let mut out = HashMap::new();
    for r in rows {
        let (id, v, t, m, p, s) = r?;
        out.insert(key_of(v.as_deref(), t.as_deref(), &m, &p), (id, s));
    }
    Ok(out)
}

fn normalize(mut e: TelecomLibEntry) -> EngineResult<TelecomLibEntry> {
    e.mo_name = e.mo_name.trim().to_string();
    e.param_name = e.param_name.trim().to_string();
    if e.mo_name.is_empty() || e.param_name.is_empty() {
        return Err(EngineError::InvalidInput(
            "mo_name and param_name are required".into(),
        ));
    }
    e.vendor = opt(e.vendor.as_deref());
    e.technology = opt(e.technology.as_deref());
    e.data_type = opt(e.data_type.as_deref());
    e.description = opt(e.description.as_deref());
    e.valid_range = opt(e.valid_range.as_deref());
    e.default_value = opt(e.default_value.as_deref());
    e.sample_values = opt(e.sample_values.as_deref());
    e.source = opt(e.source.as_deref());
    Ok(e)
}

fn insert_entry(conn: &Connection, e: &TelecomLibEntry) -> EngineResult<()> {
    conn.execute(
        &format!(
            "INSERT INTO _azimuth_telecomlib ({COLS}) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
        ),
        params![
            e.id,
            e.vendor,
            e.technology,
            e.mo_name,
            e.param_name,
            e.data_type,
            e.description,
            e.valid_range,
            e.default_value,
            e.sample_values,
            e.source
        ],
    )?;
    Ok(())
}

fn update_entry(conn: &Connection, e: &TelecomLibEntry) -> EngineResult<usize> {
    Ok(conn.execute(
        "UPDATE _azimuth_telecomlib
            SET vendor = ?, technology = ?, mo_name = ?, param_name = ?, data_type = ?, description = ?,
                valid_range = ?, default_value = ?, sample_values = ?, source = ?
          WHERE id = ?",
        params![
            e.vendor, e.technology, e.mo_name, e.param_name, e.data_type, e.description,
            e.valid_range, e.default_value, e.sample_values, e.source, e.id
        ],
    )?)
}

/// Upsert on an existing connection. Returns (entry, inserted).
fn upsert_on(
    conn: &Connection,
    keys: &mut HashMap<String, (String, Option<String>)>,
    entry: TelecomLibEntry,
) -> EngineResult<(TelecomLibEntry, bool)> {
    let mut e = normalize(entry)?;
    let key = key_of(
        e.vendor.as_deref(),
        e.technology.as_deref(),
        &e.mo_name,
        &e.param_name,
    );
    if e.id.trim().is_empty() {
        if let Some((id, _)) = keys.get(&key) {
            // Matched by natural key: keep the stored spelling of the key fields.
            e.id = id.clone();
            conn.execute(
                "UPDATE _azimuth_telecomlib
                    SET data_type = ?, description = ?, valid_range = ?, default_value = ?,
                        sample_values = ?, source = ?
                  WHERE id = ?",
                params![
                    e.data_type,
                    e.description,
                    e.valid_range,
                    e.default_value,
                    e.sample_values,
                    e.source,
                    e.id
                ],
            )?;
            let stored = conn.query_row(
                "SELECT vendor, technology, mo_name, param_name FROM _azimuth_telecomlib WHERE id = ?",
                params![e.id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )?;
            (e.vendor, e.technology, e.mo_name, e.param_name) = stored;
            keys.insert(key, (e.id.clone(), e.source.clone()));
            return Ok((e, false));
        }
    }
    if !e.id.trim().is_empty() && update_entry(conn, &e)? > 0 {
        keys.insert(key, (e.id.clone(), e.source.clone()));
        return Ok((e, false));
    }
    if e.id.trim().is_empty() {
        e.id = new_id();
    }
    insert_entry(conn, &e)?;
    keys.insert(key, (e.id.clone(), e.source.clone()));
    Ok((e, true))
}

/// Insert or update a parameter (matched by id, else by vendor/technology/MO/parameter).
pub fn upsert_parameter(
    ws: &WorkspaceManager,
    entry: TelecomLibEntry,
) -> EngineResult<TelecomLibEntry> {
    ws.with_conn(|conn| {
        let mut keys = load_keys(conn)?;
        Ok(upsert_on(conn, &mut keys, entry)?.0)
    })
}

/// One entry by id.
pub fn get_parameter(ws: &WorkspaceManager, id: &str) -> EngineResult<TelecomLibEntry> {
    ws.with_conn(|conn| {
        let mut stmt = conn.prepare(&format!(
            "SELECT {COLS} FROM _azimuth_telecomlib WHERE id = ?"
        ))?;
        let mut rows = stmt.query_map(params![id], map_entry)?;
        rows.next()
            .transpose()?
            .ok_or_else(|| EngineError::InvalidInput(format!("parameter '{id}' not found")))
    })
}

/// Delete one entry; returns whether it existed.
pub fn delete_parameter(ws: &WorkspaceManager, id: &str) -> EngineResult<bool> {
    ws.with_conn(|conn| {
        Ok(conn.execute("DELETE FROM _azimuth_telecomlib WHERE id = ?", params![id])? > 0)
    })
}

/// Delete all entries (or only those of `source`); returns the count removed.
pub fn clear_telecomlib(ws: &WorkspaceManager, source: Option<&str>) -> EngineResult<u64> {
    ws.with_conn(|conn| {
        let n = match opt(source) {
            Some(s) => conn.execute(
                "DELETE FROM _azimuth_telecomlib WHERE source = ?",
                params![s],
            )?,
            None => conn.execute("DELETE FROM _azimuth_telecomlib", [])?,
        };
        Ok(n as u64)
    })
}

fn filter_sql(f: &TelecomLibFilter) -> (String, Vec<String>) {
    let mut preds = Vec::new();
    let mut binds = Vec::new();
    let mut eq = |col: &str, v: &Option<String>| {
        if let Some(v) = opt(v.as_deref()) {
            preds.push(format!("lower(coalesce({col}, '')) = lower(?)"));
            binds.push(v);
        }
    };
    eq("vendor", &f.vendor);
    eq("technology", &f.technology);
    eq("mo_name", &f.mo_name);
    eq("source", &f.source);
    if let Some(s) = opt(f.search.as_deref()) {
        preds.push(
            "(contains(lower(mo_name), lower(?)) OR contains(lower(param_name), lower(?))
              OR contains(lower(coalesce(description, '')), lower(?)))"
                .into(),
        );
        binds.extend([s.clone(), s.clone(), s]);
    }
    let w = if preds.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", preds.join(" AND "))
    };
    (w, binds)
}

/// Search the library with filters and pagination.
pub fn search_telecomlib(
    ws: &WorkspaceManager,
    query: TelecomLibFilter,
) -> EngineResult<TelecomLibPage> {
    let limit = if query.limit == 0 {
        200
    } else {
        query.limit.min(MAX_PAGE)
    };
    let (where_sql, binds) = filter_sql(&query);
    ws.with_conn(|conn| {
        let total = query_count(
            conn,
            &format!("SELECT count(*) FROM _azimuth_telecomlib{where_sql}"),
            params_from_iter(binds.iter()),
        )?;
        let mut stmt = conn.prepare(&format!(
            "SELECT {COLS} FROM _azimuth_telecomlib{where_sql}
              ORDER BY lower(coalesce(vendor, '')), lower(coalesce(technology, '')), lower(mo_name), lower(param_name)
              LIMIT {limit} OFFSET {}",
            query.offset
        ))?;
        let rows = stmt.query_map(params_from_iter(binds.iter()), map_entry)?;
        Ok(TelecomLibPage {
            entries: rows.collect::<Result<Vec<_>, _>>()?,
            total,
            offset: query.offset,
            limit,
        })
    })
}

/// Distinct vendors, technologies and MO names (for filter dropdowns).
pub fn telecomlib_facets(
    ws: &WorkspaceManager,
) -> EngineResult<(Vec<String>, Vec<String>, Vec<String>)> {
    ws.with_conn(|conn| {
        let list = |col: &str| -> EngineResult<Vec<String>> {
            let mut stmt = conn.prepare(&format!(
                "SELECT DISTINCT {col} FROM _azimuth_telecomlib WHERE {col} IS NOT NULL ORDER BY 1"
            ))?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            Ok(rows.collect::<Result<Vec<_>, _>>()?)
        };
        Ok((list("vendor")?, list("technology")?, list("mo_name")?))
    })
}

/// Import a CSV/XLSX parameter list with automatic column detection.
pub fn import_telecomlib_file(
    ws: &WorkspaceManager,
    path: &Path,
    mapping: Option<TelecomLibColumnMap>,
) -> EngineResult<TelecomLibImportSummary> {
    let start = Instant::now();
    let data = read_tabular_file(path, None, None, None)?;
    let map = mapping.unwrap_or_default().merged(&data.headers);
    let idx = |h: &Option<String>| -> EngineResult<Option<usize>> {
        match h {
            None => Ok(None),
            Some(name) => header_index(&data.headers, name).map(Some).ok_or_else(|| {
                EngineError::InvalidInput(format!(
                    "column '{name}' not found in {}",
                    path.display()
                ))
            }),
        }
    };
    let mo_i = idx(&map.mo_name)?.ok_or_else(|| {
        EngineError::InvalidInput(
            "could not detect the MO column (expected e.g. 'mo_name' or 'MO')".into(),
        )
    })?;
    let param_i = idx(&map.param_name)?.ok_or_else(|| {
        EngineError::InvalidInput(
            "could not detect the parameter column (expected e.g. 'param_name' or 'Parameter')"
                .into(),
        )
    })?;
    let vendor_i = idx(&map.vendor)?;
    let tech_i = idx(&map.technology)?;
    let type_i = idx(&map.data_type)?;
    let desc_i = idx(&map.description)?;
    let range_i = idx(&map.valid_range)?;
    let def_i = idx(&map.default_value)?;
    let source = format!(
        "import:{}",
        path.file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default()
    );

    ws.with_conn(|conn| {
        let tx = conn.transaction()?;
        let mut keys = load_keys(&tx)?;
        let (mut inserted, mut updated, mut skipped) = (0u64, 0u64, 0u64);
        for row in &data.rows {
            let get = |i: Option<usize>| i.and_then(|i| row.get(i)).map(|s| s.trim().to_string());
            let mo = get(Some(mo_i)).unwrap_or_default();
            let param = get(Some(param_i)).unwrap_or_default();
            if mo.is_empty() || param.is_empty() {
                skipped += 1;
                continue;
            }
            let entry = TelecomLibEntry {
                id: String::new(),
                vendor: get(vendor_i),
                technology: get(tech_i),
                mo_name: mo,
                param_name: param,
                data_type: get(type_i),
                description: get(desc_i),
                valid_range: get(range_i),
                default_value: get(def_i),
                sample_values: None,
                source: Some(source.clone()),
            };
            if upsert_on(&tx, &mut keys, entry)?.1 {
                inserted += 1;
            } else {
                updated += 1;
            }
        }
        tx.commit()?;
        Ok(TelecomLibImportSummary {
            total_rows: data.rows.len() as u64,
            inserted,
            updated,
            skipped,
            mapping: map.clone(),
            duration_ms: elapsed_ms(start),
        })
    })
}

/// Column statistics gathered for auto-generation.
struct ColumnStats {
    distinct: i64,
    nulls: i64,
    non_null: i64,
    numeric_count: i64,
    min: Option<f64>,
    max: Option<f64>,
    samples: Vec<String>,
}

fn fmt_num(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

fn column_stats(
    conn: &Connection,
    table: &str,
    column: &str,
    numeric: bool,
) -> EngineResult<ColumnStats> {
    let c = quote_ident(column);
    let t = quote_ident(table);
    let num_expr = if numeric {
        format!("CAST({c} AS DOUBLE)")
    } else {
        format!("TRY_CAST(CAST({c} AS VARCHAR) AS DOUBLE)")
    };
    let (distinct, nulls, non_null, numeric_count, min, max) = conn.query_row(
        &format!(
            "SELECT count(DISTINCT {c}), count(*) - count({c}), count({c}), count({num_expr}),
                    min({num_expr}), max({num_expr})
               FROM {t}"
        ),
        [],
        |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, Option<f64>>(4)?,
                r.get::<_, Option<f64>>(5)?,
            ))
        },
    )?;
    let mut stmt = conn.prepare(&format!(
        "SELECT CAST({c} AS VARCHAR) AS v, count(*) AS n FROM {t}
          WHERE {c} IS NOT NULL GROUP BY 1 ORDER BY n DESC, v LIMIT 5"
    ))?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    let samples = rows.collect::<Result<Vec<_>, _>>()?;
    Ok(ColumnStats {
        distinct,
        nulls,
        non_null,
        numeric_count,
        min,
        max,
        samples,
    })
}

/// Build library entries from every loaded MO table: DuckDB type, distinct
/// count, min/max (numeric) and the top-5 sample values per column.
///
/// Existing auto-generated entries are refreshed; manually curated entries
/// only get missing fields filled in.
pub fn autogenerate_telecomlib(
    ws: &WorkspaceManager,
    vendor: Option<&str>,
    technology: Option<&str>,
) -> EngineResult<AutoGenSummary> {
    let start = Instant::now();
    let vendor = opt(vendor);
    let technology = opt(technology);
    ws.with_conn(|conn| {
        let catalog: HashMap<String, crate::ingest::DatasetInfo> = datasets_on(conn)?
            .into_iter()
            .map(|d| (d.table_name.clone(), d))
            .collect();
        let tables: Vec<String> = list_tables_on(conn)?
            .into_iter()
            .filter(|t| t.table_type == "table")
            .map(|t| t.name)
            .collect();
        let tx = conn.transaction()?;
        let mut keys = load_keys(&tx)?;
        let mut summary = AutoGenSummary {
            tables_scanned: 0,
            columns_scanned: 0,
            inserted: 0,
            updated: 0,
            tables: Vec::new(),
            duration_ms: 0,
        };
        for table in &tables {
            let ds = catalog.get(table);
            let mo_name = ds
                .map(|d| d.mo_name.clone())
                .unwrap_or_else(|| table.clone());
            let ent_vendor = vendor.clone().or_else(|| ds.and_then(|d| d.vendor.clone()));
            let total_rows = query_count(
                &tx,
                &format!("SELECT count(*) FROM {}", quote_ident(table)),
                [],
            )?;
            for col in table_columns(&tx, table)? {
                let numeric = is_numeric_type(&col.data_type);
                let st = column_stats(&tx, table, &col.name, numeric)?;
                let all_numeric = st.non_null > 0 && st.numeric_count == st.non_null;
                let valid_range = match (all_numeric, st.min, st.max) {
                    (true, Some(a), Some(b)) => Some(format!("{}..{}", fmt_num(a), fmt_num(b))),
                    _ => None,
                };
                let data_type = if !numeric && all_numeric {
                    format!("{} (numeric values)", col.data_type)
                } else {
                    col.data_type.clone()
                };
                let description = format!(
                    "Auto-generated from table '{table}': {} rows, {} distinct values, {} nulls",
                    total_rows, st.distinct, st.nulls
                );
                let sample_values = (!st.samples.is_empty()).then(|| st.samples.join(", "));
                let key = key_of(
                    ent_vendor.as_deref(),
                    technology.as_deref(),
                    &mo_name,
                    &col.name,
                );
                let existing = keys.get(&key).cloned();
                let entry = match existing {
                    Some((id, src)) if src.as_deref() != Some(AUTO_SOURCE) => {
                        // Curated entry: keep user values, fill blanks.
                        let mut stmt = tx.prepare(&format!(
                            "SELECT {COLS} FROM _azimuth_telecomlib WHERE id = ?"
                        ))?;
                        let mut cur = stmt
                            .query_map(params![id], map_entry)?
                            .next()
                            .transpose()?
                            .unwrap_or_default();
                        cur.data_type = cur.data_type.or(Some(data_type));
                        cur.valid_range = cur.valid_range.or(valid_range);
                        cur.description = cur.description.or(Some(description));
                        cur.sample_values = sample_values.or(cur.sample_values);
                        cur
                    }
                    other => TelecomLibEntry {
                        id: other.map(|(id, _)| id).unwrap_or_default(),
                        vendor: ent_vendor.clone(),
                        technology: technology.clone(),
                        mo_name: mo_name.clone(),
                        param_name: col.name.clone(),
                        data_type: Some(data_type),
                        description: Some(description),
                        valid_range,
                        default_value: None,
                        sample_values,
                        source: Some(AUTO_SOURCE.into()),
                    },
                };
                if upsert_on(&tx, &mut keys, entry)?.1 {
                    summary.inserted += 1;
                } else {
                    summary.updated += 1;
                }
                summary.columns_scanned += 1;
            }
            summary.tables_scanned += 1;
            summary.tables.push(table.clone());
        }
        tx.commit()?;
        summary.duration_ms = elapsed_ms(start);
        Ok(summary)
    })
}

const EXPORT_HEADERS: [&str; 11] = [
    "id",
    "vendor",
    "technology",
    "mo_name",
    "param_name",
    "data_type",
    "description",
    "valid_range",
    "default_value",
    "sample_values",
    "source",
];

fn entry_fields(e: &TelecomLibEntry) -> [String; 11] {
    let o = |v: &Option<String>| v.clone().unwrap_or_default();
    [
        e.id.clone(),
        o(&e.vendor),
        o(&e.technology),
        e.mo_name.clone(),
        e.param_name.clone(),
        o(&e.data_type),
        o(&e.description),
        o(&e.valid_range),
        o(&e.default_value),
        o(&e.sample_values),
        o(&e.source),
    ]
}

/// Export the whole library to CSV or XLSX.
pub fn export_telecomlib(
    ws: &WorkspaceManager,
    path: &Path,
    format: ExportFormat,
) -> EngineResult<ExportSummary> {
    let start = Instant::now();
    ensure_parent_dir(path)?;
    let entries: Vec<TelecomLibEntry> = ws.with_conn(|conn| {
        let mut stmt = conn.prepare(&format!(
            "SELECT {COLS} FROM _azimuth_telecomlib
              ORDER BY lower(coalesce(vendor, '')), lower(coalesce(technology, '')), lower(mo_name), lower(param_name)"
        ))?;
        let rows = stmt.query_map([], map_entry)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })?;
    match format {
        ExportFormat::Csv => {
            let mut w = csv::Writer::from_path(path)
                .map_err(|e| EngineError::Other(format!("CSV write error: {e}")))?;
            let err = |e: csv::Error| EngineError::Other(format!("CSV write error: {e}"));
            w.write_record(EXPORT_HEADERS).map_err(err)?;
            for e in &entries {
                w.write_record(entry_fields(e)).map_err(err)?;
            }
            w.flush().map_err(|e| EngineError::io(path, e))?;
        }
        ExportFormat::Xlsx => {
            let mut wb = Workbook::new();
            let sheet = wb.add_worksheet();
            sheet.set_name("TelecomLib").map_err(xlsx_err)?;
            let headers: Vec<String> = EXPORT_HEADERS.iter().map(|s| s.to_string()).collect();
            write_header_row(sheet, &headers, &header_format())?;
            for (r, e) in entries.iter().enumerate() {
                for (c, v) in entry_fields(e).iter().enumerate() {
                    write_text_cell(sheet, (r + 1) as u32, c as u16, v)?;
                }
            }
            crate::sql_util::finish_table_sheet(sheet, entries.len() as u32, headers.len() as u16)?;
            wb.save(path).map_err(xlsx_err)?;
        }
    }
    Ok(ExportSummary::new(
        path,
        match format {
            ExportFormat::Csv => "csv",
            ExportFormat::Xlsx => "xlsx",
        },
        entries.len() as u64,
        false,
        start,
    ))
}
