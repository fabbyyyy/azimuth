//! Utilities: KML/KMZ sector export and the CSV → Excel combiner.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use rust_xlsxwriter::Workbook;
use serde::{Deserialize, Serialize};

use crate::error::{EngineError, EngineResult};
use crate::gis::{sector_wedge_polygon, GisSector, DEFAULT_WEDGE_SEGMENTS};
use crate::sql_util::{
    dedupe_headers, elapsed_ms, ensure_parent_dir, excel_sheet_name, header_format,
    parse_delimiter_option, read_tabular_file, write_header_row, xlsx_err, EXCEL_MAX_COLS,
    EXCEL_MAX_DATA_ROWS,
};

// ---------------------------------------------------------------------------
// KML / KMZ
// ---------------------------------------------------------------------------

/// Attribute used to colour wedges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KmlColorBy {
    #[default]
    Technology,
    Band,
}

/// KML generation options.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KmlOptions {
    pub document_name: String,
    /// Nest a band folder inside each technology folder.
    pub group_by_band: bool,
    /// Add a pin per site.
    pub include_site_placemarks: bool,
    /// Show cell names as labels on wedges.
    pub label_sectors: bool,
    pub color_by: KmlColorBy,
    /// `#RRGGBB` overrides keyed by technology/band value (case-insensitive).
    pub custom_colors: BTreeMap<String, String>,
    /// Fill opacity 0..1.
    pub fill_opacity: f64,
    pub line_width: f64,
    /// Override every sector's radius.
    pub radius_override_m: Option<f64>,
    /// Arc segments per wedge.
    pub segments: usize,
    /// Extrude wedges slightly above ground (metres); 0 = clamp to ground.
    pub altitude_m: f64,
}

impl Default for KmlOptions {
    fn default() -> Self {
        Self {
            document_name: "Azimuth Sectors".into(),
            group_by_band: false,
            include_site_placemarks: true,
            label_sectors: false,
            color_by: KmlColorBy::Technology,
            custom_colors: BTreeMap::new(),
            fill_opacity: 0.55,
            line_width: 1.0,
            radius_override_m: None,
            segments: DEFAULT_WEDGE_SEGMENTS,
            altitude_m: 0.0,
        }
    }
}

/// Result of [`generate_kml_or_kmz`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KmlExportSummary {
    pub path: PathBuf,
    /// `kml` or `kmz`.
    pub format: String,
    pub sector_count: usize,
    pub site_count: usize,
    pub folder_count: usize,
    pub style_count: usize,
    pub bytes: u64,
}

/// Escape text for XML element content / attributes.
pub fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

/// Wrap text in a CDATA section (splitting any embedded `]]>`).
fn cdata(s: &str) -> String {
    format!("<![CDATA[{}]]>", s.replace("]]>", "]]]]><![CDATA[>"))
}

const PALETTE: [&str; 12] = [
    "#E6194B", "#3CB44B", "#4363D8", "#F58231", "#911EB4", "#42D4F4", "#F032E6", "#BFEF45",
    "#469990", "#9A6324", "#800000", "#000075",
];

fn default_tech_color(tech: &str) -> Option<&'static str> {
    let t = tech.to_ascii_lowercase();
    Some(if t.contains("5g") || t.contains("nr") {
        "#8E24AA"
    } else if t.contains("lte") || t.contains("4g") || t.contains("eutra") {
        "#E53935"
    } else if t.contains("umts") || t.contains("3g") || t.contains("wcdma") || t.contains("utra") {
        "#43A047"
    } else if t.contains("gsm") || t.contains("2g") || t.contains("geran") {
        "#1E88E5"
    } else {
        return None;
    })
}

fn parse_hex_color(hex: &str) -> Option<(u8, u8, u8)> {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

/// `#RRGGBB` + opacity → KML `AABBGGRR`.
pub fn kml_color(hex: &str, opacity: f64) -> String {
    let (r, g, b) = parse_hex_color(hex).unwrap_or((0x80, 0x80, 0x80));
    let a = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("{a:02x}{b:02x}{g:02x}{r:02x}")
}

/// Unique, XML-safe style id per colour key. Ids use the `st_cat_` prefix
/// (never colliding with the fixed `st_site` style) and are deduplicated so
/// keys that sanitise alike (`LTE-700` vs `LTE 700`) keep distinct styles.
fn style_ids<'a>(keys: impl IntoIterator<Item = &'a String>) -> HashMap<String, String> {
    let mut used: HashSet<String> = HashSet::new();
    let mut out = HashMap::new();
    for key in keys {
        let mut base: String = key
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        if base.is_empty() {
            base = "unknown".into();
        }
        let base = format!("st_cat_{base}");
        let mut id = base.clone();
        let mut n = 2;
        while !used.insert(id.clone()) {
            id = format!("{base}_{n}");
            n += 1;
        }
        out.insert(key.clone(), id);
    }
    out
}

