mod common;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use azimuth_engine::duckdb::Connection;
use azimuth_engine::ingest::list_datasets;
use azimuth_engine::parsers::bench::{generate_synthetic_bulkcm, generate_synthetic_cfgmml};
use azimuth_engine::parsers::{
    new_cancel_token, OutputFormat, ParseProgress, ParseRequest, ParseSummary, VendorFormat,
};
use azimuth_engine::{
    detect_inputs_format, inspect_inputs, parse_and_ingest, EngineError, WorkspaceManager,
};
use common::{count, project, read_xlsx, sheet_names};

fn bulkcm(dir: &Path) -> PathBuf {
    let p = dir.join("bulkcm.xml");
    generate_synthetic_bulkcm(&p, 3, 2).unwrap();
    p
}

fn cfgmml(dir: &Path) -> PathBuf {
    let p = dir.join("dump.txt");
    generate_synthetic_cfgmml(&p, 4, 3).unwrap();
    p
}

fn request(inputs: Vec<PathBuf>, format: OutputFormat, out: Option<&Path>) -> ParseRequest {
    let mut r = ParseRequest::new(inputs);
    r.output.format = format;
    r.output_dir = out.map(Path::to_path_buf);
    r
}

fn run(ws: Option<&WorkspaceManager>, req: &ParseRequest) -> ParseSummary {
    let seen = Mutex::new(Vec::<ParseProgress>::new());
    let progress = |p: ParseProgress| seen.lock().unwrap().push(p);
    let summary = parse_and_ingest(ws, req, &progress, &new_cancel_token()).unwrap();
    assert!(!seen.lock().unwrap().is_empty(), "progress was reported");
    summary
}

fn mo<'a>(s: &'a ParseSummary, name: &str) -> &'a azimuth_engine::parsers::MoSummary {
    s.mos
        .iter()
        .find(|m| m.mo_name == name)
        .unwrap_or_else(|| panic!("MO {name} missing from {:?}", s.mos))
}

fn parquet_count(path: &Path) -> i64 {
    let conn = Connection::open_in_memory().unwrap();
    conn.query_row(
        &format!(
            "SELECT count(*) FROM read_parquet('{}')",
            path.to_string_lossy().replace('\'', "''")
        ),
        [],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn detect_and_inspect() {
    let dir = tempfile::tempdir().unwrap();
    let b = bulkcm(dir.path());
    let c = cfgmml(dir.path());
    assert_eq!(
        detect_inputs_format(std::slice::from_ref(&b)).unwrap(),
        Some(VendorFormat::EricssonBulkCm)
    );
    assert_eq!(
        detect_inputs_format(std::slice::from_ref(&c)).unwrap(),
        Some(VendorFormat::HuaweiCfgMml)
    );
    let junk = common::write(dir.path(), "junk.txt", "hello world\n");
    assert_eq!(detect_inputs_format(&[junk]).unwrap(), None);

    let report = inspect_inputs(&[c], VendorFormat::Auto, &new_cancel_token()).unwrap();
    assert_eq!(report.detected_format, Some(VendorFormat::HuaweiCfgMml));
    let cell = report
        .mos
        .iter()
        .find(|m| m.mo_name == "UCELLSETUP")
        .unwrap();
    assert_eq!(cell.instance_count, 12);
}

#[test]
fn csv_output() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out");
    let req = request(vec![cfgmml(dir.path())], OutputFormat::Csv, Some(&out));
    let s = run(None, &req);
    assert_eq!(s.vendor, VendorFormat::HuaweiCfgMml);
    let cell = mo(&s, "UCELLSETUP");
    assert_eq!(cell.row_count, 12);
    let path = cell.output_path.clone().unwrap();
    let text = std::fs::read_to_string(path).unwrap();
    assert_eq!(text.lines().count(), 13);
    assert!(cell.table_name.is_none());
}

#[test]
fn xlsx_output() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out");
    let req = request(vec![bulkcm(dir.path())], OutputFormat::Xlsx, Some(&out));
    let s = run(None, &req);
    let cell = mo(&s, "EUtranCellFDD");
    assert_eq!(cell.row_count, 6);
    let path = cell.output_path.clone().unwrap();
    assert!(sheet_names(&path).iter().any(|n| n == "EUtranCellFDD"));
    assert_eq!(read_xlsx(&path, Some("EUtranCellFDD")).len(), 7);
}

#[test]
fn file_formats_require_output_dir_and_duckdb_requires_project() {
    let dir = tempfile::tempdir().unwrap();
    let input = cfgmml(dir.path());
    for f in [OutputFormat::Csv, OutputFormat::Parquet, OutputFormat::Xlsx] {
        let req = request(vec![input.clone()], f, None);
        let err = parse_and_ingest(None, &req, &|_| {}, &new_cancel_token()).unwrap_err();
        assert!(matches!(err, EngineError::InvalidInput(_)), "{f:?}: {err}");
    }
    let req = request(vec![input.clone()], OutputFormat::DuckDb, None);
    let err = parse_and_ingest(None, &req, &|_| {}, &new_cancel_token()).unwrap_err();
    assert!(matches!(err, EngineError::NoActiveProject));
    let ws = WorkspaceManager::new(dir.path().join("cfg")).unwrap();
    let err = parse_and_ingest(Some(&ws), &req, &|_| {}, &new_cancel_token()).unwrap_err();
    assert!(matches!(err, EngineError::NoActiveProject));
}

