mod common;

use std::io::Read;
use std::path::PathBuf;

use azimuth_engine::gis::{
    delete_gis_layer, destination_point, haversine_distance_m, initial_bearing_deg,
    list_gis_layers, load_gis_layer, load_gis_sectors_from_csv, load_gis_sectors_from_sql,
    load_gis_sectors_from_xlsx, save_gis_layer, sector_wedge_polygon, GisColumnMapping,
    GisLayerInput, DEFAULT_BEAMWIDTH_DEG, DEFAULT_RADIUS_M,
};
use azimuth_engine::utilities::{
    combine_csvs_to_excel, generate_kml_or_kmz, render_kml, CsvToExcelRequest, KmlColorBy,
    KmlOptions,
};
use common::{exec, project, read_xlsx, sheet_names, write};
use serde_json::json;

const SECTORS_CSV: &str =
    "Site ID;Cell Name;Latitude;Longitude;Azimuth;Beamwidth;Band;Technology;PCI;Status;Vendor\n\
S1;S1_A;19.4326;-99.1332;0;65;B7;LTE;101;active;Ericsson\n\
S1;S1_B;19.4326;-99.1332;120;;B7;LTE;102;active;Ericsson\n\
S1;S1_N;19.4326;-99.1332;240;90;n78;NR;5;active;Ericsson\n\
S2;S2_O;19,5000;-99,2000;;;B2;UMTS;7;planned;Nokia\n\
S3;bad_coords;abc;-99.1;0;65;B7;LTE;1;x;y\n\
S4;out_of_range;95;-99.1;0;65;B7;LTE;1;x;y\n";

