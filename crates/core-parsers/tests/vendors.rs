//! End-to-end tests for all 7 vendor parsers.

mod common;

use azimuth_parsers::{
    new_cancel_token, OutputConfig, ParserRegistry, TelecomParser, VendorFormat,
};
use common::*;

#[test]
fn ericsson_bulkcm_vs_containers_structs_lists_and_3gpp() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(dir.path(), "bulkcm.xml", BULKCM);
    let (summary, tables) = parse_mem(vec![f], VendorFormat::Auto, OutputConfig::default());
    assert_eq!(summary.vendor, VendorFormat::EricssonBulkCm);
    assert_eq!(summary.files_processed, 1);

    let cells = table(&tables, "EUtranCellFDD");
    assert_eq!(cells.rows.len(), 2);
    for col in [
        "FILENAME",
        "DATETIME",
        "SubNetwork_id",
        "SubNetwork_2_id",
        "MeContext_id",
        "ManagedElement_id",
        "ENodeBFunction_id",
        "EUtranCellFDD_id",
        "DN",
        "earfcndl",
        "userLabel",
        "activePlmnList",
        "additionalPlmnList_mcc",
        "additionalPlmnList_mnc",
        "qRxLevMin",
        "emptyParam",
    ] {
        assert!(
            cells.column_index(col).is_some(),
            "missing column {col}: {:?}",
            cells.columns
        );
    }
    assert_eq!(cells.value(0, "FILENAME"), Some("bulkcm.xml"));
    assert_eq!(cells.value(0, "DATETIME"), Some("2026-12-01T10:00:00Z"));
    assert_eq!(cells.value(0, "SubNetwork_id"), Some("ONRM_ROOT_MO"));
    assert_eq!(cells.value(0, "SubNetwork_2_id"), Some("RAN01"));
    assert_eq!(cells.value(0, "MeContext_id"), Some("ERBS001"));
    assert_eq!(cells.value(0, "EUtranCellFDD_id"), Some("CELL_A"));
    assert_eq!(
        cells.value(0, "DN"),
        Some("SubNetwork=ONRM_ROOT_MO,SubNetwork=RAN01,MeContext=ERBS001,ManagedElement=1,ENodeBFunction=1,EUtranCellFDD=CELL_A")
    );
    assert_eq!(cells.value(0, "userLabel"), Some("A & B, sector 1"));
    assert_eq!(cells.value(0, "activePlmnList"), Some("1;2"));
    assert_eq!(cells.value(0, "additionalPlmnList_mnc"), Some("1;3"));
    assert_eq!(cells.value(0, "emptyParam"), Some(""));
    assert_eq!(cells.value(0, "qRxLevMin"), None);
    assert_eq!(cells.value(1, "EUtranCellFDD_id"), Some("CELL_B"));
    assert_eq!(cells.value(1, "qRxLevMin"), Some("-124"));
    assert_eq!(cells.value(1, "activePlmnList"), None);

    let enb = table(&tables, "ENodeBFunction");
    assert_eq!(enb.rows.len(), 1);
    assert_eq!(enb.value(0, "eNBId"), Some("1001"));
    assert_eq!(enb.value(0, "eNodeBPlmnId_mcc"), Some("214"));
    assert_eq!(enb.value(0, "eNodeBPlmnId_mnc"), Some("7"));

    // 3GPP attributes merged into the matching vendor MO.
    let me = table(&tables, "ManagedElement");
    assert_eq!(me.rows.len(), 1);
    assert_eq!(me.value(0, "managedElementType"), Some("RBS"));
    assert_eq!(me.value(0, "userLabel"), Some("ERBS001"));
    assert_eq!(me.value(0, "swVersion"), Some("L17A"));

    // Pure 3GPP MO.
    let uc = table(&tables, "UtranCell");
    assert_eq!(uc.rows.len(), 1);
    assert_eq!(uc.value(0, "uarfcnDl"), Some("10663"));
    assert_eq!(uc.value(0, "RncFunction_id"), Some("1"));
    assert_eq!(uc.value(0, "MeContext_id"), Some("RNC01"));
    assert_eq!(uc.value(0, "UtranCell_id"), Some("UC1"));
}

