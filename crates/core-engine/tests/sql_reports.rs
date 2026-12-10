mod common;

use azimuth_engine::explorer::SortDirection;
use azimuth_engine::reports::{
    create_category, create_report, delete_category, delete_report, export_report, get_report,
    list_categories, list_reports, rename_category, run_report, update_report, ChartType,
    ReportInput, ReportType, WidgetKind,
};
use azimuth_engine::sql_studio::{
    build_visual_query, clear_query_history, execute_sql, export_sql_result,
    get_autocomplete_schema, list_query_history, run_visual_query, AggregateFn, ColumnRef,
    JoinType, SqlExportFormat, VisualFilter, VisualFilterOp, VisualJoin, VisualOrderBy,
    VisualQuerySpec, VisualSelectColumn,
};
use common::{project, read_xlsx, seed_cells, sheet_names};
use serde_json::json;

// ---------------------------------------------------------------------------
// SQL Studio
// ---------------------------------------------------------------------------

#[test]
fn execute_sql_results_types_and_history() {
    let (_dir, ws) = project();
    seed_cells(&ws);

    let r = execute_sql(
        &ws,
        "SELECT \"cellName\", earfcndl, \"txPower\" FROM \"EUtranCellFDD\" ORDER BY 1;",
        2,
    )
    .unwrap();
    assert_eq!(r.statement_kind, "SELECT");
    assert_eq!(r.columns.len(), 3);
    assert_eq!(r.columns[0].data_type, "VARCHAR");
    assert_eq!(r.columns[1].data_type, "INTEGER");
    assert_eq!(r.columns[2].data_type, "DOUBLE");
    assert_eq!(r.row_count, 2);
    assert!(r.truncated);
    assert_eq!(r.rows[0], vec![json!("C11"), json!(6200), json!(43.0)]);

    // DDL / DML.
    let r = execute_sql(&ws, "CREATE TABLE notes (id INTEGER, txt VARCHAR)", 100).unwrap();
    assert_eq!(r.statement_kind, "CREATE");
    let r = execute_sql(
        &ws,
        "INSERT INTO notes VALUES (1, 'a'), (2, 'b'), (3, NULL)",
        100,
    )
    .unwrap();
    assert_eq!(r.affected_rows, Some(3));
    let r = execute_sql(&ws, "UPDATE notes SET txt = 'z' WHERE id >= 2", 100).unwrap();
    assert_eq!(r.affected_rows, Some(2));
    let r = execute_sql(&ws, "CREATE VIEW v_notes AS SELECT * FROM notes", 100).unwrap();
    assert_eq!(r.statement_kind, "CREATE");
    let r = execute_sql(&ws, "PRAGMA table_info('notes')", 100).unwrap();
    assert_eq!(r.row_count, 2);
    let r = execute_sql(&ws, "WITH x AS (SELECT 1 AS a) SELECT a FROM x", 100).unwrap();
    assert_eq!(r.statement_kind, "SELECT");
    // Multi-statement script.
    let r = execute_sql(
        &ws,
        "CREATE TABLE t2(a INT); INSERT INTO t2 VALUES (7); SELECT a FROM t2;",
        100,
    )
    .unwrap();
    assert_eq!(r.rows, vec![vec![json!(7)]]);
    // Rich types never panic.
    let r = execute_sql(
        &ws,
        "SELECT [1,2] AS l, {'a': 1} AS s, DATE '2024-01-02' AS d, TIMESTAMP '2024-01-02 03:04:05' AS t, \
         1.25::DECIMAL(5,2) AS dec, 'x'::BLOB AS b, NULL AS n, true AS bo, 12345678901234::HUGEINT AS h",
        10,
    )
    .unwrap();
    assert_eq!(
        r.rows[0],
        vec![
            json!([1, 2]),
            json!({"a": 1}),
            json!("2024-01-02"),
            json!("2024-01-02 03:04:05"),
            json!(1.25),
            json!("\\x78"),
            json!(null),
            json!(true),
            json!(12345678901234i64)
        ]
    );

    // Errors are returned and logged.
    assert!(execute_sql(&ws, "SELECT * FROM does_not_exist", 10).is_err());
    assert!(execute_sql(&ws, "   ;  ", 10).is_err());

    let history = list_query_history(&ws, 100).unwrap();
    assert_eq!(history.len(), 11);
    assert!(history.iter().any(|h| h.status == "error"
        && h.error_msg
            .as_deref()
            .unwrap_or("")
            .contains("does_not_exist")));
    assert!(history
        .iter()
        .any(|h| h.sql_text.starts_with("INSERT INTO notes") && h.row_count == Some(3)));
    assert_eq!(list_query_history(&ws, 3).unwrap().len(), 3);
    assert_eq!(clear_query_history(&ws).unwrap(), 11);
    assert!(list_query_history(&ws, 10).unwrap().is_empty());
}