fn color_key(s: &GisSector, by: KmlColorBy) -> String {
    match by {
        KmlColorBy::Technology => s.technology.clone(),
        KmlColorBy::Band => s.band.clone(),
    }
    .unwrap_or_else(|| "Unknown".into())
}

fn sector_description(s: &GisSector) -> String {
    let mut rows: Vec<(String, String)> = vec![
        ("Site".into(), s.site_id.clone()),
        ("Cell".into(), s.cell_name.clone()),
        ("Latitude".into(), format!("{:.6}", s.lat)),
        ("Longitude".into(), format!("{:.6}", s.lon)),
        (
            "Azimuth".into(),
            s.azimuth
                .map(|a| format!("{a:.1}°"))
                .unwrap_or_else(|| "omni".into()),
        ),
        ("Beamwidth".into(), format!("{:.1}°", s.beamwidth)),
        ("Radius".into(), format!("{:.0} m", s.radius_m)),
    ];
    for (k, v) in [
        ("Technology", &s.technology),
        ("Band", &s.band),
        ("PCI", &s.pci),
        ("Status", &s.status),
    ] {
        if let Some(v) = v {
            rows.push((k.into(), v.clone()));
        }
    }
    for (k, v) in &s.attributes {
        rows.push((k.clone(), v.clone()));
    }
    let mut html = String::from(
        "<table style=\"border-collapse:collapse;font-family:Arial,sans-serif;font-size:12px\">",
    );
    for (k, v) in rows {
        let _ = write!(
            html,
            "<tr><th style=\"text-align:left;padding:2px 8px;background:#1F4E78;color:#fff\">{}</th>\
             <td style=\"padding:2px 8px;border-bottom:1px solid #ddd\">{}</td></tr>",
            xml_escape(&k),
            xml_escape(&v)
        );
    }
    html.push_str("</table>");
    html
}

fn coords_string(ring: &[[f64; 2]], alt: f64) -> String {
    let mut s = String::with_capacity(ring.len() * 32);
    for p in ring {
        let _ = write!(s, "{:.7},{:.7},{alt} ", p[0], p[1]);
    }
    s.trim_end().to_string()
}