#[test]
fn ericsson_bulkcm_list_separator_is_configurable() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(dir.path(), "bulkcm.xml", BULKCM);
    let cfg = OutputConfig {
        list_separator: "|".into(),
        ..Default::default()
    };
    let (_, tables) = parse_mem(vec![f], VendorFormat::EricssonBulkCm, cfg);
    assert_eq!(
        table(&tables, "EUtranCellFDD").value(0, "activePlmnList"),
        Some("1|2")
    );
}

#[test]
fn huawei_cfgmml_commands_quotes_and_header() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(dir.path(), "RNC01.txt", CFGMML);
    let (summary, tables) = parse_mem(vec![f], VendorFormat::Auto, OutputConfig::default());
    assert_eq!(summary.vendor, VendorFormat::HuaweiCfgMml);
    let names: Vec<&str> = tables.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        names,
        vec!["SYS", "UCELLSETUP", "UCELL_MOD", "UCELL_ACT", "UCELL_BLK"]
    );

    let sys = table(&tables, "SYS");
    assert_eq!(sys.value(0, "SYSDESC"), Some("RNC; North"));

    let cells = table(&tables, "UCELLSETUP");
    assert_eq!(cells.rows.len(), 2);
    assert_eq!(cells.value(0, "CELLNAME"), Some("Cell, One"));
    assert_eq!(cells.value(1, "CELLNAME"), Some("Cell Two"));
    assert_eq!(cells.value(1, "NEWPARAM"), Some("5"));
    assert_eq!(cells.value(0, "NEWPARAM"), None);
    assert_eq!(cells.value(0, "CELLHOSWITCH"), Some("HO_A-1&HO_B-0"));
    assert_eq!(cells.value(0, "DATETIME"), Some("2026-12-01 08:00:00"));
    assert_eq!(cells.value(0, "BSCID"), Some("7"));
    assert_eq!(cells.value(0, "BAM_VERSION"), Some("BSC6910V100R024"));
    assert_eq!(cells.value(0, "OMU_IP"), Some("10.1.1.1"));
    assert_eq!(cells.value(0, "MBSC_MODE"), Some("UO"));
    assert_eq!(cells.value(0, "FILENAME"), Some("RNC01.txt"));

    let modt = table(&tables, "UCELL_MOD");
    assert_eq!(modt.value(0, "MAXTXPOWER"), Some("430"));
    assert_eq!(table(&tables, "UCELL_BLK").value(0, "CELLID"), Some("2"));
}

#[test]
fn huawei_cfgmml_inline_trailing_comments() {
    let dir = tempfile::tempdir().unwrap();
    let mml = concat!(
        "//NE Name: RNC01\n",
        "ADD UCELLSETUP:CELLID=1, CELLNAME=\"A\"; // note: \"quoted\" text\n",
        "ADD UCELLSETUP:CELLID=2, CELLNAME=\"B // not a comment\"; /* block \" */\n",
        "ADD UCELLSETUP:CELLID=3, /* spans\n",
        "lines; with \" quote */ CELLNAME=\"C\";\n",
        "MOD UCELL:CELLID=1, MAXTXPOWER=430; /* trailing */ // and more\n",
    );
    let f = write(dir.path(), "RNC01.txt", mml);
    let (_, tables) = parse_mem(vec![f], VendorFormat::HuaweiCfgMml, OutputConfig::default());
    let cells = table(&tables, "UCELLSETUP");
    assert_eq!(cells.rows.len(), 3, "{:?}", cells.rows);
    assert_eq!(cells.value(0, "CELLNAME"), Some("A"));
    assert_eq!(cells.value(1, "CELLID"), Some("2"));
    assert_eq!(cells.value(1, "CELLNAME"), Some("B // not a comment"));
    assert_eq!(cells.value(2, "CELLID"), Some("3"));
    assert_eq!(cells.value(2, "CELLNAME"), Some("C"));
    let modt = table(&tables, "UCELL_MOD");
    assert_eq!(modt.rows.len(), 1);
    assert_eq!(modt.value(0, "MAXTXPOWER"), Some("430"));
    assert_eq!(modt.value(0, "NE_NAME"), Some("RNC01"));
}

