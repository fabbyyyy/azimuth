//! Nokia RAML 2.0 / 2.1 XML.
//!
//! ```xml
//! <raml version="2.0"><cmData type="actual">
//!   <header><log dateTime="2026-01-01T00:00:00" action="created"/></header>
//!   <managedObject class="WCEL" version="RN8.0" distName="PLMN-PLMN/RNC-1/WBTS-1/WCEL-1" id="42">
//!     <p name="name">Cell 1</p>
//!     <list name="URAId"><p>1</p><p>2</p></list>
//!     <list name="ADJ"><item><p name="a">1</p><p name="b">2</p></item></list>
//! ```
//!
//! Each `managedObject` is a row in the table named after its class (text
//! after the last `:` for namespaced classes) with `MO_CLASS`, `VERSION`,
//! `DISTNAME`, `MO_ID` and all parameters. Simple lists are joined with
//! `list_separator`; item lists produce `<list>_<param>` columns whose values
//! are joined across items. Nested lists join their names with `_`
//! (`<outer>_<inner>_<param>`).

use quick_xml::events::BytesStart;

use super::{attribute, run_xml, FieldBuf, XmlHandler};
use crate::driver::{impl_telecom_parser, FormatScanner, ScanCtx};
use crate::error::ParserError;
use crate::vendor::VendorFormat;

/// Streaming Nokia RAML parser.
#[derive(Debug, Clone, Copy, Default)]
pub struct NokiaRamlParser;

impl FormatScanner for NokiaRamlParser {
    fn format(&self) -> VendorFormat {
        VendorFormat::NokiaRaml
    }

    fn meta_columns(&self) -> &'static [&'static str] {
        &["FILENAME", "DATETIME"]
    }

    fn key_columns(&self) -> &'static [&'static str] {
        &["DISTNAME", "MO_CLASS", "VERSION"]
    }

    fn scan(&self, ctx: &mut ScanCtx<'_>) -> Result<(), ParserError> {
        let mut h = RamlHandler::default();
        run_xml(ctx, &mut h)
    }
}

impl_telecom_parser!(NokiaRamlParser);

#[derive(Debug, Default)]
struct RamlHandler {
    mo: Option<(String, FieldBuf)>,
    /// Names of the open `<list>` elements, outermost first (unnamed lists
    /// keep a placeholder so start/end stay balanced).
    list_stack: Vec<String>,
    p_name: Option<String>,
    in_p: bool,
    text: String,
}

impl XmlHandler for RamlHandler {
    fn start(
        &mut self,
        e: &BytesStart<'_>,
        local: &str,
        ctx: &mut ScanCtx<'_>,
    ) -> Result<(), ParserError> {
        match local {
            "log" => {
                if let Some(dt) = attribute(e, "dateTime") {
                    if ctx.meta_value("DATETIME").is_empty() {
                        ctx.set_meta("DATETIME", dt);
                    }
                }
            }
            "managedObject" => {
                let class = attribute(e, "class").unwrap_or_default();
                let mo = class.rsplit(':').next().unwrap_or(&class).to_string();
                let mut f = FieldBuf::new();
                f.set("FILENAME", ctx.file_name());
                f.set("DATETIME", ctx.meta_value("DATETIME"));
                f.set("MO_CLASS", class.clone());
                f.set("VERSION", attribute(e, "version").unwrap_or_default());
                f.set("DISTNAME", attribute(e, "distName").unwrap_or_default());
                if let Some(id) = attribute(e, "id") {
                    f.set("MO_ID", id);
                }
                self.mo = Some((if mo.is_empty() { "UNKNOWN".into() } else { mo }, f));
            }
            "list" => self
                .list_stack
                .push(attribute(e, "name").unwrap_or_default()),
            "p" => {
                self.p_name = attribute(e, "name");
                self.in_p = true;
                self.text.clear();
            }
            _ => {}
        }
        Ok(())
    }

    fn end(&mut self, local: &str, ctx: &mut ScanCtx<'_>) -> Result<(), ParserError> {
        match local {
            "p" => {
                self.in_p = false;
                let value = self.text.trim().to_string();
                self.text.clear();
                let list = self
                    .list_stack
                    .iter()
                    .filter(|n| !n.is_empty())
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join("_");
                let key = match (list.is_empty(), self.p_name.take()) {
                    (false, Some(n)) => format!("{list}_{n}"),
                    (false, None) => list,
                    (true, Some(n)) => n,
                    (true, None) => return Ok(()),
                };
                let sep = ctx.list_separator().to_string();
                if let Some((_, f)) = self.mo.as_mut() {
                    f.push_join(key, value, &sep);
                }
            }
            "list" => {
                self.list_stack.pop();
            }
            "managedObject" => {
                self.list_stack.clear();
                if let Some((mo, f)) = self.mo.take() {
                    ctx.emit(&mo, f.into_vec())?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn text(&mut self, text: &str) {
        if self.in_p {
            self.text.push_str(text);
        }
    }
}