/// Render the KML document text.
pub fn render_kml(sectors: &[GisSector], options: &KmlOptions) -> (String, usize, usize, usize) {
    let mut colors: BTreeMap<String, String> = BTreeMap::new();
    let mut palette_i = 0usize;
    let keys: BTreeSet<String> = sectors
        .iter()
        .map(|s| color_key(s, options.color_by))
        .collect();
    for k in &keys {
        let custom = options
            .custom_colors
            .iter()
            .find(|(ck, _)| ck.eq_ignore_ascii_case(k))
            .map(|(_, v)| v.clone())
            .filter(|v| parse_hex_color(v).is_some());
        let color = custom
            .or_else(|| {
                (options.color_by == KmlColorBy::Technology)
                    .then(|| default_tech_color(k).map(String::from))
                    .flatten()
            })
            .unwrap_or_else(|| {
                let c = PALETTE[palette_i % PALETTE.len()].to_string();
                palette_i += 1;
                c
            });
        colors.insert(k.clone(), color);
    }
    let ids = style_ids(colors.keys());

    let mut kml = String::with_capacity(sectors.len() * 2048 + 4096);
    kml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    kml.push_str("<kml xmlns=\"http://www.opengis.net/kml/2.2\" xmlns:gx=\"http://www.google.com/kml/ext/2.2\">\n");
    kml.push_str("<Document>\n");
    let _ = writeln!(kml, "  <name>{}</name>", xml_escape(&options.document_name));
    let _ = writeln!(kml, "  <open>1</open>");
    for (k, hex) in &colors {
        let _ = writeln!(
            kml,
            "  <Style id=\"{id}\"><LabelStyle><scale>{ls}</scale></LabelStyle>\
             <LineStyle><color>{line}</color><width>{w}</width></LineStyle>\
             <PolyStyle><color>{fill}</color><fill>1</fill><outline>1</outline></PolyStyle></Style>",
            id = ids[k],
            ls = if options.label_sectors { "0.8" } else { "0" },
            line = kml_color(hex, 1.0),
            w = options.line_width.max(0.0),
            fill = kml_color(hex, options.fill_opacity),
        );
    }
    kml.push_str(
        "  <Style id=\"st_site\"><IconStyle><scale>0.8</scale><Icon>\
         <href>http://maps.google.com/mapfiles/kml/shapes/placemark_circle.png</href></Icon></IconStyle>\
         <LabelStyle><scale>0.8</scale></LabelStyle></Style>\n",
    );

    // technology -> band -> sectors
    let mut tree: BTreeMap<String, BTreeMap<String, Vec<&GisSector>>> = BTreeMap::new();
    for s in sectors {
        let tech = s.technology.clone().unwrap_or_else(|| "Unknown".into());
        let band = if options.group_by_band {
            s.band.clone().unwrap_or_else(|| "Unknown band".into())
        } else {
            String::new()
        };
        tree.entry(tech)
            .or_default()
            .entry(band)
            .or_default()
            .push(s);
    }
    let alt_mode = if options.altitude_m > 0.0 {
        "relativeToGround"
    } else {
        "clampToGround"
    };
    let mut folders = 0usize;
    for (tech, bands) in &tree {
        folders += 1;
        let _ = writeln!(kml, "  <Folder>\n    <name>{}</name>", xml_escape(tech));
        for (band, secs) in bands {
            let nested = options.group_by_band;
            if nested {
                folders += 1;
                let _ = writeln!(kml, "    <Folder>\n      <name>{}</name>", xml_escape(band));
            }
            for s in secs {
                let ring = match options.radius_override_m {
                    Some(r) if r > 0.0 => sector_wedge_polygon(
                        s.lat,
                        s.lon,
                        s.azimuth.unwrap_or(0.0),
                        s.beamwidth,
                        r,
                        options.segments,
                    ),
                    // Recompute when the cached wedge is missing (e.g. sectors
                    // deserialised without geometry) or the resolution differs.
                    _ if s.polygon.is_empty() || options.segments != DEFAULT_WEDGE_SEGMENTS => {
                        sector_wedge_polygon(
                            s.lat,
                            s.lon,
                            s.azimuth.unwrap_or(0.0),
                            s.beamwidth,
                            s.radius_m,
                            options.segments,
                        )
                    }
                    _ => s.polygon.clone(),
                };
                let _ = writeln!(
                    kml,
                    "      <Placemark>\n        <name>{name}</name>\n        <styleUrl>#{style}</styleUrl>\n        \
                     <description>{desc}</description>\n        <Polygon><altitudeMode>{alt_mode}</altitudeMode>\
                     <outerBoundaryIs><LinearRing><coordinates>{coords}</coordinates></LinearRing></outerBoundaryIs>\
                     </Polygon>\n      </Placemark>",
                    name = xml_escape(&s.cell_name),
                    style = ids[&color_key(s, options.color_by)],
                    desc = cdata(&sector_description(s)),
                    coords = coords_string(&ring, options.altitude_m.max(0.0)),
                );
            }
            if nested {
                kml.push_str("    </Folder>\n");
            }
        }
        kml.push_str("  </Folder>\n");
    }

    let mut sites: BTreeMap<&str, Vec<&GisSector>> = BTreeMap::new();
    for s in sectors {
        sites.entry(s.site_id.as_str()).or_default().push(s);
    }
    if options.include_site_placemarks && !sites.is_empty() {
        folders += 1;
        kml.push_str("  <Folder>\n    <name>Sites</name>\n");
        for (site, secs) in &sites {
            let lat = secs.iter().map(|s| s.lat).sum::<f64>() / secs.len() as f64;
            let lon = secs.iter().map(|s| s.lon).sum::<f64>() / secs.len() as f64;
            let cells: Vec<String> = secs.iter().map(|s| xml_escape(&s.cell_name)).collect();
            let techs: BTreeSet<String> =
                secs.iter().filter_map(|s| s.technology.clone()).collect();
            let desc = format!(
                "<b>Site {}</b><br/>Cells ({}): {}<br/>Technologies: {}",
                xml_escape(site),
                secs.len(),
                cells.join(", "),
                xml_escape(&techs.into_iter().collect::<Vec<_>>().join(", "))
            );
            let _ = writeln!(
                kml,
                "    <Placemark>\n      <name>{}</name>\n      <styleUrl>#st_site</styleUrl>\n      \
                 <description>{}</description>\n      <Point><coordinates>{:.7},{:.7},0</coordinates></Point>\n    </Placemark>",
                xml_escape(site),
                cdata(&desc),
                lon,
                lat
            );
        }
        kml.push_str("  </Folder>\n");
    }
    kml.push_str("</Document>\n</kml>\n");
    (kml, folders, sites.len(), colors.len() + 1)
}

