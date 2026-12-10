//! Every `OutputConfig` customization, sinks, cancellation and benchmarks.

mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

use azimuth_parsers::bench::{generate_synthetic_bulkcm, generate_synthetic_cfgmml};
use azimuth_parsers::{
    new_cancel_token, ColumnCasing, ColumnOrder, FileOutputSink, LineEnding, OutputConfig,
    OutputFormat, ParsePhase, ParseProgress, ParseRequest, ParserError, ParserRegistry,
    QuotingMode, RowSink, VendorFormat,
};
use calamine::Reader;
use common::*;

fn mml_csv(cfg: OutputConfig) -> (String, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let f = write(dir.path(), "RNC01.txt", CFGMML);
    let out = dir.path().join("out");
    let summary = parse_files(vec![f], VendorFormat::HuaweiCfgMml, &out, cfg);
    let path = summary
        .mos
        .iter()
        .find(|m| m.mo_name == "UCELLSETUP")
        .and_then(|m| m.output_path.clone())
        .expect("UCELLSETUP output");
    (fs::read_to_string(path).unwrap(), dir)
}

#[test]
fn comma_semicolon_and_space_delimiters_quote_consistently() {
    let (text, _d) = mml_csv(OutputConfig::default());
    let row = text.lines().nth(1).unwrap();
    assert!(row.contains(",\"Cell, One\","), "{row}");

    let (text, _d) = mml_csv(OutputConfig {
        delimiter: ';',
        ..Default::default()
    });
    let row = text.lines().nth(1).unwrap();
    assert!(row.contains(";Cell, One;"), "{row}");
    assert!(text
        .lines()
        .next()
        .unwrap()
        .starts_with("FILENAME;DATETIME;"));

    let (text, _d) = mml_csv(OutputConfig {
        delimiter: ' ',
        ..Default::default()
    });
    let row = text.lines().nth(1).unwrap();
    assert!(row.contains(" \"Cell, One\" "), "{row}");
    assert!(row.contains(" \"2026-12-01 08:00:00\" "), "{row}");
}

#[test]
fn always_and_non_numeric_quoting_and_null_value() {
    let (text, _d) = mml_csv(OutputConfig {
        quoting: QuotingMode::Always,
        null_value: "NULL".into(),
        ..Default::default()
    });
    let header = text.lines().next().unwrap();
    assert!(header.starts_with("\"FILENAME\",\"DATETIME\""));
    let row1 = text.lines().nth(1).unwrap();
    assert!(row1.contains("\"10\""), "{row1}");
    assert!(
        row1.ends_with("\"NULL\""),
        "NEWPARAM missing in row 1: {row1}"
    );

    let (text, _d) = mml_csv(OutputConfig {
        quoting: QuotingMode::NonNumeric,
        ..Default::default()
    });
    let row1 = text.lines().nth(1).unwrap();
    assert!(row1.contains(",10,"), "{row1}");
    assert!(row1.contains("\"RNC01.txt\""), "{row1}");
}

#[test]
fn utf8_bom_written_once_and_crlf_line_endings() {
    let (text, _d) = mml_csv(OutputConfig {
        utf8_bom: true,
        line_ending: LineEnding::Crlf,
        ..Default::default()
    });
    assert!(text.starts_with('\u{FEFF}'));
    assert_eq!(text.matches('\u{FEFF}').count(), 1);
    assert_eq!(text.matches("\r\n").count(), 3);
    assert_eq!(text.matches('\n').count(), 3);

    let (text, _d) = mml_csv(OutputConfig::default());
    assert!(!text.starts_with('\u{FEFF}'));
    assert!(!text.contains('\r'));
}

#[test]
fn tsv_format_uses_tabs_and_tsv_extension() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(dir.path(), "RNC01.txt", CFGMML);
    let out = dir.path().join("out");
    let summary = parse_files(
        vec![f],
        VendorFormat::Auto,
        &out,
        OutputConfig {
            format: OutputFormat::Tsv,
            ..Default::default()
        },
    );
    let path = summary.mos[1].output_path.clone().unwrap();
    assert_eq!(path.extension().unwrap(), "tsv");
    let text = fs::read_to_string(path).unwrap();
    assert!(text
        .lines()
        .next()
        .unwrap()
        .starts_with("FILENAME\tDATETIME\t"));
}