#[test]
fn autocomplete_schema_lists_tables_columns_keywords_functions() {
    let (_dir, ws) = project();
    seed_cells(&ws);
    let a = get_autocomplete_schema(&ws).unwrap();
    let cells = a.tables.iter().find(|t| t.name == "EUtranCellFDD").unwrap();
    assert!(!cells.internal);
    assert_eq!(cells.columns.len(), 8);
    assert_eq!(cells.columns[3].name, "earfcndl");
    assert_eq!(cells.columns[3].data_type, "INTEGER");
    assert!(a
        .tables
        .iter()
        .any(|t| t.name == "_azimuth_reports" && t.internal));
    assert!(a.keywords.iter().any(|k| k == "SELECT"));
    assert!(a.functions.iter().any(|f| f == "regexp_matches"));
    assert!(a.functions.iter().any(|f| f == "read_csv"));
}

fn sel(
    table: Option<&str>,
    column: &str,
    aggregate: Option<AggregateFn>,
    alias: Option<&str>,
) -> VisualSelectColumn {
    VisualSelectColumn {
        table: table.map(String::from),
        column: column.into(),
        aggregate,
        alias: alias.map(String::from),
    }
}

#[test]
fn visual_query_builder_join_aggregate_filter_group() {
    let (_dir, ws) = project();
    seed_cells(&ws);
    let spec = VisualQuerySpec {
        base_table: "EUtranCellFDD".into(),
        joins: vec![VisualJoin {
            join_type: JoinType::Inner,
            table: "Site".into(),
            left_table: None,
            left_col: "MeContext".into(),
            right_col: "MeContext".into(),
        }],
        select_columns: vec![
            sel(Some("Site"), "region", None, None),
            sel(None, "*", Some(AggregateFn::Count), Some("cells")),
            sel(
                Some("EUtranCellFDD"),
                "txPower",
                Some(AggregateFn::Sum),
                Some("total power"),
            ),
            sel(
                Some("EUtranCellFDD"),
                "txPower",
                Some(AggregateFn::Avg),
                Some("avg_power"),
            ),
            sel(
                Some("EUtranCellFDD"),
                "earfcndl",
                Some(AggregateFn::CountDistinct),
                Some("carriers"),
            ),
            sel(
                Some("EUtranCellFDD"),
                "qRxLevMin",
                Some(AggregateFn::Min),
                Some("min_q"),
            ),
            sel(
                Some("EUtranCellFDD"),
                "qRxLevMin",
                Some(AggregateFn::Max),
                Some("max_q"),
            ),
        ],
        filters: vec![
            VisualFilter {
                table: Some("EUtranCellFDD".into()),
                column: "administrativeState".into(),
                op: VisualFilterOp::In,
                value: Some("UNLOCKED, LOCKED".into()),
                values: vec![],
            },
            VisualFilter {
                table: Some("EUtranCellFDD".into()),
                column: "earfcndl".into(),
                op: VisualFilterOp::Gte,
                value: Some("1850".into()),
                values: vec![],
            },
            VisualFilter {
                table: Some("EUtranCellFDD".into()),
                column: "DN".into(),
                op: VisualFilterOp::Like,
                value: Some("ME=%".into()),
                values: vec![],
            },
            VisualFilter {
                table: Some("Site".into()),
                column: "vendor".into(),
                op: VisualFilterOp::IsNotNull,
                value: None,
                values: vec![],
            },
        ],
        group_by: vec![ColumnRef {
            table: Some("Site".into()),
            column: "region".into(),
        }],
        order_by: vec![VisualOrderBy {
            table: None,
            column: "cells".into(),
            direction: SortDirection::Desc,
        }],
        limit: Some(10),
    };
    let sql = build_visual_query(&spec).unwrap();
    assert!(sql.contains(
        "INNER JOIN \"Site\" ON \"EUtranCellFDD\".\"MeContext\" = \"Site\".\"MeContext\""
    ));
    assert!(sql.contains("COUNT(DISTINCT \"EUtranCellFDD\".\"earfcndl\") AS \"carriers\""));
    assert!(sql.contains("IN ('UNLOCKED', 'LOCKED')"));
    assert!(sql.contains("GROUP BY \"Site\".\"region\""));
    assert!(sql.contains("ORDER BY \"cells\" DESC"));
    assert!(sql.ends_with("LIMIT 10"));

    let res = run_visual_query(&ws, &spec, 100).unwrap();
    let cols: Vec<&str> = res.result.columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        cols,
        vec![
            "region",
            "cells",
            "total power",
            "avg_power",
            "carriers",
            "min_q",
            "max_q"
        ]
    );
    assert_eq!(res.result.rows.len(), 2);
    assert_eq!(res.result.rows[0][1], json!(2));
    let north = res
        .result
        .rows
        .iter()
        .find(|r| r[0] == json!("North"))
        .unwrap();
    assert_eq!(north[2], json!(89.0));
    assert_eq!(north[4], json!(1));
    assert_eq!(north[5], json!(-140));
    assert_eq!(north[6], json!(-130));

    // LEFT join, simple select, = and != and IS NULL filters.
    let spec2 = VisualQuerySpec {
        base_table: "EUtranCellFDD".into(),
        joins: vec![VisualJoin {
            join_type: JoinType::Left,
            table: "Site".into(),
            left_table: Some("EUtranCellFDD".into()),
            left_col: "MeContext".into(),
            right_col: "MeContext".into(),
        }],
        select_columns: vec![
            sel(Some("EUtranCellFDD"), "cellName", None, Some("cell")),
            sel(Some("Site"), "region", None, None),
        ],
        filters: vec![
            VisualFilter {
                table: Some("Site".into()),
                column: "region".into(),
                op: VisualFilterOp::Eq,
                value: Some("South".into()),
                values: vec![],
            },
            VisualFilter {
                table: None,
                column: "cellName".into(),
                op: VisualFilterOp::Neq,
                value: Some("C21".into()),
                values: vec![],
            },
            VisualFilter {
                table: None,
                column: "txPower".into(),
                op: VisualFilterOp::Lt,
                value: Some("100".into()),
                values: vec![],
            },
        ],
        ..Default::default()
    };
    let res = run_visual_query(&ws, &spec2, 100).unwrap();
    assert_eq!(res.result.rows, vec![vec![json!("C22"), json!("South")]]);

    // Validation.
    assert!(build_visual_query(&VisualQuerySpec::default()).is_err());
    let bad = VisualQuerySpec {
        base_table: "x".into(),
        select_columns: vec![sel(None, "*", Some(AggregateFn::Sum), None)],
        ..Default::default()
    };
    assert!(build_visual_query(&bad).is_err());
    let bad = VisualQuerySpec {
        base_table: "x".into(),
        filters: vec![VisualFilter {
            table: None,
            column: "a".into(),
            op: VisualFilterOp::Gt,
            value: None,
            values: vec![],
        }],
        ..Default::default()
    };
    assert!(build_visual_query(&bad).is_err());
    // Simple full-table select.
    let all = build_visual_query(&VisualQuerySpec {
        base_table: "Site".into(),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(all, "SELECT *\nFROM \"Site\"");
}

#[test]
fn sql_result_exports_all_formats() {
    let (dir, ws) = project();
    seed_cells(&ws);
    let sql = "SELECT \"cellName\", earfcndl FROM \"EUtranCellFDD\" ORDER BY 1;";
    let csv = dir.path().join("q/out.csv");
    let s = export_sql_result(&ws, sql, &csv, SqlExportFormat::Csv).unwrap();
    assert_eq!(s.rows_written, 4);
    let text = std::fs::read_to_string(&csv).unwrap();
    assert!(text.starts_with("cellName,earfcndl"));
    assert_eq!(text.lines().count(), 5);

    let pq = dir.path().join("q/out.parquet");
    assert_eq!(
        export_sql_result(&ws, sql, &pq, SqlExportFormat::Parquet)
            .unwrap()
            .rows_written,
        4
    );
    let n = common::count(
        &ws,
        &format!("SELECT count(*) FROM read_parquet('{}')", pq.display()),
    );
    assert_eq!(n, 4);

    let js = dir.path().join("q/out.json");
    export_sql_result(&ws, sql, &js, SqlExportFormat::Json).unwrap();
    let parsed: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&js).unwrap()).unwrap();
    assert_eq!(parsed.as_array().unwrap().len(), 4);
    assert_eq!(parsed[0]["cellName"], json!("C11"));

    let xlsx = dir.path().join("q/out.xlsx");
    assert_eq!(
        export_sql_result(&ws, sql, &xlsx, SqlExportFormat::Xlsx)
            .unwrap()
            .rows_written,
        4
    );
    let cells = read_xlsx(&xlsx, Some("Query"));
    assert_eq!(
        cells[0],
        vec!["cellName".to_string(), "earfcndl".to_string()]
    );
    assert_eq!(cells[4], vec!["C22".to_string(), "1850".to_string()]);

    assert!(export_sql_result(&ws, "", &csv, SqlExportFormat::Csv).is_err());
}

