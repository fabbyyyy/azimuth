//! Output configuration shared by every parser and exporter.

use serde::{Deserialize, Serialize};

use crate::error::ParserError;

/// Physical output target(s) for parsed MOs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputFormat {
    /// One delimited text file per MO (delimiter configurable).
    #[default]
    Csv,
    /// Tab-separated text, one file per MO.
    Tsv,
    /// One Apache Parquet file per MO.
    Parquet,
    /// One Excel workbook, one sheet per MO.
    Xlsx,
    /// Load directly into the active DuckDB project.
    DuckDb,
    /// Write delimited files and also load into DuckDB.
    CsvAndDuckDb,
    /// Write Parquet files and also load into DuckDB.
    ParquetAndDuckDb,
}

impl OutputFormat {
    /// File extension for file-producing formats (`None` for DuckDB-only).
    pub fn extension(&self) -> Option<&'static str> {
        match self {
            Self::Csv | Self::CsvAndDuckDb => Some("csv"),
            Self::Tsv => Some("tsv"),
            Self::Parquet | Self::ParquetAndDuckDb => Some("parquet"),
            Self::Xlsx => Some("xlsx"),
            Self::DuckDb => None,
        }
    }

    /// Whether this format writes files to an output directory.
    pub fn writes_files(&self) -> bool {
        self.extension().is_some()
    }

    /// Whether this format loads tables into the project DuckDB database.
    pub fn writes_duckdb(&self) -> bool {
        matches!(
            self,
            Self::DuckDb | Self::CsvAndDuckDb | Self::ParquetAndDuckDb
        )
    }

    /// Whether the format is a delimited text format (honours delimiter/quoting).
    pub fn is_delimited(&self) -> bool {
        matches!(self, Self::Csv | Self::Tsv | Self::CsvAndDuckDb)
    }
}

/// Quoting policy for delimited text output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuotingMode {
    /// Quote only fields containing the delimiter, quote char or line breaks.
    #[default]
    Minimal,
    /// Quote every field.
    Always,
    /// Quote every field that does not parse as a number.
    NonNumeric,
}

/// Line terminator for delimited text output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineEnding {
    #[default]
    Lf,
    Crlf,
}

impl LineEnding {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::Crlf => "\r\n",
        }
    }
}

/// Column ordering within each MO table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColumnOrder {
    /// Keep the order in which attributes were first discovered.
    #[default]
    Discovered,
    /// Sort every column alphabetically (case-insensitive).
    Alphabetical,
    /// Keep key/identity columns first, then sort the remaining ones.
    AlphabeticalKeysFirst,
}

/// Casing transform applied to column names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColumnCasing {
    #[default]
    Original,
    Lowercase,
    SnakeCase,
}

impl ColumnCasing {
    /// Apply this casing to a column name.
    pub fn apply(&self, name: &str) -> String {
        match self {
            Self::Original => name.to_string(),
            Self::Lowercase => name.to_lowercase(),
            Self::SnakeCase => to_snake_case(name),
        }
    }
}