#[test]
fn huawei_cfgmml_separate_switches() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(dir.path(), "RNC01.txt", CFGMML);
    let cfg = OutputConfig {
        separate_switches: true,
        ..Default::default()
    };
    let (_, tables) = parse_mem(vec![f], VendorFormat::HuaweiCfgMml, cfg);
    let cells = table(&tables, "UCELLSETUP");
    assert!(cells.column_index("CELLHOSWITCH").is_none());
    assert_eq!(cells.value(0, "CELLHOSWITCH_HO_A"), Some("1"));
    assert_eq!(cells.value(0, "CELLHOSWITCH_HO_B"), Some("0"));
    assert_eq!(cells.value(0, "CELLHOSWITCH_HO_C"), None);
    assert_eq!(cells.value(1, "CELLHOSWITCH_HO_C"), Some("1"));
}

#[test]
fn huawei_gexport_comments_meta_and_switches() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(dir.path(), GEXPORT_NAME, GEXPORT);
    let (summary, tables) = parse_mem(vec![f.clone()], VendorFormat::Auto, OutputConfig::default());
    assert_eq!(summary.vendor, VendorFormat::HuaweiGExport);
    let t = table(&tables, "UCELL_BSC6900UMTS");
    assert_eq!(t.rows.len(), 2);
    assert_eq!(t.value(0, "DATETIME"), Some("2026-12-01 08:30:00"));
    assert_eq!(t.value(0, "NE_TECHNOLOGY"), Some("WCDMA"));
    assert_eq!(t.value(0, "NE_VENDOR"), Some("HUAWEI"));
    assert_eq!(t.value(0, "NE_VERSION"), Some("BSC6900V900R017"));
    assert_eq!(t.value(0, "NE_TYPE"), Some("BSC6900UMTSFunction"));
    assert_eq!(t.value(0, "CELLNAME"), Some("Cell & 1"));
    assert_eq!(t.value(1, "CELLNAME"), Some("Cell 2"));
    assert_eq!(t.value(0, "ACTSTATUS_LABEL"), Some("ACTIVATED"));
    assert_eq!(t.value(1, "ACTSTATUS_LABEL"), Some("DEACTIVATED"));
    assert_eq!(t.value(0, "BANDIND_LABEL"), Some("Band1"));
    assert_eq!(t.value(0, "CELLHOSWITCH"), Some("A-1&B-0"));

    let cfg = OutputConfig {
        separate_switches: true,
        ..Default::default()
    };
    let (_, tables) = parse_mem(vec![f], VendorFormat::HuaweiGExport, cfg);
    let t = table(&tables, "UCELL_BSC6900UMTS");
    assert_eq!(t.value(0, "CELLHOSWITCH_A"), Some("1"));
    assert_eq!(t.value(0, "CELLHOSWITCH_B"), Some("0"));
}

#[test]
fn nokia_raml_lists_and_items() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(dir.path(), "plan.xml", RAML);
    let (summary, tables) = parse_mem(vec![f], VendorFormat::Auto, OutputConfig::default());
    assert_eq!(summary.vendor, VendorFormat::NokiaRaml);
    let wcel = table(&tables, "WCEL");
    assert_eq!(
        wcel.value(0, "DISTNAME"),
        Some("PLMN-PLMN/RNC-1/WBTS-1/WCEL-1")
    );
    assert_eq!(wcel.value(0, "MO_CLASS"), Some("WCEL"));
    assert_eq!(wcel.value(0, "VERSION"), Some("RN8.0"));
    assert_eq!(wcel.value(0, "MO_ID"), Some("101"));
    assert_eq!(wcel.value(0, "DATETIME"), Some("2026-12-01T09:00:00"));
    assert_eq!(wcel.value(0, "name"), Some("Cell-1"));
    assert_eq!(wcel.value(0, "URAId"), Some("1;2"));
    assert_eq!(wcel.value(0, "ADJ_target"), Some("A;B"));
    assert_eq!(wcel.value(0, "ADJ_offset"), Some("1;2"));
    assert_eq!(table(&tables, "WBTS").value(0, "name"), Some("BTS-1"));
}