#[test]
fn column_ordering_modes() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(dir.path(), "bulkcm.xml", BULKCM);

    let (_, t) = parse_mem(vec![f.clone()], VendorFormat::Auto, OutputConfig::default());
    let discovered = table(&t, "EUtranCellFDD").columns.clone();
    assert_eq!(&discovered[..3], &["FILENAME", "DATETIME", "SubNetwork_id"]);
    assert_eq!(discovered.last().unwrap(), "qRxLevMin");

    let (_, t) = parse_mem(
        vec![f.clone()],
        VendorFormat::Auto,
        OutputConfig {
            column_order: ColumnOrder::Alphabetical,
            ..Default::default()
        },
    );
    let alpha = table(&t, "EUtranCellFDD").columns.clone();
    let mut sorted = alpha.clone();
    sorted.sort_by_key(|c| c.to_lowercase());
    assert_eq!(alpha, sorted);
    assert_eq!(alpha[0], "activePlmnList");

    let (_, t) = parse_mem(
        vec![f],
        VendorFormat::Auto,
        OutputConfig {
            column_order: ColumnOrder::AlphabeticalKeysFirst,
            ..Default::default()
        },
    );
    let keys_first = table(&t, "EUtranCellFDD").columns.clone();
    assert_eq!(
        &keys_first[..9],
        &[
            "FILENAME",
            "DATETIME",
            "DN",
            "SubNetwork_id",
            "SubNetwork_2_id",
            "MeContext_id",
            "ManagedElement_id",
            "ENodeBFunction_id",
            "EUtranCellFDD_id"
        ]
    );
    let rest = &keys_first[9..];
    let mut rest_sorted = rest.to_vec();
    rest_sorted.sort_by_key(|c| c.to_lowercase());
    assert_eq!(rest, &rest_sorted[..]);
    assert_eq!(rest[0], "activePlmnList");
}

#[test]
fn column_casing_snake_and_lower() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(dir.path(), "bulkcm.xml", BULKCM);
    let (_, t) = parse_mem(
        vec![f.clone()],
        VendorFormat::Auto,
        OutputConfig {
            column_casing: ColumnCasing::SnakeCase,
            ..Default::default()
        },
    );
    let cells = table(&t, "EUtranCellFDD");
    assert!(
        cells.column_index("active_plmn_list").is_some(),
        "{:?}",
        cells.columns
    );
    assert!(
        cells.column_index("sub_network_2_id").is_some(),
        "{:?}",
        cells.columns
    );
    assert_eq!(cells.value(0, "q_rx_lev_min"), None);
    assert_eq!(cells.value(1, "q_rx_lev_min"), Some("-124"));

    let (_, t) = parse_mem(
        vec![f],
        VendorFormat::Auto,
        OutputConfig {
            column_casing: ColumnCasing::Lowercase,
            ..Default::default()
        },
    );
    let cells = table(&t, "EUtranCellFDD");
    assert!(cells.columns.iter().all(|c| *c == c.to_lowercase()));
    assert_eq!(cells.value(0, "earfcndl"), Some("1300"));
}

#[test]
fn mo_and_column_filters_with_globs() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(dir.path(), "bulkcm.xml", BULKCM);
    let (_, t) = parse_mem(
        vec![f.clone()],
        VendorFormat::Auto,
        OutputConfig {
            include_mos: vec!["EUtran*".into(), "utrancell".into()],
            ..Default::default()
        },
    );
    let names: Vec<_> = t.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, vec!["EUtranCellFDD", "UtranCell"]);

    let (_, t) = parse_mem(
        vec![f.clone()],
        VendorFormat::Auto,
        OutputConfig {
            exclude_mos: vec!["*Function".into(), "ManagedElement".into()],
            ..Default::default()
        },
    );
    let names: Vec<_> = t.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, vec!["EUtranCellFDD", "UtranCell"]);

    let (_, t) = parse_mem(
        vec![f.clone()],
        VendorFormat::Auto,
        OutputConfig {
            include_mos: vec!["EUtranCellFDD".into()],
            include_columns: vec!["earfcn*".into()],
            exclude_columns: vec!["DN".into()],
            ..Default::default()
        },
    );
    let cells = table(&t, "EUtranCellFDD");
    assert!(cells.column_index("earfcndl").is_some());
    assert!(cells.column_index("userLabel").is_none());
    assert!(cells.column_index("DN").is_none());
    assert!(
        cells.column_index("EUtranCellFDD_id").is_some(),
        "keys kept"
    );
    assert!(cells.column_index("FILENAME").is_some(), "meta kept");

    let (_, t) = parse_mem(
        vec![f],
        VendorFormat::Auto,
        OutputConfig {
            include_meta_columns: false,
            ..Default::default()
        },
    );
    let cells = table(&t, "EUtranCellFDD");
    assert!(cells.column_index("FILENAME").is_none());
    assert!(cells.column_index("DATETIME").is_none());
    assert!(cells.column_index("DN").is_some());
}

