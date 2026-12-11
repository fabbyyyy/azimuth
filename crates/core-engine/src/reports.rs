//! Saved reports (table, chart and composite dashboards) organised in
//! categories.

use std::collections::HashSet;
use std::path::Path;
use std::time::Instant;

use chrono::{DateTime, NaiveDateTime, Utc};
use duckdb::{params, Connection, OptionalExt};
use rust_xlsxwriter::Workbook;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as Json};

use crate::error::{EngineError, EngineResult};
use crate::sql_studio::{
    csv_file_writer, export_sql_on, run_sql_on, write_csv_section, SqlExportFormat, SqlQueryResult,
};
use crate::sql_util::{
    elapsed_ms, ensure_parent_dir, excel_sheet_name, new_id, now_naive, utc,
    write_json_table_sheet, xlsx_err, ExportSummary,
};
use crate::workspace::WorkspaceManager;

/// Default row cap when running reports.
pub const DEFAULT_REPORT_ROWS: usize = 5000;

/// A report category (folder).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReportCategory {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub sort_order: i32,
    pub created_at: DateTime<Utc>,
    /// Number of reports directly in this category.
    pub report_count: i64,
}

/// Kind of report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportType {
    #[default]
    Table,
    Chart,
    Composite,
}

impl ReportType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Table => "table",
            Self::Chart => "chart",
            Self::Composite => "composite",
        }
    }
}

impl std::str::FromStr for ReportType {
    type Err = EngineError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "table" => Ok(Self::Table),
            "chart" => Ok(Self::Chart),
            "composite" | "dashboard" => Ok(Self::Composite),
            other => Err(EngineError::InvalidInput(format!(
                "unknown report type '{other}'"
            ))),
        }
    }
}

/// Chart kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartType {
    #[default]
    Bar,
    Line,
    Area,
    Pie,
    Scatter,
}

/// Chart configuration.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ChartConfig {
    pub chart_type: ChartType,
    pub x_column: String,
    pub y_columns: Vec<String>,
    pub series_column: Option<String>,
    pub title: Option<String>,
    pub stacked: bool,
}

/// Table report configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TableReportConfig {
    pub page_size: u32,
    /// Visible columns in order (all when empty).
    pub columns: Vec<String>,
    /// Display labels keyed by column name.
    pub column_labels: std::collections::BTreeMap<String, String>,
}

impl Default for TableReportConfig {
    fn default() -> Self {
        Self {
            page_size: 100,
            columns: Vec::new(),
            column_labels: Default::default(),
        }
    }
}

/// Dashboard widget kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetKind {
    Kpi,
    Chart,
    Table,
}

/// Widget position in a 12-column grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GridLayout {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Default for GridLayout {
    fn default() -> Self {
        Self {
            x: 0,
            y: 0,
            w: 6,
            h: 4,
        }
    }
}

/// A dashboard widget.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DashboardWidget {
    pub id: String,
    pub title: String,
    pub kind: WidgetKind,
    pub sql_query: String,
    #[serde(default)]
    pub grid: GridLayout,
    #[serde(default)]
    pub chart: Option<ChartConfig>,
    /// Optional unit/suffix for KPI widgets.
    #[serde(default)]
    pub unit: Option<String>,
}

/// A saved report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub id: String,
    pub category_id: Option<String>,
    pub name: String,
    pub report_type: ReportType,
    pub description: Option<String>,
    pub sql_query: String,
    pub config: Json,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Input for creating/updating a report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReportInput {
    #[serde(default)]
    pub category_id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub report_type: ReportType,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub sql_query: String,
    /// `TableReportConfig`, `ChartConfig` or `{ "widgets": [...] }` / `[...]`.
    #[serde(default)]
    pub config: Json,
}

