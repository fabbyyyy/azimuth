//! Ericsson 3GPP BulkCM XML (`bulkCmConfigDataFile`).
//!
//! Semantics (aligned with the Boda BulkCM parser):
//! - MO elements (`xn:SubNetwork`, `xn:MeContext`, `xn:ManagedElement`,
//!   `un:UtranCell`, ...) form a parent hierarchy. Every row carries the XML
//!   attributes of all ancestors as `<Parent>_<attr>` columns
//!   (`SubNetwork_id`, `SubNetwork_2_id` for a repeated tag, `MeContext_id`,
//!   ...), plus a `DN` column (`SubNetwork=A,MeContext=B,...`).
//! - `xn:VsDataContainer` blocks produce one row in the table named after the
//!   `vsDataType` without its `vsData` prefix (`vsDataEUtranCellFDD` →
//!   `EUtranCellFDD`); the container is labelled by that type in descendants'
//!   parent columns (`EUtranCellFDD_id`).
//! - 3GPP MOs with `<xn:attributes>` produce rows in their own table, unless a
//!   nested vendor container of the same type absorbs them (the 3GPP
//!   attributes are then merged into the vendor row).
//! - Nested struct parameters are flattened as `parent_child`; repeated
//!   (multi-valued) elements are joined with `list_separator`.
//! - `DATETIME` comes from `<fileFooter dateTime="...">` (found in pass 1).

use quick_xml::events::BytesStart;

use super::{attribute, attributes, run_xml, strip_vs_data, FieldBuf, XmlHandler};
use crate::driver::{impl_telecom_parser, FormatScanner, ScanCtx};
use crate::error::ParserError;
use crate::vendor::VendorFormat;

/// Streaming Ericsson BulkCM parser.
#[derive(Debug, Clone, Copy, Default)]
pub struct EricssonBulkCmParser;

impl FormatScanner for EricssonBulkCmParser {
    fn format(&self) -> VendorFormat {
        VendorFormat::EricssonBulkCm
    }

    fn meta_columns(&self) -> &'static [&'static str] {
        &["FILENAME", "DATETIME"]
    }

    fn key_columns(&self) -> &'static [&'static str] {
        &["DN"]
    }

    fn is_key_column(&self, name: &str) -> bool {
        name.ends_with("_id")
    }

    fn scan(&self, ctx: &mut ScanCtx<'_>) -> Result<(), ParserError> {
        let mut h = BulkCmHandler::default();
        run_xml(ctx, &mut h)
    }
}

impl_telecom_parser!(EricssonBulkCmParser);

#[derive(Debug, Default)]
struct Frame {
    tag: String,
    /// Column prefix / DN class (`SubNetwork_2`, `EUtranCellFDD`, ...).
    label: String,
    /// DN class name (tag or vendor type, without repetition suffix).
    dn_class: String,
    attrs: Vec<(String, String)>,
    container: bool,
    tgpp: FieldBuf,
    has_attributes: bool,
    consumed: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
enum Capture {
    #[default]
    None,
    VsType,
    Ignore,
}

#[derive(Debug, Default)]
struct BulkCmHandler {
    stack: Vec<Frame>,
    attrs_owner: Option<usize>,
    path: Vec<String>,
    has_child: Vec<bool>,
    vs_block: Option<String>,
    vs_fields: FieldBuf,
    capture: Capture,
    text: String,
    dn_prefix: String,
    in_header: usize,
}

impl BulkCmHandler {
    fn parent_fields(&self, upto: usize, ctx: &ScanCtx<'_>) -> FieldBuf {
        let mut f = FieldBuf::new();
        f.set("FILENAME", ctx.file_name());
        f.set("DATETIME", ctx.meta_value("DATETIME"));
        let mut dn = String::new();
        if !self.dn_prefix.is_empty() {
            dn.push_str(&self.dn_prefix);
        }
        for (i, frame) in self.stack[..=upto].iter().enumerate() {
            // A vendor container extending its same-named 3GPP parent
            // (`ManagedElement` > `vsDataManagedElement`) is the same MO.
            if frame.container
                && i > 0
                && !self.stack[i - 1].container
                && self.stack[i - 1].dn_class == frame.dn_class
            {
                continue;
            }
            for (k, v) in &frame.attrs {
                f.set(format!("{}_{}", frame.label, k), v.clone());
            }
            if let Some((_, id)) = frame.attrs.iter().find(|(k, _)| k == "id") {
                if !dn.is_empty() {
                    dn.push(',');
                }
                dn.push_str(&frame.dn_class);
                dn.push('=');
                dn.push_str(id);
            }
        }
        f.set("DN", dn);
        f
    }

    fn emit_vendor(&mut self, owner: usize, ctx: &mut ScanCtx<'_>) -> Result<(), ParserError> {
        let mo = self.stack[owner].label.clone();
        // Absorb the 3GPP attributes of the nearest same-named 3GPP ancestor.
        let absorbed = self.stack[..owner]
            .iter()
            .rposition(|f| !f.container && f.tag == mo && f.has_attributes);
        if let Some(j) = absorbed {
            self.stack[j].consumed = true;
        }
        if !ctx.wants(&mo) {
            return Ok(());
        }
        let mut fields = self.parent_fields(owner, ctx);
        for (k, v) in self.vs_fields.iter() {
            fields.set(k.clone(), v.clone());
        }
        if let Some(j) = absorbed {
            for (k, v) in self.stack[j].tgpp.iter() {
                if !fields.contains(k) {
                    fields.set(k.clone(), v.clone());
                }
            }
        }
        ctx.emit(&mo, fields.into_vec())
    }

