//! `azimuth parse` and `azimuth inspect`.

use std::path::PathBuf;
use std::time::Instant;

use azimuth_engine::parsers::{
    new_cancel_token, ColumnCasing, ColumnOrder, LineEnding, OutputConfig, OutputFormat,
    OutputPreset, ParseProgress, ParseRequest, ParseSummary, QuotingMode, VendorFormat,
};
use azimuth_engine::{inspect_inputs, parse_and_ingest};
use clap::{Args, ValueEnum};
use serde_json::json;

use crate::util::{
    absolute, fmt_bytes, fmt_count, parse_delimiter, print_json, print_table, short_path,
    ProgressLine, Project,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum VendorArg {
    Auto,
    #[value(name = "ericsson-bulkcm", alias = "bulkcm")]
    EricssonBulkCm,
    #[value(name = "huawei-cfgmml", alias = "cfgmml")]
    HuaweiCfgMml,
    #[value(name = "huawei-gexport", alias = "gexport")]
    HuaweiGExport,
    #[value(name = "nokia-raml", alias = "raml")]
    NokiaRaml,
    #[value(name = "zte-cm", alias = "zte")]
    ZteCm,
    #[value(name = "ericsson-cnaiv2", alias = "cnaiv2")]
    EricssonCnaiV2,
    #[value(name = "pm-meascollec", alias = "pm")]
    PmMeasCollec,
}

impl From<VendorArg> for VendorFormat {
    fn from(v: VendorArg) -> Self {
        match v {
            VendorArg::Auto => VendorFormat::Auto,
            VendorArg::EricssonBulkCm => VendorFormat::EricssonBulkCm,
            VendorArg::HuaweiCfgMml => VendorFormat::HuaweiCfgMml,
            VendorArg::HuaweiGExport => VendorFormat::HuaweiGExport,
            VendorArg::NokiaRaml => VendorFormat::NokiaRaml,
            VendorArg::ZteCm => VendorFormat::ZteCm,
            VendorArg::EricssonCnaiV2 => VendorFormat::EricssonCnaiV2,
            VendorArg::PmMeasCollec => VendorFormat::PmMeasCollec,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum FormatArg {
    Csv,
    Tsv,
    Parquet,
    Xlsx,
    Duckdb,
    CsvDuckdb,
    ParquetDuckdb,
}

impl From<FormatArg> for OutputFormat {
    fn from(f: FormatArg) -> Self {
        match f {
            FormatArg::Csv => OutputFormat::Csv,
            FormatArg::Tsv => OutputFormat::Tsv,
            FormatArg::Parquet => OutputFormat::Parquet,
            FormatArg::Xlsx => OutputFormat::Xlsx,
            FormatArg::Duckdb => OutputFormat::DuckDb,
            FormatArg::CsvDuckdb => OutputFormat::CsvAndDuckDb,
            FormatArg::ParquetDuckdb => OutputFormat::ParquetAndDuckDb,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum PresetArg {
    StandardCsv,
    ExcelLatamSemicolon,
    SpaceDelimitedSorted,
    ParquetAnalytics,
    DuckdbDirect,
    ExcelWorkbook,
}

impl From<PresetArg> for OutputPreset {
    fn from(p: PresetArg) -> Self {
        match p {
            PresetArg::StandardCsv => OutputPreset::StandardCsv,
            PresetArg::ExcelLatamSemicolon => OutputPreset::ExcelLatamSemicolon,
            PresetArg::SpaceDelimitedSorted => OutputPreset::SpaceDelimitedSorted,
            PresetArg::ParquetAnalytics => OutputPreset::ParquetAnalytics,
            PresetArg::DuckdbDirect => OutputPreset::DuckDbDirect,
            PresetArg::ExcelWorkbook => OutputPreset::ExcelWorkbook,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum QuotingArg {
    Minimal,
    Always,
    NonNumeric,
}

impl From<QuotingArg> for QuotingMode {
    fn from(q: QuotingArg) -> Self {
        match q {
            QuotingArg::Minimal => QuotingMode::Minimal,
            QuotingArg::Always => QuotingMode::Always,
            QuotingArg::NonNumeric => QuotingMode::NonNumeric,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum LineEndingArg {
    Lf,
    Crlf,
}

impl From<LineEndingArg> for LineEnding {
    fn from(l: LineEndingArg) -> Self {
        match l {
            LineEndingArg::Lf => LineEnding::Lf,
            LineEndingArg::Crlf => LineEnding::Crlf,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ColumnOrderArg {
    Discovered,
    Alphabetical,
    KeysFirst,
}

impl From<ColumnOrderArg> for ColumnOrder {
    fn from(c: ColumnOrderArg) -> Self {
        match c {
            ColumnOrderArg::Discovered => ColumnOrder::Discovered,
            ColumnOrderArg::Alphabetical => ColumnOrder::Alphabetical,
            ColumnOrderArg::KeysFirst => ColumnOrder::AlphabeticalKeysFirst,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ColumnCasingArg {
    Original,
    Lowercase,
    SnakeCase,
}

impl From<ColumnCasingArg> for ColumnCasing {
    fn from(c: ColumnCasingArg) -> Self {
        match c {
            ColumnCasingArg::Original => ColumnCasing::Original,
            ColumnCasingArg::Lowercase => ColumnCasing::Lowercase,
            ColumnCasingArg::SnakeCase => ColumnCasing::SnakeCase,
        }
    }
}

#[derive(Debug, Args)]
pub struct ParseArgs {
    /// Input files, folders or archives (.zip, .gz, .7z).
    #[arg(required = true)]
    pub inputs: Vec<PathBuf>,
    /// Vendor format (auto-detected by default).
    #[arg(short, long, value_enum, default_value = "auto")]
    pub vendor: VendorArg,
    /// Output directory for file formats (CSV/TSV/XLSX/Parquet).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Project `.duckdb` database for DuckDB output (created if missing).
    #[arg(long)]
    pub db: Option<PathBuf>,
    /// Start from a built-in output preset (flags below override it).
    #[arg(long, value_enum)]
    pub preset: Option<PresetArg>,
    /// Output format [default: csv, or duckdb / csv-duckdb when --db is given].
    #[arg(long, value_enum)]
    pub format: Option<FormatArg>,
    /// Field delimiter: a character or tab, space, comma, semicolon, pipe.
    #[arg(long, value_parser = parse_delimiter)]
    pub delimiter: Option<char>,
    /// Quote character for delimited output.
    #[arg(long)]
    pub quote_char: Option<char>,
    /// Quoting policy for delimited output.
    #[arg(long, value_enum)]
    pub quoting: Option<QuotingArg>,
    /// Line terminator for delimited output.
    #[arg(long, value_enum)]
    pub line_ending: Option<LineEndingArg>,
    /// Prefix delimited files with a UTF-8 BOM (Excel friendly).
    #[arg(long)]
    pub utf8_bom: bool,
    /// Column ordering within each MO.
    #[arg(long, value_enum)]
    pub column_order: Option<ColumnOrderArg>,
    /// Column name casing.
    #[arg(long, value_enum)]
    pub column_casing: Option<ColumnCasingArg>,
    /// Text written for missing values.
    #[arg(long)]
    pub null_value: Option<String>,
    /// Separator used to flatten multi-valued attributes.
    #[arg(long)]
    pub list_separator: Option<String>,
    /// Only include these MOs (names or globs; repeatable or comma-separated).
    #[arg(long = "include-mo", value_delimiter = ',')]
    pub include_mos: Vec<String>,
    /// Exclude these MOs (names or globs; repeatable or comma-separated).
    #[arg(long = "exclude-mo", value_delimiter = ',')]
    pub exclude_mos: Vec<String>,
    /// Only include these columns (names or globs; repeatable or comma-separated).
    #[arg(long = "include-col", value_delimiter = ',')]
    pub include_cols: Vec<String>,
    /// Exclude these columns (names or globs; repeatable or comma-separated).
    #[arg(long = "exclude-col", value_delimiter = ',')]
    pub exclude_cols: Vec<String>,
    /// Maximum rows written per MO.
    #[arg(long)]
    pub max_rows: Option<usize>,
    /// Output file name prefix.
    #[arg(long)]
    pub prefix: Option<String>,
    /// Output file name suffix.
    #[arg(long)]
    pub suffix: Option<String>,
    /// Keep existing files (and append to existing DuckDB tables).
    #[arg(long)]
    pub no_overwrite: bool,
    /// Snapshot tag for DuckDB tables (e.g. 2026-12-01).
    #[arg(long)]
    pub snapshot: Option<String>,
    /// Split Huawei switch values (A-1&B-0) into one column per switch.
    #[arg(long)]
    pub separate_switches: bool,
    /// Do not emit per-file metadata columns (FILENAME, DATETIME, ...).
    #[arg(long)]
    pub no_meta_columns: bool,
}

impl ParseArgs {
    /// Build the effective output configuration.
    pub fn config(&self) -> anyhow::Result<OutputConfig> {
        let mut c = self
            .preset
            .map(|p| OutputPreset::from(p).to_config())
            .unwrap_or_default();
        c.format = match (self.format, self.preset, &self.db, &self.output) {
            (Some(f), _, _, _) => f.into(),
            // A preset combined with --db also loads the project database.
            (None, Some(p), Some(_), _) => match c.format {
                OutputFormat::Csv => OutputFormat::CsvAndDuckDb,
                OutputFormat::Parquet => OutputFormat::ParquetAndDuckDb,
                f if f.writes_duckdb() => f,
                f => anyhow::bail!(
                    "--db cannot be combined with preset {:?}: {f:?} output cannot also be \
                     loaded into DuckDB (pass --format explicitly)",
                    OutputPreset::from(p).id()
                ),
            },
            (None, Some(_), None, _) => c.format,
            (None, None, Some(_), None) => OutputFormat::DuckDb,
            (None, None, Some(_), Some(_)) => OutputFormat::CsvAndDuckDb,
            (None, None, None, _) => OutputFormat::Csv,
        };
        if c.format == OutputFormat::DuckDb && self.output.is_some() {
            anyhow::bail!(
                "-o/--output is not used by DuckDB-only output; drop it or use \
                 --format csv-duckdb / parquet-duckdb"
            );
        }
        if let Some(d) = self.delimiter {
            c.delimiter = d;
        }
        if let Some(q) = self.quote_char {
            c.quote_char = q;
        }
        if let Some(q) = self.quoting {
            c.quoting = q.into();
        }
        if let Some(l) = self.line_ending {
            c.line_ending = l.into();
        }
        if self.utf8_bom {
            c.utf8_bom = true;
        }
        if let Some(o) = self.column_order {
            c.column_order = o.into();
        }
        if let Some(o) = self.column_casing {
            c.column_casing = o.into();
        }
        if let Some(v) = &self.null_value {
            c.null_value = v.clone();
        }
        if let Some(v) = &self.list_separator {
            c.list_separator = v.clone();
        }
        c.include_mos.extend(self.include_mos.iter().cloned());
        c.exclude_mos.extend(self.exclude_mos.iter().cloned());
        c.include_columns.extend(self.include_cols.iter().cloned());
        c.exclude_columns.extend(self.exclude_cols.iter().cloned());
        if self.max_rows.is_some() {
            c.max_rows_per_mo = self.max_rows;
        }
        if let Some(p) = &self.prefix {
            c.file_prefix = p.clone();
        }
        if let Some(s) = &self.suffix {
            c.file_suffix = s.clone();
        }
        if self.no_overwrite {
            c.overwrite = false;
        }
        if self.snapshot.is_some() {
            c.snapshot_tag = self.snapshot.clone();
        }
        if self.separate_switches {
            c.separate_switches = true;
        }
        if self.no_meta_columns {
            c.include_meta_columns = false;
        }
        c.validate()?;
        Ok(c)
    }
}

pub fn run_parse(args: ParseArgs, json_out: bool) -> anyhow::Result<()> {
    let config = args.config()?;
    let format = config.format;
    if format.writes_duckdb() && args.db.is_none() {
        anyhow::bail!("--db <project.duckdb> is required for {format:?} output");
    }
    if format.writes_files() && args.output.is_none() {
        anyhow::bail!("-o/--output <dir> is required for {format:?} output");
    }
    let project = match (&args.db, format.writes_duckdb()) {
        (Some(db), true) => Some(Project::open_or_create(db, true)?),
        _ => None,
    };
    let request = ParseRequest {
        inputs: args.inputs.clone(),
        output_dir: args.output.clone(),
        vendor: args.vendor.into(),
        output: config,
    };
    let line = ProgressLine::new(json_out);
    let progress = |p: ParseProgress| line.update(&p);
    let start = Instant::now();
    let result = parse_and_ingest(
        project.as_ref().map(|p| &p.ws),
        &request,
        &progress,
        &new_cancel_token(),
    );
    line.clear();
    let summary = result?;
    let elapsed_ms = start.elapsed().as_millis() as u64;
    let db_path = project.as_ref().map(|p| p.info.path.clone());

    if json_out {
        return print_json(&json!({
            "summary": summary,
            "format": format,
            "output_dir": args.output.as_deref().map(absolute),
            "db": db_path,
            "elapsed_ms": elapsed_ms,
            "throughput_mb_s": throughput(summary.bytes_processed, elapsed_ms),
        }));
    }
    print_parse_summary(&summary, elapsed_ms);
    if let Some(dir) = &args.output {
        if format.writes_files() {
            println!("  output     {}", absolute(dir).display());
        }
    }
    if let Some(db) = db_path {
        println!("  database   {}", db.display());
    }
    Ok(())
}

pub fn throughput(bytes: u64, ms: u64) -> f64 {
    if ms == 0 {
        0.0
    } else {
        bytes as f64 / 1_048_576.0 / (ms as f64 / 1000.0)
    }
}

fn print_parse_summary(s: &ParseSummary, elapsed_ms: u64) {
    println!(
        "Parsed {} file(s) as {} — {} rows in {} MO(s)\n",
        s.files_processed,
        s.vendor.label(),
        fmt_count(s.total_rows),
        s.mos.len()
    );
    let rows: Vec<Vec<String>> = s
        .mos
        .iter()
        .map(|m| {
            let target = match (&m.output_path, &m.table_name) {
                (Some(p), Some(t)) => format!("{} + {t}", short_path(p)),
                (Some(p), None) => short_path(p),
                (None, Some(t)) => t.clone(),
                (None, None) => "-".into(),
            };
            vec![
                m.mo_name.clone(),
                fmt_count(m.row_count),
                m.columns.len().to_string(),
                target,
            ]
        })
        .collect();
    print_table(&["MO", "ROWS", "COLS", "OUTPUT"], &rows);
    println!();
    println!(
        "  input      {} in {} file(s)",
        fmt_bytes(s.bytes_processed),
        s.files_processed
    );
    println!(
        "  elapsed    {elapsed_ms} ms ({:.1} MB/s)",
        throughput(s.bytes_processed, elapsed_ms)
    );
    for f in &s.files_skipped {
        println!("  skipped    {}", f.display());
    }
    for w in &s.warnings {
        println!("  warning    {w}");
    }
}

#[derive(Debug, Args)]
pub struct InspectArgs {
    /// Input files, folders or archives.
    #[arg(required = true)]
    pub inputs: Vec<PathBuf>,
    /// Vendor format (auto-detected by default).
    #[arg(short, long, value_enum, default_value = "auto")]
    pub vendor: VendorArg,
}

pub fn run_inspect(args: InspectArgs, json_out: bool) -> anyhow::Result<()> {
    let report = inspect_inputs(&args.inputs, args.vendor.into(), &new_cancel_token())?;
    if json_out {
        return print_json(&report);
    }
    let label = report
        .detected_format
        .map(|f| f.label())
        .unwrap_or("unknown");
    println!(
        "{label} — {} file(s), {}\n",
        report.files.len(),
        fmt_bytes(report.total_bytes)
    );
    println!("Files:");
    for f in &report.files {
        let size = std::fs::metadata(f).map(|m| m.len()).ok();
        match size {
            Some(s) => println!("  {}  ({})", f.display(), fmt_bytes(s)),
            None => println!("  {}", f.display()),
        }
    }
    if !report.metadata.is_empty() {
        println!("\nMetadata:");
        for (k, v) in &report.metadata {
            println!("  {k:<20} {v}");
        }
    }
    println!("\nManaged objects ({}):", report.mos.len());
    let rows: Vec<Vec<String>> = report
        .mos
        .iter()
        .map(|m| {
            vec![
                m.mo_name.clone(),
                fmt_count(m.instance_count),
                m.attributes.len().to_string(),
            ]
        })
        .collect();
    print_table(&["MO", "ROWS", "COLUMNS"], &rows);
    for w in &report.warnings {
        println!("  warning: {w}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct T {
        #[command(flatten)]
        args: ParseArgs,
    }

    fn cfg(argv: &[&str]) -> OutputConfig {
        let mut v = vec!["t"];
        v.extend_from_slice(argv);
        T::try_parse_from(v).unwrap().args.config().unwrap()
    }

    #[test]
    fn format_defaults_follow_targets() {
        assert_eq!(cfg(&["a.xml", "-o", "out"]).format, OutputFormat::Csv);
        assert_eq!(
            cfg(&["a.xml", "--db", "p.duckdb"]).format,
            OutputFormat::DuckDb
        );
        assert_eq!(
            cfg(&["a.xml", "--db", "p.duckdb", "-o", "o"]).format,
            OutputFormat::CsvAndDuckDb
        );
        assert_eq!(
            cfg(&["a.xml", "--preset", "parquet-analytics"]).format,
            OutputFormat::Parquet
        );
    }

    fn cfg_err(argv: &[&str]) -> String {
        let mut v = vec!["t"];
        v.extend_from_slice(argv);
        T::try_parse_from(v)
            .unwrap()
            .args
            .config()
            .unwrap_err()
            .to_string()
    }

    #[test]
    fn preset_with_db_also_writes_duckdb() {
        let db = ["--db", "p.duckdb", "-o", "out"];
        let with = |preset: &str| {
            let mut v = vec!["a.xml", "--preset", preset];
            v.extend_from_slice(&db);
            cfg(&v)
        };
        assert_eq!(with("standard-csv").format, OutputFormat::CsvAndDuckDb);
        assert_eq!(
            with("excel-latam-semicolon").format,
            OutputFormat::CsvAndDuckDb
        );
        assert_eq!(
            with("parquet-analytics").format,
            OutputFormat::ParquetAndDuckDb
        );
        // Preset dialect is kept while upgrading.
        assert_eq!(with("excel-latam-semicolon").delimiter, ';');
        assert_eq!(
            cfg(&["a.xml", "--preset", "duckdb-direct", "--db", "p.duckdb"]).format,
            OutputFormat::DuckDb
        );
        // Formats that cannot also write DuckDB fail fast.
        let err = cfg_err(&[
            "a.xml",
            "--preset",
            "excel-workbook",
            "--db",
            "p.duckdb",
            "-o",
            "o",
        ]);
        assert!(err.contains("--db cannot be combined"), "{err}");
        // An explicit --format still wins.
        assert_eq!(
            cfg(&[
                "a.xml",
                "--preset",
                "standard-csv",
                "--db",
                "p.duckdb",
                "-o",
                "o",
                "--format",
                "csv"
            ])
            .format,
            OutputFormat::Csv
        );
        // -o makes no sense for DuckDB-only output.
        let err = cfg_err(&[
            "a.xml",
            "--preset",
            "duckdb-direct",
            "--db",
            "p.duckdb",
            "-o",
            "o",
        ]);
        assert!(err.contains("-o/--output is not used"), "{err}");
        let err = cfg_err(&["a.xml", "--format", "duckdb", "--db", "p.duckdb", "-o", "o"]);
        assert!(err.contains("-o/--output is not used"), "{err}");
    }

    #[test]
    fn flags_override_preset() {
        let c = cfg(&[
            "a.xml",
            "--preset",
            "excel-latam-semicolon",
            "--delimiter",
            "pipe",
            "--quoting",
            "always",
            "--column-casing",
            "snake-case",
            "--include-mo",
            "A,B*",
            "--no-overwrite",
            "--no-meta-columns",
            "--max-rows",
            "10",
        ]);
        assert_eq!(c.delimiter, '|');
        assert!(c.utf8_bom);
        assert_eq!(c.quoting, QuotingMode::Always);
        assert_eq!(c.column_casing, ColumnCasing::SnakeCase);
        assert_eq!(c.include_mos, vec!["A", "B*"]);
        assert!(!c.overwrite);
        assert!(!c.include_meta_columns);
        assert_eq!(c.max_rows_per_mo, Some(10));
    }
}