#[test]
fn max_rows_per_mo_truncates_with_warning() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(dir.path(), "bulkcm.xml", BULKCM);
    let (summary, t) = parse_mem(
        vec![f],
        VendorFormat::Auto,
        OutputConfig {
            max_rows_per_mo: Some(1),
            ..Default::default()
        },
    );
    assert_eq!(table(&t, "EUtranCellFDD").rows.len(), 1);
    assert!(summary
        .warnings
        .iter()
        .any(|w| w.contains("EUtranCellFDD") && w.contains("max_rows_per_mo")));
    let mo = summary
        .mos
        .iter()
        .find(|m| m.mo_name == "EUtranCellFDD")
        .unwrap();
    assert_eq!(mo.row_count, 1);
}

#[test]
fn prefix_suffix_and_case_insensitive_filename_dedup() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(
        dir.path(),
        "case.txt",
        "ADD Cell:ID=1;\nADD CELL:ID=2;\nADD cell:ID=3;\n",
    );
    let out = dir.path().join("out");
    let summary = parse_files(
        vec![f],
        VendorFormat::HuaweiCfgMml,
        &out,
        OutputConfig {
            file_prefix: "HW_".into(),
            file_suffix: "_20261201".into(),
            ..Default::default()
        },
    );
    let paths: Vec<PathBuf> = summary
        .mos
        .iter()
        .map(|m| m.output_path.clone().unwrap())
        .collect();
    let names: Vec<String> = paths
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names,
        vec![
            "HW_Cell_20261201.csv",
            "HW_CELL_2_20261201.csv",
            "HW_cell_3_20261201.csv"
        ]
    );
    for (p, id) in paths.iter().zip(["1", "2", "3"]) {
        let text = fs::read_to_string(p).unwrap();
        assert_eq!(text.lines().nth(1).unwrap().rsplit(',').next().unwrap(), id);
    }
}

#[test]
fn overwrite_false_keeps_existing_files() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(dir.path(), "RNC01.txt", CFGMML);
    let out = dir.path().join("out");
    fs::create_dir_all(&out).unwrap();
    fs::write(out.join("UCELLSETUP.csv"), "keep me\n").unwrap();
    let summary = parse_files(
        vec![f.clone()],
        VendorFormat::HuaweiCfgMml,
        &out,
        OutputConfig {
            overwrite: false,
            ..Default::default()
        },
    );
    assert_eq!(
        fs::read_to_string(out.join("UCELLSETUP.csv")).unwrap(),
        "keep me\n"
    );
    assert!(summary
        .warnings
        .iter()
        .any(|w| w.contains("UCELLSETUP.csv")));
    let mo = summary
        .mos
        .iter()
        .find(|m| m.mo_name == "UCELLSETUP")
        .unwrap();
    assert!(mo.output_path.is_none());
    assert!(out.join("SYS.csv").exists());

    // overwrite = true replaces it.
    parse_files(
        vec![f],
        VendorFormat::HuaweiCfgMml,
        &out,
        OutputConfig::default(),
    );
    assert!(fs::read_to_string(out.join("UCELLSETUP.csv"))
        .unwrap()
        .starts_with("FILENAME,"));
}

#[test]
fn xlsx_workbook_has_one_sheet_per_mo() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(dir.path(), "bulkcm.xml", BULKCM);
    let out = dir.path().join("out");
    let summary = parse_files(
        vec![f],
        VendorFormat::Auto,
        &out,
        OutputConfig {
            format: OutputFormat::Xlsx,
            file_prefix: "ERI_".into(),
            file_suffix: "_v1".into(),
            ..Default::default()
        },
    );
    let path = out.join("ERI_parsed_output_v1.xlsx");
    assert!(path.exists());
    assert!(summary
        .mos
        .iter()
        .all(|m| m.output_path.as_ref() == Some(&path)));
    let mut wb = calamine::open_workbook_auto(&path).unwrap();
    let sheets = wb.sheet_names();
    assert_eq!(
        sheets,
        vec![
            "ManagedElement",
            "ENodeBFunction",
            "EUtranCellFDD",
            "UtranCell"
        ]
    );
    let range = wb.worksheet_range("EUtranCellFDD").unwrap();
    let rows: Vec<_> = range.rows().collect();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0][0].to_string(), "FILENAME");
    let earfcn_col = rows[0]
        .iter()
        .position(|c| *c == calamine::Data::String("earfcndl".into()))
        .unwrap();
    assert_eq!(rows[1][earfcn_col], calamine::Data::Float(1300.0));
}

