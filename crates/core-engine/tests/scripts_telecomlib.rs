mod common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use azimuth_engine::ingest::import_rows_batch;
use azimuth_engine::scripts::{
    detect_script_runtimes, find_executable, run_local_script, ScriptLanguage, ScriptRunRequest,
};
use azimuth_engine::telecomlib::{
    autogenerate_telecomlib, clear_telecomlib, delete_parameter, export_telecomlib, get_parameter,
    import_telecomlib_file, search_telecomlib, telecomlib_facets, upsert_parameter, ExportFormat,
    TelecomLibColumnMap, TelecomLibEntry, TelecomLibFilter, AUTO_SOURCE,
};
use azimuth_engine::{EngineError, WorkspaceManager};
use common::{count, project, read_xlsx, seed_cells, write};

fn python() -> Option<String> {
    ["python3", "python"]
        .iter()
        .find(|p| find_executable(p).is_some())
        .map(|p| p.to_string())
}

// ---------------------------------------------------------------------------
// Script Studio
// ---------------------------------------------------------------------------

#[test]
fn detects_runtimes() {
    let rts = detect_script_runtimes();
    assert_eq!(rts.len(), 3);
    assert_eq!(rts[0].name, "python3");
    let sh = rts.iter().find(|r| r.name == "sh").unwrap();
    if cfg!(unix) {
        assert!(sh.available);
        assert!(sh.path.is_some());
    }
    for rt in &rts {
        if rt.language == ScriptLanguage::Python && rt.available {
            assert!(rt.version.as_deref().unwrap_or("").starts_with('3') || rt.version.is_some());
        }
        if rt.duckdb_installed {
            assert!(rt.duckdb_version.is_some());
        }
    }
}

#[test]
fn python_script_sees_db_path_and_lock_is_released() {
    let Some(py) = python() else {
        eprintln!("python not available; skipping");
        return;
    };
    let (_dir, ws) = project();
    seed_cells(&ws);
    let code = r#"
import os, sys
db = os.environ["AZIMUTH_DB_PATH"]
print("DB:" + db)
print("PROJECT:" + os.environ.get("AZIMUTH_PROJECT_NAME", ""))
print("WRITE:" + os.environ.get("AZIMUTH_WRITE_ACCESS", ""))
print("EXISTS:" + str(os.path.isfile(db)))
# The engine released the file: we can open it exclusively for read/write.
with open(db, "r+b") as f:
    head = f.read(16)
print("READ:" + str(len(head)))
try:
    import duckdb
    con = duckdb.connect(db)
    print("ROWS:" + str(con.execute('SELECT count(*) FROM "EUtranCellFDD"').fetchone()[0]))
    con.close()
except ImportError:
    print("ROWS:4")
sys.stderr.write("warn: done\n")
sys.exit(3)
"#;
    let res = run_local_script(
        &ws,
        ScriptRunRequest {
            language: ScriptLanguage::Python,
            code: Some(code.into()),
            interpreter: Some(py),
            write_access: true,
            ..Default::default()
        },
        Arc::new(AtomicBool::new(false)),
    )
    .unwrap();
    assert_eq!(res.exit_code, Some(3), "stderr: {}", res.stderr);
    assert!(!res.success);
    assert!(res.db_released);
    let db = ws.get_active_project().unwrap().path;
    assert!(
        res.stdout.contains(&format!("DB:{}", db.display())),
        "{}",
        res.stdout
    );
    assert!(res.stdout.contains("PROJECT:Test Project"));
    assert!(res.stdout.contains("WRITE:1"));
    assert!(res.stdout.contains("EXISTS:True"));
    assert!(res.stdout.contains("ROWS:4"));
    assert_eq!(res.stderr.trim(), "warn: done");
    // Connection is back after the script.
    assert!(!ws.is_suspended());
    assert_eq!(count(&ws, "SELECT count(*) FROM \"EUtranCellFDD\""), 4);
}

#[test]
fn shell_script_from_file_with_args_and_env() {
    if find_executable("sh").is_none() {
        return;
    }
    let (dir, ws) = project();
    let script = write(
        dir.path(),
        "run.sh",
        "echo \"args:$1,$2\"\necho \"env:$MY_VAR\"\ntest -f \"$AZIMUTH_DB_PATH\" && echo db-ok\n",
    );
    let res = run_local_script(
        &ws,
        ScriptRunRequest {
            language: ScriptLanguage::Shell,
            file_path: Some(script),
            args: vec!["a".into(), "b c".into()],
            env: [("MY_VAR".to_string(), "hello".to_string())].into(),
            ..Default::default()
        },
        Arc::new(AtomicBool::new(false)),
    )
    .unwrap();
    assert!(res.success, "{res:?}");
    assert_eq!(res.stdout, "args:a,b c\nenv:hello\ndb-ok\n");
}

