//! `azimuth convert`: CSV → XLSX, sectors → KML/KMZ, tabular → Parquet.

use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::Context;
use azimuth_engine::duckdb::{appender_params_from_iter, Connection};
use azimuth_engine::gis::{
    load_gis_sectors_from_csv, load_gis_sectors_from_xlsx, GisColumnMapping,
};
use azimuth_engine::sql_util::{
    dedupe_headers, quote_ident, quote_literal, quote_path, read_tabular_file, tabular_kind,
    TabularFileKind,
};
use azimuth_engine::utilities::{
    combine_csvs_to_excel, generate_kml_or_kmz, CsvToExcelRequest, KmlColorBy, KmlOptions,
};
use clap::{Args, Subcommand, ValueEnum};
use serde_json::json;

use crate::util::{
    absolute, fmt_bytes, fmt_count, parse_delimiter, parse_optional_delimiter, print_json,
    print_table, short_path,
};

#[derive(Debug, Args)]
pub struct ConvertArgs {
    #[command(subcommand)]
    pub command: ConvertCommand,
}

#[derive(Debug, Subcommand)]
pub enum ConvertCommand {
    /// Combine CSV/TSV files (or folders of them) into one Excel workbook, one sheet each.
    CsvToXlsx(CsvToXlsxArgs),
    /// Build a KML/KMZ of sector wedges from a CSV/XLSX site database.
    Kml(Box<KmlArgs>),
    /// Convert a CSV/TSV/XLSX table to a ZSTD-compressed Parquet file.
    ToParquet(ToParquetArgs),
}

