//! GIS: sector datasets from CSV/XLSX/SQL, saved layers and geodesic math.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use chrono::{DateTime, NaiveDateTime, Utc};
use duckdb::params;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::error::{EngineError, EngineResult};
use crate::sql_studio::run_sql_on;
use crate::sql_util::{
    find_header, header_index, json_to_text, new_id, now_naive, parse_number, read_tabular_file,
    utc,
};
use crate::workspace::WorkspaceManager;

/// Mean Earth radius (IUGG) in metres.
pub const EARTH_RADIUS_M: f64 = 6_371_008.8;
/// Default antenna horizontal beamwidth (degrees).
pub const DEFAULT_BEAMWIDTH_DEG: f64 = 65.0;
/// Default wedge radius (metres).
pub const DEFAULT_RADIUS_M: f64 = 500.0;
/// Default number of arc segments per wedge.
pub const DEFAULT_WEDGE_SEGMENTS: usize = 16;
/// Maximum warnings kept in a dataset.
const MAX_WARNINGS: usize = 100;

// ---------------------------------------------------------------------------
// Geodesy
// ---------------------------------------------------------------------------

/// Great-circle distance in metres (haversine).
pub fn haversine_distance_m(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let dp = (lat2 - lat1).to_radians();
    let dl = (lon2 - lon1).to_radians();
    let a = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    2.0 * EARTH_RADIUS_M * a.sqrt().min(1.0).asin()
}

/// Initial bearing (forward azimuth) from point 1 to point 2, degrees `[0, 360)`.
pub fn initial_bearing_deg(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let dl = (lon2 - lon1).to_radians();
    let y = dl.sin() * p2.cos();
    let x = p1.cos() * p2.sin() - p1.sin() * p2.cos() * dl.cos();
    normalize_deg(y.atan2(x).to_degrees())
}

/// Normalize an angle to `[0, 360)`.
pub fn normalize_deg(d: f64) -> f64 {
    let r = d.rem_euclid(360.0);
    if r >= 360.0 {
        0.0
    } else {
        r
    }
}

/// Destination `(lat, lon)` travelling `distance_m` from a point on `bearing_deg`.
pub fn destination_point(lat: f64, lon: f64, bearing_deg: f64, distance_m: f64) -> (f64, f64) {
    let delta = distance_m / EARTH_RADIUS_M;
    let theta = bearing_deg.to_radians();
    let p1 = lat.to_radians();
    let l1 = lon.to_radians();
    let p2 = (p1.sin() * delta.cos() + p1.cos() * delta.sin() * theta.cos())
        .clamp(-1.0, 1.0)
        .asin();
    let l2 = l1 + (theta.sin() * delta.sin() * p1.cos()).atan2(delta.cos() - p1.sin() * p2.sin());
    let lon2 = (l2.to_degrees() + 540.0).rem_euclid(360.0) - 180.0;
    (p2.to_degrees(), lon2)
}

/// Closed polygon ring (`[lon, lat]` pairs, first == last) of an antenna wedge.
///
/// A beamwidth ≥ 360° (or ≤ 0) yields a full circle.
pub fn sector_wedge_polygon(
    lat: f64,
    lon: f64,
    azimuth_deg: f64,
    beamwidth_deg: f64,
    radius_m: f64,
    segments: usize,
) -> Vec<[f64; 2]> {
    let segments = segments.clamp(2, 720);
    let mut ring = Vec::with_capacity(segments + 3);
    if beamwidth_deg >= 360.0 || beamwidth_deg <= 0.0 {
        for i in 0..segments.max(12) {
            let b = 360.0 * i as f64 / segments.max(12) as f64;
            let (la, lo) = destination_point(lat, lon, b, radius_m);
            ring.push([lo, la]);
        }
        if let Some(first) = ring.first().copied() {
            ring.push(first);
        }
        return ring;
    }
    let start = azimuth_deg - beamwidth_deg / 2.0;
    ring.push([lon, lat]);
    for i in 0..=segments {
        let b = start + beamwidth_deg * i as f64 / segments as f64;
        let (la, lo) = destination_point(lat, lon, normalize_deg(b), radius_m);
        ring.push([lo, la]);
    }
    ring.push([lon, lat]);
    ring
}

// ---------------------------------------------------------------------------
// Sector datasets
// ---------------------------------------------------------------------------