fn approx(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

// ---------------------------------------------------------------------------
// Geodesy
// ---------------------------------------------------------------------------

#[test]
fn geodesic_math() {
    // Paris -> London ≈ 343.5 km, bearing ≈ 330°.
    let d = haversine_distance_m(48.8566, 2.3522, 51.5074, -0.1278);
    assert!(approx(d, 343_560.0, 1_000.0), "{d}");
    let b = initial_bearing_deg(48.8566, 2.3522, 51.5074, -0.1278);
    assert!(approx(b, 330.0, 1.0), "{b}");
    assert!(approx(initial_bearing_deg(0.0, 0.0, 0.0, 1.0), 90.0, 1e-9));
    assert!(approx(
        initial_bearing_deg(0.0, 0.0, -1.0, 0.0),
        180.0,
        1e-9
    ));
    assert_eq!(haversine_distance_m(10.0, 10.0, 10.0, 10.0), 0.0);

    // Destination round trip.
    let (lat, lon) = destination_point(19.4326, -99.1332, 45.0, 10_000.0);
    assert!(approx(
        haversine_distance_m(19.4326, -99.1332, lat, lon),
        10_000.0,
        0.5
    ));
    assert!(approx(
        initial_bearing_deg(19.4326, -99.1332, lat, lon),
        45.0,
        0.01
    ));
    // Antimeridian wrap.
    let (_, lon) = destination_point(0.0, 179.9, 90.0, 50_000.0);
    assert!((-180.0..-179.0).contains(&lon), "{lon}");

    // Wedge: closed ring starting/ending at the site, arc points at radius.
    let ring = sector_wedge_polygon(19.4326, -99.1332, 90.0, 60.0, 1000.0, 12);
    assert_eq!(ring.len(), 12 + 3);
    assert_eq!(ring.first(), ring.last());
    assert_eq!(ring[0], [-99.1332, 19.4326]);
    for p in &ring[1..ring.len() - 1] {
        assert!(approx(
            haversine_distance_m(19.4326, -99.1332, p[1], p[0]),
            1000.0,
            0.5
        ));
        let brg = initial_bearing_deg(19.4326, -99.1332, p[1], p[0]);
        assert!((60.0 - 1e-6..=120.0 + 1e-6).contains(&brg), "{brg}");
    }
    // Omni circle.
    let circle = sector_wedge_polygon(0.0, 0.0, 0.0, 360.0, 500.0, 24);
    assert_eq!(circle.len(), 25);
    assert_eq!(circle.first(), circle.last());
    assert!(circle
        .iter()
        .all(|p| approx(haversine_distance_m(0.0, 0.0, p[1], p[0]), 500.0, 0.5)));
}

// ---------------------------------------------------------------------------
// GIS loading
// ---------------------------------------------------------------------------

#[test]
fn load_sectors_from_csv_auto_mapping() {
    let (dir, _ws) = project();
    let csv = write(dir.path(), "sectors.csv", SECTORS_CSV);
    let ds = load_gis_sectors_from_csv(&csv, &GisColumnMapping::default(), None).unwrap();
    assert_eq!(ds.total_rows, 6);
    assert_eq!(ds.skipped_rows, 2);
    assert_eq!(ds.sectors.len(), 4);
    assert_eq!(ds.warnings.len(), 2);
    assert_eq!(ds.site_count, 2);
    assert_eq!(ds.bands, vec!["B2", "B7", "n78"]);
    assert_eq!(ds.technologies, vec!["LTE", "NR", "UMTS"]);
    assert_eq!(ds.mapping.lat.as_deref(), Some("Latitude"));
    assert_eq!(ds.mapping.pci.as_deref(), Some("PCI"));

    let a = &ds.sectors[0];
    assert_eq!(a.site_id, "S1");
    assert_eq!(a.cell_name, "S1_A");
    assert_eq!(a.azimuth, Some(0.0));
    assert_eq!(a.beamwidth, 65.0);
    assert_eq!(a.radius_m, DEFAULT_RADIUS_M);
    assert_eq!(a.pci.as_deref(), Some("101"));
    assert_eq!(
        a.attributes.get("Vendor").map(String::as_str),
        Some("Ericsson")
    );
    assert_eq!(a.polygon.first(), a.polygon.last());
    // Default beamwidth when empty.
    assert_eq!(ds.sectors[1].beamwidth, DEFAULT_BEAMWIDTH_DEG);
    // Decimal comma + missing azimuth => omni.
    let omni = &ds.sectors[3];
    assert_eq!(omni.lat, 19.5);
    assert_eq!(omni.azimuth, None);
    assert_eq!(omni.beamwidth, 360.0);

    let b = ds.bounds.unwrap();
    assert!(b.min_lat < 19.4326 && b.max_lat > 19.5);
    assert!(b.min_lon < -99.2 && b.max_lon > -99.1332);
    let c = ds.center.unwrap();
    assert!(approx(c[0], (b.min_lat + b.max_lat) / 2.0, 1e-12));

    // Explicit mapping overrides + custom radius column + no extra attributes.
    let csv2 = write(
        dir.path(),
        "s2.csv",
        "node,y,x,dir,len\nN1,10.0,20.0,90,1500\n",
    );
    let ds = load_gis_sectors_from_csv(
        &csv2,
        &GisColumnMapping {
            site_id: Some("node".into()),
            azimuth: Some("dir".into()),
            radius_m: Some("len".into()),
            include_all_attributes: false,
            ..Default::default()
        },
        Some(','),
    )
    .unwrap();
    let s = &ds.sectors[0];
    assert_eq!((s.lat, s.lon, s.radius_m), (10.0, 20.0, 1500.0));
    assert_eq!(s.cell_name, "N1_90");
    assert!(s.attributes.is_empty());

    // Missing coordinates column.
    let bad = write(dir.path(), "bad.csv", "a,b\n1,2\n");
    assert!(load_gis_sectors_from_csv(&bad, &GisColumnMapping::default(), None).is_err());
    assert!(load_gis_sectors_from_csv(
        &csv2,
        &GisColumnMapping {
            lat: Some("nope".into()),
            ..Default::default()
        },
        None
    )
    .is_err());
}

#[test]
fn load_sectors_from_xlsx_and_sql_and_layers() {
    let (dir, ws) = project();
    let xlsx = dir.path().join("sites.xlsx");
    let mut wb = rust_xlsxwriter::Workbook::new();
    wb.add_worksheet().set_name("Notes").unwrap();
    let sh = wb.add_worksheet();
    sh.set_name("Sectors").unwrap();
    for (c, h) in ["site", "cell", "lat", "lon", "azimuth", "tech"]
        .iter()
        .enumerate()
    {
        sh.write_string(0, c as u16, *h).unwrap();
    }
    sh.write_string(1, 0, "X1").unwrap();
    sh.write_string(1, 1, "X1_1").unwrap();
    sh.write_number(1, 2, 40.4168).unwrap();
    sh.write_number(1, 3, -3.7038).unwrap();
    sh.write_number(1, 4, 270.0).unwrap();
    sh.write_string(1, 5, "GSM").unwrap();
    wb.save(&xlsx).unwrap();
    let ds =
        load_gis_sectors_from_xlsx(&xlsx, Some("Sectors"), &GisColumnMapping::default()).unwrap();
    assert_eq!(ds.sectors.len(), 1);
    assert_eq!(ds.sectors[0].azimuth, Some(270.0));
    assert_eq!(ds.sectors[0].technology.as_deref(), Some("GSM"));
    assert!(
        load_gis_sectors_from_xlsx(&xlsx, Some("Missing"), &GisColumnMapping::default()).is_err()
    );

    exec(
        &ws,
        r#"CREATE TABLE "Cell Sites" (site VARCHAR, cell VARCHAR, latitude DOUBLE, longitude DOUBLE, azimuth INTEGER, band VARCHAR, rat VARCHAR);
           INSERT INTO "Cell Sites" VALUES ('A', 'A1', 51.5, -0.12, 10, 'L800', 'LTE'), ('A', 'A2', 51.5, -0.12, 130, 'L800', 'LTE'),
                                           ('B', 'B1', 51.6, -0.10, 200, 'N3500', '5G NR');"#,
    );
    let ds = load_gis_sectors_from_sql(
        &ws,
        "SELECT * FROM \"Cell Sites\" ORDER BY cell",
        &GisColumnMapping::default(),
    )
    .unwrap();
    assert_eq!(ds.sectors.len(), 3);
    assert_eq!(ds.site_count, 2);
    assert_eq!(ds.technologies, vec!["5G NR", "LTE"]);
    assert_eq!(ds.sectors[2].band.as_deref(), Some("N3500"));
    assert!(
        load_gis_sectors_from_sql(&ws, "SELECT * FROM nope", &GisColumnMapping::default()).is_err()
    );

    // Saved layers CRUD.
    let layer = save_gis_layer(
        &ws,
        GisLayerInput {
            id: None,
            name: "London".into(),
            source_type: "table".into(),
            source_ref: Some("Cell Sites".into()),
            mapping: json!({"technology": "rat"}),
            style: json!({"opacity": 0.5}),
        },
    )
    .unwrap();
    let csv = write(dir.path(), "sectors.csv", SECTORS_CSV);
    let layer2 = save_gis_layer(
        &ws,
        GisLayerInput {
            id: None,
            name: "Mexico".into(),
            source_type: "CSV".into(),
            source_ref: Some(csv.to_string_lossy().into_owned()),
            mapping: json!(null),
            style: json!(null),
        },
    )
    .unwrap();
    assert_eq!(layer2.source_type, "csv");
    assert_eq!(list_gis_layers(&ws).unwrap().len(), 2);
    assert_eq!(load_gis_layer(&ws, &layer.id).unwrap().sectors.len(), 3);
    assert_eq!(load_gis_layer(&ws, &layer2.id).unwrap().sectors.len(), 4);
    let updated = save_gis_layer(
        &ws,
        GisLayerInput {
            id: Some(layer.id.clone()),
            name: "London SQL".into(),
            source_type: "sql".into(),
            source_ref: Some("SELECT * FROM \"Cell Sites\" WHERE site = 'B'".into()),
            mapping: json!({}),
            style: json!({"opacity": 0.8}),
        },
    )
    .unwrap();
    assert_eq!(
        updated.created_at.timestamp_micros(),
        layer.created_at.timestamp_micros()
    );
    assert_eq!(load_gis_layer(&ws, &layer.id).unwrap().sectors.len(), 1);
    let layers = list_gis_layers(&ws).unwrap();
    let l = layers.iter().find(|l| l.id == layer.id).unwrap();
    assert_eq!(l.name, "London SQL");
    assert_eq!(l.style, json!({"opacity": 0.8}));
    assert!(save_gis_layer(
        &ws,
        GisLayerInput {
            id: None,
            name: "x".into(),
            source_type: "shp".into(),
            source_ref: None,
            mapping: json!(null),
            style: json!(null)
        }
    )
    .is_err());
    assert!(save_gis_layer(
        &ws,
        GisLayerInput {
            id: None,
            name: "x".into(),
            source_type: "csv".into(),
            source_ref: None,
            mapping: json!({"lat": 5}),
            style: json!(null)
        }
    )
    .is_err());
    assert!(save_gis_layer(
        &ws,
        GisLayerInput {
            id: Some("missing".into()),
            name: "x".into(),
            source_type: "csv".into(),
            source_ref: None,
            mapping: json!(null),
            style: json!(null)
        }
    )
    .is_err());
    delete_gis_layer(&ws, &layer.id).unwrap();
    assert!(delete_gis_layer(&ws, &layer.id).is_err());
    assert_eq!(list_gis_layers(&ws).unwrap().len(), 1);
}

// ---------------------------------------------------------------------------
// KML / KMZ
// ---------------------------------------------------------------------------

fn assert_well_formed(xml: &str) -> (usize, usize, usize) {
    let mut reader = quick_xml_reader(xml);
    reader.count()
}

/// Minimal XML well-formedness checker (balanced tags, CDATA, PI, self-closing).
struct XmlCheck<'a> {
    s: &'a str,
}

