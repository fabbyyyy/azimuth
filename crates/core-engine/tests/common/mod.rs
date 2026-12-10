#![allow(dead_code)]

use std::path::{Path, PathBuf};

use azimuth_engine::WorkspaceManager;
use tempfile::TempDir;

/// A temp dir with an open project.
pub fn project() -> (TempDir, WorkspaceManager) {
    let dir = tempfile::tempdir().unwrap();
    let ws = WorkspaceManager::new(dir.path().join("config")).unwrap();
    ws.create_project(dir.path().join("proj.duckdb"), Some("Test Project"))
        .unwrap();
    (dir, ws)
}

pub fn write(dir: &Path, name: &str, content: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, content).unwrap();
    p
}

pub fn exec(ws: &WorkspaceManager, sql: &str) {
    ws.with_conn(|c| Ok(c.execute_batch(sql)?)).unwrap();
}

pub fn count(ws: &WorkspaceManager, sql: &str) -> i64 {
    ws.with_conn(|c| Ok(c.query_row(sql, [], |r| r.get::<_, i64>(0))?))
        .unwrap()
}

/// Read every cell of the first (or named) sheet of an xlsx as strings.
pub fn read_xlsx(path: &Path, sheet: Option<&str>) -> Vec<Vec<String>> {
    use calamine::{open_workbook_auto, Reader};
    let mut wb = open_workbook_auto(path).unwrap();
    let name = sheet
        .map(String::from)
        .unwrap_or_else(|| wb.sheet_names()[0].clone());
    let range = wb.worksheet_range(&name).unwrap();
    range
        .rows()
        .map(|r| r.iter().map(|c| c.to_string()).collect())
        .collect()
}

pub fn sheet_names(path: &Path) -> Vec<String> {
    use calamine::{open_workbook_auto, Reader};
    open_workbook_auto(path).unwrap().sheet_names()
}

/// Small MO tables used across tests.
pub fn seed_cells(ws: &WorkspaceManager) {
    exec(
        ws,
        r#"
        CREATE TABLE "EUtranCellFDD" (
            "DN" VARCHAR, "MeContext" VARCHAR, "cellName" VARCHAR, "earfcndl" INTEGER,
            "qRxLevMin" INTEGER, "pci" VARCHAR, "administrativeState" VARCHAR, "txPower" DOUBLE
        );
        INSERT INTO "EUtranCellFDD" VALUES
          ('ME=S1,Cell=C11', 'S1', 'C11', 6200, -140, '101', 'UNLOCKED', 43.0),
          ('ME=S1,Cell=C12', 'S1', 'C12', 6200, -130, '102', 'UNLOCKED', 46.0),
          ('ME=S2,Cell=C21', 'S2', 'C21', 3000, -140, '201', 'LOCKED', NULL),
          ('ME=S2,Cell=C22', 'S2', 'C22', 1850, -124, '202', 'UNLOCKED', 40.0);
        CREATE TABLE "Site" ("MeContext" VARCHAR, "region" VARCHAR, "vendor" VARCHAR);
        INSERT INTO "Site" VALUES ('S1', 'North', 'Ericsson'), ('S2', 'South', 'Ericsson');
        "#,
    );
}