/// Convert `maxTxPower` / `EUtranCellFDD` / `Cell-Name` into `snake_case`.
pub fn to_snake_case(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::with_capacity(name.len() + 4);
    for (i, &c) in chars.iter().enumerate() {
        if c.is_alphanumeric() {
            if c.is_uppercase() && i > 0 {
                let prev = chars[i - 1];
                let next_lower = chars.get(i + 1).is_some_and(|n| n.is_lowercase());
                if (prev.is_lowercase()
                    || prev.is_ascii_digit()
                    || (prev.is_uppercase() && next_lower))
                    && !out.ends_with('_')
                    && !out.is_empty()
                {
                    out.push('_');
                }
            }
            out.extend(c.to_lowercase());
        } else if !out.is_empty() && !out.ends_with('_') {
            out.push('_');
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    out
}

/// Full output configuration for a parse/convert run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputConfig {
    pub format: OutputFormat,
    pub delimiter: char,
    pub quote_char: char,
    pub quoting: QuotingMode,
    pub line_ending: LineEnding,
    /// Prefix files with a UTF-8 BOM so Excel detects the encoding.
    pub utf8_bom: bool,
    pub column_order: ColumnOrder,
    pub column_casing: ColumnCasing,
    /// Representation of missing values.
    pub null_value: String,
    /// Separator used when flattening multi-valued attributes.
    pub list_separator: String,
    /// MOs to include (empty = all). Supports exact names and glob patterns.
    pub include_mos: Vec<String>,
    /// MOs to exclude. Supports exact names and glob patterns.
    pub exclude_mos: Vec<String>,
    /// Columns to include (empty = all). Supports exact names and glob patterns.
    pub include_columns: Vec<String>,
    /// Columns to exclude. Supports exact names and glob patterns.
    pub exclude_columns: Vec<String>,
    /// Optional cap on the number of rows written per MO.
    pub max_rows_per_mo: Option<usize>,
    pub file_prefix: String,
    pub file_suffix: String,
    /// Overwrite existing output files/tables.
    pub overwrite: bool,
    /// Snapshot label used when loading into DuckDB (e.g. `2026-12-01`).
    pub snapshot_tag: Option<String>,
    /// Split Huawei-style switch values (`FLAG1-1&FLAG2-0`) into one column
    /// per switch (`PARAM_FLAG1`, `PARAM_FLAG2`).
    #[serde(default)]
    pub separate_switches: bool,
    /// Emit per-file metadata columns (`FILENAME`, `DATETIME` and vendor
    /// header fields such as `BSCID` or `NE_VERSION`).
    #[serde(default = "default_true")]
    pub include_meta_columns: bool,
}

fn default_true() -> bool {
    true
}

impl Default for OutputConfig {
    fn default() -> Self {
        Self {
            format: OutputFormat::Csv,
            delimiter: ',',
            quote_char: '"',
            quoting: QuotingMode::Minimal,
            line_ending: LineEnding::Lf,
            utf8_bom: false,
            column_order: ColumnOrder::Discovered,
            column_casing: ColumnCasing::Original,
            null_value: String::new(),
            list_separator: ";".to_string(),
            include_mos: Vec::new(),
            exclude_mos: Vec::new(),
            include_columns: Vec::new(),
            exclude_columns: Vec::new(),
            max_rows_per_mo: None,
            file_prefix: String::new(),
            file_suffix: String::new(),
            overwrite: true,
            snapshot_tag: None,
            separate_switches: false,
            include_meta_columns: true,
        }
    }
}

/// Matches `value` against an exact name or a glob pattern (case-insensitive).
pub(crate) fn matches_pattern(pattern: &str, value: &str) -> bool {
    if pattern.eq_ignore_ascii_case(value) {
        return true;
    }
    if pattern.contains(['*', '?', '[']) {
        let opts = glob::MatchOptions {
            case_sensitive: false,
            require_literal_separator: false,
            require_literal_leading_dot: false,
        };
        if let Ok(p) = glob::Pattern::new(pattern) {
            return p.matches_with(value, opts);
        }
    }
    false
}

fn selected(include: &[String], exclude: &[String], value: &str) -> bool {
    let included = include.is_empty() || include.iter().any(|p| matches_pattern(p, value));
    included && !exclude.iter().any(|p| matches_pattern(p, value))
}

impl OutputConfig {
    /// Whether an MO passes the include/exclude filters.
    pub fn is_mo_selected(&self, mo: &str) -> bool {
        selected(&self.include_mos, &self.exclude_mos, mo)
    }

    /// Whether a column passes the include/exclude filters.
    pub fn is_column_selected(&self, column: &str) -> bool {
        selected(&self.include_columns, &self.exclude_columns, column)
    }

    /// Apply the configured casing to a column name.
    pub fn transform_column(&self, column: &str) -> String {
        self.column_casing.apply(column)
    }

    /// Order columns according to `column_order`. `keys` lists identity columns
    /// that should stay first for [`ColumnOrder::AlphabeticalKeysFirst`].
    pub fn order_columns(&self, columns: &mut Vec<String>, keys: &[&str]) {
        match self.column_order {
            ColumnOrder::Discovered => {}
            ColumnOrder::Alphabetical => {
                columns.sort_by_key(|c| c.to_lowercase());
            }
            ColumnOrder::AlphabeticalKeysFirst => {
                let (mut head, mut tail): (Vec<String>, Vec<String>) = columns
                    .drain(..)
                    .partition(|c| keys.iter().any(|k| k.eq_ignore_ascii_case(c)));
                head.sort_by_key(|c| {
                    keys.iter()
                        .position(|k| k.eq_ignore_ascii_case(c))
                        .unwrap_or(usize::MAX)
                });
                tail.sort_by_key(|c| c.to_lowercase());
                head.extend(tail);
                *columns = head;
            }
        }
    }

    /// File name for an MO (e.g. `prefix` + `EUtranCellFDD` + `suffix` + `.csv`).
    pub fn file_name_for(&self, mo: &str) -> Option<String> {
        let ext = match self.format {
            OutputFormat::Csv | OutputFormat::CsvAndDuckDb if self.delimiter == '\t' => "tsv",
            other => other.extension()?,
        };
        let safe: String = mo
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        Some(format!(
            "{}{}{}.{}",
            self.file_prefix, safe, self.file_suffix, ext
        ))
    }

    /// Effective delimiter (TSV always uses a tab).
    pub fn effective_delimiter(&self) -> char {
        if self.format == OutputFormat::Tsv {
            '\t'
        } else {
            self.delimiter
        }
    }

    /// Validate the configuration, returning a descriptive error.
    pub fn validate(&self) -> Result<(), ParserError> {
        let d = self.effective_delimiter();
        if self.format.is_delimited() {
            if !d.is_ascii() {
                return Err(ParserError::InvalidConfig(format!(
                    "delimiter '{d}' must be a single ASCII character"
                )));
            }
            if !self.quote_char.is_ascii() {
                return Err(ParserError::InvalidConfig(format!(
                    "quote character '{}' must be ASCII",
                    self.quote_char
                )));
            }
            if matches!(self.quote_char, '\n' | '\r' | '\0') {
                return Err(ParserError::InvalidConfig(
                    "quote character cannot be a line break or NUL".into(),
                ));
            }
            if d == self.quote_char {
                return Err(ParserError::InvalidConfig(
                    "delimiter and quote character must differ".into(),
                ));
            }
            if d == '\n' || d == '\r' {
                return Err(ParserError::InvalidConfig(
                    "delimiter cannot be a line break".into(),
                ));
            }
        }
        if self.max_rows_per_mo == Some(0) {
            return Err(ParserError::InvalidConfig(
                "max_rows_per_mo must be greater than zero".into(),
            ));
        }
        for (field, value) in [
            ("file_prefix", &self.file_prefix),
            ("file_suffix", &self.file_suffix),
        ] {
            // Prefix/suffix are glued onto output file names: they must never
            // traverse or escape the output directory.
            if value.contains(['/', '\\']) || value.contains("..") {
                return Err(ParserError::InvalidConfig(format!(
                    "{field} cannot contain path separators or '..'"
                )));
            }
            if value.chars().any(char::is_control) {
                return Err(ParserError::InvalidConfig(format!(
                    "{field} cannot contain control characters"
                )));
            }
        }
        for p in self
            .include_mos
            .iter()
            .chain(&self.exclude_mos)
            .chain(&self.include_columns)
            .chain(&self.exclude_columns)
        {
            if p.contains(['*', '?', '[']) {
                glob::Pattern::new(p).map_err(|e| {
                    ParserError::InvalidConfig(format!("invalid glob pattern '{p}': {e}"))
                })?;
            }
        }
        if let Some(tag) = &self.snapshot_tag {
            if tag.trim().is_empty() {
                return Err(ParserError::InvalidConfig(
                    "snapshot_tag cannot be blank".into(),
                ));
            }
        }
        Ok(())
    }
}

/// Built-in named presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputPreset {
    /// RFC 4180-style CSV: comma, minimal quoting, LF.
    StandardCsv,
    /// Excel in LATAM/EU locales: semicolon, UTF-8 BOM, CRLF.
    ExcelLatamSemicolon,
    /// Space-delimited with alphabetical columns (keys first).
    SpaceDelimitedSorted,
    /// Parquet files with snake_case columns for analytics tooling.
    ParquetAnalytics,
    /// Load straight into the project DuckDB database.
    DuckDbDirect,
    /// One Excel workbook with a sheet per MO.
    ExcelWorkbook,
}

