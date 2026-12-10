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
//! are joined across items.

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
    list: Option<String>,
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
            "list" => self.list = attribute(e, "name"),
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
                let key = match (&self.list, self.p_name.take()) {
                    (Some(l), Some(n)) => format!("{l}_{n}"),
                    (Some(l), None) => l.clone(),
                    (None, Some(n)) => n,
                    (None, None) => return Ok(()),
                };
                let sep = ctx.list_separator().to_string();
                if let Some((_, f)) = self.mo.as_mut() {
                    f.push_join(key, value, &sep);
                }
            }
            "list" => self.list = None,
            "managedObject" => {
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
