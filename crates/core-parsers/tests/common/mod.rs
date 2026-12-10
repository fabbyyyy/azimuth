//! Shared synthetic fixtures and helpers for integration tests.
#![allow(dead_code)]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use azimuth_parsers::{
    new_cancel_token, MemorySink, MemoryTable, OutputConfig, ParseProgress, ParseRequest,
    ParseSummary, ParserRegistry, VendorFormat,
};

pub const BULKCM: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<bulkCmConfigDataFile xmlns="configData.xsd" xmlns:xn="genericNrm.xsd" xmlns:un="utranNrm.xsd" xmlns:es="EricssonSpecificAttributes.17.28.xsd">
  <fileHeader fileFormatVersion="32.615 V4.5" vendorName="Ericsson"/>
  <configData dnPrefix="">
    <xn:SubNetwork id="ONRM_ROOT_MO">
      <xn:SubNetwork id="RAN01">
        <xn:MeContext id="ERBS001">
          <xn:ManagedElement id="1">
            <xn:attributes>
              <xn:userLabel>ERBS001</xn:userLabel>
              <xn:swVersion>L17A</xn:swVersion>
            </xn:attributes>
            <xn:VsDataContainer id="1">
              <xn:attributes>
                <xn:vsDataType>vsDataManagedElement</xn:vsDataType>
                <xn:vsDataFormatVersion>EricssonSpecificAttributes.17.28</xn:vsDataFormatVersion>
                <es:vsDataManagedElement>
                  <es:managedElementType>RBS</es:managedElementType>
                </es:vsDataManagedElement>
              </xn:attributes>
              <xn:VsDataContainer id="1">
                <xn:attributes>
                  <xn:vsDataType>vsDataENodeBFunction</xn:vsDataType>
                  <xn:vsDataFormatVersion>EricssonSpecificAttributes.17.28</xn:vsDataFormatVersion>
                  <es:vsDataENodeBFunction>
                    <es:eNBId>1001</es:eNBId>
                    <es:eNodeBPlmnId>
                      <es:mcc>214</es:mcc>
                      <es:mnc>7</es:mnc>
                    </es:eNodeBPlmnId>
                  </es:vsDataENodeBFunction>
                </xn:attributes>
                <xn:VsDataContainer id="CELL_A">
                  <xn:attributes>
                    <xn:vsDataType>vsDataEUtranCellFDD</xn:vsDataType>
                    <xn:vsDataFormatVersion>EricssonSpecificAttributes.17.28</xn:vsDataFormatVersion>
                    <es:vsDataEUtranCellFDD>
                      <es:earfcndl>1300</es:earfcndl>
                      <es:userLabel>A &amp; B, sector 1</es:userLabel>
                      <es:activePlmnList>1</es:activePlmnList>
                      <es:activePlmnList>2</es:activePlmnList>
                      <es:additionalPlmnList>
                        <es:mcc>214</es:mcc>
                        <es:mnc>1</es:mnc>
                      </es:additionalPlmnList>
                      <es:additionalPlmnList>
                        <es:mcc>214</es:mcc>
                        <es:mnc>3</es:mnc>
                      </es:additionalPlmnList>
                      <es:emptyParam/>
                    </es:vsDataEUtranCellFDD>
                  </xn:attributes>
                </xn:VsDataContainer>
                <xn:VsDataContainer id="CELL_B">
                  <xn:attributes>
                    <xn:vsDataType>vsDataEUtranCellFDD</xn:vsDataType>
                    <xn:vsDataFormatVersion>EricssonSpecificAttributes.17.28</xn:vsDataFormatVersion>
                    <es:vsDataEUtranCellFDD>
                      <es:earfcndl>1500</es:earfcndl>
                      <es:qRxLevMin>-124</es:qRxLevMin>
                    </es:vsDataEUtranCellFDD>
                  </xn:attributes>
                </xn:VsDataContainer>
              </xn:VsDataContainer>
            </xn:VsDataContainer>
          </xn:ManagedElement>
        </xn:MeContext>
        <xn:MeContext id="RNC01">
          <xn:ManagedElement id="1">
            <un:RncFunction id="1">
              <un:UtranCell id="UC1">
                <un:attributes>
                  <un:userLabel>UC1</un:userLabel>
                  <un:uarfcnDl>10663</un:uarfcnDl>
                </un:attributes>
              </un:UtranCell>
            </un:RncFunction>
          </xn:ManagedElement>
        </xn:MeContext>
      </xn:SubNetwork>
    </xn:SubNetwork>
  </configData>
  <fileFooter dateTime="2026-12-01T10:00:00Z"/>
</bulkCmConfigDataFile>
"#;

pub const CFGMML: &str = r#"//Export start time: 2026-12-01 08:00:00
//For BAM version: BSC6910V100R024
//OMU IP: 10.1.1.1
//System BSCID: 7
//MBSC Mode: UO

