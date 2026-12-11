//! Network baseline audit (rule sets evaluated against MO tables) and
//! snapshot diff between two tables.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::time::Instant;

use chrono::{DateTime, NaiveDateTime, Utc};
use duckdb::{params, Connection, OptionalExt};
use rust_xlsxwriter::{Color, Format, Workbook, Worksheet};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::error::{EngineError, EngineResult};
use crate::ingest::datasets_on;
use crate::sql_util::{
    detect_key_columns, elapsed_ms, ensure_parent_dir, find_column, find_header, header_format,
    header_index, json_to_text, label_format, new_id, now_naive, number_literal, parse_number,
    query_count, query_to_json, quote_ident, quote_literal, read_tabular_file, require_table,
    resolve_table_name, sanitize_table_name, utc, write_header_row, write_json_cell,
    write_text_cell, xlsx_err, ColumnInfo, EXCEL_MAX_DATA_ROWS,
};
use crate::workspace::WorkspaceManager;

/// Default cap on returned discrepancies / diff rows.
pub const DEFAULT_MAX_DETAIL_ROWS: usize = 100_000;

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

/// A baseline rule set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BaselineSet {
    pub id: String,
    pub name: String,
    pub vendor: Option<String>,
    pub description: Option<String>,
    pub created_at: DateTime<Utc>,
    pub rule_count: i64,
}

/// A rule: `param_name <operator> expected_value` on every row of `mo_name`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BaselineRule {
    /// Empty when creating.
    pub id: String,
    pub set_id: String,
    pub mo_name: String,
    pub param_name: String,
    pub operator: String,
    pub expected_value: Option<String>,
    /// `critical`, `warning` or `info`.
    pub severity: String,
    /// Optional SQL predicate restricting checked rows.
    pub filter_expr: Option<String>,
    pub description: Option<String>,
}

/// Rule operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleOperator {
    Eq,
    Neq,
    Gt,
    Gte,
    Lt,
    Lte,
    In,
    NotIn,
    Range,
    Regex,
    Contains,
    NotNull,
}

impl RuleOperator {
    pub fn parse(raw: &str) -> EngineResult<Self> {
        let s = raw.trim().to_ascii_lowercase().replace([' ', '-'], "_");
        Ok(match s.as_str() {
            "eq" | "=" | "==" | "equals" => Self::Eq,
            "neq" | "!=" | "<>" | "ne" | "not_equals" => Self::Neq,
            "gt" | ">" => Self::Gt,
            "gte" | ">=" | "ge" => Self::Gte,
            "lt" | "<" => Self::Lt,
            "lte" | "<=" | "le" => Self::Lte,
            "in" => Self::In,
            "not_in" | "notin" | "nin" => Self::NotIn,
            "range" | "between" => Self::Range,
            "regex" | "regexp" | "matches" | "~" => Self::Regex,
            "contains" | "like" => Self::Contains,
            "not_null" | "notnull" | "is_not_null" | "exists" | "present" => Self::NotNull,
            _ => {
                return Err(EngineError::InvalidInput(format!(
                    "unknown rule operator '{raw}'"
                )))
            }
        })
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Eq => "eq",
            Self::Neq => "neq",
            Self::Gt => "gt",
            Self::Gte => "gte",
            Self::Lt => "lt",
            Self::Lte => "lte",
            Self::In => "in",
            Self::NotIn => "not_in",
            Self::Range => "range",
            Self::Regex => "regex",
            Self::Contains => "contains",
            Self::NotNull => "not_null",
        }
    }
}

/// Normalize a severity string to `critical` / `warning` / `info`.
pub fn normalize_severity(raw: &str) -> EngineResult<String> {
    let s = raw.trim().to_ascii_lowercase();
    Ok(match s.as_str() {
        "" | "warning" | "warn" | "major" | "medium" => "warning",
        "critical" | "crit" | "high" | "error" => "critical",
        "info" | "information" | "low" | "minor" => "info",
        _ => {
            return Err(EngineError::InvalidInput(format!(
                "unknown severity '{raw}'"
            )))
        }
    }
    .to_string())
}

/// Audit request.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BaselineAuditRequest {
    pub set_id: String,
    /// Resolve MO tables of this snapshot.
    pub snapshot_tag: Option<String>,
    /// Explicit MO name → table mapping.
    pub table_overrides: BTreeMap<String, String>,
    /// Columns used as row key in discrepancies (auto-detected when empty).
    pub key_columns: Vec<String>,
    pub max_discrepancies: Option<usize>,
}

/// Counts per severity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SeverityCounts {
    pub critical: u64,
    pub warning: u64,
    pub info: u64,
}

impl SeverityCounts {
    fn add(&mut self, severity: &str, n: u64) {
        match severity {
            "critical" => self.critical += n,
            "info" => self.info += n,
            _ => self.warning += n,
        }
    }
}

/// Per-MO breakdown.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MoAuditSummary {
    pub mo_name: String,
    pub table_name: Option<String>,
    pub rules: u64,
    pub passed: u64,
    pub failed: u64,
    pub skipped: u64,
    pub discrepancies: u64,
}

/// Audit summary.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AuditSummary {
    pub total_rules: u64,
    pub evaluated_rules: u64,
    pub passed_rules: u64,
    pub failed_rules: u64,
    pub skipped_rules: u64,
    /// Rules skipped because the MO table was not found.
    pub missing_mo_rules: u64,
    pub total_checked_rows: u64,
    pub total_discrepancies: u64,
    /// Failing rules per severity.
    pub failed_rules_by_severity: SeverityCounts,
    /// Discrepancies per severity.
    pub discrepancies_by_severity: SeverityCounts,
    pub per_mo: Vec<MoAuditSummary>,
}

/// Status of one rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleStatus {
    Passed,
    Failed,
    Skipped,
}

/// Outcome of one rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleResult {
    pub rule_id: String,
    pub mo_name: String,
    pub param_name: String,
    pub operator: String,
    pub expected_value: Option<String>,
    pub severity: String,
    pub status: RuleStatus,
    pub table_name: Option<String>,
    pub checked_rows: u64,
    pub failed_rows: u64,
    pub message: Option<String>,
}

/// One non-compliant value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Discrepancy {
    pub rule_id: String,
    pub mo_name: String,
    pub table_name: String,
    /// Row key (DN or composite key).
    pub key_id: String,
    pub param_name: String,
    pub operator: String,
    pub expected_value: Option<String>,
    pub actual_value: Option<String>,
    pub severity: String,
    pub description: Option<String>,
}

/// Full audit report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaselineAuditReport {
    pub set_id: String,
    pub set_name: String,
    pub snapshot_tag: Option<String>,
    pub executed_at: DateTime<Utc>,
    pub duration_ms: u64,
    pub summary: AuditSummary,
    pub rule_results: Vec<RuleResult>,
    pub discrepancies: Vec<Discrepancy>,
    /// More discrepancies exist than were returned.
    pub truncated: bool,
}

/// Snapshot diff request.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SnapshotDiffRequest {
    /// Older snapshot.
    pub left_table: String,
    /// Newer snapshot.
    pub right_table: String,
    /// Join keys (auto-detected when empty).
    pub key_columns: Vec<String>,
    /// Columns to compare (all shared non-key columns when empty).
    pub compare_columns: Vec<String>,
    pub ignore_columns: Vec<String>,
    /// Cap on returned added/removed rows and cell changes (each).
    pub max_rows: Option<usize>,
}

/// A row present on one side only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiffRow {
    pub key: String,
    /// Values in the order of the side's column list.
    pub values: Vec<Json>,
}

/// One changed cell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellChange {
    pub key: String,
    pub column: String,
    pub left_value: Option<String>,
    pub right_value: Option<String>,
}