/// Source column names for sector attributes (auto-detected when `None`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GisColumnMapping {
    pub site_id: Option<String>,
    pub cell_name: Option<String>,
    pub lat: Option<String>,
    pub lon: Option<String>,
    pub azimuth: Option<String>,
    pub beamwidth: Option<String>,
    pub radius_m: Option<String>,
    pub band: Option<String>,
    pub technology: Option<String>,
    pub pci: Option<String>,
    pub status: Option<String>,
    /// Extra columns copied into `attributes` (all remaining columns when empty
    /// and `include_all_attributes` is true).
    pub extra: Vec<String>,
    pub include_all_attributes: bool,
    /// Fallbacks when the row has no value.
    pub default_beamwidth: Option<f64>,
    pub default_radius_m: Option<f64>,
}

impl Default for GisColumnMapping {
    fn default() -> Self {
        Self {
            site_id: None,
            cell_name: None,
            lat: None,
            lon: None,
            azimuth: None,
            beamwidth: None,
            radius_m: None,
            band: None,
            technology: None,
            pci: None,
            status: None,
            extra: Vec::new(),
            include_all_attributes: true,
            default_beamwidth: None,
            default_radius_m: None,
        }
    }
}

impl GisColumnMapping {
    /// Detect columns from common header names.
    pub fn auto_detect(headers: &[String]) -> Self {
        Self {
            site_id: find_header(
                headers,
                &[
                    "siteid",
                    "site",
                    "sitename",
                    "enodebid",
                    "gnodebid",
                    "nodeid",
                    "btsid",
                    "bts",
                    "nodeb",
                    "enodeb",
                    "gnodeb",
                    "mecontext",
                ],
            ),
            cell_name: find_header(
                headers,
                &[
                    "cellname",
                    "cell",
                    "cellid",
                    "sector",
                    "sectorname",
                    "cellidentity",
                    "ci",
                    "eutrancellfddid",
                    "eutrancell",
                ],
            ),
            lat: find_header(headers, &["lat", "latitude", "y", "latdeg", "latitud"]),
            lon: find_header(
                headers,
                &["lon", "long", "lng", "longitude", "x", "londeg", "longitud"],
            ),
            azimuth: find_header(
                headers,
                &[
                    "azimuth",
                    "azi",
                    "az",
                    "bearing",
                    "direction",
                    "orientation",
                    "azimut",
                ],
            ),
            beamwidth: find_header(
                headers,
                &[
                    "beamwidth",
                    "bw",
                    "hbw",
                    "horizontalbeamwidth",
                    "hbeamwidth",
                    "beam",
                ],
            ),
            radius_m: find_header(headers, &["radius", "radiusm", "range", "length", "size"]),
            band: find_header(
                headers,
                &[
                    "band",
                    "frequencyband",
                    "freqband",
                    "frequency",
                    "freq",
                    "earfcn",
                    "earfcndl",
                    "uarfcn",
                    "arfcn",
                    "nrarfcn",
                ],
            ),
            technology: find_header(headers, &["technology", "tech", "rat", "system", "type"]),
            pci: find_header(
                headers,
                &[
                    "pci",
                    "psc",
                    "bsic",
                    "physicalcellid",
                    "scramblingcode",
                    "physcellid",
                ],
            ),
            status: find_header(
                headers,
                &[
                    "status",
                    "state",
                    "administrativestate",
                    "adminstate",
                    "operationalstate",
                ],
            ),
            extra: Vec::new(),
            include_all_attributes: true,
            default_beamwidth: None,
            default_radius_m: None,
        }
    }

    /// Fill unset fields from auto-detection.
    pub fn resolve(&self, headers: &[String]) -> Self {
        let a = Self::auto_detect(headers);
        Self {
            site_id: self.site_id.clone().or(a.site_id),
            cell_name: self.cell_name.clone().or(a.cell_name),
            lat: self.lat.clone().or(a.lat),
            lon: self.lon.clone().or(a.lon),
            azimuth: self.azimuth.clone().or(a.azimuth),
            beamwidth: self.beamwidth.clone().or(a.beamwidth),
            radius_m: self.radius_m.clone().or(a.radius_m),
            band: self.band.clone().or(a.band),
            technology: self.technology.clone().or(a.technology),
            pci: self.pci.clone().or(a.pci),
            status: self.status.clone().or(a.status),
            extra: self.extra.clone(),
            include_all_attributes: self.include_all_attributes,
            default_beamwidth: self.default_beamwidth,
            default_radius_m: self.default_radius_m,
        }
    }
}

