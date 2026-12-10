//! 3GPP TS 32.435 `measCollec` PM XML (multi-vendor).
//!
//! ```xml
//! <measCollecFile>
//!   <fileHeader><measCollec beginTime="2026-01-01T00:00:00Z"/></fileHeader>
//!   <measData><managedElement localDn="ME1"/>
//!     <measInfo measInfoId="PM=1,PmGroup=EUtranCellFDD">
//!       <granPeriod duration="PT900S" endTime="2026-01-01T00:15:00Z"/>
//!       <measType p="1">pmA</measType>         <!-- or <measTypes>pmA pmB</measTypes> -->
//!       <measValue measObjLdn="ManagedElement=1,EUtranCellFDD=C1">
//!         <r p="1">42</r>                       <!-- or <measResults>42 7</measResults> -->
//! ```
//!
//! Each `measInfo` becomes a tidy table named after its `measInfoId` (the
//! value after the last `=`, or `PM_<id>` for numeric ids) with `FILENAME`,
//! `BEGIN_TIME`, `END_TIME`, `DURATION`, `MEAS_OBJ_LDN`, `MANAGED_ELEMENT`,
//! one column per counter and `SUSPECT` when present.

use std::collections::HashMap;

use quick_xml::events::BytesStart;

use super::{attribute, run_xml, FieldBuf, XmlHandler};
use crate::driver::{impl_telecom_parser, FormatScanner, ScanCtx};
use crate::error::ParserError;
use crate::vendor::VendorFormat;

/// Streaming 3GPP measCollec parser.
#[derive(Debug, Clone, Copy, Default)]
pub struct PmMeasCollecParser;

impl FormatScanner for PmMeasCollecParser {
    fn format(&self) -> VendorFormat {
        VendorFormat::PmMeasCollec
    }

    fn meta_columns(&self) -> &'static [&'static str] {
        &["FILENAME"]
    }

    fn key_columns(&self) -> &'static [&'static str] {
        &[
            "BEGIN_TIME",
            "END_TIME",
            "DURATION",
            "MEAS_OBJ_LDN",
            "MANAGED_ELEMENT",
        ]
    }

    fn scan(&self, ctx: &mut ScanCtx<'_>) -> Result<(), ParserError> {
        let mut h = PmHandler::default();
        run_xml(ctx, &mut h)
    }
}

impl_telecom_parser!(PmMeasCollecParser);

/// Table name for a `measInfoId`.
pub fn meas_info_table_name(meas_info_id: &str) -> String {
    let id = meas_info_id.trim();
    let base = id.rsplit('=').next().unwrap_or(id).trim();
    let base = if base.is_empty() { id } else { base };
    if base.is_empty() {
        return "PM".into();
    }
    if base.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("PM_{base}")
    } else {
        base.to_string()
    }
}

#[derive(Debug, Default)]
struct InfoState {
    id: Option<String>,
    end_time: String,
    duration: String,
    types: Vec<String>,
    by_p: HashMap<String, String>,
}

impl InfoState {
    fn table(&self) -> String {
        match &self.id {
            Some(id) if !id.trim().is_empty() => meas_info_table_name(id),
            _ => format!(
                "PM_{}",
                self.types.first().map(String::as_str).unwrap_or("UNNAMED")
            ),
        }
    }

    fn counter_name(&self, p: Option<&str>, position: usize) -> String {
        if let Some(p) = p {
            if let Some(n) = self.by_p.get(p) {
                return n.clone();
            }
            return format!("C{p}");
        }
        self.types
            .get(position)
            .cloned()
            .unwrap_or_else(|| format!("C{}", position + 1))
    }
}