SET SYS:SYSDESC="RNC; North", SYSOBJECTID="1.3.6";
ADD UCELLSETUP:CELLID=1, CELLNAME="Cell, One", PSCRAMBCODE=10, CELLHOSWITCH=HO_A-1&HO_B-0;
ADD UCELLSETUP:CELLID=2,
    CELLNAME="Cell Two",
    PSCRAMBCODE=11, CELLHOSWITCH=HO_A-0&HO_B-1&HO_C-1, NEWPARAM=5;
MOD UCELL:CELLID=1, MAXTXPOWER=430;
ACT UCELL:CELLID=1;
BLK UCELL:CELLID=2;
RMV UCELL:CELLID=3;
"#;

pub const GEXPORT_NAME: &str = "GExport_RNC01_10.1.1.1_20261201083000.xml";

pub const GEXPORT: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<bulkCmConfigDataFile>
<fileHeader fileFormatVersion="1.0" vendorName="Huawei"/>
<configData>
<class name="BSC6900UMTSFunction">
<object technique="WCDMA" vendor="HUAWEI" version="BSC6900V900R017">
<!-- ACTSTATUS: 0=DEACTIVATED, 1=ACTIVATED -->
<class name="UCELL_BSC6900UMTS">
<object>
<parameter name="CELLID" value="1"/>
<parameter name="CELLNAME" value="Cell &amp; 1"/>
<parameter name="ACTSTATUS" value="1"/>
<parameter name="CELLHOSWITCH" value="A-1&amp;B-0"/>
<parameter name="BANDIND" value="0"/><!-- Band1 -->
</object>
<object>
<parameter name="CELLID" value="2"/>
<attr name="CELLNAME">Cell 2</attr>
<parameter name="ACTSTATUS" value="0"/>
</object>
</class>
</object>
</class>
</configData>
</bulkCmConfigDataFile>
"#;

pub const RAML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE raml SYSTEM 'raml20.dtd'>
<raml version="2.0" xmlns="raml20.xsd">
<cmData type="actual" scope="all">
<header><log dateTime="2026-12-01T09:00:00" action="created" appInfo="PlanExporter"/></header>
<managedObject class="WCEL" version="RN8.0" distName="PLMN-PLMN/RNC-1/WBTS-1/WCEL-1" id="101">
<p name="name">Cell-1</p>
<p name="UARFCN">10663</p>
<list name="URAId"><p>1</p><p>2</p></list>
<list name="ADJ"><item><p name="target">A</p><p name="offset">1</p></item><item><p name="target">B</p><p name="offset">2</p></item></list>
</managedObject>
<managedObject class="WBTS" version="RN8.0" distName="PLMN-PLMN/RNC-1/WBTS-1" id="100">
<p name="name">BTS-1</p>
</managedObject>
</cmData>
</raml>
"#;

pub const ZTE_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<bulkCmConfigDataFile vendor="ZTE">
<fileHeader vendorName="ZTE" dateTime="2026-12-01T07:00:00"/>
<configData>
<MeLocalDn>SubNetwork=1,ManagedElement=100</MeLocalDn>
<mo className="EUtranCellFDD" ldn="ENBFunction=1,EUtranCellFDD=1">
  <attr name="cellLocalId">1</attr>
  <attr name="userLabel">Cell 1</attr>
  <attr name="plmnList">460-00</attr>
  <attr name="plmnList">460-01</attr>
  <mo className="CellRelation" ldn="ENBFunction=1,EUtranCellFDD=1,CellRelation=1">
    <attr name="target">2</attr>
  </mo>
</mo>
<mo className="EUtranCellFDD" ldn="ENBFunction=1,EUtranCellFDD=2">
  <attr name="cellLocalId">2</attr>
  <pci>7</pci>
</mo>
</configData>
</bulkCmConfigDataFile>
"#;

pub const ZTE_NBI: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<DataFile>
<Objects>
<ObjectType>GsmCell</ObjectType>
<FieldName><N i="1">CI</N><N i="2">LAC</N></FieldName>
<FieldValue>
<Cm Dn="BSC=1,Cell=10"><V i="1">10</V><V i="2">100</V></Cm>
<Cm Dn="BSC=1,Cell=11"><V i="1">11</V><V i="2">100</V></Cm>
</FieldValue>
</Objects>
</DataFile>
"#;

pub const CNAI: &str = r#".domain RNW
.set subnetwork ONRM_ROOT
.set bsc BSC01
site SITE1
    lat 40.1
cell CELL01
    bspwr 47
    cgi 214-07-1000-11
    nbr CELL02
    nbr CELL03
channel_group 0
    hop ON
cell CELL02
    bspwr 45
"#;