/// A validated sector with its precomputed wedge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GisSector {
    pub site_id: String,
    pub cell_name: String,
    pub lat: f64,
    pub lon: f64,
    /// `None` for omni cells.
    pub azimuth: Option<f64>,
    pub beamwidth: f64,
    pub radius_m: f64,
    pub band: Option<String>,
    pub technology: Option<String>,
    pub pci: Option<String>,
    pub status: Option<String>,
    pub attributes: BTreeMap<String, String>,
    /// Closed WGS84 ring of `[lon, lat]`.
    pub polygon: Vec<[f64; 2]>,
}

/// Bounding box.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GisBounds {
    pub min_lat: f64,
    pub min_lon: f64,
    pub max_lat: f64,
    pub max_lon: f64,
}

/// Sectors plus aggregate metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GisDataset {
    pub sectors: Vec<GisSector>,
    /// Bounds of all wedge polygons.
    pub bounds: Option<GisBounds>,
    /// `[lat, lon]` centre of the bounds.
    pub center: Option<[f64; 2]>,
    pub bands: Vec<String>,
    pub technologies: Vec<String>,
    pub site_count: usize,
    pub total_rows: usize,
    pub skipped_rows: usize,
    pub warnings: Vec<String>,
    /// Mapping actually used.
    pub mapping: GisColumnMapping,
}

fn parse_coord(raw: &str) -> Option<f64> {
    let s = raw.trim();
    if let Some(v) = parse_number(s) {
        return Some(v);
    }
    // Degrees-minutes-seconds: 19°25'42.5"N / 99 08 00 W
    let hemi = s.chars().last().filter(|c| "NSEWnsew".contains(*c));
    let body: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_digit() || c == '.' || c == '-' {
                c
            } else {
                ' '
            }
        })
        .collect();
    let parts: Vec<f64> = body
        .split_whitespace()
        .filter_map(|p| p.parse().ok())
        .collect();
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    let neg = parts[0] < 0.0 || matches!(hemi, Some('S' | 's' | 'W' | 'w'));
    let deg = parts[0].abs()
        + parts.get(1).unwrap_or(&0.0) / 60.0
        + parts.get(2).unwrap_or(&0.0) / 3600.0;
    Some(if neg { -deg } else { deg })
}

