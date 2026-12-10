//! `azimuth bench`: synthetic end-to-end parser throughput benchmark.

use std::time::Instant;

use azimuth_engine::parse_and_ingest;
use azimuth_engine::parsers::bench::{generate_synthetic_bulkcm, generate_synthetic_cfgmml};
use azimuth_engine::parsers::{new_cancel_token, OutputFormat, ParseProgress, ParseRequest};
use clap::{Args, ValueEnum};
use serde::Serialize;

use crate::util::{fmt_bytes, fmt_count, print_json, ProgressLine, Project};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BenchVendor {
    #[value(alias = "ericsson-bulkcm")]
    Bulkcm,
    #[value(alias = "huawei-cfgmml")]
    Cfgmml,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BenchFormat {
    Csv,
    Parquet,
    Duckdb,
}

#[derive(Debug, Args)]
pub struct BenchArgs {
    /// Synthetic dump flavour.
    #[arg(short, long, value_enum, default_value = "bulkcm")]
    pub vendor: BenchVendor,
    /// Number of sites to generate.
    #[arg(long, default_value_t = 200)]
    pub sites: usize,
    /// Cells per site.
    #[arg(long, default_value_t = 6)]
    pub cells_per_site: usize,
    /// Output target exercised by the benchmark.
    #[arg(long, value_enum, default_value = "csv")]
    pub format: BenchFormat,
}

#[derive(Debug, Serialize)]
pub struct BenchReport {
    pub vendor: BenchVendor,
    pub format: BenchFormat,
    pub sites: usize,
    pub cells_per_site: usize,
    pub input_bytes: u64,
    pub input_mb: f64,
    pub generate_ms: u64,
    pub elapsed_ms: u64,
    pub rows: u64,
    pub mos: usize,
    pub mb_per_s: f64,
    pub rows_per_s: f64,
}

pub fn run_bench(args: BenchArgs, json_out: bool) -> anyhow::Result<()> {
    if args.sites == 0 || args.cells_per_site == 0 {
        anyhow::bail!("--sites and --cells-per-site must be greater than zero");
    }
    let dir = tempfile::tempdir()?;
    let input = dir.path().join(match args.vendor {
        BenchVendor::Bulkcm => "synthetic_bulkcm.xml",
        BenchVendor::Cfgmml => "synthetic_cfgmml.txt",
    });
    let g = Instant::now();
    let input_bytes = match args.vendor {
        BenchVendor::Bulkcm => generate_synthetic_bulkcm(&input, args.sites, args.cells_per_site)?,
        BenchVendor::Cfgmml => generate_synthetic_cfgmml(&input, args.sites, args.cells_per_site)?,
    };
    let generate_ms = g.elapsed().as_millis() as u64;

    let mut request = ParseRequest::new(vec![input]);
    request.output.format = match args.format {
        BenchFormat::Csv => OutputFormat::Csv,
        BenchFormat::Parquet => OutputFormat::Parquet,
        BenchFormat::Duckdb => OutputFormat::DuckDb,
    };
    request.output_dir = Some(dir.path().join("out"));
    let project = match args.format {
        BenchFormat::Duckdb => Some(Project::open_or_create(
            &dir.path().join("bench.duckdb"),
            true,
        )?),
        _ => None,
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
    let elapsed = start.elapsed();
    line.clear();
    let summary = result?;
    drop(project);

    let secs = elapsed.as_secs_f64().max(1e-9);
    let input_mb = input_bytes as f64 / 1_048_576.0;
    let report = BenchReport {
        vendor: args.vendor,
        format: args.format,
        sites: args.sites,
        cells_per_site: args.cells_per_site,
        input_bytes,
        input_mb,
        generate_ms,
        elapsed_ms: elapsed.as_millis() as u64,
        rows: summary.total_rows,
        mos: summary.mos.len(),
        mb_per_s: input_mb / secs,
        rows_per_s: summary.total_rows as f64 / secs,
    };
    if json_out {
        return print_json(&report);
    }
    println!(
        "azimuth bench — {} → {}, {} sites × {} cells",
        format!("{:?}", report.vendor).to_lowercase(),
        format!("{:?}", report.format).to_lowercase(),
        report.sites,
        report.cells_per_site
    );
    println!(
        "  input      {} ({} ms to generate)",
        fmt_bytes(report.input_bytes),
        report.generate_ms
    );
    println!(
        "  parsed     {} rows in {} MO(s)",
        fmt_count(report.rows),
        report.mos
    );
    println!("  elapsed    {} ms", report.elapsed_ms);
    println!(
        "  throughput {:.1} MB/s · {} rows/s",
        report.mb_per_s,
        fmt_count(report.rows_per_s.round() as u64)
    );
    Ok(())
}