#[test]
fn zte_xml_mo_and_nbi_variants() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(dir.path(), "zte_cm.xml", ZTE_XML);
    let (summary, tables) = parse_mem(vec![f], VendorFormat::Auto, OutputConfig::default());
    assert_eq!(summary.vendor, VendorFormat::ZteCm);
    let cells = table(&tables, "EUtranCellFDD");
    assert_eq!(cells.rows.len(), 2);
    assert_eq!(
        cells.value(0, "ME_LOCAL_DN"),
        Some("SubNetwork=1,ManagedElement=100")
    );
    assert_eq!(cells.value(0, "LDN"), Some("ENBFunction=1,EUtranCellFDD=1"));
    assert_eq!(cells.value(0, "plmnList"), Some("460-00;460-01"));
    assert_eq!(cells.value(0, "DATETIME"), Some("2026-12-01T07:00:00"));
    assert_eq!(cells.value(1, "pci"), Some("7"));
    let rel = table(&tables, "CellRelation");
    assert_eq!(rel.value(0, "target"), Some("2"));

    let f = write(dir.path(), "nbi.xml", ZTE_NBI);
    let (_, tables) = parse_mem(vec![f], VendorFormat::Auto, OutputConfig::default());
    let g = table(&tables, "GsmCell");
    assert_eq!(g.rows.len(), 2);
    assert_eq!(g.value(1, "CI"), Some("11"));
    assert_eq!(g.value(1, "DN"), Some("BSC=1,Cell=11"));
}

#[test]
fn nokia_raml_nested_lists_join_names() {
    let dir = tempfile::tempdir().unwrap();
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<raml version="2.0" xmlns="raml20.xsd">
<cmData type="actual">
<managedObject class="LNCEL" version="FL18" distName="PLMN-PLMN/MRBTS-1/LNBTS-1/LNCEL-1" id="1">
<list name="outer">
  <item>
    <p name="a">1</p>
    <list name="inner"><p>x</p><p>y</p></list>
    <list name="deep"><item><p name="b">7</p></item></list>
    <p name="c">3</p>
  </item>
</list>
<p name="after">ok</p>
</managedObject>
</cmData>
</raml>
"#;
    let f = write(dir.path(), "raml_nested.xml", xml);
    let (_, tables) = parse_mem(vec![f], VendorFormat::NokiaRaml, OutputConfig::default());
    let t = table(&tables, "LNCEL");
    assert_eq!(t.value(0, "outer_a"), Some("1"), "{:?}", t.columns);
    assert_eq!(t.value(0, "outer_inner"), Some("x;y"));
    assert_eq!(t.value(0, "outer_deep_b"), Some("7"));
    // Closing the inner list must not drop the outer list context.
    assert_eq!(t.value(0, "outer_c"), Some("3"));
    assert_eq!(t.value(0, "after"), Some("ok"));
}

#[test]
fn zte_xml_keeps_mo_parameter_named_n() {
    let dir = tempfile::tempdir().unwrap();
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<bulkCmConfigDataFile vendor="ZTE">
<configData>
<MeLocalDn>SubNetwork=1,ManagedElement=7</MeLocalDn>
<mo className="Antenna" ldn="Antenna=1">
  <n>4</n>
  <tilt>2</tilt>
</mo>
</configData>
</bulkCmConfigDataFile>
"#;
    let f = write(dir.path(), "zte_ant.xml", xml);
    let (_, tables) = parse_mem(vec![f], VendorFormat::ZteCm, OutputConfig::default());
    let t = table(&tables, "Antenna");
    assert_eq!(t.rows.len(), 1);
    assert_eq!(t.value(0, "n"), Some("4"), "{:?}", t.columns);
    assert_eq!(t.value(0, "tilt"), Some("2"));

    // NBI `<FieldName><N ..>` still declares columns.
    let f = write(dir.path(), "nbi.xml", ZTE_NBI);
    let (_, tables) = parse_mem(vec![f], VendorFormat::ZteCm, OutputConfig::default());
    assert_eq!(table(&tables, "GsmCell").value(0, "LAC"), Some("100"));
}