pub const PM_INDEXED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<measCollecFile xmlns="http://www.3gpp.org/ftp/specs/archive/32_series/32.435#measCollec">
<fileHeader fileFormatVersion="32.435 V10.0" vendorName="Ericsson">
<fileSender elementType="ERBS"/>
<measCollec beginTime="2026-12-01T10:00:00+00:00"/>
</fileHeader>
<measData>
<managedElement localDn="ERBS001" swVersion="L17A"/>
<measInfo measInfoId="PM=1,PmGroup=EUtranCellFDD">
<job jobId="1"/>
<granPeriod duration="PT900S" endTime="2026-12-01T10:15:00+00:00"/>
<repPeriod duration="PT900S"/>
<measType p="1">pmRrcConnEstabSucc</measType>
<measType p="2">pmRrcConnEstabAtt</measType>
<measValue measObjLdn="ManagedElement=1,ENodeBFunction=1,EUtranCellFDD=C1">
<r p="1">95</r>
<r p="2">100</r>
</measValue>
<measValue measObjLdn="ManagedElement=1,ENodeBFunction=1,EUtranCellFDD=C2">
<r p="2">50</r>
<suspect>true</suspect>
</measValue>
</measInfo>
</measData>
<fileFooter><measCollec endTime="2026-12-01T10:15:00+00:00"/></fileFooter>
</measCollecFile>
"#;

pub const PM_SPACED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<measCollecFile>
<fileHeader fileFormatVersion="32.435 V10.0"><measCollec beginTime="2026-12-01T11:00:00Z"/></fileHeader>
<measData>
<managedElement userLabel="NODE2"/>
<measInfo measInfoId="1542">
<granPeriod duration="PT900S" endTime="2026-12-01T11:15:00Z"/>
<measTypes>c1 c2 c3</measTypes>
<measValue measObjLdn="Cell=1"><measResults>1 2 3</measResults></measValue>
<measValue measObjLdn="Cell=2"><measResults>4 5 6</measResults></measValue>
</measInfo>
</measData>
</measCollecFile>
"#;

pub fn write(dir: &Path, name: &str, content: &str) -> PathBuf {
    let p = dir.join(name);
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(&p, content).unwrap();
    p
}

pub fn gzip_bytes(content: &[u8]) -> Vec<u8> {
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(content).unwrap();
    enc.finish().unwrap()
}

pub fn write_gz(dir: &Path, name: &str, content: &[u8]) -> PathBuf {
    let p = dir.join(name);
    fs::write(&p, gzip_bytes(content)).unwrap();
    p
}

/// Write a zip archive with `(entry name, bytes)` members.
pub fn write_zip(path: &Path, entries: &[(&str, Vec<u8>)]) -> PathBuf {
    let f = fs::File::create(path).unwrap();
    let mut z = zip::ZipWriter::new(f);
    let opts = zip::write::SimpleFileOptions::default();
    for (name, data) in entries {
        z.start_file(*name, opts).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap();
    path.to_path_buf()
}

pub fn zip_bytes(entries: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    for (name, data) in entries {
        z.start_file(*name, opts).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap().into_inner()
}

/// Write a 7z archive with `(entry name, bytes)` members.
pub fn write_7z(path: &Path, entries: &[(&str, Vec<u8>)]) -> PathBuf {
    let f = fs::File::create(path).unwrap();
    let mut w = sevenz_rust2::ArchiveWriter::new(f).unwrap();
    for (name, data) in entries {
        w.push_archive_entry(
            sevenz_rust2::ArchiveEntry::new_file(name),
            Some(std::io::Cursor::new(data.clone())),
        )
        .unwrap();
    }
    w.finish().unwrap();
    path.to_path_buf()
}

/// Parse into memory through the registry.
pub fn parse_mem(
    inputs: Vec<PathBuf>,
    vendor: VendorFormat,
    output: OutputConfig,
) -> (ParseSummary, Vec<MemoryTable>) {
    let mut sink = MemorySink::new();
    let req = ParseRequest {
        inputs,
        output_dir: None,
        vendor,
        output,
    };
    let summary = ParserRegistry::new()
        .parse_with_sink(&req, &mut sink, &|_: ParseProgress| {}, &new_cancel_token())
        .expect("parse should succeed");
    assert!(sink.is_finished());
    (summary, sink.into_tables())
}

pub fn table<'a>(tables: &'a [MemoryTable], name: &str) -> &'a MemoryTable {
    tables.iter().find(|t| t.name == name).unwrap_or_else(|| {
        panic!(
            "table {name} not found; have {:?}",
            tables.iter().map(|t| &t.name).collect::<Vec<_>>()
        )
    })
}

/// Parse to files in `out` through the registry.
pub fn parse_files(
    inputs: Vec<PathBuf>,
    vendor: VendorFormat,
    out: &Path,
    output: OutputConfig,
) -> ParseSummary {
    let req = ParseRequest {
        inputs,
        output_dir: Some(out.to_path_buf()),
        vendor,
        output,
    };
    ParserRegistry::new()
        .parse(&req, &|_: ParseProgress| {}, &new_cancel_token())
        .expect("parse should succeed")
}