// ---------------------------------------------------------------------------
// Reports
// ---------------------------------------------------------------------------

#[test]
fn categories_crud() {
    let (_dir, ws) = project();
    let a = create_category(&ws, "Audits", None).unwrap();
    let b = create_category(&ws, "LTE", Some(&a.id)).unwrap();
    assert_eq!(b.parent_id.as_deref(), Some(a.id.as_str()));
    assert!(create_category(&ws, "  ", None).is_err());
    assert!(create_category(&ws, "x", Some("missing")).is_err());
    rename_category(&ws, &b.id, "LTE Daily").unwrap();
    assert!(rename_category(&ws, "missing", "x").is_err());
    let cats = list_categories(&ws).unwrap();
    assert_eq!(cats.len(), 2);
    assert_eq!(cats[1].name, "LTE Daily");
    assert_eq!(cats[1].sort_order, 1);

    let r = create_report(
        &ws,
        ReportInput {
            category_id: Some(a.id.clone()),
            name: "All".into(),
            report_type: ReportType::Table,
            description: None,
            sql_query: "SELECT 1".into(),
            config: json!(null),
        },
    )
    .unwrap();
    assert_eq!(list_categories(&ws).unwrap()[0].report_count, 1);
    // Deleting the parent reparents children and uncategorizes reports.
    delete_category(&ws, &a.id).unwrap();
    let cats = list_categories(&ws).unwrap();
    assert_eq!(cats.len(), 1);
    assert_eq!(cats[0].parent_id, None);
    assert_eq!(get_report(&ws, &r.id).unwrap().category_id, None);
    assert!(delete_category(&ws, &a.id).is_err());
}