/// Result of one widget.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WidgetResult {
    pub id: String,
    pub title: String,
    pub kind: WidgetKind,
    pub grid: GridLayout,
    pub chart: Option<ChartConfig>,
    pub unit: Option<String>,
    pub result: Option<SqlQueryResult>,
    /// First cell of the result (KPI widgets).
    pub kpi_value: Option<Json>,
    pub error: Option<String>,
}

/// Result of running a report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReportRunResult {
    pub report_id: String,
    pub report_name: String,
    pub report_type: ReportType,
    pub duration_ms: u64,
    /// Table/chart result.
    pub result: Option<SqlQueryResult>,
    pub table_config: Option<TableReportConfig>,
    pub chart: Option<ChartConfig>,
    /// Composite widgets, in layout order.
    pub widgets: Vec<WidgetResult>,
}

fn opt(s: Option<&str>) -> Option<String> {
    s.map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

// ---------------------------------------------------------------------------
// Categories
// ---------------------------------------------------------------------------

/// All categories ordered by `sort_order`, then name.
pub fn list_categories(ws: &WorkspaceManager) -> EngineResult<Vec<ReportCategory>> {
    ws.with_conn(|conn| {
        let mut stmt = conn.prepare(
            "SELECT c.id, c.name, c.parent_id, c.sort_order, c.created_at,
                    (SELECT count(*) FROM _azimuth_reports r WHERE r.category_id = c.id)
               FROM _azimuth_report_categories c
              ORDER BY c.sort_order, lower(c.name)",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(ReportCategory {
                id: r.get(0)?,
                name: r.get(1)?,
                parent_id: r.get(2)?,
                sort_order: r.get(3)?,
                created_at: utc(r.get::<_, NaiveDateTime>(4)?),
                report_count: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
}

fn category_exists(conn: &Connection, id: &str) -> EngineResult<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM _azimuth_report_categories WHERE id = ?",
            params![id],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Create a category (optionally nested under `parent_id`).
pub fn create_category(
    ws: &WorkspaceManager,
    name: &str,
    parent_id: Option<&str>,
) -> EngineResult<ReportCategory> {
    let name = name.trim();
    if name.is_empty() {
        return Err(EngineError::InvalidInput(
            "category name cannot be empty".into(),
        ));
    }
    let parent_id = opt(parent_id);
    ws.with_conn(|conn| {
        if let Some(p) = &parent_id {
            if !category_exists(conn, p)? {
                return Err(EngineError::InvalidInput(format!(
                    "parent category '{p}' not found"
                )));
            }
        }
        let sort_order: i32 = conn.query_row(
            "SELECT coalesce(max(sort_order) + 1, 0)::INTEGER FROM _azimuth_report_categories",
            [],
            |r| r.get(0),
        )?;
        let id = new_id();
        let now = now_naive();
        conn.execute(
            "INSERT INTO _azimuth_report_categories (id, name, parent_id, sort_order, created_at)
             VALUES (?, ?, ?, ?, ?)",
            params![id, name, parent_id, sort_order, now],
        )?;
        Ok(ReportCategory {
            id,
            name: name.to_string(),
            parent_id,
            sort_order,
            created_at: utc(now),
            report_count: 0,
        })
    })
}

/// Rename a category.
pub fn rename_category(ws: &WorkspaceManager, id: &str, name: &str) -> EngineResult<()> {
    let name = name.trim();
    if name.is_empty() {
        return Err(EngineError::InvalidInput(
            "category name cannot be empty".into(),
        ));
    }
    ws.with_conn(|conn| {
        let n = conn.execute(
            "UPDATE _azimuth_report_categories SET name = ? WHERE id = ?",
            params![name, id],
        )?;
        if n == 0 {
            return Err(EngineError::InvalidInput(format!(
                "category '{id}' not found"
            )));
        }
        Ok(())
    })
}

/// Delete a category. Its reports become uncategorized and its child
/// categories move to the deleted category's parent.
pub fn delete_category(ws: &WorkspaceManager, id: &str) -> EngineResult<()> {
    ws.with_conn(|conn| {
        let parent: Option<Option<String>> = conn
            .query_row(
                "SELECT parent_id FROM _azimuth_report_categories WHERE id = ?",
                params![id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(parent) = parent else {
            return Err(EngineError::InvalidInput(format!(
                "category '{id}' not found"
            )));
        };
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE _azimuth_reports SET category_id = NULL WHERE category_id = ?",
            params![id],
        )?;
        tx.execute(
            "UPDATE _azimuth_report_categories SET parent_id = ? WHERE parent_id = ?",
            params![parent, id],
        )?;
        tx.execute(
            "DELETE FROM _azimuth_report_categories WHERE id = ?",
            params![id],
        )?;
        tx.commit()?;
        Ok(())
    })
}

// ---------------------------------------------------------------------------
// Reports
// ---------------------------------------------------------------------------

/// Parse the widgets of a composite config (`[...]` or `{ "widgets": [...] }`).
pub fn parse_widgets(config: &Json) -> EngineResult<Vec<DashboardWidget>> {
    let arr = match config {
        Json::Array(_) => config.clone(),
        Json::Object(o) => o.get("widgets").cloned().unwrap_or(Json::Array(vec![])),
        Json::Null => Json::Array(vec![]),
        _ => {
            return Err(EngineError::InvalidInput(
                "composite config must be a widget array".into(),
            ))
        }
    };
    let widgets: Vec<DashboardWidget> = serde_json::from_value(arr)
        .map_err(|e| EngineError::InvalidInput(format!("invalid dashboard widgets: {e}")))?;
    let mut ids = HashSet::new();
    for w in &widgets {
        if w.id.trim().is_empty() {
            return Err(EngineError::InvalidInput("every widget needs an id".into()));
        }
        if !ids.insert(w.id.clone()) {
            return Err(EngineError::InvalidInput(format!(
                "duplicate widget id '{}'",
                w.id
            )));
        }
        if w.sql_query.trim().is_empty() {
            return Err(EngineError::InvalidInput(format!(
                "widget '{}' has no SQL query",
                w.id
            )));
        }
        if w.kind == WidgetKind::Chart {
            validate_chart(w.chart.as_ref().ok_or_else(|| {
                EngineError::InvalidInput(format!("chart widget '{}' needs a chart config", w.id))
            })?)?;
        }
    }
    Ok(widgets)
}

fn validate_chart(c: &ChartConfig) -> EngineResult<()> {
    if c.x_column.trim().is_empty() {
        return Err(EngineError::InvalidInput(
            "chart x_column is required".into(),
        ));
    }
    if c.y_columns.iter().all(|y| y.trim().is_empty()) {
        return Err(EngineError::InvalidInput(
            "chart needs at least one y column".into(),
        ));
    }
    Ok(())
}

fn parse_chart(config: &Json) -> EngineResult<ChartConfig> {
    let c: ChartConfig = serde_json::from_value(config.clone())
        .map_err(|e| EngineError::InvalidInput(format!("invalid chart config: {e}")))?;
    validate_chart(&c)?;
    Ok(c)
}

fn parse_table_config(config: &Json) -> EngineResult<TableReportConfig> {
    if config.is_null() {
        return Ok(TableReportConfig::default());
    }
    serde_json::from_value(config.clone())
        .map_err(|e| EngineError::InvalidInput(format!("invalid table config: {e}")))
}

/// Validate and normalize a report input. Returns the canonical config JSON.
fn validate_input(input: &ReportInput) -> EngineResult<Json> {
    if input.name.trim().is_empty() {
        return Err(EngineError::InvalidInput(
            "report name cannot be empty".into(),
        ));
    }
    match input.report_type {
        ReportType::Table => {
            if input.sql_query.trim().is_empty() {
                return Err(EngineError::InvalidInput(
                    "table report needs a SQL query".into(),
                ));
            }
            Ok(serde_json::to_value(parse_table_config(&input.config)?)?)
        }
        ReportType::Chart => {
            if input.sql_query.trim().is_empty() {
                return Err(EngineError::InvalidInput(
                    "chart report needs a SQL query".into(),
                ));
            }
            Ok(serde_json::to_value(parse_chart(&input.config)?)?)
        }
        ReportType::Composite => {
            let widgets = parse_widgets(&input.config)?;
            Ok(json!({ "widgets": widgets }))
        }
    }
}

type ReportRow = (
    String,
    Option<String>,
    String,
    String,
    Option<String>,
    String,
    String,
    NaiveDateTime,
    NaiveDateTime,
);

fn row_to_report(r: ReportRow) -> Report {
    let (id, category_id, name, rtype, description, sql_query, config, created, updated) = r;
    Report {
        id,
        category_id,
        name,
        report_type: rtype.parse().unwrap_or_default(),
        description,
        sql_query,
        config: serde_json::from_str(&config).unwrap_or(Json::Null),
        created_at: utc(created),
        updated_at: utc(updated),
    }
}

const REPORT_COLS: &str =
    "id, category_id, name, report_type, description, sql_query, config_json, created_at, updated_at";

fn map_report(r: &duckdb::Row<'_>) -> duckdb::Result<ReportRow> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
        r.get(6)?,
        r.get(7)?,
        r.get(8)?,
    ))
}

/// Reports, optionally restricted to one category (`Some("")` = uncategorized).
pub fn list_reports(ws: &WorkspaceManager, category_id: Option<&str>) -> EngineResult<Vec<Report>> {
    ws.with_conn(|conn| {
        let rows: Vec<ReportRow> = match category_id {
            Some("") => {
                let mut stmt = conn.prepare(&format!(
                    "SELECT {REPORT_COLS} FROM _azimuth_reports WHERE category_id IS NULL ORDER BY lower(name)"
                ))?;
                let rows = stmt.query_map([], map_report)?;
                rows.collect::<Result<_, _>>()?
            }
            Some(c) => {
                let mut stmt = conn.prepare(&format!(
                    "SELECT {REPORT_COLS} FROM _azimuth_reports WHERE category_id = ? ORDER BY lower(name)"
                ))?;
                let rows = stmt.query_map(params![c], map_report)?;
                rows.collect::<Result<_, _>>()?
            }
            None => {
                let mut stmt = conn.prepare(&format!(
                    "SELECT {REPORT_COLS} FROM _azimuth_reports ORDER BY lower(name)"
                ))?;
                let rows = stmt.query_map([], map_report)?;
                rows.collect::<Result<_, _>>()?
            }
        };
        Ok(rows.into_iter().map(row_to_report).collect())
    })
}

fn get_report_on(conn: &Connection, id: &str) -> EngineResult<Report> {
    conn.query_row(
        &format!("SELECT {REPORT_COLS} FROM _azimuth_reports WHERE id = ?"),
        params![id],
        map_report,
    )
    .optional()?
    .map(row_to_report)
    .ok_or_else(|| EngineError::InvalidInput(format!("report '{id}' not found")))
}

/// One report by id.
pub fn get_report(ws: &WorkspaceManager, id: &str) -> EngineResult<Report> {
    ws.with_conn(|conn| get_report_on(conn, id))
}

/// Create a report.
pub fn create_report(ws: &WorkspaceManager, input: ReportInput) -> EngineResult<Report> {
    let config = validate_input(&input)?;
    let category_id = opt(input.category_id.as_deref());
    ws.with_conn(|conn| {
        if let Some(c) = &category_id {
            if !category_exists(conn, c)? {
                return Err(EngineError::InvalidInput(format!("category '{c}' not found")));
            }
        }
        let id = new_id();
        let now = now_naive();
        conn.execute(
            "INSERT INTO _azimuth_reports
               (id, category_id, name, report_type, description, sql_query, config_json, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                id,
                category_id,
                input.name.trim(),
                input.report_type.as_str(),
                opt(input.description.as_deref()),
                input.sql_query,
                serde_json::to_string(&config)?,
                now,
                now,
            ],
        )?;
        get_report_on(conn, &id)
    })
}

/// Replace a report's definition.
pub fn update_report(ws: &WorkspaceManager, id: &str, input: ReportInput) -> EngineResult<Report> {
    let config = validate_input(&input)?;
    let category_id = opt(input.category_id.as_deref());
    ws.with_conn(|conn| {
        if let Some(c) = &category_id {
            if !category_exists(conn, c)? {
                return Err(EngineError::InvalidInput(format!(
                    "category '{c}' not found"
                )));
            }
        }
        let n = conn.execute(
            "UPDATE _azimuth_reports
                SET category_id = ?, name = ?, report_type = ?, description = ?, sql_query = ?,
                    config_json = ?, updated_at = ?
              WHERE id = ?",
            params![
                category_id,
                input.name.trim(),
                input.report_type.as_str(),
                opt(input.description.as_deref()),
                input.sql_query,
                serde_json::to_string(&config)?,
                now_naive(),
                id,
            ],
        )?;
        if n == 0 {
            return Err(EngineError::InvalidInput(format!(
                "report '{id}' not found"
            )));
        }
        get_report_on(conn, id)
    })
}

/// Delete a report.
pub fn delete_report(ws: &WorkspaceManager, id: &str) -> EngineResult<()> {
    ws.with_conn(|conn| {
        let n = conn.execute("DELETE FROM _azimuth_reports WHERE id = ?", params![id])?;
        if n == 0 {
            return Err(EngineError::InvalidInput(format!(
                "report '{id}' not found"
            )));
        }
        Ok(())
    })
}

fn run_widget(conn: &Connection, w: &DashboardWidget, max_rows: usize) -> WidgetResult {
    let rows = if w.kind == WidgetKind::Kpi {
        1
    } else {
        max_rows
    };
    let (result, error) = match run_sql_on(conn, &w.sql_query, rows) {
        Ok(r) => (Some(r), None),
        Err(e) => (None, Some(e.to_string())),
    };
    let kpi_value = if w.kind == WidgetKind::Kpi {
        result
            .as_ref()
            .and_then(|r| r.rows.first())
            .and_then(|row| row.first())
            .cloned()
    } else {
        None
    };
    WidgetResult {
        id: w.id.clone(),
        title: w.title.clone(),
        kind: w.kind,
        grid: w.grid,
        chart: w.chart.clone(),
        unit: w.unit.clone(),
        result,
        kpi_value,
        error,
    }
}

fn run_report_on(
    conn: &Connection,
    report: &Report,
    max_rows: usize,
) -> EngineResult<ReportRunResult> {
    let start = Instant::now();
    let max_rows = if max_rows == 0 {
        DEFAULT_REPORT_ROWS
    } else {
        max_rows
    };
    let mut out = ReportRunResult {
        report_id: report.id.clone(),
        report_name: report.name.clone(),
        report_type: report.report_type,
        duration_ms: 0,
        result: None,
        table_config: None,
        chart: None,
        widgets: Vec::new(),
    };
    match report.report_type {
        ReportType::Table => {
            out.table_config = Some(parse_table_config(&report.config)?);
            out.result = Some(run_sql_on(conn, &report.sql_query, max_rows)?);
        }
        ReportType::Chart => {
            out.chart = Some(parse_chart(&report.config)?);
            out.result = Some(run_sql_on(conn, &report.sql_query, max_rows)?);
        }
        ReportType::Composite => {
            let mut widgets = parse_widgets(&report.config)?;
            widgets.sort_by_key(|w| (w.grid.y, w.grid.x));
            out.widgets = widgets
                .iter()
                .map(|w| run_widget(conn, w, max_rows))
                .collect();
        }
    }
    out.duration_ms = elapsed_ms(start);
    Ok(out)
}

/// Execute a report. Composite reports run every widget query and return all
/// widget results (widget errors are reported per widget).
pub fn run_report(
    ws: &WorkspaceManager,
    report_id: &str,
    max_rows: usize,
) -> EngineResult<ReportRunResult> {
    ws.with_conn(|conn| {
        let report = get_report_on(conn, report_id)?;
        run_report_on(conn, &report, max_rows)
    })
}

/// Export a report. Table/chart reports export their full query result in any
/// format; composite reports export one sheet per widget (XLSX), titled
/// sections (CSV) or the full structured payload (JSON).
pub fn export_report(
    ws: &WorkspaceManager,
    report_id: &str,
    output_path: &Path,
    format: SqlExportFormat,
) -> EngineResult<ExportSummary> {
    ws.with_conn(|conn| {
        let report = get_report_on(conn, report_id)?;
        if report.report_type != ReportType::Composite {
            return export_sql_on(conn, &report.sql_query, output_path, format, &report.name);
        }
        let start = Instant::now();
        ensure_parent_dir(output_path)?;
        let run = run_report_on(conn, &report, crate::sql_util::EXCEL_MAX_DATA_ROWS)?;
        let total: u64 = run
            .widgets
            .iter()
            .map(|w| w.result.as_ref().map(|r| r.row_count as u64).unwrap_or(0))
            .sum();
        match format {
            SqlExportFormat::Json => {
                let f = std::fs::File::create(output_path).map_err(|e| EngineError::io(output_path, e))?;
                let mut bw = std::io::BufWriter::new(f);
                serde_json::to_writer_pretty(&mut bw, &run)?;
                // Flush explicitly: `BufWriter::drop` swallows write errors.
                std::io::Write::flush(&mut bw).map_err(|e| EngineError::io(output_path, e))?;
            }
            SqlExportFormat::Csv => {
                let mut w = csv_file_writer(output_path)?;
                for (i, widget) in run.widgets.iter().enumerate() {
                    if i > 0 {
                        w.write_record([""]).map_err(|e| EngineError::Other(e.to_string()))?;
                    }
                    match &widget.result {
                        Some(r) => write_csv_section(&mut w, Some(&widget.title), r)?,
                        None => w
                            .write_record([
                                widget.title.as_str(),
                                widget.error.as_deref().unwrap_or("no result"),
                            ])
                            .map_err(|e| EngineError::Other(e.to_string()))?,
                    }
                }
                w.flush().map_err(|e| EngineError::io(output_path, e))?;
            }
            SqlExportFormat::Xlsx => {
                let mut wb = Workbook::new();
                let mut used = HashSet::new();
                for widget in &run.widgets {
                    let sheet = wb.add_worksheet();
                    sheet.set_name(excel_sheet_name(&widget.title, &mut used)).map_err(xlsx_err)?;
                    match &widget.result {
                        Some(r) => {
                            let headers: Vec<String> = r.columns.iter().map(|c| c.name.clone()).collect();
                            write_json_table_sheet(sheet, &headers, &r.rows)?;
                        }
                        None => {
                            sheet
                                .write_string(0, 0, widget.error.as_deref().unwrap_or("no result"))
                                .map_err(xlsx_err)?;
                        }
                    }
                }
                if run.widgets.is_empty() {
                    wb.add_worksheet().set_name("Dashboard").map_err(xlsx_err)?;
                }
                wb.save(output_path).map_err(xlsx_err)?;
            }
            SqlExportFormat::Parquet => {
                return Err(EngineError::InvalidInput(
                    "composite dashboards cannot be exported to a single Parquet file; use xlsx, csv or json".into(),
                ))
            }
        }
        Ok(ExportSummary::new(output_path, format.as_str(), total, false, start))
    })
}
