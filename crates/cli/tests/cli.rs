//! End-to-end tests invoking the compiled `azimuth` binary.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use azimuth_engine::duckdb::Connection;
use azimuth_parsers::bench::{generate_synthetic_bulkcm, generate_synthetic_cfgmml};
use serde_json::Value;

fn azimuth(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_azimuth"))
        .args(args)
        .env_remove("AZIMUTH_LOG")
        .output()
        .expect("failed to run azimuth")
}

fn ok(args: &[&str]) -> String {
    let out = azimuth(args);
    assert!(
        out.status.success(),
        "azimuth {args:?} failed ({}):\nstdout: {}\nstderr: {}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn ok_json(args: &[&str]) -> Value {
    let mut v = args.to_vec();
    v.push("--json");
    let text = ok(&v);
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("invalid JSON ({e}): {text}"))
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

fn cfgmml(dir: &Path, name: &str, sites: usize) -> PathBuf {
    let p = dir.join(name);
    generate_synthetic_cfgmml(&p, sites, 3).unwrap();
    p
}

fn bulkcm(dir: &Path) -> PathBuf {
    let p = dir.join("bulkcm.xml");
    generate_synthetic_bulkcm(&p, 3, 2).unwrap();
    p
}

fn parquet_rows(path: &Path) -> i64 {
    Connection::open_in_memory()
        .unwrap()
        .query_row(
            &format!("SELECT count(*) FROM read_parquet('{}')", s(path)),
            [],
            |r| r.get(0),
        )
        .unwrap()
}

/// A project with snapshot `s1` (4 sites) and `s2` (5 sites) of a CFGMML dump.
fn loaded_project(dir: &Path) -> PathBuf {
    let db = dir.join("proj.duckdb");
    let a = cfgmml(dir, "a.txt", 4);
    let b = cfgmml(dir, "b.txt", 5);
    ok(&["parse", s(&a), "--db", s(&db), "--snapshot", "s1"]);
    ok(&["parse", s(&b), "--db", s(&db), "--snapshot", "s2"]);
    db
}

#[test]
fn formats_and_info() {
    let v = ok_json(&["formats"]);
    assert_eq!(v["formats"].as_array().unwrap().len(), 7);
    assert!(ok(&["formats"]).contains("ericsson_bulk_cm"));
    assert!(ok(&["--version"]).contains("azimuth"));
}

#[test]
fn inspect_detects_and_lists_mos() {
    let dir = tempfile::tempdir().unwrap();
    let input = cfgmml(dir.path(), "dump.txt", 4);
    let v = ok_json(&["inspect", s(&input)]);
    assert_eq!(v["detected_format"], "huawei_cfg_mml");
    let cell = v["mos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["mo_name"] == "UCELLSETUP")
        .unwrap();
    assert_eq!(cell["instance_count"], 12);
    let text = ok(&["inspect", s(&input), "-v", "huawei-cfgmml"]);
    assert!(text.contains("Huawei CFGMML"));
    assert!(text.contains("UCELLSETUP"));
}

#[test]
fn parse_csv_with_options() {
    let dir = tempfile::tempdir().unwrap();
    let input = bulkcm(dir.path());
    let out = dir.path().join("csv");
    let v = ok_json(&[
        "parse",
        s(&input),
        "-o",
        s(&out),
        "--delimiter",
        "semicolon",
        "--prefix",
        "ERI_",
        "--include-mo",
        "EUtranCell*",
        "--no-meta-columns",
    ]);
    let mos = v["summary"]["mos"].as_array().unwrap();
    assert_eq!(mos.len(), 1);
    assert_eq!(mos[0]["row_count"], 6);
    let file = out.join("ERI_EUtranCellFDD.csv");
    let text = std::fs::read_to_string(&file).unwrap();
    assert_eq!(text.lines().count(), 7);
    assert!(text.lines().next().unwrap().contains(';'));
    assert!(!text.contains("FILENAME"));

    let human = ok(&["parse", s(&input), "-o", s(&out)]);
    assert!(human.contains("EUtranCellFDD"));
    assert!(human.contains("MB/s"));
}

#[test]
fn parse_parquet_and_xlsx() {
    let dir = tempfile::tempdir().unwrap();
    let input = cfgmml(dir.path(), "dump.txt", 4);
    let out = dir.path().join("pq");
    ok(&["parse", s(&input), "-o", s(&out), "--format", "parquet"]);
    assert_eq!(parquet_rows(&out.join("UCELLSETUP.parquet")), 12);

    let xl = dir.path().join("xl");
    ok(&[
        "parse",
        s(&input),
        "-o",
        s(&xl),
        "--preset",
        "excel-workbook",
    ]);
    let book = std::fs::read_dir(&xl)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|e| e == "xlsx"))
        .expect("workbook written");
    use calamine::Reader;
    let wb = calamine::open_workbook_auto(&book).unwrap();
    assert!(wb.sheet_names().iter().any(|n| n == "UCELLSETUP"));
}

