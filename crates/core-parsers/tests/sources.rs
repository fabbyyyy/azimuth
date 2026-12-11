//! Input expansion, archive handling, auto-detection and safety guards.

mod common;

use azimuth_parsers::{
    expand_inputs, expand_inputs_cancellable, new_cancel_token, MemorySink, OutputConfig,
    ParseRequest, ParserError, ParserRegistry, SourceOptions, VendorFormat,
};
use common::*;

#[test]
fn detects_raw_files_for_every_format() {
    let dir = tempfile::tempdir().unwrap();
    let reg = ParserRegistry::new();
    let cases = [
        ("bulkcm.xml", BULKCM, VendorFormat::EricssonBulkCm),
        ("rnc.txt", CFGMML, VendorFormat::HuaweiCfgMml),
        (GEXPORT_NAME, GEXPORT, VendorFormat::HuaweiGExport),
        ("raml.xml", RAML, VendorFormat::NokiaRaml),
        ("zte.xml", ZTE_XML, VendorFormat::ZteCm),
        ("cnai.txt", CNAI, VendorFormat::EricssonCnaiV2),
        ("pm.xml", PM_INDEXED, VendorFormat::PmMeasCollec),
    ];
    for (name, content, expected) in cases {
        let f = write(dir.path(), name, content);
        assert_eq!(reg.detect_format(&[f]).unwrap(), expected, "{name}");
    }
    let junk = write(dir.path(), "readme.md", "# hello");
    assert!(matches!(
        reg.detect_format(&[junk]),
        Err(ParserError::UnknownFormat(_))
    ));
}

#[test]
fn detects_and_parses_inside_gz_zip_7z_and_nested_archives() {
    let dir = tempfile::tempdir().unwrap();
    let reg = ParserRegistry::new();

    let gz = write_gz(dir.path(), "rnc.mml.gz", CFGMML.as_bytes());
    assert_eq!(
        reg.detect_format(std::slice::from_ref(&gz)).unwrap(),
        VendorFormat::HuaweiCfgMml
    );

    let zip = write_zip(
        &dir.path().join("raml.zip"),
        &[("plans/plan.xml", RAML.as_bytes().to_vec())],
    );
    assert_eq!(reg.detect_format(&[zip]).unwrap(), VendorFormat::NokiaRaml);

    let sz = write_7z(
        &dir.path().join("pm.7z"),
        &[("pm/A.xml", PM_INDEXED.as_bytes().to_vec())],
    );
    assert_eq!(
        reg.detect_format(std::slice::from_ref(&sz)).unwrap(),
        VendorFormat::PmMeasCollec
    );

    // zip > zip > xml.gz
    let inner = zip_bytes(&[("deep/bulkcm.xml.gz", gzip_bytes(BULKCM.as_bytes()))]);
    let outer = write_zip(&dir.path().join("outer.zip"), &[("inner.zip", inner)]);
    let set = expand_inputs(std::slice::from_ref(&outer), &SourceOptions::default()).unwrap();
    assert_eq!(set.len(), 1);
    let src = &set.sources[0];
    assert!(src
        .display_name()
        .ends_with("outer.zip!/inner.zip!/deep/bulkcm.xml.gz"));
    assert_eq!(src.base_name(), "bulkcm.xml.gz");
    assert_eq!(src.logical_name(), "bulkcm.xml");
    assert_eq!(src.sniff_format(), Some(VendorFormat::EricssonBulkCm));

    let (summary, tables) = parse_mem(vec![outer], VendorFormat::Auto, OutputConfig::default());
    assert_eq!(summary.vendor, VendorFormat::EricssonBulkCm);
    assert_eq!(table(&tables, "EUtranCellFDD").rows.len(), 2);
    assert_eq!(
        table(&tables, "EUtranCellFDD").value(0, "FILENAME"),
        Some("bulkcm.xml.gz")
    );

    // gz and 7z parse end-to-end too.
    let (_, tables) = parse_mem(vec![gz], VendorFormat::Auto, OutputConfig::default());
    assert_eq!(table(&tables, "UCELLSETUP").rows.len(), 2);
    let (_, tables) = parse_mem(vec![sz], VendorFormat::Auto, OutputConfig::default());
    assert_eq!(table(&tables, "EUtranCellFDD").rows.len(), 2);

    // zip containing a .mml and a nested .xml.gz of the same format.
    let mixed = write_zip(
        &dir.path().join("mml.zip"),
        &[
            ("a.mml", CFGMML.as_bytes().to_vec()),
            ("b.mml.gz", gzip_bytes(CFGMML.as_bytes())),
        ],
    );
    let (summary, tables) = parse_mem(vec![mixed], VendorFormat::Auto, OutputConfig::default());
    assert_eq!(summary.files_processed, 2);
    assert_eq!(table(&tables, "UCELLSETUP").rows.len(), 4);
}