#[derive(Debug, Args)]
pub struct CsvToXlsxArgs {
    /// CSV/TSV/TXT files or folders.
    #[arg(required = true)]
    pub inputs: Vec<PathBuf>,
    /// Output workbook (.xlsx).
    #[arg(short, long)]
    pub output: PathBuf,
    /// Delimiter: auto, or a character / tab, space, comma, semicolon, pipe.
    #[arg(long, default_value = "auto")]
    pub delimiter: String,
    /// Recurse into sub-folders.
    #[arg(long)]
    pub recursive: bool,
    /// Keep every value as text (no numeric conversion).
    #[arg(long)]
    pub text_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ColorByArg {
    #[value(alias = "technology")]
    Tech,
    Band,
}

#[derive(Debug, Args)]
pub struct KmlArgs {
    /// Site database (.csv/.tsv/.txt or .xlsx).
    pub input: PathBuf,
    /// Output file (.kml or .kmz).
    #[arg(short, long)]
    pub output: PathBuf,
    /// Delimiter for text inputs (auto-detected by default).
    #[arg(long, value_parser = parse_delimiter)]
    pub delimiter: Option<char>,
    /// Sheet name for Excel inputs (first sheet by default).
    #[arg(long)]
    pub sheet: Option<String>,
    #[arg(long)]
    pub site_col: Option<String>,
    #[arg(long)]
    pub cell_col: Option<String>,
    #[arg(long)]
    pub lat_col: Option<String>,
    #[arg(long)]
    pub lon_col: Option<String>,
    #[arg(long)]
    pub azimuth_col: Option<String>,
    #[arg(long)]
    pub beamwidth_col: Option<String>,
    #[arg(long)]
    pub radius_col: Option<String>,
    #[arg(long)]
    pub band_col: Option<String>,
    #[arg(long)]
    pub tech_col: Option<String>,
    /// Colour wedges by technology or band.
    #[arg(long, value_enum, default_value = "tech")]
    pub color_by: ColorByArg,
    /// Document name shown in Google Earth.
    #[arg(long)]
    pub name: Option<String>,
    /// Override every sector radius (metres).
    #[arg(long)]
    pub radius: Option<f64>,
    /// Nest band folders inside technology folders.
    #[arg(long)]
    pub group_by_band: bool,
    /// Label wedges with cell names.
    #[arg(long)]
    pub labels: bool,
    /// Do not add a pin per site.
    #[arg(long)]
    pub no_site_pins: bool,
}

#[derive(Debug, Args)]
pub struct ToParquetArgs {
    /// Source table (.csv/.tsv/.txt or .xlsx).
    pub input: PathBuf,
    /// Output file (.parquet).
    #[arg(short, long)]
    pub output: PathBuf,
    /// Delimiter for text inputs (auto-detected by default).
    #[arg(long, value_parser = parse_delimiter)]
    pub delimiter: Option<char>,
    /// Sheet name for Excel inputs.
    #[arg(long)]
    pub sheet: Option<String>,
    /// Keep every column as VARCHAR instead of inferring types.
    #[arg(long)]
    pub all_varchar: bool,
}

pub fn run_convert(args: ConvertArgs, json_out: bool) -> anyhow::Result<()> {
    match args.command {
        ConvertCommand::CsvToXlsx(a) => csv_to_xlsx(a, json_out),
        ConvertCommand::Kml(a) => kml(*a, json_out),
        ConvertCommand::ToParquet(a) => to_parquet(a, json_out),
    }
}

fn csv_to_xlsx(a: CsvToXlsxArgs, json_out: bool) -> anyhow::Result<()> {
    parse_optional_delimiter(&a.delimiter).map_err(anyhow::Error::msg)?;
    let req = CsvToExcelRequest {
        inputs: a.inputs,
        output_path: a.output,
        delimiter: a.delimiter,
        auto_numeric: !a.text_only,
        recursive: a.recursive,
        ..Default::default()
    };
    let s = combine_csvs_to_excel(&req)?;
    if json_out {
        return print_json(&s);
    }
    println!(
        "Wrote {} ({}) — {} sheet(s), {} rows in {} ms\n",
        absolute(&s.output_path).display(),
        fmt_bytes(s.bytes),
        s.sheets.len(),
        fmt_count(s.total_rows),
        s.duration_ms
    );
    let rows: Vec<Vec<String>> = s
        .sheets
        .iter()
        .map(|sh| {
            vec![
                sh.sheet_name.clone(),
                short_path(&sh.source_file),
                fmt_count(sh.rows),
                sh.columns.to_string(),
                sh.delimiter.clone(),
                if sh.truncated { "yes" } else { "" }.into(),
            ]
        })
        .collect();
    print_table(
        &["SHEET", "SOURCE", "ROWS", "COLS", "DELIM", "TRUNCATED"],
        &rows,
    );
    Ok(())
}

fn kml(a: KmlArgs, json_out: bool) -> anyhow::Result<()> {
    let mapping = GisColumnMapping {
        site_id: a.site_col,
        cell_name: a.cell_col,
        lat: a.lat_col,
        lon: a.lon_col,
        azimuth: a.azimuth_col,
        beamwidth: a.beamwidth_col,
        radius_m: a.radius_col,
        band: a.band_col,
        technology: a.tech_col,
        ..Default::default()
    };
    let dataset = match tabular_kind(&a.input)? {
        TabularFileKind::Excel => {
            load_gis_sectors_from_xlsx(&a.input, a.sheet.as_deref(), &mapping)?
        }
        TabularFileKind::Delimited => load_gis_sectors_from_csv(&a.input, &mapping, a.delimiter)?,
    };
    if dataset.sectors.is_empty() {
        anyhow::bail!(
            "no valid sectors found in {} ({} rows skipped){}",
            a.input.display(),
            dataset.skipped_rows,
            dataset
                .warnings
                .first()
                .map(|w| format!(": {w}"))
                .unwrap_or_default()
        );
    }
    let mut options = KmlOptions {
        color_by: match a.color_by {
            ColorByArg::Tech => KmlColorBy::Technology,
            ColorByArg::Band => KmlColorBy::Band,
        },
        group_by_band: a.group_by_band,
        label_sectors: a.labels,
        include_site_placemarks: !a.no_site_pins,
        radius_override_m: a.radius,
        ..Default::default()
    };
    if let Some(n) = a.name {
        options.document_name = n;
    }
    let s = generate_kml_or_kmz(&dataset.sectors, &options, &a.output)?;
    if json_out {
        return print_json(&json!({
            "export": s,
            "total_rows": dataset.total_rows,
            "skipped_rows": dataset.skipped_rows,
            "warnings": dataset.warnings,
            "mapping": dataset.mapping,
        }));
    }
    println!(
        "Wrote {} ({}, {})",
        absolute(&s.path).display(),
        s.format.to_uppercase(),
        fmt_bytes(s.bytes)
    );
    println!(
        "  {} sector(s) on {} site(s), {} folder(s), {} style(s); {} of {} row(s) skipped",
        s.sector_count,
        s.site_count,
        s.folder_count,
        s.style_count,
        dataset.skipped_rows,
        dataset.total_rows
    );
    for w in dataset.warnings.iter().take(10) {
        println!("  warning: {w}");
    }
    Ok(())
}

fn to_parquet(a: ToParquetArgs, json_out: bool) -> anyhow::Result<()> {
    let start = Instant::now();
    if !a.input.is_file() {
        anyhow::bail!("input file {} does not exist", a.input.display());
    }
    if let Some(parent) = a.output.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    let conn = Connection::open_in_memory()?;
    let source = match tabular_kind(&a.input)? {
        TabularFileKind::Delimited => {
            let mut opts = vec![
                quote_path(&a.input),
                "header = true".to_string(),
                "auto_detect = true".to_string(),
            ];
            if let Some(d) = a.delimiter {
                opts.push(format!("delim = {}", quote_literal(&d.to_string())));
            }
            if a.all_varchar {
                opts.push("all_varchar = true".into());
            }
            format!("read_csv({})", opts.join(", "))
        }
        TabularFileKind::Excel => {
            load_excel(&conn, &a.input, a.sheet.as_deref())?;
            "xl".to_string()
        }
    };
    if a.output.exists() {
        std::fs::remove_file(&a.output)
            .with_context(|| format!("replacing {}", a.output.display()))?;
    }
    conn.execute_batch(&format!(
        "COPY (SELECT * FROM {source}) TO {} (FORMAT PARQUET, COMPRESSION ZSTD)",
        quote_path(&a.output)
    ))?;
    let (rows, cols) = parquet_shape(&conn, &a.output)?;
    let bytes = std::fs::metadata(&a.output).map(|m| m.len()).unwrap_or(0);
    let ms = start.elapsed().as_millis() as u64;
    if json_out {
        return print_json(&json!({
            "input": absolute(&a.input),
            "output": absolute(&a.output),
            "rows": rows,
            "columns": cols,
            "bytes": bytes,
            "duration_ms": ms,
        }));
    }
    println!(
        "Wrote {} ({}) — {} rows × {} columns in {ms} ms",
        absolute(&a.output).display(),
        fmt_bytes(bytes),
        fmt_count(rows),
        cols
    );
    Ok(())
}

/// Load an Excel sheet into an in-memory `xl` table (all VARCHAR).
fn load_excel(conn: &Connection, path: &Path, sheet: Option<&str>) -> anyhow::Result<()> {
    let data = read_tabular_file(path, None, sheet, None)?;
    if data.headers.is_empty() {
        anyhow::bail!("{} has no header row", path.display());
    }
    let headers = dedupe_headers(data.headers);
    let defs: Vec<String> = headers
        .iter()
        .map(|h| format!("{} VARCHAR", quote_ident(h)))
        .collect();
    conn.execute_batch(&format!("CREATE TABLE xl ({})", defs.join(", ")))?;
    let mut app = conn.appender("xl")?;
    let width = headers.len();
    for row in &data.rows {
        app.append_row(appender_params_from_iter(
            (0..width).map(|i| row.get(i).map(String::as_str).filter(|v| !v.is_empty())),
        ))?;
    }
    app.flush()?;
    Ok(())
}

pub fn parquet_shape(conn: &Connection, path: &Path) -> anyhow::Result<(u64, usize)> {
    let rows: i64 = conn.query_row(
        &format!("SELECT count(*) FROM read_parquet({})", quote_path(path)),
        [],
        |r| r.get(0),
    )?;
    let cols: i64 = conn.query_row(
        &format!(
            "SELECT count(*) FROM (DESCRIBE SELECT * FROM read_parquet({}))",
            quote_path(path)
        ),
        [],
        |r| r.get(0),
    )?;
    Ok((rows.max(0) as u64, cols.max(0) as usize))
}