/// Write sectors as `.kml` or zipped `.kmz` (chosen by the output extension).
pub fn generate_kml_or_kmz(
    sectors: &[GisSector],
    options: &KmlOptions,
    output_path: &Path,
) -> EngineResult<KmlExportSummary> {
    let ext = output_path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let kmz = match ext.as_str() {
        "kmz" => true,
        "kml" => false,
        other => {
            return Err(EngineError::InvalidInput(format!(
                "output must end in .kml or .kmz (got '.{other}')"
            )))
        }
    };
    ensure_parent_dir(output_path)?;
    let (kml, folder_count, site_count, style_count) = render_kml(sectors, options);
    let file = File::create(output_path).map_err(|e| EngineError::io(output_path, e))?;
    if kmz {
        let mut zip = zip::ZipWriter::new(BufWriter::new(file));
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("doc.kml", opts)
            .map_err(|e| EngineError::Other(format!("KMZ write error: {e}")))?;
        zip.write_all(kml.as_bytes())
            .map_err(|e| EngineError::io(output_path, e))?;
        let mut inner = zip
            .finish()
            .map_err(|e| EngineError::Other(format!("KMZ write error: {e}")))?;
        inner.flush().map_err(|e| EngineError::io(output_path, e))?;
    } else {
        let mut w = BufWriter::new(file);
        w.write_all(kml.as_bytes())
            .map_err(|e| EngineError::io(output_path, e))?;
        w.flush().map_err(|e| EngineError::io(output_path, e))?;
    }
    Ok(KmlExportSummary {
        path: output_path.to_path_buf(),
        format: if kmz { "kmz" } else { "kml" }.into(),
        sector_count: sectors.len(),
        site_count,
        folder_count,
        style_count,
        bytes: std::fs::metadata(output_path).map(|m| m.len()).unwrap_or(0),
    })
}

// ---------------------------------------------------------------------------
// CSV → Excel combiner
// ---------------------------------------------------------------------------

/// Combiner request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CsvToExcelRequest {
    /// CSV files and/or directories (every `.csv`/`.tsv`/`.txt` inside).
    pub inputs: Vec<PathBuf>,
    pub output_path: PathBuf,
    /// `auto`, `,`, `;`, `\t`/`tab`, ` `/`space`, `|`.
    pub delimiter: String,
    /// Write numeric-looking values as numbers.
    pub auto_numeric: bool,
    /// Recurse into sub-directories.
    pub recursive: bool,
    pub freeze_header: bool,
    pub autofilter: bool,
    pub autofit: bool,
}

impl Default for CsvToExcelRequest {
    fn default() -> Self {
        Self {
            inputs: Vec::new(),
            output_path: PathBuf::new(),
            delimiter: "auto".into(),
            auto_numeric: true,
            recursive: false,
            freeze_header: true,
            autofilter: true,
            autofit: true,
        }
    }
}

/// One generated sheet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CsvSheetSummary {
    pub sheet_name: String,
    pub source_file: PathBuf,
    pub rows: u64,
    pub columns: u64,
    pub delimiter: String,
    pub truncated: bool,
}

/// Combiner result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CsvToExcelSummary {
    pub output_path: PathBuf,
    pub sheets: Vec<CsvSheetSummary>,
    pub total_rows: u64,
    pub bytes: u64,
    pub duration_ms: u64,
}