#[test]
fn folders_are_walked_recursively_and_dominant_format_wins() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "a/one.xml", BULKCM);
    write(dir.path(), "a/b/two.xml", BULKCM);
    write(dir.path(), "c/pm.xml", PM_INDEXED);
    write(dir.path(), ".hidden/skip.xml", BULKCM);
    write(dir.path(), "notes.md", "not telecom");
    let reg = ParserRegistry::new();
    let set = reg.expand(&[dir.path().to_path_buf()]).unwrap();
    assert_eq!(set.len(), 4, "hidden folders are skipped");
    assert_eq!(
        reg.detect_format(&[dir.path().to_path_buf()]).unwrap(),
        VendorFormat::EricssonBulkCm
    );
    let (summary, tables) = parse_mem(
        vec![dir.path().to_path_buf()],
        VendorFormat::Auto,
        OutputConfig::default(),
    );
    assert_eq!(summary.files_processed, 2);
    assert_eq!(summary.files_skipped.len(), 2);
    assert!(summary.warnings.iter().any(|w| w.contains("pm.xml")));
    assert_eq!(table(&tables, "EUtranCellFDD").rows.len(), 4);
}

#[test]
fn zip_slip_entries_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let evil = write_zip(
        &dir.path().join("evil.zip"),
        &[
            ("ok.xml", BULKCM.as_bytes().to_vec()),
            ("../../escape.xml", BULKCM.as_bytes().to_vec()),
        ],
    );
    let err = expand_inputs(std::slice::from_ref(&evil), &SourceOptions::default()).unwrap_err();
    assert!(matches!(err, ParserError::Archive { .. }), "{err}");
    assert!(err.to_string().contains("path traversal"));

    let mut sink = MemorySink::new();
    let req = ParseRequest::new(vec![evil]);
    assert!(ParserRegistry::new()
        .parse_with_sink(&req, &mut sink, &|_| {}, &new_cancel_token())
        .is_err());
    assert!(!dir.path().parent().unwrap().join("escape.xml").exists());

    let abs = write_zip(
        &dir.path().join("abs.zip"),
        &[("/etc/evil.xml", b"x".to_vec())],
    );
    assert!(expand_inputs(&[abs], &SourceOptions::default()).is_err());
}

#[test]
fn decompressed_size_limit_is_enforced() {
    let dir = tempfile::tempdir().unwrap();
    let gz = write_gz(dir.path(), "big.xml.gz", BULKCM.as_bytes());
    let opts = SourceOptions {
        max_entry_bytes: 256,
        ..Default::default()
    };
    let reg = ParserRegistry::new().with_source_options(opts.clone());
    let mut sink = MemorySink::new();
    let req = ParseRequest {
        vendor: VendorFormat::EricssonBulkCm,
        ..ParseRequest::new(vec![gz])
    };
    let err = reg
        .parse_with_sink(&req, &mut sink, &|_| {}, &new_cancel_token())
        .unwrap_err();
    assert!(err.to_string().contains("safety limit"), "{err}");

    // Spooled members (zip inside zip) are bounded too.
    let inner = zip_bytes(&[("x.xml", vec![b'a'; 4096])]);
    let outer = write_zip(&dir.path().join("o.zip"), &[("i.zip", inner)]);
    let opts = SourceOptions {
        max_entry_bytes: 1024,
        ..Default::default()
    };
    let err = expand_inputs(&[outer], &opts).unwrap_err();
    assert!(err.to_string().contains("safety limit"), "{err}");
}

#[test]
fn archive_depth_is_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let mut data = zip_bytes(&[("bulkcm.xml", BULKCM.as_bytes().to_vec())]);
    for i in 0..3 {
        data = zip_bytes(&[(if i % 2 == 0 { "n.zip" } else { "m.zip" }, data)]);
    }
    let path = dir.path().join("deep.zip");
    std::fs::write(&path, data).unwrap();
    let shallow = SourceOptions {
        max_archive_depth: 1,
        ..Default::default()
    };
    let set = expand_inputs(std::slice::from_ref(&path), &shallow).unwrap();
    assert!(set.is_empty());
    assert!(!set.warnings.is_empty());
    let set = expand_inputs(&[path], &SourceOptions::default()).unwrap();
    assert_eq!(set.len(), 1);
}