impl OutputPreset {
    pub const ALL: [OutputPreset; 6] = [
        OutputPreset::StandardCsv,
        OutputPreset::ExcelLatamSemicolon,
        OutputPreset::SpaceDelimitedSorted,
        OutputPreset::ParquetAnalytics,
        OutputPreset::DuckDbDirect,
        OutputPreset::ExcelWorkbook,
    ];

    pub fn id(&self) -> &'static str {
        match self {
            Self::StandardCsv => "standard_csv",
            Self::ExcelLatamSemicolon => "excel_latam_semicolon",
            Self::SpaceDelimitedSorted => "space_delimited_sorted",
            Self::ParquetAnalytics => "parquet_analytics",
            Self::DuckDbDirect => "duck_db_direct",
            Self::ExcelWorkbook => "excel_workbook",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::StandardCsv => "Standard CSV",
            Self::ExcelLatamSemicolon => "Excel (semicolon, BOM)",
            Self::SpaceDelimitedSorted => "Space-delimited, sorted",
            Self::ParquetAnalytics => "Parquet analytics",
            Self::DuckDbDirect => "DuckDB direct load",
            Self::ExcelWorkbook => "Excel workbook",
        }
    }

    pub fn to_config(&self) -> OutputConfig {
        let base = OutputConfig::default();
        match self {
            Self::StandardCsv => base,
            Self::ExcelLatamSemicolon => OutputConfig {
                delimiter: ';',
                utf8_bom: true,
                line_ending: LineEnding::Crlf,
                list_separator: "|".into(),
                ..base
            },
            Self::SpaceDelimitedSorted => OutputConfig {
                delimiter: ' ',
                quoting: QuotingMode::Minimal,
                column_order: ColumnOrder::AlphabeticalKeysFirst,
                list_separator: ";".into(),
                ..base
            },
            Self::ParquetAnalytics => OutputConfig {
                format: OutputFormat::Parquet,
                column_casing: ColumnCasing::SnakeCase,
                column_order: ColumnOrder::AlphabeticalKeysFirst,
                ..base
            },
            Self::DuckDbDirect => OutputConfig {
                format: OutputFormat::DuckDb,
                ..base
            },
            Self::ExcelWorkbook => OutputConfig {
                format: OutputFormat::Xlsx,
                column_order: ColumnOrder::AlphabeticalKeysFirst,
                ..base
            },
        }
    }
}