#[test]
fn xlsx_sheet_names_are_sanitized_and_unique() {
    let dir = tempfile::tempdir().unwrap();
    let long = "A".repeat(40);
    let f = write(
        dir.path(),
        "m.txt",
        &format!("ADD {long}:X=1;\nADD {long}B:X=2;\nADD Cell:X=3;\nADD CELL:X=4;\n"),
    );
    let out = dir.path().join("out");
    parse_files(
        vec![f],
        VendorFormat::HuaweiCfgMml,
        &out,
        OutputConfig {
            format: OutputFormat::Xlsx,
            ..Default::default()
        },
    );
    let wb = calamine::open_workbook_auto(out.join("parsed_output.xlsx")).unwrap();
    let names = wb.sheet_names();
    assert_eq!(names.len(), 4);
    assert!(names.iter().all(|n| n.chars().count() <= 31));
    let lower: std::collections::HashSet<_> = names.iter().map(|n| n.to_lowercase()).collect();
    assert_eq!(lower.len(), 4);
}

/// Custom sink recording the call sequence.
#[derive(Default)]
struct RecordingSink {
    registered: Vec<(String, Vec<String>)>,
    rows: Vec<(String, Vec<Option<String>>)>,
    finished: bool,
}

impl RowSink for RecordingSink {
    fn register_mo(&mut self, mo: &str, columns: &[String]) -> Result<(), ParserError> {
        assert!(self.rows.is_empty(), "all MOs are registered before rows");
        self.registered.push((mo.into(), columns.to_vec()));
        Ok(())
    }
    fn write_row(&mut self, mo: &str, values: &[Option<String>]) -> Result<(), ParserError> {
        let cols = &self.registered.iter().find(|(m, _)| m == mo).unwrap().1;
        assert_eq!(cols.len(), values.len());
        self.rows.push((mo.into(), values.to_vec()));
        Ok(())
    }
    fn finish(&mut self) -> Result<Vec<PathBuf>, ParserError> {
        self.finished = true;
        Ok(vec![])
    }
}

#[test]
fn row_sink_streaming_contract() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(dir.path(), "pm.xml", PM_INDEXED);
    let mut sink = RecordingSink::default();
    let progress_events = Mutex::new(Vec::new());
    let summary = ParserRegistry::new()
        .parse_with_sink(
            &ParseRequest::new(vec![f]),
            &mut sink,
            &|p: ParseProgress| progress_events.lock().unwrap().push(p),
            &new_cancel_token(),
        )
        .unwrap();
    assert!(sink.finished);
    assert_eq!(sink.registered.len(), 1);
    assert_eq!(sink.rows.len(), 2);
    assert_eq!(summary.total_rows, 2);
    let events = progress_events.into_inner().unwrap();
    assert!(events.iter().any(|p| p.phase == ParsePhase::Discovering));
    assert!(events.iter().any(|p| p.phase == ParsePhase::Parsing));
    let last = events.last().unwrap();
    assert_eq!(last.phase, ParsePhase::Finished);
    assert_eq!(last.percent(), 100.0);
    let mut prev = 0.0;
    for p in &events {
        assert!(p.percent() >= prev, "progress is monotonic");
        prev = p.percent();
    }
}

#[test]
fn cancellation_token_stops_parsing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.xml");
    generate_synthetic_bulkcm(&path, 200, 3).unwrap();

    // Cancelled before start.
    let token = new_cancel_token();
    token.store(true, Ordering::Relaxed);
    let mut sink = azimuth_parsers::MemorySink::new();
    let err = ParserRegistry::new()
        .parse_with_sink(
            &ParseRequest::new(vec![path.clone()]),
            &mut sink,
            &|_| {},
            &token,
        )
        .unwrap_err();
    assert!(err.is_cancelled());

    // Cancelled mid-way from the progress callback.
    let token = new_cancel_token();
    let fired = AtomicBool::new(false);
    let mut sink = azimuth_parsers::MemorySink::new();
    let err = ParserRegistry::new()
        .parse_with_sink(
            &ParseRequest::new(vec![path]),
            &mut sink,
            &|p: ParseProgress| {
                if p.phase == ParsePhase::Parsing && p.bytes_done > p.bytes_total / 2 {
                    fired.store(true, Ordering::Relaxed);
                    token.store(true, Ordering::Relaxed);
                }
            },
            &token,
        )
        .unwrap_err();
    assert!(fired.load(Ordering::Relaxed));
    assert!(err.is_cancelled());
    assert!(!sink.is_finished());
}