fn is_csv_like(p: &Path) -> bool {
    p.extension()
        .map(|e| {
            matches!(
                e.to_string_lossy().to_ascii_lowercase().as_str(),
                "csv" | "tsv" | "txt"
            )
        })
        .unwrap_or(false)
}

fn collect_inputs(req: &CsvToExcelRequest) -> EngineResult<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut seen = HashSet::new();
    for input in &req.inputs {
        if input.is_dir() {
            let mut found: Vec<PathBuf> = walkdir::WalkDir::new(input)
                .max_depth(if req.recursive { usize::MAX } else { 1 })
                .into_iter()
                .filter_map(Result::ok)
                .filter(|e| e.file_type().is_file() && is_csv_like(e.path()))
                .map(|e| e.into_path())
                .collect();
            found.sort();
            for f in found {
                if seen.insert(f.clone()) {
                    files.push(f);
                }
            }
        } else if input.is_file() {
            if seen.insert(input.clone()) {
                files.push(input.clone());
            }
        } else {
            return Err(EngineError::io(
                input,
                std::io::Error::new(std::io::ErrorKind::NotFound, "input not found"),
            ));
        }
    }
    if files.is_empty() {
        return Err(EngineError::InvalidInput(
            "no CSV files found in the given inputs".into(),
        ));
    }
    Ok(files)
}

/// Typed cell value for numeric auto-detection.
enum Cell<'a> {
    Int(i64),
    Float(f64),
    Text(&'a str),
}

fn classify(raw: &str, auto_numeric: bool) -> Cell<'_> {
    let s = raw.trim();
    if !auto_numeric || s.is_empty() {
        return Cell::Text(raw);
    }
    let digits = s.trim_start_matches(['-', '+']);
    // Keep identifiers like "007" or long numeric ids (> 15 digits) as text.
    let leading_zero = digits.len() > 1 && digits.starts_with('0') && !digits.starts_with("0.");
    if leading_zero {
        return Cell::Text(raw);
    }
    if digits.chars().all(|c| c.is_ascii_digit()) && !digits.is_empty() {
        if digits.len() > 15 {
            return Cell::Text(raw);
        }
        if let Ok(i) = s.parse::<i64>() {
            return Cell::Int(i);
        }
    }
    let looks_float = s
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E'))
        && s.chars().any(|c| c.is_ascii_digit())
        && !s.eq_ignore_ascii_case("e");
    if looks_float {
        if let Ok(f) = s.parse::<f64>() {
            if f.is_finite() {
                return Cell::Float(f);
            }
        }
    }
    Cell::Text(raw)
}