/// Changes per column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnChangeCount {
    pub column: String,
    pub changed: u64,
}

/// Snapshot diff result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapshotDiffReport {
    pub left_table: String,
    pub right_table: String,
    pub key_columns: Vec<String>,
    pub compared_columns: Vec<String>,
    pub left_only_columns: Vec<String>,
    pub right_only_columns: Vec<String>,
    pub left_columns: Vec<String>,
    pub right_columns: Vec<String>,
    pub left_row_count: u64,
    pub right_row_count: u64,
    pub added_count: u64,
    pub removed_count: u64,
    /// Matched rows with at least one changed column.
    pub changed_count: u64,
    pub unchanged_count: u64,
    pub cell_change_count: u64,
    pub column_changes: Vec<ColumnChangeCount>,
    /// Rows only in `right_table` (values in `right_columns` order).
    pub added_rows: Vec<DiffRow>,
    /// Rows only in `left_table` (values in `left_columns` order).
    pub removed_rows: Vec<DiffRow>,
    pub cell_changes: Vec<CellChange>,
    pub truncated: bool,
    pub duration_ms: u64,
}

/// Resolved audit table: (name, columns, key columns).
type ResolvedTable = (String, Vec<ColumnInfo>, Vec<String>);
/// Diff detail: (matched rows, changed rows, per-column counts, cell changes, truncated).
type DiffDetail = (u64, u64, Vec<ColumnChangeCount>, Vec<CellChange>, bool);