#[derive(Debug, Default)]
struct ValueState {
    ldn: String,
    counters: FieldBuf,
    position: usize,
    suspect: Option<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
enum Capture {
    #[default]
    None,
    MeasType(Option<String>),
    MeasTypes,
    R(Option<String>),
    MeasResults,
    Suspect,
}

#[derive(Debug, Default)]
struct PmHandler {
    begin_time: String,
    managed_element: String,
    info: Option<InfoState>,
    value: Option<ValueState>,
    capture: Capture,
    text: String,
    in_footer: bool,
}

impl XmlHandler for PmHandler {
    fn start(
        &mut self,
        e: &BytesStart<'_>,
        local: &str,
        ctx: &mut ScanCtx<'_>,
    ) -> Result<(), ParserError> {
        match local {
            "fileFooter" => self.in_footer = true,
            "measCollec" if !self.in_footer => {
                if let Some(b) = attribute(e, "beginTime") {
                    self.begin_time = b;
                    ctx.set_meta("BEGIN_TIME", self.begin_time.clone());
                }
            }
            "managedElement" => {
                self.managed_element = attribute(e, "localDn")
                    .filter(|s| !s.is_empty())
                    .or_else(|| attribute(e, "userLabel"))
                    .unwrap_or_default();
            }
            "measInfo" => {
                self.info = Some(InfoState {
                    id: attribute(e, "measInfoId"),
                    ..Default::default()
                });
            }
            "granPeriod" => {
                if let Some(info) = self.info.as_mut() {
                    info.duration = attribute(e, "duration").unwrap_or_default();
                    info.end_time = attribute(e, "endTime").unwrap_or_default();
                }
            }
            "measType" => {
                self.capture = Capture::MeasType(attribute(e, "p"));
                self.text.clear();
            }
            "measTypes" => {
                self.capture = Capture::MeasTypes;
                self.text.clear();
            }
            "measValue" => {
                self.value = Some(ValueState {
                    ldn: attribute(e, "measObjLdn").unwrap_or_default(),
                    ..Default::default()
                });
            }
            "r" => {
                self.capture = Capture::R(attribute(e, "p"));
                self.text.clear();
            }
            "measResults" => {
                self.capture = Capture::MeasResults;
                self.text.clear();
            }
            "suspect" => {
                self.capture = Capture::Suspect;
                self.text.clear();
            }
            _ => {}
        }
        Ok(())
    }

    fn end(&mut self, local: &str, ctx: &mut ScanCtx<'_>) -> Result<(), ParserError> {
        let sep = ctx.list_separator().to_string();
        match local {
            "fileFooter" => self.in_footer = false,
            "measType" => {
                if let (Capture::MeasType(p), Some(info)) =
                    (std::mem::take(&mut self.capture), self.info.as_mut())
                {
                    let name = self.text.trim().to_string();
                    let p = p.unwrap_or_else(|| (info.types.len() + 1).to_string());
                    info.by_p.insert(p, name.clone());
                    info.types.push(name);
                }
            }
            "measTypes" => {
                self.capture = Capture::None;
                if let Some(info) = self.info.as_mut() {
                    for name in self.text.split_whitespace() {
                        let p = (info.types.len() + 1).to_string();
                        info.by_p.insert(p, name.to_string());
                        info.types.push(name.to_string());
                    }
                }
            }
            "r" => {
                if let (Capture::R(p), Some(info), Some(val)) = (
                    std::mem::take(&mut self.capture),
                    self.info.as_ref(),
                    self.value.as_mut(),
                ) {
                    let name = info.counter_name(p.as_deref(), val.position);
                    val.position += 1;
                    val.counters.push_join(name, self.text.trim(), &sep);
                }
            }
            "measResults" => {
                self.capture = Capture::None;
                if let (Some(info), Some(val)) = (self.info.as_ref(), self.value.as_mut()) {
                    for v in self.text.split_whitespace() {
                        let name = info.counter_name(None, val.position);
                        val.position += 1;
                        val.counters.push_join(name, v, &sep);
                    }
                }
            }
            "suspect" => {
                self.capture = Capture::None;
                if let Some(val) = self.value.as_mut() {
                    val.suspect = Some(self.text.trim().to_string());
                }
            }
            "measValue" => {
                if let (Some(info), Some(val)) = (self.info.as_ref(), self.value.take()) {
                    let table = info.table();
                    if ctx.wants(&table) {
                        let mut fields = Vec::with_capacity(val.counters.len() + 7);
                        fields.push(("FILENAME".to_string(), ctx.file_name().to_string()));
                        fields.push(("BEGIN_TIME".to_string(), self.begin_time.clone()));
                        fields.push(("END_TIME".to_string(), info.end_time.clone()));
                        fields.push(("DURATION".to_string(), info.duration.clone()));
                        fields.push(("MEAS_OBJ_LDN".to_string(), val.ldn));
                        if !self.managed_element.is_empty() {
                            fields.push((
                                "MANAGED_ELEMENT".to_string(),
                                self.managed_element.clone(),
                            ));
                        }
                        fields.extend(val.counters.into_vec());
                        if let Some(s) = val.suspect {
                            fields.push(("SUSPECT".to_string(), s));
                        }
                        ctx.emit(&table, fields)?;
                    }
                }
            }
            "measInfo" => self.info = None,
            _ => {}
        }
        Ok(())
    }

    fn text(&mut self, text: &str) {
        if self.capture != Capture::None {
            self.text.push_str(text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_names() {
        assert_eq!(
            meas_info_table_name("PM=1,PmGroup=EUtranCellFDD"),
            "EUtranCellFDD"
        );
        assert_eq!(meas_info_table_name("1234"), "PM_1234");
        assert_eq!(meas_info_table_name("CellStats"), "CellStats");
    }
}