impl From<OutputPreset> for OutputConfig {
    fn from(p: OutputPreset) -> Self {
        p.to_config()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_rejects_unsafe_prefix_suffix_and_quote() {
        let ok = OutputConfig {
            file_prefix: "ERI_".into(),
            file_suffix: "_2026.v1".into(),
            ..Default::default()
        };
        assert!(ok.validate().is_ok());
        for bad in ["../x", "a/b", "a\\b", "..", "x..y", "a\0", "a\nb", "\t"] {
            let p = OutputConfig {
                file_prefix: bad.into(),
                ..Default::default()
            };
            assert!(p.validate().is_err(), "prefix {bad:?} accepted");
            let s = OutputConfig {
                file_suffix: bad.into(),
                ..Default::default()
            };
            assert!(s.validate().is_err(), "suffix {bad:?} accepted");
        }
        for q in ['\n', '\r', '\0'] {
            let c = OutputConfig {
                quote_char: q,
                ..Default::default()
            };
            assert!(c.validate().is_err(), "quote {q:?} accepted");
        }
    }

    #[test]
    fn defaults_are_sane() {
        let c = OutputConfig::default();
        assert_eq!(c.delimiter, ',');
        assert_eq!(c.quote_char, '"');
        assert_eq!(c.list_separator, ";");
        assert!(c.overwrite);
        assert!(c.validate().is_ok());
    }

    #[test]
    fn all_presets_validate_and_roundtrip() {
        for p in OutputPreset::ALL {
            let cfg = p.to_config();
            cfg.validate().unwrap();
            let json = serde_json::to_string(&cfg).unwrap();
            let back: OutputConfig = serde_json::from_str(&json).unwrap();
            assert_eq!(cfg, back);
        }
    }

    #[test]
    fn partial_json_uses_defaults() {
        let cfg: OutputConfig = serde_json::from_str(r#"{"delimiter":";"}"#).unwrap();
        assert_eq!(cfg.delimiter, ';');
        assert_eq!(cfg.format, OutputFormat::Csv);
        assert!(cfg.overwrite);
        assert!(cfg.include_meta_columns);
        assert!(!cfg.separate_switches);
    }

    #[test]
    fn mo_filters_support_globs() {
        let cfg = OutputConfig {
            include_mos: vec!["EUtranCell*".into(), "NRCellDU".into()],
            exclude_mos: vec!["*TDD".into()],
            ..Default::default()
        };
        assert!(cfg.is_mo_selected("EUtranCellFDD"));
        assert!(cfg.is_mo_selected("nrcelldu"));
        assert!(!cfg.is_mo_selected("EUtranCellTDD"));
        assert!(!cfg.is_mo_selected("ENodeBFunction"));
    }

    #[test]
    fn snake_case_conversion() {
        assert_eq!(to_snake_case("maxTxPower"), "max_tx_power");
        assert_eq!(to_snake_case("EUtranCellFDD"), "e_utran_cell_fdd");
        assert_eq!(to_snake_case("NRCellDU"), "nr_cell_du");
        assert_eq!(to_snake_case("Cell-Name 2"), "cell_name_2");
        assert_eq!(to_snake_case("already_snake"), "already_snake");
    }

    #[test]
    fn keys_first_ordering() {
        let cfg = OutputPreset::SpaceDelimitedSorted.to_config();
        let mut cols = vec![
            "zeta".to_string(),
            "MeContext".into(),
            "alpha".into(),
            "SubNetwork".into(),
        ];
        cfg.order_columns(&mut cols, &["SubNetwork", "MeContext"]);
        assert_eq!(cols, vec!["SubNetwork", "MeContext", "alpha", "zeta"]);
    }

    #[test]
    fn file_names_and_validation() {
        let cfg = OutputConfig {
            file_prefix: "ERI_".into(),
            file_suffix: "_20261201".into(),
            ..Default::default()
        };
        assert_eq!(
            cfg.file_name_for("EUtranCellFDD").unwrap(),
            "ERI_EUtranCellFDD_20261201.csv"
        );
        assert!(OutputPreset::DuckDbDirect
            .to_config()
            .file_name_for("X")
            .is_none());

        let bad = OutputConfig {
            delimiter: '"',
            ..Default::default()
        };
        assert!(bad.validate().is_err());
    }
}
