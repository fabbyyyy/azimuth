mod common;

use std::collections::BTreeMap;

use azimuth_engine::baseline::{
    create_baseline_set, delete_baseline_rule, delete_baseline_set, export_baseline_audit_xlsx,
    export_snapshot_diff_xlsx, import_baseline_rules_file, list_baseline_rules, list_baseline_sets,
    run_baseline_audit, run_snapshot_diff, upsert_baseline_rule, BaselineAuditRequest,
    BaselineRule, RuleStatus, SnapshotDiffRequest,
};
use azimuth_engine::ingest::import_rows_batch;
use common::{count, exec, project, read_xlsx, seed_cells, sheet_names, write};
use serde_json::json;

fn rule(set: &str, mo: &str, param: &str, op: &str, val: Option<&str>, sev: &str) -> BaselineRule {
    BaselineRule {
        set_id: set.into(),
        mo_name: mo.into(),
        param_name: param.into(),
        operator: op.into(),
        expected_value: val.map(String::from),
        severity: sev.into(),
        ..Default::default()
    }
}

#[test]
fn sets_and_rules_crud() {
    let (dir, ws) = project();
    let set = create_baseline_set(&ws, "LTE Golden", Some("Ericsson"), Some("baseline")).unwrap();
    assert!(create_baseline_set(&ws, " ", None, None).is_err());
    let r = upsert_baseline_rule(
        &ws,
        rule(
            &set.id,
            "EUtranCellFDD",
            "qRxLevMin",
            ">=",
            Some("-140"),
            "HIGH",
        ),
    )
    .unwrap();
    assert_eq!(r.operator, "gte");
    assert_eq!(r.severity, "critical");
    // Update existing rule.
    let mut r2 = r.clone();
    r2.expected_value = Some("-130".into());
    r2.operator = "between".into();
    assert!(upsert_baseline_rule(&ws, r2.clone()).is_err()); // invalid range
    r2.expected_value = Some("-140..-120".into());
    let r2 = upsert_baseline_rule(&ws, r2).unwrap();
    assert_eq!(r2.id, r.id);
    assert_eq!(r2.operator, "range");
    // Validation errors.
    assert!(
        upsert_baseline_rule(&ws, rule(&set.id, "X", "y", "bogus", Some("1"), "info")).is_err()
    );
    assert!(upsert_baseline_rule(&ws, rule(&set.id, "X", "y", "eq", None, "info")).is_err());
    assert!(upsert_baseline_rule(&ws, rule(&set.id, "X", "y", "eq", Some("1"), "urgent")).is_err());
    assert!(
        upsert_baseline_rule(&ws, rule("missing-set", "X", "y", "eq", Some("1"), "info")).is_err()
    );
    let mut unsafe_rule = rule(&set.id, "X", "y", "eq", Some("1"), "info");
    unsafe_rule.filter_expr = Some("1=1; DROP TABLE x".into());
    assert!(upsert_baseline_rule(&ws, unsafe_rule).is_err());
    upsert_baseline_rule(&ws, rule(&set.id, "X", "y", "not_null", None, "info")).unwrap();

    let sets = list_baseline_sets(&ws).unwrap();
    assert_eq!(sets.len(), 1);
    assert_eq!(sets[0].rule_count, 2);
    assert_eq!(list_baseline_rules(&ws, &set.id).unwrap().len(), 2);
    delete_baseline_rule(&ws, &r.id).unwrap();
    assert!(delete_baseline_rule(&ws, &r.id).is_err());

    // Import rules from CSV (with a bad row) and XLSX.
    let csv = write(
        dir.path(),
        "rules.csv",
        "MO,Parameter,Operator,Value,Severity,Filter,Description\n\
         EUtranCellFDD,earfcndl,in,6200;3000,warning,,allowed carriers\n\
         EUtranCellFDD,pci,regex,^[0-9]+$,info,,numeric pci\n\
         EUtranCellFDD,txPower,>,abc,critical,,bad numeric\n",
    );
    let s = import_baseline_rules_file(&ws, &set.id, &csv).unwrap();
    assert_eq!(s.total_rows, 3);
    assert_eq!(s.imported, 2);
    assert_eq!(s.skipped, 1);
    assert!(s.errors[0].starts_with("row 4"));
    let xlsx = dir.path().join("rules.xlsx");
    let mut wb = rust_xlsxwriter::Workbook::new();
    let sh = wb.add_worksheet();
    for (c, h) in [
        "mo_name",
        "param_name",
        "operator",
        "expected_value",
        "severity",
    ]
    .iter()
    .enumerate()
    {
        sh.write_string(0, c as u16, *h).unwrap();
    }
    for (c, v) in ["Site", "region", "eq", "North", "info"].iter().enumerate() {
        sh.write_string(1, c as u16, *v).unwrap();
    }
    wb.save(&xlsx).unwrap();
    assert_eq!(
        import_baseline_rules_file(&ws, &set.id, &xlsx)
            .unwrap()
            .imported,
        1
    );
    assert_eq!(list_baseline_rules(&ws, &set.id).unwrap().len(), 4);

    delete_baseline_set(&ws, &set.id).unwrap();
    assert!(list_baseline_sets(&ws).unwrap().is_empty());
    assert_eq!(
        count(&ws, "SELECT count(*) FROM _azimuth_baseline_rules"),
        0
    );
    assert!(delete_baseline_set(&ws, &set.id).is_err());
}