fn opt(s: Option<&str>) -> Option<String> {
    s.map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

// ---------------------------------------------------------------------------
// Sets & rules CRUD
// ---------------------------------------------------------------------------

/// All rule sets with rule counts.
pub fn list_baseline_sets(ws: &WorkspaceManager) -> EngineResult<Vec<BaselineSet>> {
    ws.with_conn(|conn| {
        let mut stmt = conn.prepare(
            "SELECT s.id, s.name, s.vendor, s.description, s.created_at,
                    (SELECT count(*) FROM _azimuth_baseline_rules r WHERE r.set_id = s.id)
               FROM _azimuth_baseline_sets s ORDER BY lower(s.name)",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(BaselineSet {
                id: r.get(0)?,
                name: r.get(1)?,
                vendor: r.get(2)?,
                description: r.get(3)?,
                created_at: utc(r.get::<_, NaiveDateTime>(4)?),
                rule_count: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
}

/// Create a rule set.
pub fn create_baseline_set(
    ws: &WorkspaceManager,
    name: &str,
    vendor: Option<&str>,
    description: Option<&str>,
) -> EngineResult<BaselineSet> {
    let name = name.trim();
    if name.is_empty() {
        return Err(EngineError::InvalidInput(
            "baseline set name cannot be empty".into(),
        ));
    }
    ws.with_conn(|conn| {
        let id = new_id();
        let now = now_naive();
        conn.execute(
            "INSERT INTO _azimuth_baseline_sets (id, name, vendor, description, created_at) VALUES (?, ?, ?, ?, ?)",
            params![id, name, opt(vendor), opt(description), now],
        )?;
        Ok(BaselineSet {
            id,
            name: name.to_string(),
            vendor: opt(vendor),
            description: opt(description),
            created_at: utc(now),
            rule_count: 0,
        })
    })
}

/// Delete a rule set and all its rules.
pub fn delete_baseline_set(ws: &WorkspaceManager, set_id: &str) -> EngineResult<()> {
    ws.with_conn(|conn| {
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM _azimuth_baseline_rules WHERE set_id = ?",
            params![set_id],
        )?;
        let n = tx.execute(
            "DELETE FROM _azimuth_baseline_sets WHERE id = ?",
            params![set_id],
        )?;
        if n == 0 {
            return Err(EngineError::InvalidInput(format!(
                "baseline set '{set_id}' not found"
            )));
        }
        tx.commit()?;
        Ok(())
    })
}

fn set_name(conn: &Connection, set_id: &str) -> EngineResult<String> {
    conn.query_row(
        "SELECT name FROM _azimuth_baseline_sets WHERE id = ?",
        params![set_id],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| EngineError::InvalidInput(format!("baseline set '{set_id}' not found")))
}

fn rules_on(conn: &Connection, set_id: &str) -> EngineResult<Vec<BaselineRule>> {
    let mut stmt = conn.prepare(
        "SELECT id, set_id, mo_name, param_name, operator, expected_value, severity, filter_expr, description
           FROM _azimuth_baseline_rules WHERE set_id = ?
          ORDER BY lower(mo_name), lower(param_name), id",
    )?;
    let rows = stmt.query_map(params![set_id], |r| {
        Ok(BaselineRule {
            id: r.get(0)?,
            set_id: r.get(1)?,
            mo_name: r.get(2)?,
            param_name: r.get(3)?,
            operator: r.get(4)?,
            expected_value: r.get(5)?,
            severity: r.get(6)?,
            filter_expr: r.get(7)?,
            description: r.get(8)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

/// Rules of a set.
pub fn list_baseline_rules(ws: &WorkspaceManager, set_id: &str) -> EngineResult<Vec<BaselineRule>> {
    ws.with_conn(|conn| {
        set_name(conn, set_id)?;
        rules_on(conn, set_id)
    })
}

fn normalize_rule(mut rule: BaselineRule) -> EngineResult<BaselineRule> {
    rule.mo_name = rule.mo_name.trim().to_string();
    rule.param_name = rule.param_name.trim().to_string();
    if rule.mo_name.is_empty() || rule.param_name.is_empty() {
        return Err(EngineError::InvalidInput(
            "rule needs mo_name and param_name".into(),
        ));
    }
    let op = RuleOperator::parse(if rule.operator.trim().is_empty() {
        "eq"
    } else {
        &rule.operator
    })?;
    rule.operator = op.as_str().to_string();
    rule.severity = normalize_severity(&rule.severity)?;
    rule.expected_value = rule
        .expected_value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
    rule.filter_expr = opt(rule.filter_expr.as_deref());
    rule.description = opt(rule.description.as_deref());
    if op != RuleOperator::NotNull && rule.expected_value.is_none() {
        return Err(EngineError::InvalidInput(format!(
            "rule {}.{} ({}) needs an expected value",
            rule.mo_name, rule.param_name, rule.operator
        )));
    }
    // Validate the operator/value combination and the filter up front.
    violation_predicate("v", op, rule.expected_value.as_deref())?;
    if let Some(f) = &rule.filter_expr {
        validate_filter_expr(f)?;
    }
    Ok(rule)
}

fn upsert_rule_on(conn: &Connection, rule: BaselineRule) -> EngineResult<(BaselineRule, bool)> {
    let mut rule = normalize_rule(rule)?;
    set_name(conn, &rule.set_id)?;
    if !rule.id.trim().is_empty() {
        let n = conn.execute(
            "UPDATE _azimuth_baseline_rules
                SET set_id = ?, mo_name = ?, param_name = ?, operator = ?, expected_value = ?, severity = ?,
                    filter_expr = ?, description = ?
              WHERE id = ?",
            params![
                rule.set_id, rule.mo_name, rule.param_name, rule.operator, rule.expected_value,
                rule.severity, rule.filter_expr, rule.description, rule.id
            ],
        )?;
        if n > 0 {
            return Ok((rule, false));
        }
    } else {
        rule.id = new_id();
    }
    conn.execute(
        "INSERT INTO _azimuth_baseline_rules
           (id, set_id, mo_name, param_name, operator, expected_value, severity, filter_expr, description)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        params![
            rule.id, rule.set_id, rule.mo_name, rule.param_name, rule.operator, rule.expected_value,
            rule.severity, rule.filter_expr, rule.description
        ],
    )?;
    Ok((rule, true))
}

/// Insert (empty id) or update a rule; operator and severity are normalized.
pub fn upsert_baseline_rule(
    ws: &WorkspaceManager,
    rule: BaselineRule,
) -> EngineResult<BaselineRule> {
    ws.with_conn(|conn| Ok(upsert_rule_on(conn, rule)?.0))
}

/// Delete a rule.
pub fn delete_baseline_rule(ws: &WorkspaceManager, rule_id: &str) -> EngineResult<()> {
    ws.with_conn(|conn| {
        let n = conn.execute(
            "DELETE FROM _azimuth_baseline_rules WHERE id = ?",
            params![rule_id],
        )?;
        if n == 0 {
            return Err(EngineError::InvalidInput(format!(
                "rule '{rule_id}' not found"
            )));
        }
        Ok(())
    })
}

/// Rule import outcome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleImportSummary {
    pub total_rows: u64,
    pub imported: u64,
    pub skipped: u64,
    /// `row N: reason` for skipped rows (first 100).
    pub errors: Vec<String>,
}

/// Import rules from CSV/XLSX. Recognized headers: `mo_name`/`mo`,
/// `param_name`/`parameter`, `operator`/`op`, `expected_value`/`value`,
/// `severity`, `filter_expr`/`filter`, `description`.
pub fn import_baseline_rules_file(
    ws: &WorkspaceManager,
    set_id: &str,
    path: &Path,
) -> EngineResult<RuleImportSummary> {
    let data = read_tabular_file(path, None, None, None)?;
    let h = &data.headers;
    let col = |cands: &[&str]| find_header(h, cands).and_then(|n| header_index(h, &n));
    let mo_i = col(&[
        "moname",
        "mo",
        "moclass",
        "managedobject",
        "object",
        "table",
    ])
    .ok_or_else(|| EngineError::InvalidInput("rules file needs an 'mo_name' column".into()))?;
    let param_i =
        col(&["paramname", "parameter", "param", "attribute", "column"]).ok_or_else(|| {
            EngineError::InvalidInput("rules file needs a 'param_name' column".into())
        })?;
    let op_i = col(&["operator", "op", "condition", "comparison"]);
    let val_i = col(&[
        "expectedvalue",
        "expected",
        "value",
        "baselinevalue",
        "baseline",
        "recommendedvalue",
    ]);
    let sev_i = col(&["severity", "priority", "level"]);
    let filter_i = col(&["filterexpr", "filter", "where", "condition_sql"]);
    let desc_i = col(&["description", "desc", "comment"]);
    ws.with_conn(|conn| {
        set_name(conn, set_id)?;
        let tx = conn.transaction()?;
        let mut summary = RuleImportSummary {
            total_rows: data.rows.len() as u64,
            imported: 0,
            skipped: 0,
            errors: Vec::new(),
        };
        for (n, row) in data.rows.iter().enumerate() {
            let get = |i: Option<usize>| i.and_then(|i| row.get(i)).cloned();
            let rule = BaselineRule {
                id: String::new(),
                set_id: set_id.to_string(),
                mo_name: get(Some(mo_i)).unwrap_or_default(),
                param_name: get(Some(param_i)).unwrap_or_default(),
                operator: get(op_i).unwrap_or_else(|| "eq".into()),
                expected_value: get(val_i),
                severity: get(sev_i).unwrap_or_default(),
                filter_expr: get(filter_i),
                description: get(desc_i),
            };
            match upsert_rule_on(&tx, rule) {
                Ok(_) => summary.imported += 1,
                Err(EngineError::InvalidInput(msg)) => {
                    summary.skipped += 1;
                    if summary.errors.len() < 100 {
                        summary.errors.push(format!("row {}: {msg}", n + 2));
                    }
                }
                Err(e) => return Err(e),
            }
        }
        tx.commit()?;
        Ok(summary)
    })
}

// ---------------------------------------------------------------------------
// Rule evaluation
// ---------------------------------------------------------------------------

const FORBIDDEN_FILTER_WORDS: &[&str] = &[
    "select",
    "insert",
    "update",
    "delete",
    "drop",
    "alter",
    "create",
    "attach",
    "detach",
    "copy",
    "pragma",
    "install",
    "load",
    "export",
    "import",
    "call",
    "checkpoint",
    "vacuum",
    "commit",
    "rollback",
    "union",
    "grant",
    "truncate",
    "summarize",
    "query",
    "query_table",
    "getenv",
    "current_setting",
    "sniff_csv",
    "from",
    "table",
    "values",
    "with",
    "describe",
    "show",
    "explain",
    "pivot",
    "unpivot",
    "use",
    "set",
    "reset",
    "begin",
    "st_read",
    "read_blob",
    "read_text",
    "httpfs",
    "force",
];

/// Keywords that open a subquery when they directly follow `(`.
const SUBQUERY_STARTERS: &[&str] = &[
    "select",
    "from",
    "with",
    "table",
    "values",
    "pivot",
    "unpivot",
    "describe",
    "show",
    "summarize",
    "explain",
];

/// Reject anything but a plain boolean predicate: no statement separators,
/// comments, subqueries, DDL/DML keywords or file/table functions.
pub fn validate_filter_expr(expr: &str) -> EngineResult<()> {
    let bad = |why: &str| {
        Err(EngineError::InvalidInput(format!(
            "unsafe filter expression ({why}): {expr}"
        )))
    };
    let mut depth: i32 = 0;
    let mut word = String::new();
    let mut chars = expr.chars().peekable();
    // True right after `(` until the first token: used to reject `(FROM ...)`,
    // `(SELECT ...)` and friends with a clear message.
    let mut after_open = false;
    let check_word = |w: &mut String, after_open: &mut bool| -> EngineResult<()> {
        if w.is_empty() {
            return Ok(());
        }
        let lw = w.to_ascii_lowercase();
        if std::mem::take(after_open) && SUBQUERY_STARTERS.contains(&lw.as_str()) {
            return Err(EngineError::InvalidInput(format!(
                "unsafe filter expression (subqueries are not allowed): {expr}"
            )));
        }
        if FORBIDDEN_FILTER_WORDS.contains(&lw.as_str())
            || lw.starts_with("read_")
            || lw.starts_with("glob")
            || lw.starts_with("duckdb_")
            || lw.starts_with("pragma_")
            || lw.starts_with("parquet_")
        {
            return Err(EngineError::InvalidInput(format!(
                "unsafe filter expression (keyword '{w}' is not allowed): {expr}"
            )));
        }
        w.clear();
        Ok(())
    };
    while let Some(ch) = chars.next() {
        match ch {
            '\'' => {
                // `E'...'` escape strings allow backslash escapes that defeat
                // the simple '' tokenizer below.
                if word.eq_ignore_ascii_case("e") {
                    return bad("escape string literals are not allowed");
                }
                check_word(&mut word, &mut after_open)?;
                // Skip string literal ('' escapes).
                loop {
                    match chars.next() {
                        Some('\'') if chars.peek() == Some(&'\'') => {
                            chars.next();
                        }
                        Some('\'') => break,
                        Some(_) => {}
                        None => return bad("unterminated string"),
                    }
                }
            }
            '"' => {
                check_word(&mut word, &mut after_open)?;
                loop {
                    match chars.next() {
                        Some('"') if chars.peek() == Some(&'"') => {
                            chars.next();
                        }
                        Some('"') => break,
                        Some(_) => {}
                        None => return bad("unterminated identifier"),
                    }
                }
            }
            ';' => return bad("';' is not allowed"),
            // Dollar-quoted strings (`$$...$$`, `$tag$...$tag$`) and `$n`
            // parameters hide arbitrary text from the tokenizer.
            '$' => return bad("'$' is not allowed"),
            '-' if chars.peek() == Some(&'-') => return bad("comments are not allowed"),
            '/' if chars.peek() == Some(&'*') => return bad("comments are not allowed"),
            '(' => {
                check_word(&mut word, &mut after_open)?;
                depth += 1;
                after_open = true;
            }
            ')' => {
                check_word(&mut word, &mut after_open)?;
                depth -= 1;
                if depth < 0 {
                    return bad("unbalanced parentheses");
                }
            }
            c if c.is_alphanumeric() || c == '_' => word.push(c),
            c if c.is_whitespace() => check_word(&mut word, &mut after_open)?,
            _ => {
                check_word(&mut word, &mut after_open)?;
                after_open = false;
            }
        }
    }
    check_word(&mut word, &mut after_open)?;
    if depth != 0 {
        return bad("unbalanced parentheses");
    }
    if expr.trim().is_empty() {
        return bad("empty");
    }
    Ok(())
}

fn split_values(raw: &str) -> Vec<String> {
    raw.split([',', ';', '|'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

fn parse_range(raw: &str) -> EngineResult<(f64, f64)> {
    let s = raw
        .trim()
        .trim_start_matches(['[', '('])
        .trim_end_matches([']', ')']);
    let parts: Vec<&str> = if s.contains("..") {
        s.splitn(2, "..").collect()
    } else if s.contains(';') {
        s.splitn(2, ';').collect()
    } else {
        s.splitn(2, ',').collect()
    };
    if parts.len() == 2 {
        if let (Some(a), Some(b)) = (parse_number(parts[0]), parse_number(parts[1])) {
            return Ok((a.min(b), a.max(b)));
        }
    }
    Err(EngineError::InvalidInput(format!(
        "invalid range '{raw}' (expected 'min..max')"
    )))
}

fn num_required(raw: Option<&str>, op: RuleOperator) -> EngineResult<String> {
    let v = raw.unwrap_or("");
    let n = parse_number(v).ok_or_else(|| {
        EngineError::InvalidInput(format!(
            "operator '{}' needs a numeric expected value, got '{v}'",
            op.as_str()
        ))
    })?;
    number_literal(n)
}

/// SQL predicate that is TRUE for rows violating the rule. `col` must already
/// be a quoted identifier.
pub fn violation_predicate(
    col: &str,
    op: RuleOperator,
    expected: Option<&str>,
) -> EngineResult<String> {
    let text = format!("trim(CAST({col} AS VARCHAR))");
    let num = format!("TRY_CAST(trim(CAST({col} AS VARCHAR)) AS DOUBLE)");
    let exp = expected.unwrap_or("").trim();
    Ok(match op {
        RuleOperator::Eq | RuleOperator::Neq => {
            let equal = match parse_number(exp) {
                Some(n) => format!("coalesce({num} = {}, false)", number_literal(n)?),
                None => format!("coalesce({text} = {}, false)", quote_literal(exp)),
            };
            if op == RuleOperator::Eq {
                format!("NOT {equal}")
            } else {
                equal
            }
        }
        RuleOperator::Gt | RuleOperator::Gte | RuleOperator::Lt | RuleOperator::Lte => {
            let sym = match op {
                RuleOperator::Gt => ">",
                RuleOperator::Gte => ">=",
                RuleOperator::Lt => "<",
                _ => "<=",
            };
            format!(
                "NOT coalesce({num} {sym} {}, false)",
                num_required(expected, op)?
            )
        }
        RuleOperator::In | RuleOperator::NotIn => {
            let vals = split_values(exp);
            if vals.is_empty() {
                return Err(EngineError::InvalidInput(format!(
                    "operator '{}' needs a value list",
                    op.as_str()
                )));
            }
            let nums: Option<Vec<f64>> = vals.iter().map(|v| parse_number(v)).collect();
            let member = match nums {
                Some(ns) => {
                    let list = ns
                        .iter()
                        .map(|n| number_literal(*n))
                        .collect::<EngineResult<Vec<_>>>()?;
                    format!("coalesce({num} IN ({}), false)", list.join(", "))
                }
                None => {
                    let list: Vec<String> = vals.iter().map(|v| quote_literal(v)).collect();
                    format!("coalesce({text} IN ({}), false)", list.join(", "))
                }
            };
            if op == RuleOperator::In {
                format!("NOT {member}")
            } else {
                member
            }
        }
        RuleOperator::Range => {
            let (a, b) = parse_range(exp)?;
            format!(
                "NOT coalesce({num} BETWEEN {} AND {}, false)",
                number_literal(a)?,
                number_literal(b)?
            )
        }
        RuleOperator::Regex => {
            regex::Regex::new(exp)
                .map_err(|e| EngineError::InvalidInput(format!("invalid regex '{exp}': {e}")))?;
            format!(
                "NOT coalesce(regexp_matches({text}, {}), false)",
                quote_literal(exp)
            )
        }
        RuleOperator::Contains => {
            format!(
                "NOT coalesce(contains({text}, {}), false)",
                quote_literal(exp)
            )
        }
        RuleOperator::NotNull => format!("({col} IS NULL OR {text} = '')"),
    })
}

/// Resolve the table holding an MO for an audit.
fn resolve_mo_table(
    conn: &Connection,
    mo_name: &str,
    req: &BaselineAuditRequest,
    catalog: &[crate::ingest::DatasetInfo],
) -> EngineResult<Option<String>> {
    if let Some(t) = req
        .table_overrides
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(mo_name))
        .map(|(_, v)| v)
    {
        return resolve_table_name(conn, t);
    }
    let tag = opt(req.snapshot_tag.as_deref());
    let from_catalog = catalog.iter().find(|d| {
        d.table_exists
            && d.mo_name.eq_ignore_ascii_case(mo_name)
            && match &tag {
                Some(t) => d
                    .snapshot_tag
                    .as_deref()
                    .is_some_and(|s| s.eq_ignore_ascii_case(t)),
                None => true,
            }
    });
    if let Some(d) = from_catalog {
        return Ok(Some(d.table_name.clone()));
    }
    if tag.is_some() {
        if let Some(t) = resolve_table_name(conn, &sanitize_table_name(mo_name, tag.as_deref()))? {
            return Ok(Some(t));
        }
        return Ok(None);
    }
    if let Some(t) = resolve_table_name(conn, mo_name)? {
        return Ok(Some(t));
    }
    resolve_table_name(conn, &sanitize_table_name(mo_name, None))
}

/// Evaluate every rule of a set and collect discrepancies.
pub fn run_baseline_audit(
    ws: &WorkspaceManager,
    req: BaselineAuditRequest,
) -> EngineResult<BaselineAuditReport> {
    let start = Instant::now();
    let max_disc = req.max_discrepancies.unwrap_or(DEFAULT_MAX_DETAIL_ROWS);
    ws.with_conn(|conn| {
        let name = set_name(conn, &req.set_id)?;
        let rules = rules_on(conn, &req.set_id)?;
        let catalog = datasets_on(conn)?;
        let mut table_cache: HashMap<String, Option<ResolvedTable>> = HashMap::new();
        let mut per_mo: BTreeMap<String, MoAuditSummary> = BTreeMap::new();
        let mut summary = AuditSummary {
            total_rules: rules.len() as u64,
            ..Default::default()
        };
        let mut results = Vec::with_capacity(rules.len());
        let mut discrepancies = Vec::new();
        let mut truncated = false;

        for rule in &rules {
            let mo_key = rule.mo_name.to_lowercase();
            if !table_cache.contains_key(&mo_key) {
                let resolved = match resolve_mo_table(conn, &rule.mo_name, &req, &catalog)? {
                    Some(t) => {
                        let cols = require_table(conn, &t)?;
                        let keys = if req.key_columns.is_empty() {
                            detect_key_columns(&cols)
                        } else {
                            req.key_columns
                                .iter()
                                .filter_map(|k| find_column(&cols, k).map(|c| c.name.clone()))
                                .collect()
                        };
                        Some((t, cols, keys))
                    }
                    None => None,
                };
                table_cache.insert(mo_key.clone(), resolved);
            }
            let resolved = table_cache.get(&mo_key).cloned().flatten();
            let mo = per_mo
                .entry(rule.mo_name.clone())
                .or_insert_with(|| MoAuditSummary {
                    mo_name: rule.mo_name.clone(),
                    table_name: resolved.as_ref().map(|r| r.0.clone()),
                    ..Default::default()
                });
            mo.rules += 1;
            let mut result = RuleResult {
                rule_id: rule.id.clone(),
                mo_name: rule.mo_name.clone(),
                param_name: rule.param_name.clone(),
                operator: rule.operator.clone(),
                expected_value: rule.expected_value.clone(),
                severity: rule.severity.clone(),
                status: RuleStatus::Skipped,
                table_name: resolved.as_ref().map(|r| r.0.clone()),
                checked_rows: 0,
                failed_rows: 0,
                message: None,
            };
            let skip = |result: &mut RuleResult, mo: &mut MoAuditSummary, msg: String| {
                result.message = Some(msg);
                mo.skipped += 1;
            };
            let Some((table, cols, keys)) = resolved else {
                summary.missing_mo_rules += 1;
                summary.skipped_rules += 1;
                skip(
                    &mut result,
                    mo,
                    format!("MO table for '{}' not found", rule.mo_name),
                );
                results.push(result);
                continue;
            };
            let Some(col) = find_column(&cols, &rule.param_name) else {
                summary.skipped_rules += 1;
                skip(
                    &mut result,
                    mo,
                    format!(
                        "parameter '{}' not found in table '{table}'",
                        rule.param_name
                    ),
                );
                results.push(result);
                continue;
            };
            let op = RuleOperator::parse(&rule.operator)?;
            let qcol = quote_ident(&col.name);
            let violation = match violation_predicate(&qcol, op, rule.expected_value.as_deref()) {
                Ok(v) => v,
                Err(e) => {
                    summary.skipped_rules += 1;
                    skip(&mut result, mo, e.to_string());
                    results.push(result);
                    continue;
                }
            };
            let scope = match &rule.filter_expr {
                Some(f) => {
                    if let Err(e) = validate_filter_expr(f) {
                        summary.skipped_rules += 1;
                        skip(&mut result, mo, e.to_string());
                        results.push(result);
                        continue;
                    }
                    format!("({f})")
                }
                None => "TRUE".into(),
            };
            let t = quote_ident(&table);
            let counts = conn.query_row(
                &format!(
                    "SELECT count(*), count(*) FILTER (WHERE {violation}) FROM {t} WHERE {scope}"
                ),
                [],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
            );
            let (checked, failed) = match counts {
                Ok(c) => c,
                Err(e) => {
                    summary.skipped_rules += 1;
                    skip(&mut result, mo, format!("evaluation failed: {e}"));
                    results.push(result);
                    continue;
                }
            };
            result.checked_rows = checked.max(0) as u64;
            result.failed_rows = failed.max(0) as u64;
            summary.evaluated_rules += 1;
            summary.total_checked_rows += result.checked_rows;
            if checked == 0 {
                result.status = RuleStatus::Skipped;
                result.message = Some("no rows matched the rule scope".into());
                summary.evaluated_rules -= 1;
                summary.skipped_rules += 1;
                mo.skipped += 1;
            } else if failed == 0 {
                result.status = RuleStatus::Passed;
                summary.passed_rules += 1;
                mo.passed += 1;
            } else {
                result.status = RuleStatus::Failed;
                summary.failed_rules += 1;
                summary.failed_rules_by_severity.add(&rule.severity, 1);
                summary
                    .discrepancies_by_severity
                    .add(&rule.severity, result.failed_rows);
                summary.total_discrepancies += result.failed_rows;
                mo.failed += 1;
                mo.discrepancies += result.failed_rows;
                let room = max_disc.saturating_sub(discrepancies.len());
                if (result.failed_rows as usize) > room {
                    truncated = true;
                }
                if room > 0 {
                    let key_sql = crate::sql_util::key_expr(None, &keys);
                    let out = query_to_json(
                        conn,
                        &format!(
                            "SELECT {key_sql} AS k, CAST({qcol} AS VARCHAR) AS v FROM {t}
                              WHERE {scope} AND {violation} ORDER BY 1 LIMIT {room}"
                        ),
                        [],
                        None,
                    )?;
                    for row in out.rows {
                        discrepancies.push(Discrepancy {
                            rule_id: rule.id.clone(),
                            mo_name: rule.mo_name.clone(),
                            table_name: table.clone(),
                            key_id: row.first().map(json_to_text).unwrap_or_default(),
                            param_name: col.name.clone(),
                            operator: rule.operator.clone(),
                            expected_value: rule.expected_value.clone(),
                            actual_value: row.get(1).and_then(crate::sql_util::json_to_opt_text),
                            severity: rule.severity.clone(),
                            description: rule.description.clone(),
                        });
                    }
                }
            }
            results.push(result);
        }
        summary.per_mo = per_mo.into_values().collect();
        Ok(BaselineAuditReport {
            set_id: req.set_id.clone(),
            set_name: name,
            snapshot_tag: opt(req.snapshot_tag.as_deref()),
            executed_at: Utc::now(),
            duration_ms: elapsed_ms(start),
            summary,
            rule_results: results,
            discrepancies,
            truncated,
        })
    })
}

// ---------------------------------------------------------------------------
// Snapshot diff
// ---------------------------------------------------------------------------

/// Compare two tables row-by-row on key columns.
pub fn run_snapshot_diff(
    ws: &WorkspaceManager,
    req: SnapshotDiffRequest,
) -> EngineResult<SnapshotDiffReport> {
    let start = Instant::now();
    let max_rows = req.max_rows.unwrap_or(DEFAULT_MAX_DETAIL_ROWS);
    ws.with_conn(|conn| {
        let left_cols = require_table(conn, &req.left_table)?;
        let right_cols = require_table(conn, &req.right_table)?;
        let right_lc: HashSet<String> = right_cols.iter().map(|c| c.name.to_lowercase()).collect();
        let left_lc: HashSet<String> = left_cols.iter().map(|c| c.name.to_lowercase()).collect();
        let shared: Vec<&ColumnInfo> = left_cols.iter().filter(|c| right_lc.contains(&c.name.to_lowercase())).collect();
        if shared.is_empty() {
            return Err(EngineError::InvalidInput("the two tables share no columns".into()));
        }
        let shared_info: Vec<ColumnInfo> = shared.iter().map(|c| (*c).clone()).collect();
        // Keys: (left name, right name)
        let key_names: Vec<String> = if req.key_columns.is_empty() {
            detect_key_columns(&shared_info)
        } else {
            req.key_columns
                .iter()
                .map(|k| {
                    find_column(&shared_info, k).map(|c| c.name.clone()).ok_or_else(|| {
                        EngineError::InvalidInput(format!("key column '{k}' is not present in both tables"))
                    })
                })
                .collect::<EngineResult<_>>()?
        };
        if key_names.is_empty() {
            return Err(EngineError::InvalidInput("no key columns could be determined".into()));
        }
        let right_name = |n: &str| -> String {
            find_column(&right_cols, n).map(|c| c.name.clone()).unwrap_or_else(|| n.to_string())
        };
        let ignore: HashSet<String> = req.ignore_columns.iter().map(|c| c.to_lowercase()).collect();
        let key_lc: HashSet<String> = key_names.iter().map(|k| k.to_lowercase()).collect();
        let compared: Vec<String> = if req.compare_columns.is_empty() {
            shared
                .iter()
                .map(|c| c.name.clone())
                .filter(|c| !key_lc.contains(&c.to_lowercase()) && !ignore.contains(&c.to_lowercase()))
                .collect()
        } else {
            req.compare_columns
                .iter()
                .map(|c| {
                    find_column(&shared_info, c).map(|c| c.name.clone()).ok_or_else(|| {
                        EngineError::InvalidInput(format!("compare column '{c}' is not present in both tables"))
                    })
                })
                .collect::<EngineResult<_>>()?
        };

        let lt = quote_ident(&req.left_table);
        let rt = quote_ident(&req.right_table);
        let right_keys: Vec<String> = key_names.iter().map(|k| right_name(k)).collect();
        let on = key_names
            .iter()
            .zip(&right_keys)
            .map(|(lk, rk)| {
                format!(
                    "CAST(l.{} AS VARCHAR) IS NOT DISTINCT FROM CAST(r.{} AS VARCHAR)",
                    quote_ident(lk),
                    quote_ident(rk)
                )
            })
            .collect::<Vec<_>>()
            .join(" AND ");
        let lkey = crate::sql_util::key_expr(Some("l"), &key_names);
        let rkey = crate::sql_util::key_expr(Some("r"), &right_keys);

        let left_row_count = query_count(conn, &format!("SELECT count(*) FROM {lt}"), [])?.max(0) as u64;
        let right_row_count = query_count(conn, &format!("SELECT count(*) FROM {rt}"), [])?.max(0) as u64;
        let added_count = query_count(
            conn,
            &format!("SELECT count(*) FROM {rt} r WHERE NOT EXISTS (SELECT 1 FROM {lt} l WHERE {on})"),
            [],
        )?
        .max(0) as u64;
        let removed_count = query_count(
            conn,
            &format!("SELECT count(*) FROM {lt} l WHERE NOT EXISTS (SELECT 1 FROM {rt} r WHERE {on})"),
            [],
        )?
        .max(0) as u64;
        let mut truncated = added_count as usize > max_rows || removed_count as usize > max_rows;

        let added = query_to_json(
            conn,
            &format!(
                "SELECT {rkey} AS __k, r.* FROM {rt} r WHERE NOT EXISTS (SELECT 1 FROM {lt} l WHERE {on})
                  ORDER BY 1 LIMIT {max_rows}"
            ),
            [],
            None,
        )?;
        let removed = query_to_json(
            conn,
            &format!(
                "SELECT {lkey} AS __k, l.* FROM {lt} l WHERE NOT EXISTS (SELECT 1 FROM {rt} r WHERE {on})
                  ORDER BY 1 LIMIT {max_rows}"
            ),
            [],
            None,
        )?;
        let to_rows = |out: crate::sql_util::QueryOutput| -> Vec<DiffRow> {
            out.rows
                .into_iter()
                .map(|mut r| {
                    let key = if r.is_empty() { String::new() } else { json_to_text(&r.remove(0)) };
                    DiffRow { key, values: r }
                })
                .collect()
        };

        // Materialize matched pairs once, then compare column by column.
        let tmp = format!("__azimuth_diff_{}", new_id().replace('-', ""));
        let qtmp = quote_ident(&tmp);
        let mut select_parts = vec![format!("{lkey} AS __k")];
        for (i, c) in compared.iter().enumerate() {
            select_parts.push(format!("CAST(l.{} AS VARCHAR) AS l_{i}", quote_ident(c)));
            select_parts.push(format!("CAST(r.{} AS VARCHAR) AS r_{i}", quote_ident(&right_name(c))));
        }
        conn.execute_batch(&format!(
            "CREATE OR REPLACE TEMP TABLE {qtmp} AS SELECT {} FROM {lt} l JOIN {rt} r ON {on}",
            select_parts.join(", ")
        ))?;
        let diff_result = (|| -> EngineResult<DiffDetail> {
            let matched = query_count(conn, &format!("SELECT count(*) FROM {qtmp}"), [])?.max(0) as u64;
            let changed_rows = if compared.is_empty() {
                0
            } else {
                let any = (0..compared.len())
                    .map(|i| format!("l_{i} IS DISTINCT FROM r_{i}"))
                    .collect::<Vec<_>>()
                    .join(" OR ");
                query_count(conn, &format!("SELECT count(*) FROM {qtmp} WHERE {any}"), [])?.max(0) as u64
            };
            let mut col_counts = Vec::new();
            let mut cells = Vec::new();
            let mut trunc = false;
            for (i, c) in compared.iter().enumerate() {
                let pred = format!("l_{i} IS DISTINCT FROM r_{i}");
                let n = query_count(conn, &format!("SELECT count(*) FROM {qtmp} WHERE {pred}"), [])?.max(0) as u64;
                if n == 0 {
                    continue;
                }
                col_counts.push(ColumnChangeCount { column: c.clone(), changed: n });
                let room = max_rows.saturating_sub(cells.len());
                if n as usize > room {
                    trunc = true;
                }
                if room == 0 {
                    continue;
                }
                let mut stmt = conn.prepare(&format!(
                    "SELECT __k, l_{i}, r_{i} FROM {qtmp} WHERE {pred} ORDER BY __k LIMIT {room}"
                ))?;
                let rows = stmt.query_map([], |r| {
                    Ok(CellChange {
                        key: r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                        column: c.clone(),
                        left_value: r.get(1)?,
                        right_value: r.get(2)?,
                    })
                })?;
                for r in rows {
                    cells.push(r?);
                }
            }
            Ok((matched, changed_rows, col_counts, cells, trunc))
        })();
        conn.execute_batch(&format!("DROP TABLE IF EXISTS {qtmp}"))?;
        let (matched, changed_count, column_changes, cell_changes, cell_trunc) = diff_result?;
        truncated |= cell_trunc;
        let cell_change_count = column_changes.iter().map(|c| c.changed).sum();

        Ok(SnapshotDiffReport {
            left_table: req.left_table.clone(),
            right_table: req.right_table.clone(),
            key_columns: key_names.clone(),
            compared_columns: compared,
            left_only_columns: left_cols
                .iter()
                .filter(|c| !right_lc.contains(&c.name.to_lowercase()))
                .map(|c| c.name.clone())
                .collect(),
            right_only_columns: right_cols
                .iter()
                .filter(|c| !left_lc.contains(&c.name.to_lowercase()))
                .map(|c| c.name.clone())
                .collect(),
            left_columns: left_cols.iter().map(|c| c.name.clone()).collect(),
            right_columns: right_cols.iter().map(|c| c.name.clone()).collect(),
            left_row_count,
            right_row_count,
            added_count,
            removed_count,
            changed_count,
            unchanged_count: matched.saturating_sub(changed_count),
            cell_change_count,
            column_changes,
            added_rows: to_rows(added),
            removed_rows: to_rows(removed),
            cell_changes,
            truncated,
            duration_ms: elapsed_ms(start),
        })
    })
}

// ---------------------------------------------------------------------------
// Excel exports
// ---------------------------------------------------------------------------

fn severity_format(severity: &str) -> Format {
    let color = match severity {
        "critical" => Color::RGB(0xF8CBAD),
        "info" => Color::RGB(0xDDEBF7),
        _ => Color::RGB(0xFFE699),
    };
    Format::new().set_background_color(color)
}

fn kv(sheet: &mut Worksheet, row: u32, label: &str, value: Json) -> EngineResult<()> {
    sheet
        .write_string_with_format(row, 0, label, &label_format())
        .map_err(xlsx_err)?;
    write_json_cell(sheet, row, 1, &value)
}

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// Multi-sheet audit workbook: `Summary`, `Discrepancies`, `By Severity`,
/// `By MO` and `Rule Results`.
pub fn export_baseline_audit_xlsx(
    report: &BaselineAuditReport,
    output_path: &Path,
) -> EngineResult<()> {
    ensure_parent_dir(output_path)?;
    let mut wb = Workbook::new();
    let hdr = header_format();
    let s = &report.summary;
    {
        let sheet = wb.add_worksheet();
        sheet.set_name("Summary").map_err(xlsx_err)?;
        sheet
            .write_string_with_format(
                0,
                0,
                "Baseline Audit Report",
                &Format::new().set_bold().set_font_size(14),
            )
            .map_err(xlsx_err)?;
        let rows: Vec<(&str, Json)> = vec![
            ("Baseline set", report.set_name.clone().into()),
            (
                "Snapshot",
                report
                    .snapshot_tag
                    .clone()
                    .map(Json::from)
                    .unwrap_or(Json::Null),
            ),
            (
                "Executed at (UTC)",
                report
                    .executed_at
                    .format("%Y-%m-%d %H:%M:%S")
                    .to_string()
                    .into(),
            ),
            ("Duration (ms)", report.duration_ms.into()),
            ("Total rules", s.total_rules.into()),
            ("Evaluated rules", s.evaluated_rules.into()),
            ("Passed rules", s.passed_rules.into()),
            ("Failed rules", s.failed_rules.into()),
            ("Skipped rules", s.skipped_rules.into()),
            ("Rules with missing MO", s.missing_mo_rules.into()),
            ("Checked rows", s.total_checked_rows.into()),
            ("Total discrepancies", s.total_discrepancies.into()),
            (
                "Critical discrepancies",
                s.discrepancies_by_severity.critical.into(),
            ),
            (
                "Warning discrepancies",
                s.discrepancies_by_severity.warning.into(),
            ),
            (
                "Info discrepancies",
                s.discrepancies_by_severity.info.into(),
            ),
            ("Detail truncated", report.truncated.into()),
        ];
        for (i, (k, v)) in rows.into_iter().enumerate() {
            kv(sheet, (i + 2) as u32, k, v)?;
        }
        sheet.set_column_width(0, 28).map_err(xlsx_err)?;
        sheet.set_column_width(1, 40).map_err(xlsx_err)?;
    }
    {
        let sheet = wb.add_worksheet();
        sheet.set_name("Discrepancies").map_err(xlsx_err)?;
        let headers = strings(&[
            "Severity",
            "MO",
            "Table",
            "Key / DN",
            "Parameter",
            "Operator",
            "Expected",
            "Actual",
            "Description",
            "Rule ID",
        ]);
        write_header_row(sheet, &headers, &hdr)?;
        let n = report.discrepancies.len().min(EXCEL_MAX_DATA_ROWS);
        for (i, d) in report.discrepancies.iter().take(n).enumerate() {
            let r = (i + 1) as u32;
            sheet
                .write_string_with_format(r, 0, &d.severity, &severity_format(&d.severity))
                .map_err(xlsx_err)?;
            let vals = [
                d.mo_name.as_str(),
                d.table_name.as_str(),
                d.key_id.as_str(),
                d.param_name.as_str(),
                d.operator.as_str(),
                d.expected_value.as_deref().unwrap_or(""),
                d.actual_value.as_deref().unwrap_or("<null>"),
                d.description.as_deref().unwrap_or(""),
                d.rule_id.as_str(),
            ];
            for (c, v) in vals.iter().enumerate() {
                write_text_cell(sheet, r, (c + 1) as u16, v)?;
            }
        }
        crate::sql_util::finish_table_sheet(sheet, n as u32, headers.len() as u16)?;
    }
    {
        let sheet = wb.add_worksheet();
        sheet.set_name("By Severity").map_err(xlsx_err)?;
        let headers = strings(&["Severity", "Failed rules", "Discrepancies"]);
        write_header_row(sheet, &headers, &hdr)?;
        let rows = [
            (
                "critical",
                s.failed_rules_by_severity.critical,
                s.discrepancies_by_severity.critical,
            ),
            (
                "warning",
                s.failed_rules_by_severity.warning,
                s.discrepancies_by_severity.warning,
            ),
            (
                "info",
                s.failed_rules_by_severity.info,
                s.discrepancies_by_severity.info,
            ),
        ];
        for (i, (sev, rules, disc)) in rows.iter().enumerate() {
            let r = (i + 1) as u32;
            sheet
                .write_string_with_format(r, 0, *sev, &severity_format(sev))
                .map_err(xlsx_err)?;
            sheet.write_number(r, 1, *rules as f64).map_err(xlsx_err)?;
            sheet.write_number(r, 2, *disc as f64).map_err(xlsx_err)?;
        }
        crate::sql_util::finish_table_sheet(sheet, rows.len() as u32, 3)?;
    }
    {
        let sheet = wb.add_worksheet();
        sheet.set_name("By MO").map_err(xlsx_err)?;
        let headers = strings(&[
            "MO",
            "Table",
            "Rules",
            "Passed",
            "Failed",
            "Skipped",
            "Discrepancies",
        ]);
        write_header_row(sheet, &headers, &hdr)?;
        for (i, m) in s.per_mo.iter().enumerate() {
            let r = (i + 1) as u32;
            write_text_cell(sheet, r, 0, &m.mo_name)?;
            write_text_cell(
                sheet,
                r,
                1,
                m.table_name.as_deref().unwrap_or("(not found)"),
            )?;
            for (c, v) in [m.rules, m.passed, m.failed, m.skipped, m.discrepancies]
                .iter()
                .enumerate()
            {
                sheet
                    .write_number(r, (c + 2) as u16, *v as f64)
                    .map_err(xlsx_err)?;
            }
        }
        crate::sql_util::finish_table_sheet(sheet, s.per_mo.len() as u32, headers.len() as u16)?;
    }
    {
        let sheet = wb.add_worksheet();
        sheet.set_name("Rule Results").map_err(xlsx_err)?;
        let headers = strings(&[
            "Status",
            "Severity",
            "MO",
            "Parameter",
            "Operator",
            "Expected",
            "Table",
            "Checked rows",
            "Failed rows",
            "Message",
            "Rule ID",
        ]);
        write_header_row(sheet, &headers, &hdr)?;
        for (i, rr) in report.rule_results.iter().enumerate() {
            let r = (i + 1) as u32;
            let status = match rr.status {
                RuleStatus::Passed => "passed",
                RuleStatus::Failed => "failed",
                RuleStatus::Skipped => "skipped",
            };
            write_text_cell(sheet, r, 0, status)?;
            sheet
                .write_string_with_format(r, 1, &rr.severity, &severity_format(&rr.severity))
                .map_err(xlsx_err)?;
            write_text_cell(sheet, r, 2, &rr.mo_name)?;
            write_text_cell(sheet, r, 3, &rr.param_name)?;
            write_text_cell(sheet, r, 4, &rr.operator)?;
            write_text_cell(sheet, r, 5, rr.expected_value.as_deref().unwrap_or(""))?;
            write_text_cell(sheet, r, 6, rr.table_name.as_deref().unwrap_or(""))?;
            sheet
                .write_number(r, 7, rr.checked_rows as f64)
                .map_err(xlsx_err)?;
            sheet
                .write_number(r, 8, rr.failed_rows as f64)
                .map_err(xlsx_err)?;
            write_text_cell(sheet, r, 9, rr.message.as_deref().unwrap_or(""))?;
            write_text_cell(sheet, r, 10, &rr.rule_id)?;
        }
        crate::sql_util::finish_table_sheet(
            sheet,
            report.rule_results.len() as u32,
            headers.len() as u16,
        )?;
    }
    wb.save(output_path).map_err(xlsx_err)
}

fn write_diff_rows(
    sheet: &mut Worksheet,
    columns: &[String],
    rows: &[DiffRow],
) -> EngineResult<()> {
    let mut headers = vec!["Key".to_string()];
    headers.extend(columns.iter().cloned());
    write_header_row(sheet, &headers, &header_format())?;
    let n = rows.len().min(EXCEL_MAX_DATA_ROWS);
    for (i, row) in rows.iter().take(n).enumerate() {
        let r = (i + 1) as u32;
        write_text_cell(sheet, r, 0, &row.key)?;
        for (c, v) in row
            .values
            .iter()
            .enumerate()
            .take(crate::sql_util::EXCEL_MAX_COLS - 1)
        {
            write_json_cell(sheet, r, (c + 1) as u16, v)?;
        }
    }
    crate::sql_util::finish_table_sheet(
        sheet,
        n as u32,
        headers.len().min(crate::sql_util::EXCEL_MAX_COLS) as u16,
    )
}

/// Multi-sheet diff workbook: `Summary`, `Changed Parameters`, `Added Rows`,
/// `Removed Rows`.
pub fn export_snapshot_diff_xlsx(
    report: &SnapshotDiffReport,
    output_path: &Path,
) -> EngineResult<()> {
    ensure_parent_dir(output_path)?;
    let mut wb = Workbook::new();
    {
        let sheet = wb.add_worksheet();
        sheet.set_name("Summary").map_err(xlsx_err)?;
        sheet
            .write_string_with_format(
                0,
                0,
                "Snapshot Diff Report",
                &Format::new().set_bold().set_font_size(14),
            )
            .map_err(xlsx_err)?;
        let rows: Vec<(&str, Json)> = vec![
            ("Left (old) table", report.left_table.clone().into()),
            ("Right (new) table", report.right_table.clone().into()),
            ("Key columns", report.key_columns.join(", ").into()),
            ("Compared columns", report.compared_columns.len().into()),
            ("Left rows", report.left_row_count.into()),
            ("Right rows", report.right_row_count.into()),
            ("Added rows", report.added_count.into()),
            ("Removed rows", report.removed_count.into()),
            ("Changed rows", report.changed_count.into()),
            ("Unchanged rows", report.unchanged_count.into()),
            ("Changed cells", report.cell_change_count.into()),
            (
                "Columns only in left",
                report.left_only_columns.join(", ").into(),
            ),
            (
                "Columns only in right",
                report.right_only_columns.join(", ").into(),
            ),
            ("Detail truncated", report.truncated.into()),
        ];
        for (i, (k, v)) in rows.into_iter().enumerate() {
            kv(sheet, (i + 2) as u32, k, v)?;
        }
        let start = 2 + 15;
        let hdr = header_format();
        sheet
            .write_string_with_format(start, 0, "Column", &hdr)
            .map_err(xlsx_err)?;
        sheet
            .write_string_with_format(start, 1, "Changed cells", &hdr)
            .map_err(xlsx_err)?;
        for (i, c) in report.column_changes.iter().enumerate() {
            let r = start + 1 + i as u32;
            write_text_cell(sheet, r, 0, &c.column)?;
            sheet
                .write_number(r, 1, c.changed as f64)
                .map_err(xlsx_err)?;
        }
        sheet.set_column_width(0, 28).map_err(xlsx_err)?;
        sheet.set_column_width(1, 40).map_err(xlsx_err)?;
    }
    {
        let sheet = wb.add_worksheet();
        sheet.set_name("Changed Parameters").map_err(xlsx_err)?;
        let headers = strings(&["Key", "Parameter", "Old value", "New value"]);
        write_header_row(sheet, &headers, &header_format())?;
        let n = report.cell_changes.len().min(EXCEL_MAX_DATA_ROWS);
        for (i, c) in report.cell_changes.iter().take(n).enumerate() {
            let r = (i + 1) as u32;
            write_text_cell(sheet, r, 0, &c.key)?;
            write_text_cell(sheet, r, 1, &c.column)?;
            write_text_cell(sheet, r, 2, c.left_value.as_deref().unwrap_or("<null>"))?;
            write_text_cell(sheet, r, 3, c.right_value.as_deref().unwrap_or("<null>"))?;
        }
        crate::sql_util::finish_table_sheet(sheet, n as u32, headers.len() as u16)?;
    }
    {
        let sheet = wb.add_worksheet();
        sheet.set_name("Added Rows").map_err(xlsx_err)?;
        write_diff_rows(sheet, &report.right_columns, &report.added_rows)?;
    }
    {
        let sheet = wb.add_worksheet();
        sheet.set_name("Removed Rows").map_err(xlsx_err)?;
        write_diff_rows(sheet, &report.left_columns, &report.removed_rows)?;
    }
    wb.save(output_path).map_err(xlsx_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_validation() {
        assert!(
            validate_filter_expr("\"administrativeState\" = 'UNLOCKED' AND earfcndl > 100").is_ok()
        );
        assert!(validate_filter_expr("name = 'drop table x'").is_ok());
        assert!(validate_filter_expr("1=1; DROP TABLE x").is_err());
        assert!(validate_filter_expr("x IN (SELECT 1)").is_err());
        assert!(validate_filter_expr("x = 1 -- c").is_err());
        assert!(validate_filter_expr("read_csv('/etc/passwd') IS NOT NULL").is_err());
        assert!(validate_filter_expr("(x = 1").is_err());
    }

    #[test]
    fn filter_validation_blocks_dollar_quote_bypass() {
        // `$$...$$` hides `'` from the tokenizer, letting a forbidden call
        // look like it lives inside a string.
        assert!(
            validate_filter_expr("x = $$'$$ OR read_csv('/etc/passwd') IS NOT NULL --$$").is_err()
        );
        assert!(validate_filter_expr("x = $$abc$$").is_err());
        assert!(validate_filter_expr("x = $tag$abc$tag$").is_err());
        assert!(validate_filter_expr("x = $1").is_err());
        // `$` inside a regular string literal is fine.
        assert!(validate_filter_expr("x = '$$cost$$'").is_ok());
    }

    #[test]
    fn filter_validation_blocks_escape_strings() {
        assert!(validate_filter_expr(r"x = E'\' OR 1=1").is_err());
        assert!(validate_filter_expr(r"x = e'\''").is_err());
        // Identifiers ending in `e` followed by a space are still fine.
        assert!(validate_filter_expr("name = 'e'").is_ok());
        assert!(validate_filter_expr("state = 'x'").is_ok());
    }

    #[test]
    fn filter_validation_blocks_from_subquery_bypass() {
        let err = validate_filter_expr("x = (FROM '/etc/passwd' LIMIT 1)")
            .unwrap_err()
            .to_string();
        assert!(err.contains("subqueries"), "{err}");
        assert!(validate_filter_expr("x IN (from read_text('/etc/passwd'))").is_err());
        assert!(validate_filter_expr("x IN (VALUES (1))").is_err());
        assert!(validate_filter_expr("x IN (WITH t AS (SELECT 1) TABLE t)").is_err());
        assert!(validate_filter_expr("x = (TABLE secrets)").is_err());
        assert!(validate_filter_expr("st_read('a.shp') IS NULL").is_err());
        assert!(validate_filter_expr("x IN ('from', 'table')").is_ok());
        assert!(validate_filter_expr("(a = 1) AND (b = 2)").is_ok());
    }

    #[test]
    fn operators_and_ranges() {
        assert_eq!(RuleOperator::parse(">=").unwrap(), RuleOperator::Gte);
        assert_eq!(RuleOperator::parse("not in").unwrap(), RuleOperator::NotIn);
        assert_eq!(parse_range("-140..-120").unwrap(), (-140.0, -120.0));
        assert!(violation_predicate("\"x\"", RuleOperator::Gt, Some("abc")).is_err());
        assert!(violation_predicate("\"x\"", RuleOperator::Regex, Some("(")).is_err());
    }
}