/// Build a dataset from header + string rows.
pub fn build_gis_dataset(
    headers: &[String],
    rows: &[Vec<String>],
    mapping: &GisColumnMapping,
) -> EngineResult<GisDataset> {
    let m = mapping.resolve(headers);
    let idx = |h: &Option<String>, what: &str| -> EngineResult<Option<usize>> {
        match h {
            None => Ok(None),
            Some(name) => header_index(headers, name).map(Some).ok_or_else(|| {
                EngineError::InvalidInput(format!("{what} column '{name}' not found"))
            }),
        }
    };
    let lat_i = idx(&m.lat, "latitude")?
        .ok_or_else(|| EngineError::InvalidInput("could not detect a latitude column".into()))?;
    let lon_i = idx(&m.lon, "longitude")?
        .ok_or_else(|| EngineError::InvalidInput("could not detect a longitude column".into()))?;
    let site_i = idx(&m.site_id, "site")?;
    let cell_i = idx(&m.cell_name, "cell")?;
    let az_i = idx(&m.azimuth, "azimuth")?;
    let bw_i = idx(&m.beamwidth, "beamwidth")?;
    let rad_i = idx(&m.radius_m, "radius")?;
    let band_i = idx(&m.band, "band")?;
    let tech_i = idx(&m.technology, "technology")?;
    let pci_i = idx(&m.pci, "pci")?;
    let status_i = idx(&m.status, "status")?;
    let mapped: BTreeSet<usize> = [
        Some(lat_i),
        Some(lon_i),
        site_i,
        cell_i,
        az_i,
        bw_i,
        rad_i,
        band_i,
        tech_i,
        pci_i,
        status_i,
    ]
    .into_iter()
    .flatten()
    .collect();
    let extra_idx: Vec<usize> = if m.extra.is_empty() {
        if m.include_all_attributes {
            (0..headers.len()).filter(|i| !mapped.contains(i)).collect()
        } else {
            Vec::new()
        }
    } else {
        m.extra
            .iter()
            .filter_map(|e| header_index(headers, e))
            .collect()
    };
    let def_bw = m.default_beamwidth.unwrap_or(DEFAULT_BEAMWIDTH_DEG);
    let def_r = m.default_radius_m.unwrap_or(DEFAULT_RADIUS_M);

    let mut sectors = Vec::with_capacity(rows.len());
    let mut warnings = Vec::new();
    let mut skipped = 0usize;
    let warn = |w: String, warnings: &mut Vec<String>| {
        if warnings.len() < MAX_WARNINGS {
            warnings.push(w);
        }
    };
    for (n, row) in rows.iter().enumerate() {
        let line = n + 2;
        let cell = |i: Option<usize>| -> Option<String> {
            i.and_then(|i| row.get(i))
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        };
        let (lat, lon) = match (
            cell(Some(lat_i)).and_then(|v| parse_coord(&v)),
            cell(Some(lon_i)).and_then(|v| parse_coord(&v)),
        ) {
            (Some(a), Some(b)) => (a, b),
            _ => {
                skipped += 1;
                warn(
                    format!("row {line}: missing or invalid coordinates"),
                    &mut warnings,
                );
                continue;
            }
        };
        if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
            skipped += 1;
            warn(
                format!("row {line}: coordinates out of range ({lat}, {lon})"),
                &mut warnings,
            );
            continue;
        }
        if lat == 0.0 && lon == 0.0 {
            skipped += 1;
            warn(
                format!("row {line}: null-island coordinates (0, 0)"),
                &mut warnings,
            );
            continue;
        }
        let azimuth = match cell(az_i) {
            Some(v) => match parse_number(&v) {
                Some(a) => Some(normalize_deg(a)),
                None => {
                    warn(
                        format!("row {line}: invalid azimuth '{v}', drawn as omni"),
                        &mut warnings,
                    );
                    None
                }
            },
            None => None,
        };
        let beamwidth = cell(bw_i)
            .and_then(|v| parse_number(&v))
            .filter(|b| *b > 0.0 && *b <= 360.0)
            .unwrap_or(if azimuth.is_some() { def_bw } else { 360.0 });
        let beamwidth = if azimuth.is_none() { 360.0 } else { beamwidth };
        let radius_m = cell(rad_i)
            .and_then(|v| parse_number(&v))
            .filter(|r| *r > 0.0)
            .unwrap_or(def_r);
        let site_id = cell(site_i).unwrap_or_default();
        let cell_name = cell(cell_i).unwrap_or_else(|| {
            if site_id.is_empty() {
                format!("row{line}")
            } else {
                format!(
                    "{site_id}_{}",
                    azimuth
                        .map(|a| format!("{a:.0}"))
                        .unwrap_or_else(|| "omni".into())
                )
            }
        });
        let site_id = if site_id.is_empty() {
            format!("{lat:.5},{lon:.5}")
        } else {
            site_id
        };
        let mut attributes = BTreeMap::new();
        for &i in &extra_idx {
            if let (Some(h), Some(v)) = (headers.get(i), row.get(i)) {
                if !v.trim().is_empty() {
                    attributes.insert(h.clone(), v.trim().to_string());
                }
            }
        }
        let polygon = sector_wedge_polygon(
            lat,
            lon,
            azimuth.unwrap_or(0.0),
            beamwidth,
            radius_m,
            DEFAULT_WEDGE_SEGMENTS,
        );
        sectors.push(GisSector {
            site_id,
            cell_name,
            lat,
            lon,
            azimuth,
            beamwidth,
            radius_m,
            band: cell(band_i),
            technology: cell(tech_i),
            pci: cell(pci_i),
            status: cell(status_i),
            attributes,
            polygon,
        });
    }
    Ok(finish_dataset(sectors, rows.len(), skipped, warnings, m))
}

