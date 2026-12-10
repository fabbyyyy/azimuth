//! Huawei GExport XML.
//!
//! ```xml
//! <class name="BSC6900UMTSFunction">
//!   <object technique="WCDMA" vendor="HUAWEI" version="V900R017">
//!     <class name="UCELL_BSC6900UMTS">
//!       <object>
//!         <parameter name="CELLID" value="1"/>  <!-- optional label -->
//!         <attr name="CELLNAME">Cell 1</attr>
//! ```
//!
//! - Each `<object>` with parameters becomes a row in the table named after
//!   its (upper-cased) enclosing class (Boda convention).
//! - Metadata columns: `FILENAME`, `DATETIME` (from the file name, e.g.
//!   `GExport_RNC1_10.1.1.1_20260101000000.xml`), `NE_TECHNOLOGY`,
//!   `NE_VENDOR`, `NE_VERSION` (first-level object) and `NE_TYPE`
//!   (first-level class name or `spec:syndata FunctionType`).
//! - Comment-based enum resolution: a comment directly following a
//!   `<parameter>` (`<!-- ACTIVATED -->`) or a dictionary comment
//!   (`<!-- ACTSTATUS: 0=DEACTIVATED, 1=ACTIVATED -->`) adds a
//!   `<PARAM>_LABEL` column with the human-readable value.
//! - With `separate_switches`, `A-1&B-0` values are split into columns.

use std::collections::HashMap;

use quick_xml::events::BytesStart;

use super::{attribute, attribute_any, run_xml, FieldBuf, XmlHandler};
use crate::driver::{impl_telecom_parser, util::datetime_from_file_name, FormatScanner, ScanCtx};
use crate::error::ParserError;
use crate::vendor::VendorFormat;

/// Streaming Huawei GExport parser.
#[derive(Debug, Clone, Copy, Default)]
pub struct HuaweiGExportParser;

const META: [&str; 6] = [
    "FILENAME",
    "DATETIME",
    "NE_TECHNOLOGY",
    "NE_VENDOR",
    "NE_VERSION",
    "NE_TYPE",
];

impl FormatScanner for HuaweiGExportParser {
    fn format(&self) -> VendorFormat {
        VendorFormat::HuaweiGExport
    }

    fn meta_columns(&self) -> &'static [&'static str] {
        &META
    }

    fn scan(&self, ctx: &mut ScanCtx<'_>) -> Result<(), ParserError> {
        let dt = datetime_from_file_name(ctx.file_name()).unwrap_or_default();
        ctx.set_meta("DATETIME", dt);
        let mut h = GExportHandler::default();
        run_xml(ctx, &mut h)
    }
}

impl_telecom_parser!(HuaweiGExportParser);

#[derive(Debug, Default)]
struct ObjState {
    class: String,
    fields: FieldBuf,
}

#[derive(Debug, Default)]
struct GExportHandler {
    classes: Vec<String>,
    objects: Vec<ObjState>,
    capture: Option<String>,
    text: String,
    last_param: Option<String>,
    enums: HashMap<String, HashMap<String, String>>,
}

impl GExportHandler {
    fn add_param(&mut self, name: String, value: String, ctx: &ScanCtx<'_>) {
        let sep = ctx.list_separator().to_string();
        let switches = ctx.config.separate_switches;
        let label = self
            .enums
            .get(&name)
            .and_then(|m| m.get(value.trim()))
            .cloned();
        if let Some(obj) = self.objects.last_mut() {
            obj.fields.push_param(name.clone(), value, &sep, switches);
            if let Some(l) = label {
                obj.fields.set(format!("{name}_LABEL"), l);
            }
        }
        self.last_param = Some(name);
    }
}

/// Parse `NAME: 0=A, 1=B` dictionary comments.
fn parse_enum_comment(text: &str) -> Option<(String, HashMap<String, String>)> {
    let (name, rest) = text.split_once(':')?;
    let name = name.trim();
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let mut map = HashMap::new();
    for part in rest.split([',', ';']) {
        let (k, v) = part.split_once('=')?;
        let (k, v) = (k.trim(), v.trim());
        if k.is_empty() || v.is_empty() {
            return None;
        }
        map.insert(k.to_string(), v.to_string());
    }
    (!map.is_empty()).then(|| (name.to_ascii_uppercase(), map))
}

