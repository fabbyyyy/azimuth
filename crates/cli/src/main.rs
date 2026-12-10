//! `azimuth` — command-line interface for Azimuth.

use std::path::PathBuf;
use std::process::ExitCode;

use azimuth_parsers::{OutputFormat, OutputPreset, VendorFormat};
use clap::{Args, Parser, Subcommand, ValueEnum};

#[derive(Debug, Parser)]
#[command(
    name = "azimuth",
    version,
    about = "Parse, inspect, convert, query and audit mobile network CM/PM dumps",
    propagate_version = true
)]
struct Cli {
    /// Increase log verbosity (-v, -vv).
    #[arg(short, long, action = clap::ArgAction::Count, global = true)]
    verbose: u8,

    /// Emit machine-readable JSON instead of human output where supported.
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Parse vendor dumps (files, folders or archives) into CSV/Parquet/XLSX/DuckDB.
    Parse(ParseArgs),
    /// List MOs, attributes and metadata without writing output.
    Inspect(InspectArgs),
    /// Convert between output formats (e.g. CSV folder -> Parquet / DuckDB).
    Convert(ConvertArgs),
    /// Run SQL against a project `.duckdb` database.
    Query(QueryArgs),
    /// Audit a project against a baseline rule set.
    Audit(AuditArgs),
    /// Benchmark parser throughput on sample inputs.
    Bench(BenchArgs),
    /// List supported vendor formats and built-in output presets.
    Formats,
    /// Show versions, the app config directory and recent projects.
    Info,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum VendorArg {
    Auto,
    EricssonBulkCm,
    HuaweiCfgMml,
    HuaweiGExport,
    NokiaRaml,
    ZteCm,
    EricssonCnaiV2,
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

#[derive(Debug, Clone, Copy, ValueEnum)]
enum FormatArg {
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

#[derive(Debug, Clone, Copy, ValueEnum)]
enum PresetArg {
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

#[derive(Debug, Args)]
struct ParseArgs {
    /// Input files, folders or archives (.zip, .gz, .7z).
    #[arg(required = true)]
    inputs: Vec<PathBuf>,
    /// Output directory for file formats.
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Vendor format (auto-detected by default).
    #[arg(long, value_enum, default_value = "auto")]
    vendor: VendorArg,
    /// Output format.
    #[arg(short, long, value_enum)]
    format: Option<FormatArg>,
    /// Start from a built-in output preset.
    #[arg(long, value_enum)]
    preset: Option<PresetArg>,
    /// Field delimiter for delimited output.
    #[arg(short, long)]
    delimiter: Option<char>,
    /// Target project database for DuckDB output.
    #[arg(long)]
    project: Option<PathBuf>,
    /// Only include these MOs (exact names or globs, repeatable).
    #[arg(long = "mo")]
    include_mos: Vec<String>,
    /// Exclude these MOs (exact names or globs, repeatable).
    #[arg(long = "exclude-mo")]
    exclude_mos: Vec<String>,
}

#[derive(Debug, Args)]
struct InspectArgs {
    #[arg(required = true)]
    inputs: Vec<PathBuf>,
    #[arg(long, value_enum, default_value = "auto")]
    vendor: VendorArg,
}

#[derive(Debug, Args)]
struct ConvertArgs {
    /// Source file or folder.
    input: PathBuf,
    /// Destination file, folder or `.duckdb` project.
    output: PathBuf,
    #[arg(short, long, value_enum, default_value = "parquet")]
    format: FormatArg,
}

#[derive(Debug, Args)]
struct QueryArgs {
    /// Project `.duckdb` file.
    #[arg(short, long)]
    project: PathBuf,
    /// SQL to execute.
    sql: String,
    /// Write results to a file (format from extension: .csv, .parquet, .xlsx).
    #[arg(short, long)]
    output: Option<PathBuf>,
}

#[derive(Debug, Args)]
struct AuditArgs {
    /// Project `.duckdb` file.
    #[arg(short, long)]
    project: PathBuf,
    /// Baseline set name or id.
    #[arg(short, long)]
    baseline: String,
    /// Write the discrepancy report to this `.xlsx` file.
    #[arg(short, long)]
    output: Option<PathBuf>,
}

#[derive(Debug, Args)]
struct BenchArgs {
    #[arg(required = true)]
    inputs: Vec<PathBuf>,
    #[arg(long, value_enum, default_value = "auto")]
    vendor: VendorArg,
    /// Number of iterations.
    #[arg(short = 'n', long, default_value_t = 3)]
    iterations: u32,
}

fn not_yet(command: &str, phase: &str) -> anyhow::Result<()> {
    anyhow::bail!("`azimuth {command}` is not yet implemented (planned for {phase})")
}

fn run(cli: Cli) -> anyhow::Result<()> {
    match cli.command {
        Command::Parse(args) => {
            let mut config = args
                .preset
                .map(|p| OutputPreset::from(p).to_config())
                .unwrap_or_default();
            if let Some(f) = args.format {
                config.format = f.into();
            }
            if let Some(d) = args.delimiter {
                config.delimiter = d;
            }
            config.include_mos = args.include_mos;
            config.exclude_mos = args.exclude_mos;
            config.validate()?;
            tracing::debug!(
                inputs = ?args.inputs,
                output = ?args.output,
                project = ?args.project,
                vendor = %VendorFormat::from(args.vendor),
                "parse requested with config {}",
                serde_json::to_string(&config)?
            );
            not_yet("parse", "Phase 1 (streaming parsers)")
        }
        Command::Inspect(args) => {
            tracing::debug!(inputs = ?args.inputs, vendor = %VendorFormat::from(args.vendor), "inspect requested");
            not_yet("inspect", "Phase 1 (streaming parsers)")
        }
        Command::Convert(args) => {
            tracing::debug!(?args, format = ?OutputFormat::from(args.format), "convert requested");
            not_yet("convert", "Phase 1 (output writers)")
        }
        Command::Query(args) => {
            tracing::debug!(?args, "query requested");
            not_yet("query", "Phase 2 (SQL Studio)")
        }
        Command::Audit(args) => {
            tracing::debug!(?args, "audit requested");
            not_yet("audit", "Phase 4 (Baseline Audit)")
        }
        Command::Bench(args) => {
            tracing::debug!(?args, vendor = %VendorFormat::from(args.vendor), "bench requested");
            not_yet("bench", "Phase 1 (streaming parsers)")
        }
        Command::Formats => print_formats(cli.json),
        Command::Info => print_info(cli.json),
    }
}

fn print_info(json: bool) -> anyhow::Result<()> {
    let config_dir = azimuth_engine::default_config_dir();
    // Read-only: only load metadata if the config dir already exists.
    let recent = if config_dir.is_dir() {
        azimuth_engine::WorkspaceManager::new(&config_dir)?.list_recent_projects()
    } else {
        Vec::new()
    };
    if json {
        let info = serde_json::json!({
            "version": env!("CARGO_PKG_VERSION"),
            "engine_version": azimuth_engine::VERSION,
            "parsers_version": azimuth_parsers::VERSION,
            "config_dir": config_dir,
            "recent_projects": recent,
        });
        println!("{}", serde_json::to_string_pretty(&info)?);
        return Ok(());
    }
    println!("azimuth {}", env!("CARGO_PKG_VERSION"));
    println!("  engine   {}", azimuth_engine::VERSION);
    println!("  parsers  {}", azimuth_parsers::VERSION);
    println!("  config   {}", config_dir.display());
    if recent.is_empty() {
        println!("\nNo recent projects.");
    } else {
        println!("\nRecent projects:");
        for p in recent {
            let flag = if p.exists { "" } else { "  (missing)" };
            println!("  {:<24} {}{}", p.name, p.path.display(), flag);
        }
    }
    Ok(())
}

fn print_formats(json: bool) -> anyhow::Result<()> {
    if json {
        let formats: Vec<_> = VendorFormat::ALL
            .iter()
            .map(|f| serde_json::json!({"id": f.id(), "label": f.label(), "vendor": f.vendor(), "domain": f.domain()}))
            .collect();
        let presets: Vec<_> = OutputPreset::ALL
            .iter()
            .map(|p| serde_json::json!({"id": p.id(), "label": p.label(), "config": p.to_config()}))
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(
                &serde_json::json!({"formats": formats, "presets": presets})
            )?
        );
        return Ok(());
    }
    println!("Vendor formats:");
    for f in VendorFormat::ALL {
        println!("  {:<20} {}", f.id(), f.label());
    }
    println!("\nOutput presets:");
    for p in OutputPreset::ALL {
        println!("  {:<24} {}", p.id(), p.label());
    }
    Ok(())
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let level = match cli.verbose {
        0 => "warn",
        1 => "info",
        _ => "debug",
    };
    let filter = tracing_subscriber::EnvFilter::try_from_env("AZIMUTH_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(level));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();

    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn parse_subcommand_is_stubbed() {
        let cli = Cli::try_parse_from(["azimuth", "parse", "dump.xml", "-d", ";"]).unwrap();
        let err = run(cli).unwrap_err().to_string();
        assert!(err.contains("not yet implemented"));
    }
}