fn quick_xml_reader(s: &str) -> XmlCheck<'_> {
    XmlCheck { s }
}

impl XmlCheck<'_> {
    /// Returns (placemarks, folders, styles); panics if not well formed.
    fn count(&mut self) -> (usize, usize, usize) {
        let mut stack: Vec<String> = Vec::new();
        let (mut placemarks, mut folders, mut styles) = (0, 0, 0);
        let s = self.s;
        let mut i = 0;
        while let Some(off) = s[i..].find('<') {
            let start = i + off;
            let rest = &s[start..];
            if rest.starts_with("<![CDATA[") {
                let end = rest.find("]]>").expect("unterminated CDATA");
                i = start + end + 3;
                continue;
            }
            if rest.starts_with("<?") {
                let end = rest.find("?>").expect("unterminated PI");
                i = start + end + 2;
                continue;
            }
            let end = rest.find('>').expect("unterminated tag");
            let tag = &rest[1..end];
            i = start + end + 1;
            if let Some(name) = tag.strip_prefix('/') {
                let open = stack.pop().expect("unbalanced close tag");
                assert_eq!(open, name.trim(), "mismatched tag");
            } else if tag.ends_with('/') {
                continue;
            } else {
                let name = tag.split_whitespace().next().unwrap().to_string();
                match name.as_str() {
                    "Placemark" => placemarks += 1,
                    "Folder" => folders += 1,
                    "Style" => styles += 1,
                    _ => {}
                }
                stack.push(name);
            }
        }
        assert!(stack.is_empty(), "unclosed tags: {stack:?}");
        (placemarks, folders, styles)
    }
}