impl XmlHandler for GExportHandler {
    fn start(
        &mut self,
        e: &BytesStart<'_>,
        local: &str,
        ctx: &mut ScanCtx<'_>,
    ) -> Result<(), ParserError> {
        if local != "parameter" {
            self.last_param = None;
        }
        match local {
            "syndata" => {
                if let Some(t) = attribute_any(e, &["FunctionType"]) {
                    if !ctx.meta.contains_key("NE_TYPE") {
                        ctx.set_meta("NE_TYPE", t);
                    }
                }
                if let Some(v) = attribute_any(e, &["productversion", "version"]) {
                    if !ctx.meta.contains_key("NE_VERSION") {
                        ctx.set_meta("NE_VERSION", v);
                    }
                }
            }
            "class" => {
                let name = attribute(e, "name").unwrap_or_default();
                if self.classes.is_empty() && !ctx.meta.contains_key("NE_TYPE") && !name.is_empty()
                {
                    ctx.set_meta("NE_TYPE", name.clone());
                }
                self.classes.push(name.to_ascii_uppercase());
            }
            "object" => {
                if self.objects.is_empty() {
                    for (attr, key) in [
                        ("technique", "NE_TECHNOLOGY"),
                        ("vendor", "NE_VENDOR"),
                        ("version", "NE_VERSION"),
                    ] {
                        if let Some(v) = attribute(e, attr) {
                            ctx.set_meta(key, v);
                        }
                    }
                }
                self.objects.push(ObjState {
                    class: self
                        .classes
                        .last()
                        .cloned()
                        .unwrap_or_else(|| "OBJECT".into()),
                    fields: FieldBuf::new(),
                });
            }
            "parameter" => {
                let name = attribute(e, "name")
                    .unwrap_or_default()
                    .to_ascii_uppercase();
                if name.is_empty() {
                    return Ok(());
                }
                match attribute(e, "value") {
                    Some(v) => {
                        self.add_param(name, v, ctx);
                        self.capture = None;
                    }
                    None => {
                        self.capture = Some(name);
                        self.text.clear();
                    }
                }
            }
            "attr" => {
                if let Some(name) = attribute(e, "name") {
                    self.capture = Some(name.to_ascii_uppercase());
                    self.text.clear();
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn end(&mut self, local: &str, ctx: &mut ScanCtx<'_>) -> Result<(), ParserError> {
        match local {
            "parameter" | "attr" => {
                if let Some(name) = self.capture.take() {
                    let v = self.text.trim().to_string();
                    self.text.clear();
                    self.add_param(name, v, ctx);
                }
            }
            "object" => {
                if let Some(obj) = self.objects.pop() {
                    if !obj.fields.is_empty() && ctx.wants(&obj.class) {
                        let mut fields = Vec::with_capacity(obj.fields.len() + META.len());
                        fields.push(("FILENAME".to_string(), ctx.file_name().to_string()));
                        for m in &META[1..] {
                            fields.push((m.to_string(), ctx.meta_value(m)));
                        }
                        fields.extend(obj.fields.into_vec());
                        ctx.emit(&obj.class, fields)?;
                    } else if !obj.fields.is_empty() {
                        ctx.rows += 1;
                    }
                }
                self.last_param = None;
            }
            "class" => {
                self.classes.pop();
                self.last_param = None;
            }
            _ => {}
        }
        Ok(())
    }

    fn text(&mut self, text: &str) {
        if self.capture.is_some() {
            self.text.push_str(text);
        }
    }

    fn comment(&mut self, text: &str, _ctx: &mut ScanCtx<'_>) {
        let t = text.trim();
        if t.is_empty() {
            return;
        }
        if let Some((name, map)) = parse_enum_comment(t) {
            self.enums.insert(name, map);
            return;
        }
        if let Some(p) = self.last_param.take() {
            if t.len() <= 200 && !t.contains('\n') {
                if let Some(obj) = self.objects.last_mut() {
                    let key = format!("{p}_LABEL");
                    if !obj.fields.contains(&key) {
                        obj.fields.set(key, t.to_string());
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enum_comments() {
        let (n, m) = parse_enum_comment("ACTSTATUS: 0=DEACTIVATED, 1=ACTIVATED").unwrap();
        assert_eq!(n, "ACTSTATUS");
        assert_eq!(m["1"], "ACTIVATED");
        assert!(parse_enum_comment("just a note").is_none());
        assert!(parse_enum_comment("Generated: 2026-01-01").is_none());
    }
}