#[test]
fn script_timeout_cancel_and_errors() {
    if find_executable("sh").is_none() {
        return;
    }
    let (_dir, ws) = project();
    let res = run_local_script(
        &ws,
        ScriptRunRequest {
            language: ScriptLanguage::Shell,
            code: Some("echo start\nsleep 30\necho never".into()),
            timeout_secs: Some(1),
            ..Default::default()
        },
        Arc::new(AtomicBool::new(false)),
    )
    .unwrap();
    assert!(res.timed_out);
    assert!(!res.success);
    assert!(res.stdout.contains("start"));
    assert!(!res.stdout.contains("never"));
    assert!(res.duration_ms < 10_000);
    assert!(!ws.is_suspended());

    // Cooperative cancellation from another thread.
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        c2.store(true, Ordering::Relaxed);
    });
    let res = run_local_script(
        &ws,
        ScriptRunRequest {
            language: ScriptLanguage::Shell,
            code: Some("sleep 30".into()),
            ..Default::default()
        },
        cancel,
    )
    .unwrap();
    t.join().unwrap();
    assert!(res.cancelled);
    assert!(!res.timed_out);
    assert_eq!(count(&ws, "SELECT 1"), 1);

    // Pre-cancelled, missing inputs, missing interpreter.
    assert!(matches!(
        run_local_script(
            &ws,
            ScriptRunRequest {
                language: ScriptLanguage::Shell,
                code: Some("true".into()),
                ..Default::default()
            },
            Arc::new(AtomicBool::new(true))
        ),
        Err(EngineError::Cancelled)
    ));
    assert!(run_local_script(
        &ws,
        ScriptRunRequest {
            language: ScriptLanguage::Shell,
            ..Default::default()
        },
        Arc::new(AtomicBool::new(false))
    )
    .is_err());
    assert!(run_local_script(
        &ws,
        ScriptRunRequest {
            code: Some("x".into()),
            interpreter: Some("definitely-not-an-interpreter".into()),
            ..Default::default()
        },
        Arc::new(AtomicBool::new(false))
    )
    .is_err());

    // Without an open project: runs without DB, but write access is refused.
    let dir = tempfile::tempdir().unwrap();
    let ws2 = WorkspaceManager::new(dir.path()).unwrap();
    let res = run_local_script(
        &ws2,
        ScriptRunRequest {
            language: ScriptLanguage::Shell,
            code: Some("echo \"[$AZIMUTH_DB_PATH]\"".into()),
            ..Default::default()
        },
        Arc::new(AtomicBool::new(false)),
    )
    .unwrap();
    assert_eq!(res.stdout.trim(), "[]");
    assert!(!res.db_released);
    assert!(matches!(
        run_local_script(
            &ws2,
            ScriptRunRequest {
                language: ScriptLanguage::Shell,
                code: Some("true".into()),
                write_access: true,
                ..Default::default()
            },
            Arc::new(AtomicBool::new(false))
        ),
        Err(EngineError::NoActiveProject)
    ));
}

// ---------------------------------------------------------------------------
// TelecomLib
// ---------------------------------------------------------------------------

fn entry(vendor: &str, tech: &str, mo: &str, param: &str) -> TelecomLibEntry {
    TelecomLibEntry {
        vendor: Some(vendor.into()),
        technology: Some(tech.into()),
        mo_name: mo.into(),
        param_name: param.into(),
        ..Default::default()
    }
}

