//! Deterministic synthetic dump generators for benchmarks and large-input tests.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;

/// Write a synthetic Ericsson BulkCM file with `num_sites` MeContexts, each
/// holding an `ENodeBFunction` with `cells_per_site` `EUtranCellFDD`
/// containers (including struct and multi-valued parameters).
///
/// Returns the number of bytes written.
pub fn generate_synthetic_bulkcm(
    path: impl AsRef<Path>,
    num_sites: usize,
    cells_per_site: usize,
) -> io::Result<u64> {
    let file = File::create(path.as_ref())?;
    let mut w = CountingWriter::new(BufWriter::with_capacity(1 << 20, file));
    writeln!(w, r#"<?xml version="1.0" encoding="UTF-8"?>"#)?;
    writeln!(
        w,
        r#"<bulkCmConfigDataFile xmlns="configData.xsd" xmlns:xn="genericNrm.xsd" xmlns:es="EricssonSpecificAttributes.xsd">"#
    )?;
    writeln!(
        w,
        r#"<fileHeader fileFormatVersion="32.615 V4.5" vendorName="Ericsson"/>"#
    )?;
    writeln!(w, r#"<configData dnPrefix="">"#)?;
    writeln!(
        w,
        r#"<xn:SubNetwork id="ONRM_ROOT_MO"><xn:SubNetwork id="LTE_RAN">"#
    )?;
    for s in 0..num_sites {
        let site = format!("SITE{s:05}");
        writeln!(w, r#"<xn:MeContext id="{site}"><xn:ManagedElement id="1">"#)?;
        writeln!(
            w,
            r#"<xn:attributes><xn:userLabel>{site}</xn:userLabel><xn:swVersion>L22.Q4</xn:swVersion></xn:attributes>"#
        )?;
        writeln!(
            w,
            r#"<xn:VsDataContainer id="1"><xn:attributes><xn:vsDataType>vsDataENodeBFunction</xn:vsDataType><xn:vsDataFormatVersion>EricssonSpecificAttributes.22.1</xn:vsDataFormatVersion><es:vsDataENodeBFunction><es:eNBId>{}</es:eNBId><es:eNodeBPlmnId><es:mcc>214</es:mcc><es:mnc>7</es:mnc><es:mncLength>2</es:mncLength></es:eNodeBPlmnId></es:vsDataENodeBFunction></xn:attributes>"#,
            10000 + s
        )?;
        for c in 0..cells_per_site {
            let cell = format!("{site}_{c}");
            writeln!(
                w,
                r#"<xn:VsDataContainer id="{cell}"><xn:attributes><xn:vsDataType>vsDataEUtranCellFDD</xn:vsDataType><xn:vsDataFormatVersion>EricssonSpecificAttributes.22.1</xn:vsDataFormatVersion><es:vsDataEUtranCellFDD><es:cellId>{c}</es:cellId><es:earfcndl>{}</es:earfcndl><es:earfcnul>{}</es:earfcnul><es:physicalLayerCellIdGroup>{}</es:physicalLayerCellIdGroup><es:tac>{}</es:tac><es:administrativeState>UNLOCKED</es:administrativeState><es:userLabel>Cell &amp; {cell}</es:userLabel><es:additionalPlmnList><es:mcc>214</es:mcc><es:mnc>1</es:mnc></es:additionalPlmnList><es:additionalPlmnList><es:mcc>214</es:mcc><es:mnc>3</es:mnc></es:additionalPlmnList><es:activePlmnList>1</es:activePlmnList><es:activePlmnList>2</es:activePlmnList></es:vsDataEUtranCellFDD></xn:attributes></xn:VsDataContainer>"#,
                1300 + (c % 3) * 100,
                19300 + (c % 3) * 100,
                (s * 7 + c) % 168,
                1000 + s % 500
            )?;
        }
        writeln!(w, "</xn:VsDataContainer>")?;
        writeln!(w, "</xn:ManagedElement></xn:MeContext>")?;
    }
    writeln!(w, "</xn:SubNetwork></xn:SubNetwork>")?;
    writeln!(w, "</configData>")?;
    writeln!(w, r#"<fileFooter dateTime="2026-12-01T00:00:00Z"/>"#)?;
    writeln!(w, "</bulkCmConfigDataFile>")?;
    w.flush()?;
    Ok(w.count)
}

/// Write a synthetic Huawei CFGMML script with `num_sites` NodeBs and
/// `cells_per_site` cells each (quotes, switches and multi-verb commands).
///
/// Returns the number of bytes written.
pub fn generate_synthetic_cfgmml(
    path: impl AsRef<Path>,
    num_sites: usize,
    cells_per_site: usize,
) -> io::Result<u64> {
    let file = File::create(path.as_ref())?;
    let mut w = CountingWriter::new(BufWriter::with_capacity(1 << 20, file));
    writeln!(w, "//Export start time: 2026-12-01 00:00:00")?;
    writeln!(w, "//For BAM version: BSC6910V100R024C10")?;
    writeln!(w, "//OMU IP: 10.0.0.1")?;
    writeln!(w, "//System BSCID: 42")?;
    writeln!(w, "//MBSC Mode: UO")?;
    writeln!(w)?;
    writeln!(
        w,
        r#"SET SYS:SYSDESC="Synthetic RNC", SYSOBJECTID="1.3.6";"#
    )?;
    for s in 0..num_sites {
        writeln!(
            w,
            r#"ADD UNODEB:NODEBNAME="NB{s:05}", NODEBID={s}, SRN=0, SN=0, TRANST=IP;"#
        )?;
        for c in 0..cells_per_site {
            let cell = s * cells_per_site + c;
            writeln!(
                w,
                r#"ADD UCELLSETUP:CELLID={cell}, CELLNAME="NB{s:05}_C{c}, sector {c}", PSCRAMBCODE={}, UARFCNDOWNLINK=10663, LAC={}, NODEBNAME="NB{s:05}", CELLHOSWITCH=HO_ALGO_LDR_ALLOW_SHO_SWITCH-1&HO_INTRA_FREQ_RPRT_1D_SWITCH-{}, TCELL=CELL{};"#,
                cell % 512,
                1000 + s % 100,
                cell % 2,
                c
            )?;
            if c == 0 {
                writeln!(w, "MOD UCELL:CELLID={cell},\n    MAXTXPOWER=430;")?;
                writeln!(w, "ACT UCELL:CELLID={cell};")?;
            }
        }
    }
    w.flush()?;
    Ok(w.count)
}

struct CountingWriter<W> {
    inner: W,
    count: u64,
}

impl<W> CountingWriter<W> {
    fn new(inner: W) -> Self {
        Self { inner, count: 0 }
    }
}

impl<W: Write> Write for CountingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.count += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}