fn finish_dataset(
    sectors: Vec<GisSector>,
    total_rows: usize,
    skipped_rows: usize,
    warnings: Vec<String>,
    mapping: GisColumnMapping,
) -> GisDataset {
    let mut bounds: Option<GisBounds> = None;
    for s in &sectors {
        for p in s.polygon.iter().chain(std::iter::once(&[s.lon, s.lat])) {
            let b = bounds.get_or_insert(GisBounds {
                min_lat: p[1],
                min_lon: p[0],
                max_lat: p[1],
                max_lon: p[0],
            });
            b.min_lat = b.min_lat.min(p[1]);
            b.max_lat = b.max_lat.max(p[1]);
            b.min_lon = b.min_lon.min(p[0]);
            b.max_lon = b.max_lon.max(p[0]);
        }
    }
    let bands: BTreeSet<String> = sectors.iter().filter_map(|s| s.band.clone()).collect();
    let techs: BTreeSet<String> = sectors
        .iter()
        .filter_map(|s| s.technology.clone())
        .collect();
    let sites: BTreeSet<&str> = sectors.iter().map(|s| s.site_id.as_str()).collect();
    GisDataset {
        site_count: sites.len(),
        center: bounds.map(|b| [(b.min_lat + b.max_lat) / 2.0, (b.min_lon + b.max_lon) / 2.0]),
        bounds,
        bands: bands.into_iter().collect(),
        technologies: techs.into_iter().collect(),
        total_rows,
        skipped_rows,
        warnings,
        mapping,
        sectors,
    }
}

/// Load sectors from a delimited text file.
pub fn load_gis_sectors_from_csv(
    path: &Path,
    mapping: &GisColumnMapping,
    delimiter: Option<char>,
) -> EngineResult<GisDataset> {
    let data = read_tabular_file(path, delimiter, None, None)?;
    build_gis_dataset(&data.headers, &data.rows, mapping)
}

/// Load sectors from an Excel sheet (first sheet when `sheet` is `None`).
pub fn load_gis_sectors_from_xlsx(
    path: &Path,
    sheet: Option<&str>,
    mapping: &GisColumnMapping,
) -> EngineResult<GisDataset> {
    if crate::sql_util::tabular_kind(path)? != crate::sql_util::TabularFileKind::Excel {
        return Err(EngineError::InvalidInput(format!(
            "{} is not an Excel workbook",
            path.display()
        )));
    }
    let data = read_tabular_file(path, None, sheet, None)?;
    build_gis_dataset(&data.headers, &data.rows, mapping)
}

/// Load sectors from the result of a SQL query on the project database.
pub fn load_gis_sectors_from_sql(
    ws: &WorkspaceManager,
    sql: &str,
    mapping: &GisColumnMapping,
) -> EngineResult<GisDataset> {
    let res = ws.with_conn(|conn| run_sql_on(conn, sql, usize::MAX))?;
    let headers: Vec<String> = res.columns.iter().map(|c| c.name.clone()).collect();
    let rows: Vec<Vec<String>> = res
        .rows
        .iter()
        .map(|r| r.iter().map(json_to_text).collect())
        .collect();
    build_gis_dataset(&headers, &rows, mapping)
}

// ---------------------------------------------------------------------------
// Saved layers
// ---------------------------------------------------------------------------

/// A saved GIS layer definition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GisLayer {
    pub id: String,
    pub name: String,
    /// `csv`, `xlsx` or `sql`.
    pub source_type: String,
    /// File path or SQL text.
    pub source_ref: Option<String>,
    pub mapping: Json,
    pub style: Json,
    pub created_at: DateTime<Utc>,
}

/// Input for [`save_gis_layer`] (`id` set = update).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GisLayerInput {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    pub source_type: String,
    #[serde(default)]
    pub source_ref: Option<String>,
    #[serde(default)]
    pub mapping: Json,
    #[serde(default)]
    pub style: Json,
}

