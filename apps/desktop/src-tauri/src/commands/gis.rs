//! GIS sector maps, saved layers, geodesic measurements and file utilities.

use std::path::PathBuf;

use azimuth_engine::gis::{self, GisColumnMapping, GisDataset, GisLayer, GisLayerInput, GisSector};
use azimuth_engine::utilities::{
    self, CsvToExcelRequest, CsvToExcelSummary, KmlExportSummary, KmlOptions,
};
use serde::Serialize;
use tauri::State;

use super::blocking;
use crate::error::CommandResult;
use crate::state::AppState;

#[tauri::command]
pub async fn load_gis_from_csv(
    path: PathBuf,
    mapping: Option<GisColumnMapping>,
    delimiter: Option<char>,
) -> CommandResult<GisDataset> {
    blocking(move || gis::load_gis_sectors_from_csv(&path, &mapping.unwrap_or_default(), delimiter))
        .await
}

#[tauri::command]
pub async fn load_gis_from_xlsx(
    path: PathBuf,
    sheet: Option<String>,
    mapping: Option<GisColumnMapping>,
) -> CommandResult<GisDataset> {
    blocking(move || {
        gis::load_gis_sectors_from_xlsx(&path, sheet.as_deref(), &mapping.unwrap_or_default())
    })
    .await
}

#[tauri::command]
pub async fn load_gis_from_sql(
    state: State<'_, AppState>,
    sql: String,
    mapping: Option<GisColumnMapping>,
) -> CommandResult<GisDataset> {
    let ws = state.workspace.clone();
    blocking(move || gis::load_gis_sectors_from_sql(&ws, &sql, &mapping.unwrap_or_default())).await
}

#[tauri::command]
pub async fn list_gis_layers(state: State<'_, AppState>) -> CommandResult<Vec<GisLayer>> {
    let ws = state.workspace.clone();
    blocking(move || gis::list_gis_layers(&ws)).await
}

/// Create (no `id`) or update a saved layer definition.
#[tauri::command]
pub async fn save_gis_layer(
    state: State<'_, AppState>,
    layer: GisLayerInput,
) -> CommandResult<GisLayer> {
    let ws = state.workspace.clone();
    blocking(move || gis::save_gis_layer(&ws, layer)).await
}

/// Re-load a saved layer from its source (file or SQL).
#[tauri::command]
pub async fn load_gis_layer(state: State<'_, AppState>, id: String) -> CommandResult<GisDataset> {
    let ws = state.workspace.clone();
    blocking(move || gis::load_gis_layer(&ws, &id)).await
}

#[tauri::command]
pub async fn delete_gis_layer(state: State<'_, AppState>, id: String) -> CommandResult<()> {
    let ws = state.workspace.clone();
    blocking(move || gis::delete_gis_layer(&ws, &id)).await
}

/// Great-circle distance and bearings between two WGS84 points.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct GeodesicMeasurement {
    pub distance_m: f64,
    pub distance_km: f64,
    /// Bearing from point 1 to point 2 (degrees from north, 0..360).
    pub initial_bearing_deg: f64,
    /// Bearing from point 2 back to point 1.
    pub reverse_bearing_deg: f64,
}

pub fn measure(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> GeodesicMeasurement {
    let distance_m = gis::haversine_distance_m(lat1, lon1, lat2, lon2);
    GeodesicMeasurement {
        distance_m,
        distance_km: distance_m / 1000.0,
        initial_bearing_deg: gis::initial_bearing_deg(lat1, lon1, lat2, lon2),
        reverse_bearing_deg: gis::initial_bearing_deg(lat2, lon2, lat1, lon1),
    }
}

#[tauri::command]
pub fn measure_geodesic(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> GeodesicMeasurement {
    measure(lat1, lon1, lat2, lon2)
}

/// Write `.kml` or `.kmz` (by extension of `output_path`).
#[tauri::command]
pub async fn generate_kml_kmz(
    sectors: Vec<GisSector>,
    options: Option<KmlOptions>,
    output_path: PathBuf,
) -> CommandResult<KmlExportSummary> {
    blocking(move || {
        utilities::generate_kml_or_kmz(&sectors, &options.unwrap_or_default(), &output_path)
    })
    .await
}

#[tauri::command]
pub async fn combine_csvs_to_excel(request: CsvToExcelRequest) -> CommandResult<CsvToExcelSummary> {
    blocking(move || utilities::combine_csvs_to_excel(&request)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geodesic_measurement() {
        let m = measure(0.0, 0.0, 0.0, 1.0);
        assert!((m.distance_km - 111.19).abs() < 0.1);
        assert!((m.initial_bearing_deg - 90.0).abs() < 1e-6);
        assert!((m.reverse_bearing_deg - 270.0).abs() < 1e-6);
    }
}