#[test]
fn reports_crud_and_run_table_chart_composite() {
    let (dir, ws) = project();
    seed_cells(&ws);
    let cat = create_category(&ws, "Radio", None).unwrap();

    // Table report.
    let table = create_report(
        &ws,
        ReportInput {
            category_id: Some(cat.id.clone()),
            name: "Cells".into(),
            report_type: ReportType::Table,
            description: Some("All cells".into()),
            sql_query: "SELECT \"cellName\", \"txPower\" FROM \"EUtranCellFDD\" ORDER BY 1".into(),
            config: json!({"page_size": 50, "columns": ["cellName"]}),
        },
    )
    .unwrap();
    assert_eq!(table.config["page_size"], json!(50));
    let run = run_report(&ws, &table.id, 3).unwrap();
    assert_eq!(run.report_type, ReportType::Table);
    let res = run.result.unwrap();
    assert_eq!(res.row_count, 3);
    assert!(res.truncated);
    assert_eq!(
        run.table_config.unwrap().columns,
        vec!["cellName".to_string()]
    );

    // Chart report.
    let chart = create_report(
        &ws,
        ReportInput {
            category_id: None,
            name: "Power by site".into(),
            report_type: ReportType::Chart,
            description: None,
            sql_query: "SELECT \"MeContext\", sum(\"txPower\") AS p FROM \"EUtranCellFDD\" GROUP BY 1 ORDER BY 1".into(),
            config: json!({"chart_type": "bar", "x_column": "MeContext", "y_columns": ["p"], "title": "Power"}),
        },
    )
    .unwrap();
    let run = run_report(&ws, &chart.id, 0).unwrap();
    let c = run.chart.unwrap();
    assert_eq!(c.chart_type, ChartType::Bar);
    assert_eq!(c.title.as_deref(), Some("Power"));
    assert_eq!(
        run.result.unwrap().rows,
        vec![
            vec![json!("S1"), json!(89.0)],
            vec![json!("S2"), json!(40.0)]
        ]
    );
    // Invalid chart configs are rejected.
    assert!(create_report(
        &ws,
        ReportInput {
            category_id: None,
            name: "bad".into(),
            report_type: ReportType::Chart,
            description: None,
            sql_query: "SELECT 1".into(),
            config: json!({"chart_type": "bar"}),
        }
    )
    .is_err());

    // Composite dashboard.
    let widgets = json!([
        {"id": "kpi1", "title": "Cells", "kind": "kpi", "sql_query": "SELECT count(*) FROM \"EUtranCellFDD\"", "grid": {"x": 0, "y": 0, "w": 3, "h": 2}, "unit": "cells"},
        {"id": "chart1", "title": "By band", "kind": "chart", "sql_query": "SELECT earfcndl, count(*) AS n FROM \"EUtranCellFDD\" GROUP BY 1 ORDER BY 1",
         "grid": {"x": 3, "y": 0, "w": 9, "h": 4}, "chart": {"chart_type": "pie", "x_column": "earfcndl", "y_columns": ["n"]}},
        {"id": "tbl1", "title": "Locked", "kind": "table", "sql_query": "SELECT \"cellName\" FROM \"EUtranCellFDD\" WHERE \"administrativeState\" = 'LOCKED'", "grid": {"x": 0, "y": 4, "w": 12, "h": 4}},
        {"id": "broken", "title": "Broken", "kind": "table", "sql_query": "SELECT * FROM missing_table", "grid": {"x": 0, "y": 8, "w": 12, "h": 2}}
    ]);
    let dash = create_report(
        &ws,
        ReportInput {
            category_id: Some(cat.id.clone()),
            name: "Dashboard".into(),
            report_type: ReportType::Composite,
            description: None,
            sql_query: String::new(),
            config: widgets,
        },
    )
    .unwrap();
    let run = run_report(&ws, &dash.id, 100).unwrap();
    assert_eq!(run.widgets.len(), 4);
    let kpi = &run.widgets[0];
    assert_eq!(kpi.kind, WidgetKind::Kpi);
    assert_eq!(kpi.kpi_value, Some(json!(4)));
    assert_eq!(kpi.unit.as_deref(), Some("cells"));
    assert_eq!(run.widgets[1].id, "chart1");
    assert_eq!(run.widgets[1].result.as_ref().unwrap().row_count, 3);
    assert_eq!(
        run.widgets[2].result.as_ref().unwrap().rows,
        vec![vec![json!("C21")]]
    );
    assert!(run.widgets[3]
        .error
        .as_deref()
        .unwrap()
        .contains("missing_table"));
    // Duplicate widget ids are rejected.
    assert!(update_report(
        &ws,
        &dash.id,
        ReportInput {
            category_id: None,
            name: "Dashboard".into(),
            report_type: ReportType::Composite,
            description: None,
            sql_query: String::new(),
            config: json!({"widgets": [
                {"id": "a", "title": "x", "kind": "kpi", "sql_query": "SELECT 1"},
                {"id": "a", "title": "y", "kind": "kpi", "sql_query": "SELECT 2"}
            ]}),
        }
    )
    .is_err());

    // List / update / delete.
    assert_eq!(list_reports(&ws, None).unwrap().len(), 3);
    assert_eq!(list_reports(&ws, Some(&cat.id)).unwrap().len(), 2);
    assert_eq!(list_reports(&ws, Some("")).unwrap().len(), 1);
    let updated = update_report(
        &ws,
        &table.id,
        ReportInput {
            category_id: None,
            name: "Cells v2".into(),
            report_type: ReportType::Table,
            description: None,
            sql_query: "SELECT 42 AS answer".into(),
            config: json!({}),
        },
    )
    .unwrap();
    assert_eq!(updated.name, "Cells v2");
    assert!(updated.updated_at >= updated.created_at);
    assert_eq!(
        run_report(&ws, &table.id, 10).unwrap().result.unwrap().rows,
        vec![vec![json!(42)]]
    );

    // Exports.
    let x = dir.path().join("rep/dash.xlsx");
    let s = export_report(&ws, &dash.id, &x, SqlExportFormat::Xlsx).unwrap();
    assert_eq!(s.rows_written, 1 + 3 + 1);
    assert_eq!(
        sheet_names(&x),
        vec!["Cells", "By band", "Locked", "Broken"]
    );
    assert_eq!(
        read_xlsx(&x, Some("Locked")),
        vec![vec!["cellName".to_string()], vec!["C21".to_string()]]
    );
    let j = dir.path().join("rep/dash.json");
    export_report(&ws, &dash.id, &j, SqlExportFormat::Json).unwrap();
    let parsed: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&j).unwrap()).unwrap();
    assert_eq!(parsed["widgets"].as_array().unwrap().len(), 4);
    let c = dir.path().join("rep/dash.csv");
    export_report(&ws, &dash.id, &c, SqlExportFormat::Csv).unwrap();
    assert!(std::fs::read_to_string(&c).unwrap().contains("Locked"));
    assert!(export_report(
        &ws,
        &dash.id,
        &dir.path().join("rep/d.parquet"),
        SqlExportFormat::Parquet
    )
    .is_err());
    let c2 = dir.path().join("rep/chart.csv");
    assert_eq!(
        export_report(&ws, &chart.id, &c2, SqlExportFormat::Csv)
            .unwrap()
            .rows_written,
        2
    );

    delete_report(&ws, &chart.id).unwrap();
    assert!(get_report(&ws, &chart.id).is_err());
    assert!(delete_report(&ws, &chart.id).is_err());
    assert!(run_report(&ws, "missing", 10).is_err());
}