#[test]
fn spreadsheet_leaves_do_not_count_as_archive_depth() {
    let dir = tempfile::tempdir().unwrap();
    // A real (tiny) xlsx inside a zip, plus a nested zip next to it.
    let xlsx_path = dir.path().join("src.xlsx");
    let mut wb = rust_xlsxwriter::Workbook::new();
    wb.add_worksheet().write_string(0, 0, "CI").unwrap();
    wb.save(&xlsx_path).unwrap();
    let xlsx = std::fs::read(&xlsx_path).unwrap();
    let nested = zip_bytes(&[("bulkcm.xml", BULKCM.as_bytes().to_vec())]);
    let gz_xlsx = gzip_bytes(&xlsx);
    let outer = write_zip(
        &dir.path().join("outer.zip"),
        &[
            ("cells.xlsx", xlsx),
            ("cells2.xlsx.gz", gz_xlsx),
            ("inner.zip", nested),
        ],
    );
    let opts = SourceOptions {
        max_archive_depth: 0,
        ..Default::default()
    };
    let set = expand_inputs(&[outer], &opts).unwrap();
    let names: Vec<String> = set
        .sources
        .iter()
        .map(|s| s.logical_name().to_string())
        .collect();
    assert!(names.contains(&"cells.xlsx".to_string()), "{names:?}");
    assert!(names.contains(&"cells2.xlsx".to_string()), "{names:?}");
    // The real nested archive is still bounded.
    assert!(!names.iter().any(|n| n == "bulkcm.xml"), "{names:?}");
    assert!(
        set.warnings.iter().any(|w| w.contains("inner.zip")),
        "{:?}",
        set.warnings
    );
}

#[test]
fn expansion_stops_when_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    let z = write_zip(
        &dir.path().join("a.zip"),
        &[("a.xml", BULKCM.as_bytes().to_vec())],
    );
    let sz = write_7z(
        &dir.path().join("b.7z"),
        &[("b.xml", PM_INDEXED.as_bytes().to_vec())],
    );
    let cancel = new_cancel_token();
    assert!(expand_inputs_cancellable(
        &[z.clone(), sz.clone()],
        &SourceOptions::default(),
        Some(&cancel)
    )
    .is_ok());
    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    for input in [z.clone(), sz] {
        let err = expand_inputs_cancellable(&[input], &SourceOptions::default(), Some(&cancel))
            .unwrap_err();
        assert!(matches!(err, ParserError::Cancelled), "{err}");
    }
    // The registry threads the token into expansion.
    let reg = ParserRegistry::new();
    let mut sink = MemorySink::new();
    let err = reg
        .parse_with_sink(&ParseRequest::new(vec![z]), &mut sink, &|_| {}, &cancel)
        .unwrap_err();
    assert!(err.is_cancelled(), "{err}");
}

#[test]
fn hidden_7z_entries_are_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let sz = write_7z(
        &dir.path().join("pm.7z"),
        &[
            (".hidden.xml", vec![b'x'; 512]),
            ("A.xml", PM_INDEXED.as_bytes().to_vec()),
        ],
    );
    let set = expand_inputs(&[sz], &SourceOptions::default()).unwrap();
    assert_eq!(set.len(), 1);
    assert_eq!(set.sources[0].logical_name(), "A.xml");
}

#[test]
fn spool_files_are_cleaned_up() {
    let dir = tempfile::tempdir().unwrap();
    let spool = dir.path().join("spool");
    std::fs::create_dir_all(&spool).unwrap();
    let sz = write_7z(
        &dir.path().join("pm.7z"),
        &[("A.xml", PM_INDEXED.as_bytes().to_vec())],
    );
    let opts = SourceOptions {
        spool_dir: Some(spool.clone()),
        ..Default::default()
    };
    {
        let set = expand_inputs(&[sz], &opts).unwrap();
        assert_eq!(set.len(), 1);
        assert_eq!(std::fs::read_dir(&spool).unwrap().count(), 1);
    }
    assert_eq!(std::fs::read_dir(&spool).unwrap().count(), 0);
}

#[test]
fn explicit_vendor_skips_other_known_formats() {
    let dir = tempfile::tempdir().unwrap();
    let a = write(dir.path(), "a.txt", CFGMML);
    let b = write(dir.path(), "b.xml", RAML);
    let mut sink = MemorySink::new();
    let req = ParseRequest {
        vendor: VendorFormat::HuaweiCfgMml,
        ..ParseRequest::new(vec![a, b])
    };
    let summary = ParserRegistry::new()
        .parse_with_sink(&req, &mut sink, &|_| {}, &new_cancel_token())
        .unwrap();
    assert_eq!(summary.files_processed, 1);
    assert_eq!(summary.files_skipped.len(), 1);
}