/// All saved layers.
pub fn list_gis_layers(ws: &WorkspaceManager) -> EngineResult<Vec<GisLayer>> {
    ws.with_conn(|conn| {
        let mut stmt = conn.prepare(
            "SELECT id, name, source_type, source_ref, mapping_json, style_json, created_at
               FROM _azimuth_gis_layers ORDER BY created_at, lower(name)",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(GisLayer {
                id: r.get(0)?,
                name: r.get(1)?,
                source_type: r.get(2)?,
                source_ref: r.get(3)?,
                mapping: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or(Json::Null),
                style: serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or(Json::Null),
                created_at: utc(r.get::<_, NaiveDateTime>(6)?),
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
}

/// Create or update a saved layer.
pub fn save_gis_layer(ws: &WorkspaceManager, input: GisLayerInput) -> EngineResult<GisLayer> {
    let name = input.name.trim().to_string();
    if name.is_empty() {
        return Err(EngineError::InvalidInput(
            "layer name cannot be empty".into(),
        ));
    }
    let source_type = input.source_type.trim().to_ascii_lowercase();
    if !["csv", "xlsx", "sql", "table"].contains(&source_type.as_str()) {
        return Err(EngineError::InvalidInput(format!(
            "unknown layer source type '{}' (expected csv, xlsx, sql or table)",
            input.source_type
        )));
    }
    if !input.mapping.is_null() {
        serde_json::from_value::<GisColumnMapping>(input.mapping.clone())
            .map_err(|e| EngineError::InvalidInput(format!("invalid column mapping: {e}")))?;
    }
    let mapping = if input.mapping.is_null() {
        Json::Object(Default::default())
    } else {
        input.mapping.clone()
    };
    let style = if input.style.is_null() {
        Json::Object(Default::default())
    } else {
        input.style.clone()
    };
    ws.with_conn(|conn| {
        let now = now_naive();
        if let Some(id) = input.id.as_deref().filter(|i| !i.trim().is_empty()) {
            let n = conn.execute(
                "UPDATE _azimuth_gis_layers SET name = ?, source_type = ?, source_ref = ?, mapping_json = ?, style_json = ?
                  WHERE id = ?",
                params![name, source_type, input.source_ref, mapping.to_string(), style.to_string(), id],
            )?;
            if n == 0 {
                return Err(EngineError::InvalidInput(format!("layer '{id}' not found")));
            }
            let created: NaiveDateTime = conn.query_row(
                "SELECT created_at FROM _azimuth_gis_layers WHERE id = ?",
                params![id],
                |r| r.get(0),
            )?;
            return Ok(GisLayer {
                id: id.to_string(),
                name: name.clone(),
                source_type: source_type.clone(),
                source_ref: input.source_ref.clone(),
                mapping: mapping.clone(),
                style: style.clone(),
                created_at: utc(created),
            });
        }
        let id = new_id();
        conn.execute(
            "INSERT INTO _azimuth_gis_layers (id, name, source_type, source_ref, mapping_json, style_json, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
            params![id, name, source_type, input.source_ref, mapping.to_string(), style.to_string(), now],
        )?;
        Ok(GisLayer {
            id,
            name: name.clone(),
            source_type: source_type.clone(),
            source_ref: input.source_ref.clone(),
            mapping: mapping.clone(),
            style: style.clone(),
            created_at: utc(now),
        })
    })
}

/// Delete a saved layer.
pub fn delete_gis_layer(ws: &WorkspaceManager, id: &str) -> EngineResult<()> {
    ws.with_conn(|conn| {
        let n = conn.execute("DELETE FROM _azimuth_gis_layers WHERE id = ?", params![id])?;
        if n == 0 {
            return Err(EngineError::InvalidInput(format!("layer '{id}' not found")));
        }
        Ok(())
    })
}

/// Load the sectors of a saved layer from its source.
pub fn load_gis_layer(ws: &WorkspaceManager, id: &str) -> EngineResult<GisDataset> {
    let layer = list_gis_layers(ws)?
        .into_iter()
        .find(|l| l.id == id)
        .ok_or_else(|| EngineError::InvalidInput(format!("layer '{id}' not found")))?;
    let mapping: GisColumnMapping = if layer.mapping.is_null() {
        GisColumnMapping::default()
    } else {
        serde_json::from_value(layer.mapping.clone())
            .map_err(|e| EngineError::InvalidInput(format!("invalid column mapping: {e}")))?
    };
    let source = layer
        .source_ref
        .clone()
        .ok_or_else(|| EngineError::InvalidInput("layer has no source".into()))?;
    match layer.source_type.as_str() {
        "csv" => load_gis_sectors_from_csv(Path::new(&source), &mapping, None),
        "xlsx" => load_gis_sectors_from_xlsx(Path::new(&source), None, &mapping),
        "table" => load_gis_sectors_from_sql(
            ws,
            &format!("SELECT * FROM {}", crate::sql_util::quote_ident(&source)),
            &mapping,
        ),
        _ => load_gis_sectors_from_sql(ws, &source, &mapping),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coords() {
        assert_eq!(parse_coord("19,5"), Some(19.5));
        let v = parse_coord("19°30'00\"S").unwrap();
        assert!((v + 19.5).abs() < 1e-9);
    }
}