    fn emit_3gpp(&mut self, idx: usize, ctx: &mut ScanCtx<'_>) -> Result<(), ParserError> {
        let mo = self.stack[idx].tag.clone();
        if !ctx.wants(&mo) {
            return Ok(());
        }
        let mut fields = self.parent_fields(idx, ctx);
        for (k, v) in self.stack[idx].tgpp.iter() {
            fields.set(k.clone(), v.clone());
        }
        ctx.emit(&mo, fields.into_vec())
    }
}

impl XmlHandler for BulkCmHandler {
    fn start(
        &mut self,
        e: &BytesStart<'_>,
        local: &str,
        ctx: &mut ScanCtx<'_>,
    ) -> Result<(), ParserError> {
        if let Some(owner) = self.attrs_owner {
            if self.capture != Capture::None {
                return Ok(());
            }
            let is_container = self.stack[owner].container;
            if is_container && self.path.is_empty() && self.vs_block.is_none() {
                if local == "vsDataType" {
                    self.capture = Capture::VsType;
                    self.text.clear();
                    return Ok(());
                }
                if local == "vsDataFormatVersion" {
                    self.capture = Capture::Ignore;
                    return Ok(());
                }
                if local.starts_with("vsData") {
                    self.vs_block = Some(local.to_string());
                    self.vs_fields.clear();
                    return Ok(());
                }
            }
            if let Some(last) = self.has_child.last_mut() {
                *last = true;
            }
            self.path.push(local.to_string());
            self.has_child.push(false);
            self.text.clear();
            return Ok(());
        }
        match local {
            "attributes" => {
                if let Some(top) = self.stack.len().checked_sub(1) {
                    self.stack[top].has_attributes = true;
                    self.attrs_owner = Some(top);
                    self.path.clear();
                    self.has_child.clear();
                }
            }
            "fileFooter" => {
                if let Some(dt) = attribute(e, "dateTime") {
                    ctx.set_meta("DATETIME", dt);
                }
                self.in_header += 1;
            }
            "fileHeader" => {
                if let Some(v) = attribute(e, "vendorName") {
                    ctx.set_meta("VENDOR", v);
                }
                if let Some(v) = attribute(e, "fileFormatVersion") {
                    ctx.set_meta("FILE_FORMAT_VERSION", v);
                }
                self.in_header += 1;
            }
            "configData" => {
                if let Some(p) = attribute(e, "dnPrefix") {
                    self.dn_prefix = p;
                }
            }
            "bulkCmConfigDataFile" => {}
            _ if self.in_header > 0 => {}
            _ => {
                let container = local.eq_ignore_ascii_case("VsDataContainer");
                let (label, dn_class) = if container {
                    ("VsDataContainer".to_string(), "VsDataContainer".to_string())
                } else {
                    let n = self
                        .stack
                        .iter()
                        .filter(|f| !f.container && f.tag == local)
                        .count();
                    let label = if n == 0 {
                        local.to_string()
                    } else {
                        format!("{local}_{}", n + 1)
                    };
                    (label, local.to_string())
                };
                self.stack.push(Frame {
                    tag: local.to_string(),
                    label,
                    dn_class,
                    attrs: attributes(e),
                    container,
                    ..Default::default()
                });
            }
        }
        Ok(())
    }

    fn end(&mut self, local: &str, ctx: &mut ScanCtx<'_>) -> Result<(), ParserError> {
        if let Some(owner) = self.attrs_owner {
            match self.capture {
                Capture::VsType => {
                    if local == "vsDataType" {
                        let t = self.text.trim().to_string();
                        let label = strip_vs_data(&t).to_string();
                        let f = &mut self.stack[owner];
                        f.dn_class = label.clone();
                        f.label = label;
                        self.capture = Capture::None;
                        self.text.clear();
                    }
                    return Ok(());
                }
                Capture::Ignore => {
                    if local == "vsDataFormatVersion" {
                        self.capture = Capture::None;
                    }
                    return Ok(());
                }
                Capture::None => {}
            }
            if let Some(name) = self.path.pop() {
                let had_child = self.has_child.pop().unwrap_or(false);
                if !had_child {
                    let key = if self.path.is_empty() {
                        name
                    } else {
                        format!("{}_{}", self.path.join("_"), name)
                    };
                    let value = self.text.trim().to_string();
                    self.text.clear();
                    let sep = ctx.list_separator().to_string();
                    if self.vs_block.is_some() {
                        self.vs_fields.push_join(key, value, &sep);
                    } else {
                        self.stack[owner].tgpp.push_join(key, value, &sep);
                    }
                }
                return Ok(());
            }
            if self.vs_block.as_deref() == Some(local) {
                self.emit_vendor(owner, ctx)?;
                self.vs_block = None;
                self.vs_fields.clear();
                return Ok(());
            }
            if local == "attributes" {
                self.attrs_owner = None;
            }
            return Ok(());
        }
        if matches!(local, "fileHeader" | "fileFooter") {
            self.in_header = self.in_header.saturating_sub(1);
            return Ok(());
        }
        if self.stack.last().is_some_and(|f| f.tag == local) {
            let idx = self.stack.len() - 1;
            let f = &self.stack[idx];
            if !f.container && f.has_attributes && !f.consumed {
                self.emit_3gpp(idx, ctx)?;
            }
            self.stack.pop();
        }
        Ok(())
    }

    fn text(&mut self, text: &str) {
        if self.attrs_owner.is_some() {
            self.text.push_str(text);
        }
    }
}