#[test]
fn lru_pool_bounds_open_files_and_appends_correctly() {
    let dir = tempfile::tempdir().unwrap();
    let mut sink = FileOutputSink::new(
        dir.path(),
        &OutputConfig {
            utf8_bom: true,
            ..Default::default()
        },
    )
    .unwrap()
    .with_max_open_files(2);
    let cols = vec!["a".to_string(), "b".to_string()];
    for m in 0..5 {
        sink.register_mo(&format!("MO{m}"), &cols).unwrap();
    }
    for r in 0..10 {
        for m in 0..5 {
            sink.write_row(
                &format!("MO{m}"),
                &[Some(format!("{m}")), Some(format!("{r}"))],
            )
            .unwrap();
            assert!(sink.open_files() <= 2);
        }
    }
    assert!(sink.reopen_count() > 0);
    let files = sink.finish().unwrap();
    assert_eq!(files.len(), 5);
    for (m, f) in files.iter().enumerate() {
        let text = fs::read_to_string(f).unwrap();
        assert_eq!(
            text.matches('\u{FEFF}').count(),
            1,
            "BOM only once after reopen"
        );
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 11);
        assert_eq!(lines[10], format!("{m},9"));
    }
}

#[test]
fn many_mos_never_exceed_handle_limit() {
    // 300 MOs interleaved through the default 64-handle pool.
    let dir = tempfile::tempdir().unwrap();
    let mut mml = String::new();
    for round in 0..3 {
        for m in 0..300 {
            mml.push_str(&format!("ADD MO{m}:ROUND={round}, V=\"x,{m}\";\n"));
        }
    }
    let f = write(dir.path(), "many.txt", &mml);
    let out = dir.path().join("out");
    let summary = parse_files(
        vec![f],
        VendorFormat::HuaweiCfgMml,
        &out,
        OutputConfig::default(),
    );
    assert_eq!(summary.mos.len(), 300);
    assert_eq!(summary.total_rows, 900);
    let text = fs::read_to_string(out.join("MO299.csv")).unwrap();
    assert_eq!(text.lines().count(), 4);
}

#[test]
fn unsupported_file_formats_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = OutputConfig {
        format: OutputFormat::Parquet,
        ..Default::default()
    };
    assert!(matches!(
        FileOutputSink::new(dir.path(), &cfg),
        Err(ParserError::UnsupportedFormat(_))
    ));
    let f = write(dir.path(), "RNC01.txt", CFGMML);
    let req = ParseRequest::new(vec![f]);
    let err = ParserRegistry::new()
        .parse(&req, &|_| {}, &new_cancel_token())
        .unwrap_err();
    assert!(
        matches!(err, ParserError::InvalidConfig(_)),
        "output_dir required: {err}"
    );
}

#[test]
fn synthetic_benchmarks_parse_to_expected_counts() {
    let dir = tempfile::tempdir().unwrap();
    let b = dir.path().join("bulk.xml");
    let m = dir.path().join("mml.txt");
    assert!(generate_synthetic_bulkcm(&b, 20, 3).unwrap() > 0);
    assert!(generate_synthetic_cfgmml(&m, 20, 3).unwrap() > 0);

    let calls = AtomicUsize::new(0);
    let mut sink = azimuth_parsers::MemorySink::new();
    let summary = ParserRegistry::new()
        .parse_with_sink(
            &ParseRequest::new(vec![b]),
            &mut sink,
            &|_| {
                calls.fetch_add(1, Ordering::Relaxed);
            },
            &new_cancel_token(),
        )
        .unwrap();
    assert!(calls.load(Ordering::Relaxed) > 2);
    assert_eq!(summary.vendor, VendorFormat::EricssonBulkCm);
    let cells = sink.table("EUtranCellFDD").unwrap();
    assert_eq!(cells.rows.len(), 60);
    assert_eq!(cells.value(0, "userLabel"), Some("Cell & SITE00000_0"));
    assert_eq!(cells.value(0, "additionalPlmnList_mnc"), Some("1;3"));
    assert_eq!(sink.table("ManagedElement").unwrap().rows.len(), 20);

    let (summary, t) = parse_mem(vec![m], VendorFormat::Auto, OutputConfig::default());
    assert_eq!(summary.vendor, VendorFormat::HuaweiCfgMml);
    assert_eq!(table(&t, "UCELLSETUP").rows.len(), 60);
    assert_eq!(table(&t, "UNODEB").rows.len(), 20);
    assert_eq!(table(&t, "UCELL_MOD").rows.len(), 20);
    assert_eq!(table(&t, "UCELL_MOD").value(0, "MAXTXPOWER"), Some("430"));
}
