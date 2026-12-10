//! `azimuth` — command-line interface for Azimuth.

mod audit;
mod bench;
mod convert;
mod parse;
mod query;
mod util;

use std::process::ExitCode;

use azimuth_parsers::{OutputPreset, VendorFormat};
use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "azimuth",
    version,
    about = "Parse, inspect, convert, query and audit mobile network CM/PM dumps",
    propagate_version = true
)]
struct Cli {
    /// Increase log verbosity (--verbose, --verbose --verbose).
    #[arg(long, action = clap::ArgAction::Count, global = true)]
    verbose: u8,

    /// Emit machine-readable JSON instead of human output.
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Parse vendor dumps (files, folders or archives) into CSV/TSV/XLSX/Parquet/DuckDB.
    Parse(parse::ParseArgs),
    /// Detect the vendor format and list MOs with row and column counts.
    Inspect(parse::InspectArgs),
    /// File conversions: CSV → XLSX, sectors → KML/KMZ, table → Parquet.
    Convert(convert::ConvertArgs),
    /// Run SQL against a project `.duckdb` database.
    Query(query::QueryArgs),
    /// Baseline audits and snapshot diffs on a project database.
    Audit(audit::AuditArgs),
    /// Benchmark streaming parse throughput on a synthetic multi-site dump.
    Bench(bench::BenchArgs),
    /// List supported vendor formats and built-in output presets.
    Formats,
    /// Show versions, the app config directory and recent projects.
    Info,
}

fn run(cli: Cli) -> anyhow::Result<()> {
    let json = cli.json;
    match cli.command {
        Command::Parse(args) => parse::run_parse(args, json),
        Command::Inspect(args) => parse::run_inspect(args, json),
        Command::Convert(args) => convert::run_convert(args, json),
        Command::Query(args) => query::run_query(args, json),
        Command::Audit(args) => audit::run_audit(args, json),
        Command::Bench(args) => bench::run_bench(args, json),
        Command::Formats => print_formats(json),
        Command::Info => print_info(json),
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
    fn subcommands_parse() {
        for argv in [
            vec![
                "azimuth",
                "parse",
                "a.xml",
                "-v",
                "ericsson-bulkcm",
                "-o",
                "out",
            ],
            vec!["azimuth", "inspect", "a.xml", "-v", "cfgmml", "--json"],
            vec!["azimuth", "convert", "csv-to-xlsx", "a.csv", "-o", "a.xlsx"],
            vec![
                "azimuth",
                "convert",
                "kml",
                "s.csv",
                "-o",
                "s.kmz",
                "--color-by",
                "band",
            ],
            vec![
                "azimuth",
                "convert",
                "to-parquet",
                "a.csv",
                "-o",
                "a.parquet",
            ],
            vec![
                "azimuth", "query", "p.duckdb", "SELECT 1", "--format", "csv",
            ],
            vec![
                "azimuth", "audit", "baseline", "p.duckdb", "--rules", "r.csv",
            ],
            vec![
                "azimuth", "audit", "diff", "p.duckdb", "--left", "a", "--right", "b",
            ],
            vec!["azimuth", "bench", "--sites", "5", "--format", "parquet"],
        ] {
            Cli::try_parse_from(&argv).unwrap_or_else(|e| panic!("{argv:?}: {e}"));
        }
    }
}