#[test]
fn parse_duckdb_then_query() {
    let dir = tempfile::tempdir().unwrap();
    let db = loaded_project(dir.path());
    assert!(db.is_file());

    let v = ok_json(&["query", s(&db), "SELECT count(*) AS n FROM UCELLSETUP__s1"]);
    assert_eq!(v["rows"][0][0], 12);

    let csv = ok(&[
        "query",
        s(&db),
        "SELECT table_name, vendor FROM _azimuth_datasets WHERE mo_name = 'UCELLSETUP' ORDER BY 1",
        "--format",
        "csv",
    ]);
    assert_eq!(
        csv.trim(),
        "table_name,vendor\nUCELLSETUP__s1,Huawei\nUCELLSETUP__s2,Huawei"
    );

    let table = ok(&[
        "query",
        s(&db),
        "SELECT CELLID FROM UCELLSETUP__s2",
        "--limit",
        "5",
    ]);
    assert!(table.contains("CELLID"));
    assert!(table.contains("limited to 5"));

    let xlsx = dir.path().join("q.xlsx");
    ok(&[
        "query",
        s(&db),
        "SELECT * FROM UCELLSETUP__s1",
        "-o",
        s(&xlsx),
    ]);
    assert!(xlsx.is_file());
    let pq = dir.path().join("q.parquet");
    ok(&[
        "query",
        s(&db),
        "SELECT * FROM UCELLSETUP__s2",
        "--format",
        "parquet",
        "-o",
        s(&pq),
    ]);
    assert_eq!(parquet_rows(&pq), 15);

    let err = azimuth(&["query", s(&db), "SELECT 1", "--format", "xlsx"]);
    assert!(!err.status.success());
}

#[test]
fn parse_errors_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    let input = cfgmml(dir.path(), "dump.txt", 2);
    let out = azimuth(&["parse", s(&input)]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("--output"));
    let out = azimuth(&["parse", s(&input), "--format", "duckdb"]);
    assert!(String::from_utf8_lossy(&out.stderr).contains("--db"));
    let out = azimuth(&["query", s(&dir.path().join("missing.duckdb")), "SELECT 1"]);
    assert!(String::from_utf8_lossy(&out.stderr).contains("does not exist"));
}

#[test]
fn convert_csv_to_xlsx_kml_and_parquet() {
    let dir = tempfile::tempdir().unwrap();
    let sites = dir.path().join("sites.csv");
    std::fs::write(
        &sites,
        "Site,Cell,Lat,Lon,Azimuth,Band,Tech\n\
         S1,S1A,19.4326,-99.1332,0,B4,LTE\n\
         S1,S1B,19.4326,-99.1332,120,B4,LTE\n\
         S2,S2A,19.4400,-99.1400,240,n78,NR\n",
    )
    .unwrap();
    let other = dir.path().join("other.csv");
    std::fs::write(&other, "a;b\n1;x\n2;y\n").unwrap();

    let xlsx = dir.path().join("book.xlsx");
    let v = ok_json(&[
        "convert",
        "csv-to-xlsx",
        s(&sites),
        s(&other),
        "-o",
        s(&xlsx),
    ]);
    assert_eq!(v["sheets"].as_array().unwrap().len(), 2);
    assert_eq!(v["total_rows"], 5);

    let kmz = dir.path().join("sectors.kmz");
    let v = ok_json(&[
        "convert",
        "kml",
        s(&sites),
        "-o",
        s(&kmz),
        "--color-by",
        "band",
    ]);
    assert_eq!(v["export"]["sector_count"], 3);
    assert_eq!(v["export"]["site_count"], 2);
    assert_eq!(&std::fs::read(&kmz).unwrap()[..2], b"PK");
    let kml = dir.path().join("sectors.kml");
    let text = ok(&[
        "convert",
        "kml",
        s(&sites),
        "-o",
        s(&kml),
        "--lat-col",
        "Lat",
        "--lon-col",
        "Lon",
    ]);
    assert!(text.contains("3 sector(s)"));
    assert!(std::fs::read_to_string(&kml).unwrap().contains("<kml"));

    let pq = dir.path().join("sites.parquet");
    let v = ok_json(&["convert", "to-parquet", s(&sites), "-o", s(&pq)]);
    assert_eq!(v["rows"], 3);
    assert_eq!(v["columns"], 7);
    assert_eq!(parquet_rows(&pq), 3);

    // Round-trip the workbook back into Parquet.
    let pq2 = dir.path().join("book.parquet");
    ok(&["convert", "to-parquet", s(&xlsx), "-o", s(&pq2)]);
    assert_eq!(parquet_rows(&pq2), 3);
}