#[test]
fn audit_evaluates_every_operator_and_reports_discrepancies() {
    let (dir, ws) = project();
    seed_cells(&ws);
    let set = create_baseline_set(&ws, "Audit", None, None).unwrap();
    let id = set.id.as_str();
    let mo = "EUtranCellFDD";
    let add = |r: BaselineRule| upsert_baseline_rule(&ws, r).unwrap();
    // Each comment: failing cells.
    add(rule(id, mo, "qRxLevMin", "eq", Some("-140"), "critical")); // C12, C22
    add(rule(
        id,
        mo,
        "administrativeState",
        "!=",
        Some("LOCKED"),
        "critical",
    )); // C21
    add(rule(id, mo, "earfcndl", "gt", Some("1850"), "warning")); // C22
    add(rule(id, mo, "earfcndl", ">=", Some("1850"), "warning")); // none
    add(rule(id, mo, "qRxLevMin", "<", Some("-125"), "info")); // C22
    add(rule(id, mo, "qRxLevMin", "lte", Some("-130"), "info")); // C22
    add(rule(
        id,
        mo,
        "earfcndl",
        "in",
        Some("6200, 3000"),
        "warning",
    )); // C22
    add(rule(
        id,
        mo,
        "administrativeState",
        "not_in",
        Some("LOCKED;SHUTTINGDOWN"),
        "warning",
    )); // C21
    add(rule(id, mo, "txPower", "range", Some("41..50"), "critical")); // C21 (null), C22 (40)
    add(rule(id, mo, "pci", "regex", Some("^1[0-9]{2}$"), "info")); // C21, C22
    add(rule(id, mo, "DN", "contains", Some("Cell=C1"), "info")); // C21, C22
    add(rule(id, mo, "txPower", "not_null", None, "warning")); // C21
                                                               // String equality + filter_expr scope (only S1 cells checked).
    let mut scoped = rule(id, mo, "pci", "eq", Some("101"), "warning"); // C12
    scoped.filter_expr = Some("\"MeContext\" = 'S1'".into());
    add(scoped);
    // Filter matching nothing => skipped.
    let mut empty_scope = rule(id, mo, "pci", "eq", Some("1"), "info");
    empty_scope.filter_expr = Some("\"MeContext\" = 'nowhere'".into());
    add(empty_scope);
    // Missing MO / missing parameter => skipped.
    add(rule(id, "GhostMO", "x", "eq", Some("1"), "critical"));
    add(rule(id, mo, "ghostParam", "eq", Some("1"), "critical"));
    // Passing rule on another MO resolved case-insensitively.
    add(rule(id, "site", "vendor", "eq", Some("Ericsson"), "info"));

    let report = run_baseline_audit(
        &ws,
        BaselineAuditRequest {
            set_id: set.id.clone(),
            ..Default::default()
        },
    )
    .unwrap();
    let s = &report.summary;
    assert_eq!(s.total_rules, 17);
    assert_eq!(s.skipped_rules, 3);
    assert_eq!(s.missing_mo_rules, 1);
    assert_eq!(s.evaluated_rules, 14);
    assert_eq!(s.passed_rules, 2);
    assert_eq!(s.failed_rules, 12);
    assert_eq!(
        s.total_discrepancies,
        2 + 1 + 1 + 1 + 1 + 1 + 1 + 2 + 2 + 2 + 1 + 1
    );
    assert_eq!(report.discrepancies.len() as u64, s.total_discrepancies);
    assert_eq!(s.failed_rules_by_severity.critical, 3);
    assert_eq!(s.discrepancies_by_severity.critical, 2 + 1 + 2);
    assert_eq!(s.per_mo.len(), 3);
    let ghost = s.per_mo.iter().find(|m| m.mo_name == "GhostMO").unwrap();
    assert_eq!(ghost.table_name, None);
    assert_eq!(ghost.skipped, 1);

    let by_rule = |param: &str, op: &str| {
        report
            .rule_results
            .iter()
            .find(|r| r.param_name == param && r.operator == op)
            .unwrap()
    };
    assert_eq!(by_rule("earfcndl", "gte").status, RuleStatus::Passed);
    assert_eq!(by_rule("txPower", "range").failed_rows, 2);
    assert_eq!(by_rule("ghostParam", "eq").status, RuleStatus::Skipped);
    assert!(by_rule("ghostParam", "eq")
        .message
        .as_deref()
        .unwrap()
        .contains("not found"));
    let scoped_res = report
        .rule_results
        .iter()
        .find(|r| r.param_name == "pci" && r.expected_value.as_deref() == Some("101"))
        .unwrap();
    assert_eq!(scoped_res.checked_rows, 2);
    assert_eq!(scoped_res.failed_rows, 1);

    // Discrepancy details use DN as key and carry actual values.
    let d = report
        .discrepancies
        .iter()
        .find(|d| d.param_name == "qRxLevMin" && d.operator == "eq" && d.key_id == "ME=S1,Cell=C12")
        .unwrap();
    assert_eq!(d.actual_value.as_deref(), Some("-130"));
    assert_eq!(d.expected_value.as_deref(), Some("-140"));
    assert_eq!(d.severity, "critical");
    let null_d = report
        .discrepancies
        .iter()
        .find(|d| d.operator == "not_null")
        .unwrap();
    assert_eq!(null_d.actual_value, None);

    // Cap on returned discrepancies.
    let capped = run_baseline_audit(
        &ws,
        BaselineAuditRequest {
            set_id: set.id.clone(),
            max_discrepancies: Some(3),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(capped.discrepancies.len(), 3);
    assert!(capped.truncated);
    assert_eq!(capped.summary.total_discrepancies, s.total_discrepancies);

    // Excel export.
    let x = dir.path().join("audit/report.xlsx");
    export_baseline_audit_xlsx(&report, &x).unwrap();
    assert_eq!(
        sheet_names(&x),
        vec![
            "Summary",
            "Discrepancies",
            "By Severity",
            "By MO",
            "Rule Results"
        ]
    );
    let disc = read_xlsx(&x, Some("Discrepancies"));
    assert_eq!(disc.len() as u64, s.total_discrepancies + 1);
    assert_eq!(disc[0][0], "Severity");
    let summary = read_xlsx(&x, Some("Summary"));
    assert!(summary
        .iter()
        .any(|r| r[0] == "Failed rules" && r[1] == "12"));
    let sev = read_xlsx(&x, Some("By Severity"));
    assert_eq!(sev[1], vec!["critical", "3", "5"]);
}

#[test]
fn audit_resolves_snapshot_tables_and_overrides() {
    let (_dir, ws) = project();
    let cols = vec!["DN".to_string(), "hoMargin".to_string()];
    import_rows_batch(
        &ws,
        "EUtranCellRelation__w1",
        "EUtranCellRelation",
        None,
        Some("w1"),
        &cols,
        &[vec![Some("a".into()), Some("3".into())]],
        true,
    )
    .unwrap();
    import_rows_batch(
        &ws,
        "EUtranCellRelation__w2",
        "EUtranCellRelation",
        None,
        Some("w2"),
        &cols,
        &[vec![Some("a".into()), Some("5".into())]],
        true,
    )
    .unwrap();
    exec(
        &ws,
        "CREATE TABLE custom_rel AS SELECT 'b' AS \"DN\", '9' AS \"hoMargin\"",
    );
    let set = create_baseline_set(&ws, "Rel", None, None).unwrap();
    upsert_baseline_rule(
        &ws,
        rule(
            &set.id,
            "EUtranCellRelation",
            "hoMargin",
            "eq",
            Some("3"),
            "warning",
        ),
    )
    .unwrap();

    let w1 = run_baseline_audit(
        &ws,
        BaselineAuditRequest {
            set_id: set.id.clone(),
            snapshot_tag: Some("w1".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(w1.summary.passed_rules, 1);
    assert_eq!(
        w1.rule_results[0].table_name.as_deref(),
        Some("EUtranCellRelation__w1")
    );
    let w2 = run_baseline_audit(
        &ws,
        BaselineAuditRequest {
            set_id: set.id.clone(),
            snapshot_tag: Some("w2".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(w2.summary.failed_rules, 1);
    assert_eq!(w2.discrepancies[0].key_id, "a");
    assert_eq!(w2.discrepancies[0].actual_value.as_deref(), Some("5"));
    let none = run_baseline_audit(
        &ws,
        BaselineAuditRequest {
            set_id: set.id.clone(),
            snapshot_tag: Some("w9".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(none.summary.missing_mo_rules, 1);
    let mut overrides = BTreeMap::new();
    overrides.insert("eutrancellrelation".to_string(), "custom_rel".to_string());
    let o = run_baseline_audit(
        &ws,
        BaselineAuditRequest {
            set_id: set.id.clone(),
            table_overrides: overrides,
            key_columns: vec!["DN".into()],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(o.rule_results[0].table_name.as_deref(), Some("custom_rel"));
    assert_eq!(o.discrepancies[0].key_id, "b");
    assert!(run_baseline_audit(
        &ws,
        BaselineAuditRequest {
            set_id: "missing".into(),
            ..Default::default()
        }
    )
    .is_err());
}

#[test]
fn snapshot_diff_added_removed_changed_and_excel() {
    let (dir, ws) = project();
    exec(
        &ws,
        r#"
        CREATE TABLE "cells_w1" ("MeContext" VARCHAR, "ID" VARCHAR, "pci" INTEGER, "tilt" VARCHAR, "old_only" VARCHAR);
        INSERT INTO "cells_w1" VALUES
          ('S1', 'C1', 1, '2', 'x'), ('S1', 'C2', 2, '4', 'x'), ('S2', 'C1', 3, '0', 'x'), ('S3', 'C9', 9, '1', 'x');
        CREATE TABLE "cells_w2" ("MeContext" VARCHAR, "ID" VARCHAR, "pci" INTEGER, "tilt" VARCHAR, "new_only" VARCHAR);
        INSERT INTO "cells_w2" VALUES
          ('S1', 'C1', 1, '2', 'y'), ('S1', 'C2', 7, '6', 'y'), ('S2', 'C1', 3, NULL, 'y'), ('S4', 'C1', 4, '3', 'y'), ('S4', 'C2', 5, '3', 'y');
        "#,
    );
    let r = run_snapshot_diff(
        &ws,
        SnapshotDiffRequest {
            left_table: "cells_w1".into(),
            right_table: "cells_w2".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(r.key_columns, vec!["MeContext", "ID"]);
    assert_eq!(r.compared_columns, vec!["pci", "tilt"]);
    assert_eq!(r.left_only_columns, vec!["old_only"]);
    assert_eq!(r.right_only_columns, vec!["new_only"]);
    assert_eq!((r.left_row_count, r.right_row_count), (4, 5));
    assert_eq!(r.added_count, 2);
    assert_eq!(r.removed_count, 1);
    assert_eq!(r.changed_count, 2);
    assert_eq!(r.unchanged_count, 1);
    assert_eq!(r.cell_change_count, 3);
    assert_eq!(r.added_rows.len(), 2);
    assert_eq!(r.added_rows[0].key, "S4|C1");
    assert_eq!(r.added_rows[0].values[4], json!("y"));
    assert_eq!(r.removed_rows[0].key, "S3|C9");
    let pci = r.cell_changes.iter().find(|c| c.column == "pci").unwrap();
    assert_eq!(
        (
            pci.key.as_str(),
            pci.left_value.as_deref(),
            pci.right_value.as_deref()
        ),
        ("S1|C2", Some("2"), Some("7"))
    );
    let null_change = r.cell_changes.iter().find(|c| c.key == "S2|C1").unwrap();
    assert_eq!(null_change.right_value, None);
    assert!(!r.truncated);
    // Temp table is cleaned up.
    assert_eq!(
        count(
            &ws,
            "SELECT count(*) FROM duckdb_tables() WHERE starts_with(table_name, '__azimuth_diff_')"
        ),
        0
    );

    // Explicit keys + compare subset + caps.
    let r2 = run_snapshot_diff(
        &ws,
        SnapshotDiffRequest {
            left_table: "cells_w1".into(),
            right_table: "cells_w2".into(),
            key_columns: vec!["mecontext".into(), "id".into()],
            compare_columns: vec!["tilt".into()],
            max_rows: Some(1),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(r2.compared_columns, vec!["tilt"]);
    assert_eq!(r2.cell_change_count, 2);
    assert_eq!(r2.cell_changes.len(), 1);
    assert_eq!(r2.added_rows.len(), 1);
    assert!(r2.truncated);
    let r3 = run_snapshot_diff(
        &ws,
        SnapshotDiffRequest {
            left_table: "cells_w1".into(),
            right_table: "cells_w2".into(),
            ignore_columns: vec!["PCI".into()],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(r3.compared_columns, vec!["tilt"]);
    assert!(run_snapshot_diff(
        &ws,
        SnapshotDiffRequest {
            left_table: "cells_w1".into(),
            right_table: "nope".into(),
            ..Default::default()
        }
    )
    .is_err());
    assert!(run_snapshot_diff(
        &ws,
        SnapshotDiffRequest {
            left_table: "cells_w1".into(),
            right_table: "cells_w2".into(),
            key_columns: vec!["old_only".into()],
            ..Default::default()
        }
    )
    .is_err());

    // DN auto-detection on parser-style tables.
    seed_cells(&ws);
    exec(&ws, "CREATE TABLE cells_b AS SELECT * FROM \"EUtranCellFDD\"; UPDATE cells_b SET \"pci\" = '999' WHERE \"cellName\" = 'C11'");
    let r4 = run_snapshot_diff(
        &ws,
        SnapshotDiffRequest {
            left_table: "EUtranCellFDD".into(),
            right_table: "cells_b".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(r4.key_columns, vec!["DN"]);
    assert_eq!(r4.changed_count, 1);
    assert_eq!(r4.cell_changes[0].key, "ME=S1,Cell=C11");

    let x = dir.path().join("diff/diff.xlsx");
    export_snapshot_diff_xlsx(&r, &x).unwrap();
    assert_eq!(
        sheet_names(&x),
        vec![
            "Summary",
            "Changed Parameters",
            "Added Rows",
            "Removed Rows"
        ]
    );
    let changed = read_xlsx(&x, Some("Changed Parameters"));
    assert_eq!(
        changed[0],
        vec!["Key", "Parameter", "Old value", "New value"]
    );
    assert_eq!(changed.len(), 4);
    let added = read_xlsx(&x, Some("Added Rows"));
    assert_eq!(
        added[0],
        vec!["Key", "MeContext", "ID", "pci", "tilt", "new_only"]
    );
    assert_eq!(added.len(), 3);
    let removed = read_xlsx(&x, Some("Removed Rows"));
    assert_eq!(removed[1][0], "S3|C9");
}