#[test]
fn duckdb_output_registers_datasets() {
    let (dir, ws) = project();
    let mut req = request(vec![cfgmml(dir.path())], OutputFormat::DuckDb, None);
    req.output.snapshot_tag = Some("2026-12-01".into());
    let s = run(Some(&ws), &req);
    let cell = mo(&s, "UCELLSETUP");
    assert_eq!(cell.table_name.as_deref(), Some("UCELLSETUP__2026_12_01"));
    assert!(cell.output_path.is_none());
    assert_eq!(
        count(&ws, "SELECT count(*) FROM UCELLSETUP__2026_12_01"),
        12
    );
    assert_eq!(
        count(
            &ws,
            "SELECT count(*) FROM UCELLSETUP__2026_12_01 WHERE CELLNAME = 'NB00001_C2, sector 2'"
        ),
        1
    );

    let ds = list_datasets(&ws).unwrap();
    let d = ds
        .iter()
        .find(|d| d.table_name == "UCELLSETUP__2026_12_01")
        .unwrap();
    assert_eq!(d.mo_name, "UCELLSETUP");
    assert_eq!(d.row_count, 12);
    assert_eq!(d.column_count as usize, cell.columns.len());
    assert_eq!(d.vendor.as_deref(), Some("Huawei"));
    assert_eq!(d.snapshot_tag.as_deref(), Some("2026-12-01"));
    assert_eq!(d.source_files.len(), 1);
    assert_eq!(ds.len(), s.mos.len());

    // Re-running with overwrite replaces; without it appends.
    run(Some(&ws), &req);
    assert_eq!(
        count(&ws, "SELECT count(*) FROM UCELLSETUP__2026_12_01"),
        12
    );
    req.output.overwrite = false;
    run(Some(&ws), &req);
    assert_eq!(
        count(&ws, "SELECT count(*) FROM UCELLSETUP__2026_12_01"),
        24
    );
    let d = list_datasets(&ws)
        .unwrap()
        .into_iter()
        .find(|d| d.table_name == "UCELLSETUP__2026_12_01")
        .unwrap();
    assert_eq!(d.row_count, 24);
}

#[test]
fn cancelled_duckdb_load_leaves_project_untouched() {
    let (dir, ws) = project();
    let req = request(vec![cfgmml(dir.path())], OutputFormat::DuckDb, None);
    let cancel = new_cancel_token();
    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    let err = parse_and_ingest(Some(&ws), &req, &|_| {}, &cancel).unwrap_err();
    assert!(err.is_cancelled());
    assert!(list_datasets(&ws).unwrap().is_empty());
}

#[test]
fn csv_and_duckdb_single_pass() {
    let (dir, ws) = project();
    let out = dir.path().join("out");
    let req = request(
        vec![bulkcm(dir.path())],
        OutputFormat::CsvAndDuckDb,
        Some(&out),
    );
    let s = run(Some(&ws), &req);
    let cell = mo(&s, "EUtranCellFDD");
    let path = cell.output_path.clone().unwrap();
    assert!(path.starts_with(&out));
    assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 7);
    assert_eq!(cell.table_name.as_deref(), Some("EUtranCellFDD"));
    assert_eq!(count(&ws, "SELECT count(*) FROM EUtranCellFDD"), 6);
    let d = list_datasets(&ws)
        .unwrap()
        .into_iter()
        .find(|d| d.table_name == "EUtranCellFDD")
        .unwrap();
    assert_eq!(d.vendor.as_deref(), Some("Ericsson"));
}

#[test]
fn parquet_output_without_project() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("pq");
    let mut req = request(vec![cfgmml(dir.path())], OutputFormat::Parquet, Some(&out));
    req.output.file_prefix = "HW_".into();
    let s = run(None, &req);
    let cell = mo(&s, "UCELLSETUP");
    let path = cell.output_path.clone().unwrap();
    assert_eq!(path, out.join("HW_UCELLSETUP.parquet"));
    assert!(cell.table_name.is_none());
    assert_eq!(parquet_count(&path), 12);
    for m in &s.mos {
        assert_eq!(
            parquet_count(m.output_path.as_ref().unwrap()),
            m.row_count as i64
        );
    }

    // overwrite = false keeps the existing file.
    std::fs::write(&path, b"sentinel").unwrap();
    req.output.overwrite = false;
    let s = run(None, &req);
    assert_eq!(std::fs::read(&path).unwrap(), b"sentinel");
    assert!(mo(&s, "UCELLSETUP").output_path.is_none());
    assert!(s.warnings.iter().any(|w| w.contains("overwrite disabled")));
}

#[test]
fn parquet_and_duckdb() {
    let (dir, ws) = project();
    let out = dir.path().join("pq");
    let mut req = request(
        vec![bulkcm(dir.path())],
        OutputFormat::ParquetAndDuckDb,
        Some(&out),
    );
    req.vendor = VendorFormat::EricssonBulkCm;
    req.output.snapshot_tag = Some("w49".into());
    let s = run(Some(&ws), &req);
    let cell = mo(&s, "EUtranCellFDD");
    assert_eq!(cell.table_name.as_deref(), Some("EUtranCellFDD__w49"));
    let path = cell.output_path.clone().unwrap();
    assert_eq!(path, out.join("EUtranCellFDD.parquet"));
    assert_eq!(parquet_count(&path), 6);
    assert_eq!(count(&ws, "SELECT count(*) FROM EUtranCellFDD__w49"), 6);
    let n = ws
        .with_conn(|c| {
            Ok(c.query_row(
                &format!(
                    "SELECT count(*) FROM read_parquet('{}') p JOIN EUtranCellFDD__w49 t USING (earfcndl)",
                    path.display()
                ),
                [],
                |r| r.get::<_, i64>(0),
            )?)
        })
        .unwrap();
    assert!(n > 0);
}