#[test]
fn bom_prefixed_cnaiv2_and_zte_txt_are_detected() {
    let dir = tempfile::tempdir().unwrap();
    // CNAIv2 CSV with a UTF-8 BOM.
    let csv = write(
        dir.path(),
        "cnai_export.csv",
        "\u{feff}subnetwork,bsc,object,cell,bspwr\nONRM,BSC01,cell,C1,47\n",
    );
    let (summary, tables) = parse_mem(vec![csv], VendorFormat::Auto, OutputConfig::default());
    assert_eq!(summary.vendor, VendorFormat::EricssonCnaiV2);
    let t = table(&tables, "cell");
    assert_eq!(t.value(0, "bspwr"), Some("47"));
    assert_eq!(t.value(0, "subnetwork"), Some("ONRM"));

    // CNAIv2 block export with a UTF-8 BOM.
    let blocks = write(dir.path(), "cnai_blocks.txt", &format!("\u{feff}{CNAI}"));
    let (summary, tables) = parse_mem(vec![blocks], VendorFormat::Auto, OutputConfig::default());
    assert_eq!(summary.vendor, VendorFormat::EricssonCnaiV2);
    assert_eq!(table(&tables, "cell").value(0, "DOMAIN"), Some("RNW"));

    // ZTE XML saved as `.txt` with a UTF-8 BOM.
    let txt = write(dir.path(), "zte_dump.txt", &format!("\u{feff}{ZTE_XML}"));
    let (summary, tables) = parse_mem(vec![txt], VendorFormat::Auto, OutputConfig::default());
    assert_eq!(summary.vendor, VendorFormat::ZteCm);
    assert_eq!(table(&tables, "EUtranCellFDD").rows.len(), 2);
}

#[test]
fn zte_xlsx_and_csv_tabular() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("zte_export.xlsx");
    let mut wb = rust_xlsxwriter::Workbook::new();
    {
        let s = wb.add_worksheet();
        s.set_name("EUtranCellFDD").unwrap();
        s.write_string(0, 0, "cellLocalId").unwrap();
        s.write_string(0, 1, "userLabel").unwrap();
        s.write_string(0, 2, "pci").unwrap();
        s.write_number(1, 0, 1.0).unwrap();
        s.write_string(1, 1, "Cell A").unwrap();
        s.write_number(1, 2, 101.0).unwrap();
        s.write_number(2, 0, 2.0).unwrap();
        s.write_string(2, 1, "Cell B").unwrap();
    }
    {
        let s = wb.add_worksheet();
        s.set_name("GsmCell").unwrap();
        s.write_string(0, 0, "CI").unwrap();
        s.write_number(1, 0, 7.0).unwrap();
    }
    wb.add_worksheet().set_name("Empty").unwrap();
    wb.save(&path).unwrap();

    let (summary, tables) = parse_mem(vec![path], VendorFormat::Auto, OutputConfig::default());
    assert_eq!(summary.vendor, VendorFormat::ZteCm);
    let t = table(&tables, "EUtranCellFDD");
    assert_eq!(t.rows.len(), 2);
    assert_eq!(t.value(0, "cellLocalId"), Some("1"));
    assert_eq!(t.value(1, "userLabel"), Some("Cell B"));
    assert_eq!(t.value(0, "pci"), Some("101"));
    assert_eq!(table(&tables, "GsmCell").value(0, "CI"), Some("7"));
    assert!(tables.iter().all(|t| t.name != "Empty"));

    let csv = write(dir.path(), "zte_cells.csv", "cellId;name\n1;\"A;B\"\n2;C\n");
    let (_, tables) = parse_mem(vec![csv], VendorFormat::Auto, OutputConfig::default());
    let t = table(&tables, "zte_cells");
    assert_eq!(t.rows.len(), 2);
    assert_eq!(t.value(0, "name"), Some("A;B"));
}

#[test]
fn ericsson_cnaiv2_blocks_and_hierarchy() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(dir.path(), "export.txt", CNAI);
    let (summary, tables) = parse_mem(vec![f], VendorFormat::Auto, OutputConfig::default());
    assert_eq!(summary.vendor, VendorFormat::EricssonCnaiV2);
    let cell = table(&tables, "cell");
    assert_eq!(cell.rows.len(), 2);
    assert_eq!(cell.value(0, "SUBNETWORK"), Some("ONRM_ROOT"));
    assert_eq!(cell.value(0, "BSC"), Some("BSC01"));
    assert_eq!(cell.value(0, "SITE"), Some("SITE1"));
    assert_eq!(cell.value(0, "CELL"), Some("CELL01"));
    assert_eq!(cell.value(0, "DOMAIN"), Some("RNW"));
    assert_eq!(cell.value(0, "nbr"), Some("CELL02;CELL03"));
    assert_eq!(cell.value(0, "cgi"), Some("214-07-1000-11"));
    assert_eq!(cell.value(1, "CELL"), Some("CELL02"));
    assert_eq!(cell.value(1, "bspwr"), Some("45"));
    let chgr = table(&tables, "channel_group");
    assert_eq!(chgr.value(0, "CELL"), Some("CELL01"));
    assert_eq!(chgr.value(0, "CHANNEL_GROUP"), Some("0"));
    assert_eq!(chgr.value(0, "hop"), Some("ON"));
    assert_eq!(table(&tables, "site").value(0, "lat"), Some("40.1"));
}