#[test]
fn audit_baseline_and_diff() {
    let dir = tempfile::tempdir().unwrap();
    let db = loaded_project(dir.path());
    let rules = dir.path().join("rules.csv");
    std::fs::write(
        &rules,
        "mo_name,param_name,operator,expected_value,severity\n\
         UCELLSETUP,UARFCNDOWNLINK,eq,10663,critical\n\
         UCELLSETUP,LAC,eq,1000,warning\n",
    )
    .unwrap();
    let report = dir.path().join("audit.xlsx");
    let v = ok_json(&[
        "audit",
        "baseline",
        s(&db),
        "--rules",
        s(&rules),
        "--snapshot",
        "s1",
        "-o",
        s(&report),
    ]);
    let summary = &v["report"]["summary"];
    assert_eq!(summary["total_rules"], 2);
    assert_eq!(summary["passed_rules"], 1);
    assert_eq!(summary["failed_rules"], 1);
    assert_eq!(summary["total_discrepancies"], 9);
    assert!(report.is_file());
    let text = ok(&[
        "audit",
        "baseline",
        s(&db),
        "--rules",
        s(&rules),
        "--snapshot",
        "s1",
    ]);
    assert!(text.contains("UCELLSETUP.LAC"));
    // Temporary rule sets are removed.
    let sets = ok_json(&[
        "query",
        s(&db),
        "SELECT count(*) FROM _azimuth_baseline_sets",
    ]);
    assert_eq!(sets["rows"][0][0], 0);

    let diff_xlsx = dir.path().join("diff.xlsx");
    let v = ok_json(&[
        "audit",
        "diff",
        s(&db),
        "--left",
        "UCELLSETUP__s1",
        "--right",
        "UCELLSETUP__s2",
        "--key",
        "CELLID",
        "--compare",
        "LAC,PSCRAMBCODE",
        "-o",
        s(&diff_xlsx),
    ]);
    assert_eq!(v["report"]["added_count"], 3);
    assert_eq!(v["report"]["removed_count"], 0);
    assert!(diff_xlsx.is_file());
    let text = ok(&[
        "audit",
        "diff",
        s(&db),
        "--left",
        "UCELLSETUP__s1",
        "--right",
        "UCELLSETUP__s2",
        "--key",
        "CELLID",
    ]);
    assert!(text.contains("added 3"));
}

#[test]
fn bench_reports_throughput() {
    for (vendor, format) in [
        ("bulkcm", "csv"),
        ("cfgmml", "duckdb"),
        ("bulkcm", "parquet"),
    ] {
        let v = ok_json(&[
            "bench",
            "--vendor",
            vendor,
            "--format",
            format,
            "--sites",
            "10",
            "--cells-per-site",
            "2",
        ]);
        assert!(v["rows"].as_u64().unwrap() > 0, "{vendor}/{format}: {v}");
        assert!(v["mos"].as_u64().unwrap() > 0);
        assert!(v["input_bytes"].as_u64().unwrap() > 0);
        assert!(v["mb_per_s"].as_f64().unwrap() > 0.0);
    }
    let text = ok(&["bench", "--sites", "5", "--cells-per-site", "1"]);
    assert!(text.contains("rows/s"));
}