#[test]
fn kml_and_kmz_generation() {
    let (dir, _ws) = project();
    let mut csv_text = SECTORS_CSV.to_string();
    csv_text.push_str("S9;Esc<&>\"cell]]>;19.40;-99.10;45;65;B7;LTE;9;active;A&B\n");
    let csv = write(dir.path(), "sectors.csv", &csv_text);
    let ds = load_gis_sectors_from_csv(&csv, &GisColumnMapping::default(), None).unwrap();
    assert_eq!(ds.sectors.len(), 5);

    let kml_path = dir.path().join("out/sectors.kml");
    let opts = KmlOptions {
        document_name: "Test <Doc>".into(),
        label_sectors: true,
        ..Default::default()
    };
    let s = generate_kml_or_kmz(&ds.sectors, &opts, &kml_path).unwrap();
    assert_eq!(s.format, "kml");
    assert_eq!(s.sector_count, 5);
    assert_eq!(s.site_count, 3);
    assert_eq!(s.folder_count, 3 + 1);
    let xml = std::fs::read_to_string(&kml_path).unwrap();
    assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
    assert!(xml.contains("xmlns=\"http://www.opengis.net/kml/2.2\""));
    assert!(xml.contains("<name>Test &lt;Doc&gt;</name>"));
    assert!(xml.contains("<name>Esc&lt;&amp;&gt;&quot;cell]]&gt;</name>"));
    // Default technology colours (LTE red, translucent fill).
    assert!(xml.contains("<Style id=\"st_cat_LTE\">"));
    assert!(xml.contains("<color>ff3539e5</color>"));
    assert!(xml.contains("<color>8c3539e5</color>"));
    assert!(xml.contains("<description><![CDATA[<table"));
    assert!(xml.contains(
        "<th style=\"text-align:left;padding:2px 8px;background:#1F4E78;color:#fff\">Vendor</th>"
    ));
    let (placemarks, folders, styles) = assert_well_formed(&xml);
    assert_eq!(placemarks, 5 + 3);
    assert_eq!(folders, 4);
    assert_eq!(styles, 3 + 1);

    // KMZ with band sub-folders, custom colours, no site pins.
    let kmz_path = dir.path().join("out/sectors.kmz");
    let mut custom = std::collections::BTreeMap::new();
    custom.insert("b7".to_string(), "#00FF00".to_string());
    let opts = KmlOptions {
        group_by_band: true,
        include_site_placemarks: false,
        color_by: KmlColorBy::Band,
        custom_colors: custom,
        fill_opacity: 1.0,
        radius_override_m: Some(250.0),
        ..Default::default()
    };
    let s = generate_kml_or_kmz(&ds.sectors, &opts, &kmz_path).unwrap();
    assert_eq!(s.format, "kmz");
    assert_eq!(s.folder_count, 3 + 3);
    let file = std::fs::File::open(&kmz_path).unwrap();
    let mut zip = zip::ZipArchive::new(file).unwrap();
    assert_eq!(zip.len(), 1);
    let mut doc = zip.by_name("doc.kml").unwrap();
    let mut inner = String::new();
    doc.read_to_string(&mut inner).unwrap();
    let (placemarks, folders, _) = assert_well_formed(&inner);
    assert_eq!(placemarks, 5);
    assert_eq!(folders, 6);
    assert!(inner.contains("<Style id=\"st_cat_B7\">"));
    assert!(inner.contains("<color>ff00ff00</color>"));
    assert!(!inner.contains("<name>Sites</name>"));

    // render_kml is usable directly and output must be .kml/.kmz.
    let (text, _, _, _) = render_kml(&ds.sectors[..1], &KmlOptions::default());
    assert!(text.contains("<Polygon>"));
    assert!(generate_kml_or_kmz(
        &ds.sectors,
        &KmlOptions::default(),
        &dir.path().join("x.txt")
    )
    .is_err());
    // Empty input still yields a valid document.
    let empty = dir.path().join("out/empty.kml");
    generate_kml_or_kmz(&[], &KmlOptions::default(), &empty).unwrap();
    assert_well_formed(&std::fs::read_to_string(&empty).unwrap());
}

