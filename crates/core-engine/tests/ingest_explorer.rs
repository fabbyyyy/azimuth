mod common;

use azimuth_engine::explorer::{
    column_distinct_values, export_table_to_csv, export_table_to_xlsx, get_table_schema,
    list_tables, query_table_page, ColumnFilter, FilterOp, SortDirection, SortSpec,
    TableExportRequest, TablePageRequest, MAX_PAGE_SIZE,
};
use azimuth_engine::ingest::{
    delete_dataset, export_table_to_parquet, import_csv_to_table, import_parquet_to_table,
    import_rows_batch, list_datasets, list_snapshots, CsvImportOptions,
};
use azimuth_engine::sql_util::{inspect_file_headers, TabularFileKind};
use azimuth_engine::EngineError;
use common::{count, exec, project, read_xlsx, seed_cells, write};
use serde_json::json;

fn s(v: &str) -> String {
    v.to_string()
}

// ---------------------------------------------------------------------------
// Ingestion
// ---------------------------------------------------------------------------

#[test]
fn csv_import_replace_append_and_catalog() {
    let (dir, ws) = project();
    let csv = write(
        dir.path(),
        "cells.csv",
        "cell;earfcn;power\nA;6200;43.5\nB;3000;40\n",
    );
    let sum = import_csv_to_table(
        &ws,
        &csv,
        "Cells \"LTE\"",
        CsvImportOptions {
            delimiter: Some(';'),
            vendor: Some("Ericsson".into()),
            snapshot_tag: Some("2024-05-01".into()),
            mo_name: Some("EUtranCellFDD".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(sum.rows_imported, 2);
    assert_eq!(sum.total_rows, 2);
    assert_eq!(sum.column_count, 3);
    assert!(sum.replaced);
    assert_eq!(sum.dataset.mo_name, "EUtranCellFDD");
    // Auto-detected types.
    let schema = get_table_schema(&ws, "Cells \"LTE\"").unwrap();
    assert_eq!(schema.len(), 3);
    assert!(schema[1].data_type.contains("INT"));
    assert_eq!(schema[2].data_type, "DOUBLE");

    // Append adds rows and merges sources.
    let csv2 = write(dir.path(), "cells2.csv", "cell;earfcn;power\nC;1850;46\n");
    let sum = import_csv_to_table(
        &ws,
        &csv2,
        "Cells \"LTE\"",
        CsvImportOptions {
            delimiter: Some(';'),
            replace: false,
            mo_name: Some("EUtranCellFDD".into()),
            vendor: Some("Ericsson".into()),
            snapshot_tag: Some("2024-05-01".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(sum.rows_imported, 1);
    assert_eq!(sum.total_rows, 3);
    assert!(!sum.replaced);
    assert_eq!(sum.dataset.source_files.len(), 2);

    // all-varchar import (auto_detect = false) with header sniffing still works.
    let sum = import_csv_to_table(
        &ws,
        &csv,
        "raw_cells",
        CsvImportOptions {
            delimiter: Some(';'),
            auto_detect: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(sum.total_rows, 2);
    let schema = get_table_schema(&ws, "raw_cells").unwrap();
    assert!(schema.iter().all(|c| c.data_type == "VARCHAR"));

    let datasets = list_datasets(&ws).unwrap();
    assert_eq!(datasets.len(), 2);
    let lte = datasets
        .iter()
        .find(|d| d.table_name == "Cells \"LTE\"")
        .unwrap();
    assert_eq!(lte.row_count, 3);
    assert_eq!(lte.vendor.as_deref(), Some("Ericsson"));
    assert!(lte.table_exists);

    let snaps = list_snapshots(&ws).unwrap();
    assert_eq!(snaps.len(), 2);
    let tagged = snaps
        .iter()
        .find(|s| s.snapshot_tag.as_deref() == Some("2024-05-01"))
        .unwrap();
    assert_eq!(tagged.dataset_count, 1);
    assert_eq!(tagged.total_rows, 3);
    assert_eq!(tagged.vendors, vec![s("Ericsson")]);

    // Delete catalog entry + table.
    assert!(delete_dataset(&ws, "raw_cells", true).unwrap());
    assert_eq!(list_datasets(&ws).unwrap().len(), 1);
    assert!(get_table_schema(&ws, "raw_cells").is_err());
    // Catalog-only delete keeps the table.
    assert!(delete_dataset(&ws, "Cells \"LTE\"", false).unwrap());
    assert_eq!(count(&ws, "SELECT count(*) FROM \"Cells \"\"LTE\"\"\""), 3);
    assert!(!delete_dataset(&ws, "nope", true).unwrap());
}

#[test]
fn import_rejects_internal_names_and_missing_files() {
    let (dir, ws) = project();
    let csv = write(dir.path(), "a.csv", "x\n1\n");
    assert!(matches!(
        import_csv_to_table(&ws, &csv, "_azimuth_jobs", CsvImportOptions::default()),
        Err(EngineError::InvalidInput(_))
    ));
    assert!(matches!(
        import_csv_to_table(
            &ws,
            &dir.path().join("missing.csv"),
            "t",
            CsvImportOptions::default()
        ),
        Err(EngineError::Io { .. })
    ));
    assert!(import_rows_batch(&ws, "t", "T", None, None, &[], &[], true).is_err());
    assert!(import_rows_batch(
        &ws,
        "t",
        "T",
        None,
        None,
        &[s("a")],
        &[vec![Some(s("1")), Some(s("2"))]],
        true
    )
    .is_err());
}

#[test]
fn appender_batch_and_parquet_roundtrip() {
    let (dir, ws) = project();
    let cols = vec![s("DN"), s("cell name"), s("weird\"col")];
    let rows: Vec<Vec<Option<String>>> = (0..1000)
        .map(|i| {
            vec![
                Some(format!("DN={i}")),
                Some(format!("C{i}")),
                if i % 2 == 0 { None } else { Some(s("x")) },
            ]
        })
        .collect();
    let sum = import_rows_batch(
        &ws,
        "Batch Table",
        "BatchMo",
        Some("Nokia"),
        Some("w1"),
        &cols,
        &rows,
        true,
    )
    .unwrap();
    assert_eq!(sum.rows_imported, 1000);
    assert_eq!(sum.column_count, 3);
    assert_eq!(
        count(
            &ws,
            "SELECT count(*) FROM \"Batch Table\" WHERE \"weird\"\"col\" IS NULL"
        ),
        500
    );

    // Append with a new column (added as VARCHAR) and a short row (padded with NULL).
    let sum = import_rows_batch(
        &ws,
        "Batch Table",
        "BatchMo",
        Some("Nokia"),
        Some("w1"),
        &[s("dn"), s("extra")],
        &[
            vec![Some(s("DN=new")), Some(s("e"))],
            vec![Some(s("DN=short"))],
        ],
        false,
    )
    .unwrap();
    assert_eq!(sum.rows_imported, 2);
    assert_eq!(sum.total_rows, 1002);
    assert_eq!(sum.column_count, 4);
    assert_eq!(
        count(
            &ws,
            "SELECT count(*) FROM \"Batch Table\" WHERE extra = 'e' AND \"DN\" = 'DN=new'"
        ),
        1
    );

    // Parquet export + import.
    let pq = dir.path().join("out/batch.parquet");
    let exp = export_table_to_parquet(&ws, "Batch Table", &pq).unwrap();
    assert_eq!(exp.rows_written, 1002);
    assert!(exp.bytes > 0);
    let sum = import_parquet_to_table(
        &ws,
        &pq,
        "from_parquet",
        Some("BatchMo"),
        Some("Nokia"),
        Some("w2"),
    )
    .unwrap();
    assert_eq!(sum.total_rows, 1002);
    assert_eq!(sum.dataset.snapshot_tag.as_deref(), Some("w2"));
    assert!(export_table_to_parquet(&ws, "missing", &pq).is_err());
}

#[test]
fn file_header_inspection() {
    let (dir, _ws) = project();
    let tsv = write(dir.path(), "a.tsv", "\u{feff}col a\tcol b\n1\t2\n3\t4\n");
    let p = inspect_file_headers(&tsv, None, None).unwrap();
    assert_eq!(p.file_kind, TabularFileKind::Delimited);
    assert_eq!(p.columns, vec![s("col a"), s("col b")]);
    assert_eq!(p.delimiter.as_deref(), Some("\t"));
    assert_eq!(p.preview_rows.len(), 2);

    let mut body = String::from("x;y\n");
    for i in 0..20 {
        body.push_str(&format!("{i};v{i}\n"));
    }
    let csv = write(dir.path(), "b.txt", &body);
    let p = inspect_file_headers(&csv, None, None).unwrap();
    assert_eq!(p.delimiter.as_deref(), Some(";"));
    assert_eq!(p.preview_rows.len(), 5);

    // Excel: write a 2-sheet workbook and inspect it.
    let xlsx = dir.path().join("book.xlsx");
    let mut wb = rust_xlsxwriter::Workbook::new();
    let sh = wb.add_worksheet();
    sh.set_name("Cells").unwrap();
    sh.write_string(0, 0, "name").unwrap();
    sh.write_string(0, 1, "value").unwrap();
    sh.write_string(1, 0, "a").unwrap();
    sh.write_number(1, 1, 5.0).unwrap();
    let other = wb.add_worksheet();
    other.set_name("Other").unwrap();
    other.write_string(0, 0, "site").unwrap();
    other.write_string(0, 1, "band").unwrap();
    other.write_string(0, 2, "azimuth").unwrap();
    other.write_string(1, 0, "S1").unwrap();
    other.write_string(1, 1, "L700").unwrap();
    other.write_number(1, 2, 120.0).unwrap();
    wb.save(&xlsx).unwrap();
    let p = inspect_file_headers(&xlsx, None, None).unwrap();
    assert_eq!(p.file_kind, TabularFileKind::Excel);
    assert_eq!(p.sheet_names, vec![s("Cells"), s("Other")]);
    assert_eq!(p.columns, vec![s("name"), s("value")]);
    assert_eq!(p.preview_rows, vec![vec![s("a"), s("5")]]);

    // Second sheet selected explicitly.
    let p = inspect_file_headers(&xlsx, None, Some("Other")).unwrap();
    assert_eq!(p.sheet.as_deref(), Some("Other"));
    assert_eq!(p.sheet_names, vec![s("Cells"), s("Other")]);
    assert_eq!(p.columns, vec![s("site"), s("band"), s("azimuth")]);
    assert_eq!(p.preview_rows, vec![vec![s("S1"), s("L700"), s("120")]]);
    assert!(inspect_file_headers(&xlsx, None, Some("Missing")).is_err());

    assert!(inspect_file_headers(&dir.path().join("x.pdf"), None, None).is_err());
}

// ---------------------------------------------------------------------------
// Explorer
// ---------------------------------------------------------------------------

#[test]
fn list_tables_excludes_internal_and_reports_counts() {
    let (_dir, ws) = project();
    seed_cells(&ws);
    exec(&ws, "CREATE VIEW unlocked AS SELECT * FROM \"EUtranCellFDD\" WHERE \"administrativeState\" = 'UNLOCKED'");
    let tables = list_tables(&ws).unwrap();
    let names: Vec<&str> = tables.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, vec!["EUtranCellFDD", "Site", "unlocked"]);
    let cells = &tables[0];
    assert_eq!(cells.row_count, 4);
    assert_eq!(cells.column_count, 8);
    assert_eq!(cells.table_type, "table");
    assert_eq!(tables[2].table_type, "view");
    assert_eq!(tables[2].row_count, 3);
}

#[test]
fn page_sort_filter_and_search() {
    let (_dir, ws) = project();
    seed_cells(&ws);
    let base = TablePageRequest {
        table_name: "EUtranCellFDD".into(),
        ..Default::default()
    };

    // Pagination.
    let p = query_table_page(
        &ws,
        TablePageRequest {
            offset: 1,
            limit: 2,
            ..base.clone()
        },
    )
    .unwrap();
    assert_eq!(p.total_rows, 4);
    assert_eq!(p.filtered_rows, 4);
    assert_eq!(p.rows.len(), 2);
    assert_eq!(p.columns.len(), 8);
    assert_eq!(p.rows[0][2], json!("C12"));

    // Limit is clamped.
    let p = query_table_page(
        &ws,
        TablePageRequest {
            limit: 1_000_000,
            ..base.clone()
        },
    )
    .unwrap();
    assert_eq!(p.limit, MAX_PAGE_SIZE);

    // Multi-column sort.
    let p = query_table_page(
        &ws,
        TablePageRequest {
            sort: vec![
                SortSpec {
                    column: "qRxLevMin".into(),
                    direction: SortDirection::Asc,
                },
                SortSpec {
                    column: "cellname".into(),
                    direction: SortDirection::Desc,
                },
            ],
            ..base.clone()
        },
    )
    .unwrap();
    let names: Vec<_> = p.rows.iter().map(|r| r[2].clone()).collect();
    assert_eq!(
        names,
        vec![json!("C21"), json!("C11"), json!("C12"), json!("C22")]
    );

    let filter = |column: &str, op: FilterOp, value: Option<&str>| ColumnFilter {
        column: column.into(),
        op,
        value: value.map(String::from),
    };
    let run = |filters: Vec<ColumnFilter>, search: Option<&str>| {
        query_table_page(
            &ws,
            TablePageRequest {
                filters,
                global_search: search.map(String::from),
                ..base.clone()
            },
        )
        .unwrap()
    };
    assert_eq!(
        run(
            vec![filter("cellName", FilterOp::Contains, Some("c1"))],
            None
        )
        .filtered_rows,
        2
    );
    assert_eq!(
        run(
            vec![filter("cellName", FilterOp::StartsWith, Some("C2"))],
            None
        )
        .filtered_rows,
        2
    );
    assert_eq!(
        run(vec![filter("earfcndl", FilterOp::Eq, Some("6200"))], None).filtered_rows,
        2
    );
    assert_eq!(
        run(vec![filter("earfcndl", FilterOp::Neq, Some("6200"))], None).filtered_rows,
        2
    );
    // Decimal-comma numbers match numeric columns (bound normalised).
    assert_eq!(
        run(vec![filter("txPower", FilterOp::Eq, Some("43,0"))], None).filtered_rows,
        1
    );
    assert_eq!(
        run(vec![filter("txPower", FilterOp::Neq, Some("46,0"))], None).filtered_rows,
        3
    );
    assert_eq!(
        run(vec![filter("earfcndl", FilterOp::Gt, Some("2000"))], None).filtered_rows,
        3
    );
    assert_eq!(
        run(vec![filter("earfcndl", FilterOp::Lt, Some("2000"))], None).filtered_rows,
        1
    );
    assert_eq!(
        run(vec![filter("earfcndl", FilterOp::Gte, Some("3000"))], None).filtered_rows,
        3
    );
    assert_eq!(
        run(vec![filter("earfcndl", FilterOp::Lte, Some("3000"))], None).filtered_rows,
        2
    );
    // Numeric comparison on a VARCHAR column.
    assert_eq!(
        run(vec![filter("pci", FilterOp::Gt, Some("150"))], None).filtered_rows,
        2
    );
    assert_eq!(
        run(vec![filter("txPower", FilterOp::IsNull, None)], None).filtered_rows,
        1
    );
    assert_eq!(
        run(vec![filter("txPower", FilterOp::NotNull, None)], None).filtered_rows,
        3
    );
    // Combined filters AND together.
    let p = run(
        vec![
            filter("administrativeState", FilterOp::Eq, Some("UNLOCKED")),
            filter("MeContext", FilterOp::Eq, Some("S2")),
        ],
        None,
    );
    assert_eq!(p.filtered_rows, 1);
    assert_eq!(p.total_rows, 4);
    // Global search (case-insensitive, across casted columns).
    assert_eq!(run(vec![], Some("locked")).filtered_rows, 4);
    assert_eq!(run(vec![], Some("me=s2")).filtered_rows, 2);
    assert_eq!(run(vec![], Some("-124")).filtered_rows, 1);
    // Injection attempts are just data.
    assert_eq!(
        run(
            vec![filter("cellName", FilterOp::Eq, Some("x' OR '1'='1"))],
            None
        )
        .filtered_rows,
        0
    );
    assert_eq!(count(&ws, "SELECT count(*) FROM \"EUtranCellFDD\""), 4);

    // Errors.
    assert!(query_table_page(
        &ws,
        TablePageRequest {
            table_name: "missing".into(),
            ..Default::default()
        }
    )
    .is_err());
    assert!(query_table_page(
        &ws,
        TablePageRequest {
            filters: vec![filter("nope", FilterOp::IsNull, None)],
            ..base.clone()
        }
    )
    .is_err());
    assert!(query_table_page(
        &ws,
        TablePageRequest {
            filters: vec![filter("pci", FilterOp::Eq, None)],
            ..base.clone()
        }
    )
    .is_err());

    let distinct = column_distinct_values(&ws, "EUtranCellFDD", "earfcndl", 10).unwrap();
    assert_eq!(distinct[0], (json!(6200), 2));
    assert_eq!(distinct.len(), 3);
}

#[test]
fn csv_and_xlsx_exports_respect_filters_and_sort() {
    let (dir, ws) = project();
    seed_cells(&ws);
    let req = TableExportRequest {
        table_name: "EUtranCellFDD".into(),
        filters: vec![ColumnFilter {
            column: "administrativeState".into(),
            op: FilterOp::Eq,
            value: Some("UNLOCKED".into()),
        }],
        sort: vec![SortSpec {
            column: "txPower".into(),
            direction: SortDirection::Desc,
        }],
        columns: vec!["cellName".into(), "txPower".into()],
        delimiter: Some(';'),
        include_bom: true,
        ..Default::default()
    };
    let csv = dir.path().join("exp/cells.csv");
    let sum = export_table_to_csv(&ws, req.clone(), &csv).unwrap();
    assert_eq!(sum.rows_written, 3);
    let text = std::fs::read_to_string(&csv).unwrap();
    assert!(text.starts_with('\u{feff}'));
    let lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().collect();
    assert_eq!(
        lines,
        vec!["cellName;txPower", "C12;46.0", "C11;43.0", "C22;40.0"]
    );

    let xlsx = dir.path().join("exp/cells.xlsx");
    let sum = export_table_to_xlsx(
        &ws,
        TableExportRequest {
            include_bom: false,
            ..req
        },
        &xlsx,
    )
    .unwrap();
    assert_eq!(sum.rows_written, 3);
    assert!(!sum.truncated);
    let cells = read_xlsx(&xlsx, Some("EUtranCellFDD"));
    assert_eq!(cells[0], vec![s("cellName"), s("txPower")]);
    assert_eq!(cells[1], vec![s("C12"), s("46")]);
    assert_eq!(cells.len(), 4);

    // Max rows cap + all columns.
    let sum = export_table_to_csv(
        &ws,
        TableExportRequest {
            table_name: "Site".into(),
            max_rows: Some(1),
            ..Default::default()
        },
        &dir.path().join("exp/site.csv"),
    )
    .unwrap();
    assert_eq!(sum.rows_written, 1);
    assert!(sum.truncated, "cap of 1 on 2 rows must report truncation");
    let text = std::fs::read_to_string(dir.path().join("exp/site.csv")).unwrap();
    assert_eq!(text.lines().count(), 2);

    // Cap equal to the row count is not a truncation.
    let sum = export_table_to_csv(
        &ws,
        TableExportRequest {
            table_name: "Site".into(),
            max_rows: Some(2),
            ..Default::default()
        },
        &dir.path().join("exp/site2.csv"),
    )
    .unwrap();
    assert_eq!(sum.rows_written, 2);
    assert!(!sum.truncated);

    let sum = export_table_to_xlsx(
        &ws,
        TableExportRequest {
            table_name: "Site".into(),
            max_rows: Some(1),
            ..Default::default()
        },
        &dir.path().join("exp/site.xlsx"),
    )
    .unwrap();
    assert_eq!(sum.rows_written, 1);
    assert!(sum.truncated);
}