#[test]
fn pm_meascollec_indexed_and_space_separated() {
    let dir = tempfile::tempdir().unwrap();
    let a = write(dir.path(), "A20261201.1000-1015_ERBS001.xml", PM_INDEXED);
    let b = write(dir.path(), "B_node2.xml", PM_SPACED);
    let (summary, tables) = parse_mem(vec![a, b], VendorFormat::Auto, OutputConfig::default());
    assert_eq!(summary.vendor, VendorFormat::PmMeasCollec);
    assert_eq!(summary.files_processed, 2);

    let t = table(&tables, "EUtranCellFDD");
    assert_eq!(
        &t.columns[..5],
        &[
            "FILENAME",
            "BEGIN_TIME",
            "END_TIME",
            "DURATION",
            "MEAS_OBJ_LDN"
        ]
    );
    assert_eq!(t.rows.len(), 2);
    assert_eq!(t.value(0, "pmRrcConnEstabSucc"), Some("95"));
    assert_eq!(t.value(0, "pmRrcConnEstabAtt"), Some("100"));
    assert_eq!(t.value(0, "BEGIN_TIME"), Some("2026-12-01T10:00:00+00:00"));
    assert_eq!(t.value(0, "END_TIME"), Some("2026-12-01T10:15:00+00:00"));
    assert_eq!(t.value(0, "DURATION"), Some("PT900S"));
    assert_eq!(t.value(0, "MANAGED_ELEMENT"), Some("ERBS001"));
    assert_eq!(t.value(1, "pmRrcConnEstabSucc"), None);
    assert_eq!(t.value(1, "SUSPECT"), Some("true"));

    let s = table(&tables, "PM_1542");
    assert_eq!(s.rows.len(), 2);
    assert_eq!(s.value(0, "c1"), Some("1"));
    assert_eq!(s.value(1, "c3"), Some("6"));
    assert_eq!(s.value(1, "MEAS_OBJ_LDN"), Some("Cell=2"));
    assert_eq!(s.value(0, "MANAGED_ELEMENT"), Some("NODE2"));
}

#[test]
fn every_parser_is_registered_and_inspectable() {
    let reg = ParserRegistry::new();
    assert_eq!(reg.formats().len(), 7);
    for f in VendorFormat::ALL {
        let p = reg.parser(f).expect("registered");
        assert_eq!(p.format(), f);
    }
    let dir = tempfile::tempdir().unwrap();
    let f = write(dir.path(), "bulkcm.xml", BULKCM);
    let report = reg
        .inspect(&[f], VendorFormat::Auto, &new_cancel_token())
        .unwrap();
    assert_eq!(report.detected_format, Some(VendorFormat::EricssonBulkCm));
    let cells = report
        .mos
        .iter()
        .find(|m| m.mo_name == "EUtranCellFDD")
        .unwrap();
    assert_eq!(cells.instance_count, 2);
    assert!(cells.attributes.contains(&"earfcndl".to_string()));
    assert_eq!(
        report.metadata.get("DATETIME").map(String::as_str),
        Some("2026-12-01T10:00:00Z")
    );
}

#[test]
fn telecom_parser_trait_parse_writes_files() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(dir.path(), "RNC01.txt", CFGMML);
    let out = dir.path().join("out");
    let parser = azimuth_parsers::HuaweiCfgMmlParser;
    let req = azimuth_parsers::ParseRequest {
        inputs: vec![f],
        output_dir: Some(out.clone()),
        vendor: VendorFormat::HuaweiCfgMml,
        output: OutputConfig::default(),
    };
    let summary = parser.parse(&req, &|_| {}, &new_cancel_token()).unwrap();
    assert_eq!(summary.total_rows, 6);
    let path = summary
        .mos
        .iter()
        .find(|m| m.mo_name == "UCELLSETUP")
        .and_then(|m| m.output_path.clone())
        .unwrap();
    assert_eq!(path, out.join("UCELLSETUP.csv"));
    let text = std::fs::read_to_string(path).unwrap();
    assert_eq!(text.lines().count(), 3);
    assert!(text.contains("\"Cell, One\""));
}