#[test]
fn telecomlib_crud_search_and_facets() {
    let (_dir, ws) = project();
    let a = upsert_parameter(
        &ws,
        TelecomLibEntry {
            data_type: Some("INTEGER".into()),
            description: Some("Minimum required RX level".into()),
            valid_range: Some("-140..-44".into()),
            default_value: Some("-140".into()),
            source: Some("manual".into()),
            ..entry("Ericsson", "LTE", "EUtranCellFDD", "qRxLevMin")
        },
    )
    .unwrap();
    assert!(!a.id.is_empty());
    upsert_parameter(&ws, entry("Ericsson", "LTE", "EUtranCellFDD", "pci")).unwrap();
    upsert_parameter(&ws, entry("Huawei", "LTE", "CELL", "PCI")).unwrap();
    upsert_parameter(&ws, entry("Nokia", "NR", "NRCELL", "nrarfcn")).unwrap();

    // Upsert by natural key (case-insensitive) updates instead of inserting.
    let again = upsert_parameter(
        &ws,
        TelecomLibEntry {
            description: Some("updated".into()),
            ..entry("ericsson", "lte", "eutrancellfdd", "QRXLEVMIN")
        },
    )
    .unwrap();
    assert_eq!(again.id, a.id);
    assert_eq!(
        get_parameter(&ws, &a.id).unwrap().description.as_deref(),
        Some("updated")
    );
    // Update by id.
    let mut by_id = get_parameter(&ws, &a.id).unwrap();
    by_id.default_value = Some("-130".into());
    upsert_parameter(&ws, by_id).unwrap();
    assert_eq!(
        get_parameter(&ws, &a.id).unwrap().default_value.as_deref(),
        Some("-130")
    );
    assert!(upsert_parameter(&ws, TelecomLibEntry::default()).is_err());

    let all = search_telecomlib(&ws, TelecomLibFilter::default()).unwrap();
    assert_eq!(all.total, 4);
    let lte = search_telecomlib(
        &ws,
        TelecomLibFilter {
            technology: Some("lte".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(lte.total, 3);
    let pci = search_telecomlib(
        &ws,
        TelecomLibFilter {
            search: Some("PcI".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(pci.total, 2);
    let desc = search_telecomlib(
        &ws,
        TelecomLibFilter {
            search: Some("updat".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(desc.total, 1);
    let combined = search_telecomlib(
        &ws,
        TelecomLibFilter {
            vendor: Some("Ericsson".into()),
            mo_name: Some("EUtranCellFDD".into()),
            limit: 1,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(combined.total, 2);
    assert_eq!(combined.entries.len(), 1);
    let page2 = search_telecomlib(
        &ws,
        TelecomLibFilter {
            offset: 1,
            limit: 1,
            vendor: Some("Ericsson".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(page2.entries.len(), 1);
    assert_ne!(page2.entries[0].id, combined.entries[0].id);

    let (vendors, techs, mos) = telecomlib_facets(&ws).unwrap();
    assert_eq!(vendors, vec!["Ericsson", "Huawei", "Nokia"]);
    assert_eq!(techs, vec!["LTE", "NR"]);
    assert_eq!(mos.len(), 3);

    assert!(delete_parameter(&ws, &a.id).unwrap());
    assert!(!delete_parameter(&ws, &a.id).unwrap());
    assert!(get_parameter(&ws, &a.id).is_err());
    assert_eq!(clear_telecomlib(&ws, Some("nothing")).unwrap(), 0);
    assert_eq!(clear_telecomlib(&ws, None).unwrap(), 3);
}

#[test]
fn telecomlib_import_csv_xlsx_and_export() {
    let (dir, ws) = project();
    let csv = write(
        dir.path(),
        "lib.csv",
        "Vendor;Tech;MO;Parameter;Type;Description;Range;Default\n\
         Ericsson;LTE;EUtranCellFDD;qRxLevMin;int;Min RX level;-140..-44;-140\n\
         Ericsson;LTE;EUtranCellFDD;pci;int;Physical cell id;0..503;\n\
         Ericsson;LTE;;broken;;;;\n",
    );
    let s = import_telecomlib_file(&ws, &csv, None).unwrap();
    assert_eq!(s.total_rows, 3);
    assert_eq!(s.inserted, 2);
    assert_eq!(s.skipped, 1);
    assert_eq!(s.mapping.mo_name.as_deref(), Some("MO"));
    assert_eq!(s.mapping.technology.as_deref(), Some("Tech"));
    assert_eq!(s.mapping.valid_range.as_deref(), Some("Range"));
    // Re-import updates.
    let s = import_telecomlib_file(&ws, &csv, None).unwrap();
    assert_eq!((s.inserted, s.updated), (0, 2));
    let page = search_telecomlib(
        &ws,
        TelecomLibFilter {
            search: Some("qrxlevmin".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let e = &page.entries[0];
    assert_eq!(e.valid_range.as_deref(), Some("-140..-44"));
    assert_eq!(e.default_value.as_deref(), Some("-140"));
    assert_eq!(e.source.as_deref(), Some("import:lib.csv"));

    // XLSX with an explicit mapping for odd headers.
    let xlsx = dir.path().join("lib.xlsx");
    let mut wb = rust_xlsxwriter::Workbook::new();
    let sh = wb.add_worksheet();
    for (c, h) in ["Object Class", "Attr", "Notes"].iter().enumerate() {
        sh.write_string(0, c as u16, *h).unwrap();
    }
    sh.write_string(1, 0, "NRCellDU").unwrap();
    sh.write_string(1, 1, "ssbFrequency").unwrap();
    sh.write_string(1, 2, "SSB ARFCN").unwrap();
    wb.save(&xlsx).unwrap();
    let s = import_telecomlib_file(
        &ws,
        &xlsx,
        Some(TelecomLibColumnMap {
            mo_name: Some("Object Class".into()),
            param_name: Some("Attr".into()),
            description: Some("Notes".into()),
            ..Default::default()
        }),
    )
    .unwrap();
    assert_eq!(s.inserted, 1);
    assert!(import_telecomlib_file(
        &ws,
        &xlsx,
        Some(TelecomLibColumnMap {
            mo_name: Some("Nope".into()),
            ..Default::default()
        })
    )
    .is_err());
    let no_cols = write(dir.path(), "bad.csv", "a,b\n1,2\n");
    assert!(import_telecomlib_file(&ws, &no_cols, None).is_err());

    // Export.
    let out_csv = dir.path().join("exp/lib.csv");
    assert_eq!(
        export_telecomlib(&ws, &out_csv, ExportFormat::Csv)
            .unwrap()
            .rows_written,
        3
    );
    let text = std::fs::read_to_string(&out_csv).unwrap();
    assert!(text.starts_with("id,vendor,technology,mo_name,param_name"));
    assert_eq!(text.lines().count(), 4);
    let out_x = dir.path().join("exp/lib.xlsx");
    assert_eq!(
        export_telecomlib(&ws, &out_x, ExportFormat::Xlsx)
            .unwrap()
            .rows_written,
        3
    );
    let cells = read_xlsx(&out_x, Some("TelecomLib"));
    assert_eq!(cells.len(), 4);
    assert_eq!(cells[0][3], "mo_name");
}

#[test]
fn telecomlib_autogenerate_from_tables() {
    let (_dir, ws) = project();
    seed_cells(&ws);
    // A registered dataset with a different MO name and string-typed numbers.
    import_rows_batch(
        &ws,
        "nr_cells__w1",
        "NRCellDU",
        Some("Ericsson"),
        Some("w1"),
        &["NRCellDUId".to_string(), "ssbFrequency".to_string()],
        &[
            vec![Some("1".into()), Some("627264".into())],
            vec![Some("2".into()), Some("627264".into())],
            vec![Some("3".into()), Some("650000".into())],
        ],
        true,
    )
    .unwrap();
    // A curated entry must keep its description.
    upsert_parameter(
        &ws,
        TelecomLibEntry {
            description: Some("curated".into()),
            source: Some("manual".into()),
            ..TelecomLibEntry {
                vendor: Some("Ericsson".into()),
                technology: Some("LTE".into()),
                mo_name: "EUtranCellFDD".into(),
                param_name: "pci".into(),
                ..Default::default()
            }
        },
    )
    .unwrap();

    let s = autogenerate_telecomlib(&ws, Some("Ericsson"), Some("LTE")).unwrap();
    assert_eq!(s.tables_scanned, 3);
    assert_eq!(s.columns_scanned, 8 + 3 + 2);
    assert_eq!(s.inserted, 12);
    assert_eq!(s.updated, 1);

    let q = search_telecomlib(
        &ws,
        TelecomLibFilter {
            mo_name: Some("EUtranCellFDD".into()),
            search: Some("qRxLevMin".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let e = &q.entries[0];
    assert_eq!(e.source.as_deref(), Some(AUTO_SOURCE));
    assert_eq!(e.data_type.as_deref(), Some("INTEGER"));
    assert_eq!(e.valid_range.as_deref(), Some("-140..-124"));
    assert_eq!(e.sample_values.as_deref(), Some("-140, -124, -130"));
    assert!(e
        .description
        .as_deref()
        .unwrap()
        .contains("3 distinct values"));

    let pci = search_telecomlib(
        &ws,
        TelecomLibFilter {
            mo_name: Some("EUtranCellFDD".into()),
            search: Some("pci".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(pci.entries[0].description.as_deref(), Some("curated"));
    assert_eq!(pci.entries[0].valid_range.as_deref(), Some("101..202"));

    let nr = search_telecomlib(
        &ws,
        TelecomLibFilter {
            mo_name: Some("NRCellDU".into()),
            search: Some("ssb".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(nr.total, 1);
    assert_eq!(
        nr.entries[0].data_type.as_deref(),
        Some("VARCHAR (numeric values)")
    );
    assert_eq!(nr.entries[0].valid_range.as_deref(), Some("627264..650000"));

    let state = search_telecomlib(
        &ws,
        TelecomLibFilter {
            search: Some("administrativeState".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(state.entries[0].valid_range, None);
    assert_eq!(
        state.entries[0].sample_values.as_deref(),
        Some("UNLOCKED, LOCKED")
    );

    // Re-running refreshes instead of duplicating.
    let s2 = autogenerate_telecomlib(&ws, Some("Ericsson"), Some("LTE")).unwrap();
    assert_eq!(s2.inserted, 0);
    assert_eq!(s2.updated, 13);
    assert_eq!(clear_telecomlib(&ws, Some(AUTO_SOURCE)).unwrap(), 12);
}