/// Combine CSV files into one workbook, one sheet per file.
pub fn combine_csvs_to_excel(req: &CsvToExcelRequest) -> EngineResult<CsvToExcelSummary> {
    let start = Instant::now();
    if req.output_path.as_os_str().is_empty() {
        return Err(EngineError::InvalidInput("output path is required".into()));
    }
    let delimiter = parse_delimiter_option(Some(req.delimiter.as_str()))?;
    let files = collect_inputs(req)?;
    ensure_parent_dir(&req.output_path)?;
    let mut wb = Workbook::new();
    let hdr = header_format();
    let mut used = HashSet::new();
    let mut sheets = Vec::new();
    let mut total_rows = 0u64;
    for file in &files {
        let data = read_tabular_file(file, delimiter, None, None)?;
        let stem = file
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let name = excel_sheet_name(&stem, &mut used);
        let sheet = wb.add_worksheet();
        sheet.set_name(&name).map_err(xlsx_err)?;
        let headers = dedupe_headers(data.headers.clone());
        let ncols = headers
            .len()
            .max(data.rows.iter().map(Vec::len).max().unwrap_or(0))
            .min(EXCEL_MAX_COLS);
        let mut full_headers = headers;
        while full_headers.len() < ncols {
            full_headers.push(format!("col_{}", full_headers.len() + 1));
        }
        full_headers.truncate(ncols);
        write_header_row(sheet, &full_headers, &hdr)?;
        let truncated = data.rows.len() > EXCEL_MAX_DATA_ROWS;
        let mut written = 0u64;
        for (r, row) in data.rows.iter().take(EXCEL_MAX_DATA_ROWS).enumerate() {
            let rr = (r + 1) as u32;
            for (c, v) in row.iter().enumerate().take(ncols) {
                let c = c as u16;
                match classify(v, req.auto_numeric) {
                    Cell::Int(i) => {
                        sheet.write_number(rr, c, i as f64).map_err(xlsx_err)?;
                    }
                    Cell::Float(f) => {
                        sheet.write_number(rr, c, f).map_err(xlsx_err)?;
                    }
                    Cell::Text(t) => crate::sql_util::write_text_cell(sheet, rr, c, t)?,
                }
            }
            written += 1;
        }
        if ncols > 0 {
            if req.freeze_header {
                sheet.set_freeze_panes(1, 0).map_err(xlsx_err)?;
            }
            if req.autofilter {
                sheet
                    .autofilter(0, 0, written as u32, (ncols - 1) as u16)
                    .map_err(xlsx_err)?;
            }
            if req.autofit {
                sheet.set_autofit_max_width(400);
                sheet.autofit();
            }
        }
        total_rows += written;
        sheets.push(CsvSheetSummary {
            sheet_name: name,
            source_file: file.clone(),
            rows: written,
            columns: ncols as u64,
            delimiter: data.delimiter.map(|d| d.to_string()).unwrap_or_default(),
            truncated,
        });
    }
    wb.save(&req.output_path).map_err(xlsx_err)?;
    Ok(CsvToExcelSummary {
        output_path: req.output_path.clone(),
        bytes: std::fs::metadata(&req.output_path)
            .map(|m| m.len())
            .unwrap_or(0),
        sheets,
        total_rows,
        duration_ms: elapsed_ms(start),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_and_escape() {
        assert_eq!(kml_color("#FF8000", 1.0), "ff0080ff");
        assert_eq!(kml_color("#000000", 0.0), "00000000");
        assert_eq!(xml_escape("a<b&\"c\""), "a&lt;b&amp;&quot;c&quot;");
        assert_eq!(cdata("x]]>y"), "<![CDATA[x]]]]><![CDATA[>y]]>");
    }

    fn sector(cell: &str, tech: &str) -> GisSector {
        GisSector {
            site_id: "S1".into(),
            cell_name: cell.into(),
            lat: 40.0,
            lon: -3.0,
            azimuth: Some(90.0),
            beamwidth: 65.0,
            radius_m: 500.0,
            band: None,
            technology: Some(tech.into()),
            pci: None,
            status: None,
            attributes: BTreeMap::new(),
            polygon: Vec::new(),
        }
    }

    #[test]
    fn kml_style_ids_are_unique_and_wedges_recomputed() {
        let sectors = vec![
            sector("A", "LTE-700"),
            sector("B", "LTE 700"),
            sector("C", "site"),
        ];
        let (kml, _, _, styles) = render_kml(&sectors, &KmlOptions::default());
        assert_eq!(styles, 4);
        assert!(kml.contains("<Style id=\"st_cat_LTE_700\">"));
        assert!(kml.contains("<Style id=\"st_cat_LTE_700_2\">"));
        assert!(kml.contains("<Style id=\"st_cat_site\">"));
        assert_eq!(kml.matches("<Style id=\"st_site\">").count(), 1);
        // Each placemark points at its own style.
        let a = kml.find("<name>A</name>").unwrap();
        let b = kml.find("<name>B</name>").unwrap();
        let style_after = |i: usize| {
            let rest = &kml[i..];
            let st = rest.find("#").unwrap();
            rest[st + 1..].split('<').next().unwrap().to_string()
        };
        assert_ne!(style_after(a), style_after(b));
        // Empty cached polygons are recomputed, never emitted as empty rings.
        assert!(!kml.contains("<coordinates></coordinates>"));
        let ring = sector_wedge_polygon(40.0, -3.0, 90.0, 65.0, 500.0, DEFAULT_WEDGE_SEGMENTS);
        assert!(ring.len() > 3);
    }

    #[test]
    fn numeric_classification() {
        assert!(matches!(classify("42", true), Cell::Int(42)));
        assert!(matches!(classify("-3.5", true), Cell::Float(_)));
        assert!(matches!(classify("007", true), Cell::Text(_)));
        assert!(matches!(
            classify("1234567890123456789", true),
            Cell::Text(_)
        ));
        assert!(matches!(classify("42", false), Cell::Text(_)));
        assert!(matches!(classify("abc", true), Cell::Text(_)));
    }
}