// ---------------------------------------------------------------------------
// CSV → Excel
// ---------------------------------------------------------------------------

#[test]
fn combine_csvs_into_workbook() {
    let (dir, _ws) = project();
    let in_dir = dir.path().join("in");
    std::fs::create_dir_all(in_dir.join("sub")).unwrap();
    write(
        &in_dir,
        "cells.csv",
        "cell,pci,power,id\nA,101,43.5,007\nB,102,-1e3,1234567890123456789\n",
    );
    write(
        &in_dir,
        "sites;semicolon.csv",
        "site;region\nS1;North\nS2;South\nS3;East\n",
    );
    write(&in_dir, "notes.md", "ignored");
    write(&in_dir.join("sub"), "deep.csv", "a,b\n1,2\n");
    let tab = write(
        dir.path(),
        "a very long file name that exceeds the excel limit.tsv",
        "x\ty\n1\t2\n",
    );

    let out = dir.path().join("out/combined.xlsx");
    let s = combine_csvs_to_excel(&CsvToExcelRequest {
        inputs: vec![in_dir.clone(), tab.clone(), in_dir.join("cells.csv")],
        output_path: out.clone(),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(s.sheets.len(), 3);
    assert_eq!(s.total_rows, 2 + 3 + 1);
    let names = sheet_names(&out);
    assert_eq!(names[0], "cells");
    assert_eq!(names[1], "sites;semicolon");
    assert!(names[2].chars().count() <= 31);
    assert_eq!(s.sheets[1].delimiter, ";");
    assert_eq!(s.sheets[2].delimiter, "\t");

    // Read back via calamine: numbers are numeric, ids keep leading zeros/precision.
    use calamine::{open_workbook_auto, Data, Reader};
    let mut wb = open_workbook_auto(&out).unwrap();
    let r = wb.worksheet_range("cells").unwrap();
    assert_eq!(r.get_value((0, 0)), Some(&Data::String("cell".into())));
    assert_eq!(r.get_value((1, 1)), Some(&Data::Float(101.0)));
    assert_eq!(r.get_value((1, 2)), Some(&Data::Float(43.5)));
    assert_eq!(r.get_value((2, 2)), Some(&Data::Float(-1000.0)));
    assert_eq!(r.get_value((1, 3)), Some(&Data::String("007".into())));
    assert_eq!(
        r.get_value((2, 3)),
        Some(&Data::String("1234567890123456789".into()))
    );
    let sites = read_xlsx(&out, Some("sites;semicolon"));
    assert_eq!(sites.len(), 4);
    assert_eq!(sites[3], vec!["S3", "East"]);

    // Recursive + explicit delimiter + no numeric parsing.
    let out2 = dir.path().join("out/rec.xlsx");
    let s = combine_csvs_to_excel(&CsvToExcelRequest {
        inputs: vec![in_dir.clone()],
        output_path: out2.clone(),
        delimiter: ",".into(),
        recursive: true,
        auto_numeric: false,
        ..Default::default()
    })
    .unwrap();
    assert_eq!(s.sheets.len(), 3);
    let mut wb = open_workbook_auto(&out2).unwrap();
    let r = wb.worksheet_range("cells").unwrap();
    assert_eq!(r.get_value((1, 1)), Some(&Data::String("101".into())));

    // Duplicate stems get unique sheet names.
    let d2 = dir.path().join("dup");
    std::fs::create_dir_all(&d2).unwrap();
    let dup = write(&d2, "cells.csv", "z\n1\n");
    let out3 = dir.path().join("out/dup.xlsx");
    combine_csvs_to_excel(&CsvToExcelRequest {
        inputs: vec![in_dir.join("cells.csv"), dup],
        output_path: out3.clone(),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(sheet_names(&out3), vec!["cells", "cells_2"]);

    // Errors.
    assert!(combine_csvs_to_excel(&CsvToExcelRequest {
        inputs: vec![],
        output_path: out.clone(),
        ..Default::default()
    })
    .is_err());
    assert!(combine_csvs_to_excel(&CsvToExcelRequest {
        inputs: vec![PathBuf::from("/nonexistent/x.csv")],
        output_path: out.clone(),
        ..Default::default()
    })
    .is_err());
    assert!(combine_csvs_to_excel(&CsvToExcelRequest {
        inputs: vec![tab],
        output_path: out,
        delimiter: "::".into(),
        ..Default::default()
    })
    .is_err());
}
