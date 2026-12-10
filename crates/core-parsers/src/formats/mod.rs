//! Streaming vendor parsers.
//!
//! Every parser implements [`TelecomParser`](crate::parser::TelecomParser)
//! through the shared two-pass driver; see each module for format details.

pub mod ericsson_bulkcm;
pub mod ericsson_cnaiv2;
pub mod huawei_cfgmml;
pub mod huawei_gexport;
pub mod nokia_raml;
pub mod pm_meascollec;
pub mod zte_cm;

pub use ericsson_bulkcm::EricssonBulkCmParser;
pub use ericsson_cnaiv2::EricssonCnaiV2Parser;
pub use huawei_cfgmml::HuaweiCfgMmlParser;
pub use huawei_gexport::HuaweiGExportParser;
pub use nokia_raml::NokiaRamlParser;
pub use pm_meascollec::PmMeasCollecParser;
pub use zte_cm::ZteCmParser;

use std::collections::HashMap;

use quick_xml::events::{BytesRef, BytesStart, Event};
use quick_xml::XmlVersion;

use crate::driver::{Field, ScanCtx};
use crate::error::ParserError;

/// Ordered record fields with O(1) "append to existing key" support.
#[derive(Debug, Default, Clone)]
pub(crate) struct FieldBuf {
    fields: Vec<Field>,
    index: HashMap<String, usize>,
}

impl FieldBuf {
    pub fn new() -> Self {
        Self::default()
    }

    /// Set or overwrite a field.
    pub fn set(&mut self, key: impl Into<String>, value: impl Into<String>) {
        let key = key.into();
        let value = value.into();
        match self.index.get(&key) {
            Some(&i) => self.fields[i].1 = value,
            None => {
                self.index.insert(key.clone(), self.fields.len());
                self.fields.push((key, value));
            }
        }
    }

    /// Add a field; repeated keys are joined with `sep`.
    pub fn push_join(&mut self, key: impl Into<String>, value: impl Into<String>, sep: &str) {
        let key = key.into();
        let value = value.into();
        match self.index.get(&key) {
            Some(&i) => {
                let existing = &mut self.fields[i].1;
                existing.push_str(sep);
                existing.push_str(&value);
            }
            None => {
                self.index.insert(key.clone(), self.fields.len());
                self.fields.push((key, value));
            }
        }
    }

    /// Add a parameter, splitting Huawei switches when enabled.
    pub fn push_param(&mut self, key: String, value: String, sep: &str, separate_switches: bool) {
        if separate_switches {
            if let Some(children) = crate::driver::util::split_switches(&key, &value) {
                for (k, v) in children {
                    self.push_join(k, v, sep);
                }
                return;
            }
        }
        self.push_join(key, value, sep);
    }

    pub fn contains(&self, key: &str) -> bool {
        self.index.contains_key(key)
    }

    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }

    pub fn len(&self) -> usize {
        self.fields.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Field> {
        self.fields.iter()
    }

    pub fn into_vec(self) -> Vec<Field> {
        self.fields
    }

    pub fn clear(&mut self) {
        self.fields.clear();
        self.index.clear();
    }
}

/// Local (prefix-less) name of an element.
pub(crate) fn local_name<'a>(e: &'a BytesStart<'_>) -> std::borrow::Cow<'a, str> {
    let ln = e.local_name();
    std::borrow::Cow::Owned(ln.as_ref().to_string())
}

/// All attributes as `(local_name, unescaped value)`, skipping `xmlns*`.
pub(crate) fn attributes(e: &BytesStart<'_>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for a in e.attributes().with_checks(false).flatten() {
        let full: &str = a.key.as_ref();
        if full == "xmlns" || full.starts_with("xmlns:") {
            continue;
        }
        let key = a.key.local_name().as_ref().to_string();
        let value = a
            .normalized_value(XmlVersion::Implicit1_0)
            .map(|v| v.into_owned())
            .unwrap_or_else(|_| a.value.to_string());
        out.push((key, value));
    }
    out
}

/// Value of the attribute with this local name (case-sensitive).
pub(crate) fn attribute(e: &BytesStart<'_>, name: &str) -> Option<String> {
    e.attributes()
        .with_checks(false)
        .flatten()
        .find(|a| a.key.local_name().as_ref() == name)
        .map(|a| {
            a.normalized_value(XmlVersion::Implicit1_0)
                .map(|v| v.into_owned())
                .unwrap_or_else(|_| a.value.to_string())
        })
}

/// First attribute matching any of `names` (case-insensitive).
pub(crate) fn attribute_any(e: &BytesStart<'_>, names: &[&str]) -> Option<String> {
    attributes(e)
        .into_iter()
        .find(|(k, _)| names.iter().any(|n| n.eq_ignore_ascii_case(k)))
        .map(|(_, v)| v)
}

fn push_ref(buf: &mut String, r: &BytesRef<'_>) {
    if r.is_char_ref() {
        if let Ok(Some(c)) = r.resolve_char_ref() {
            buf.push(c);
            return;
        }
    }
    let name = r.xml10_content();
    match quick_xml::escape::resolve_predefined_entity(&name) {
        Some(s) => buf.push_str(s),
        None => {
            buf.push('&');
            buf.push_str(&name);
            buf.push(';');
        }
    }
}

/// Event callbacks for [`run_xml`].
pub(crate) trait XmlHandler {
    fn start(
        &mut self,
        e: &BytesStart<'_>,
        local: &str,
        ctx: &mut ScanCtx<'_>,
    ) -> Result<(), ParserError>;
    fn end(&mut self, local: &str, ctx: &mut ScanCtx<'_>) -> Result<(), ParserError>;
    /// Character data (text, CDATA and resolved entity references).
    fn text(&mut self, text: &str);
    fn comment(&mut self, text: &str, ctx: &mut ScanCtx<'_>) {
        let _ = (text, ctx);
    }
}

/// Stream an XML source through `handler`.
pub(crate) fn run_xml<H: XmlHandler>(
    ctx: &mut ScanCtx<'_>,
    handler: &mut H,
) -> Result<(), ParserError> {
    ctx.open(|r, ctx| {
        let mut reader = quick_xml::Reader::from_reader(r);
        reader.config_mut().trim_text(false);
        let mut buf = Vec::with_capacity(16 * 1024);
        let mut scratch = String::new();
        loop {
            let event = match reader.read_event_into(&mut buf) {
                Ok(ev) => ev,
                Err(e) => {
                    return Err(
                        ctx.malformed(format!("byte {}", reader.error_position()), e.to_string())
                    )
                }
            };
            match event {
                Event::Start(e) => {
                    let local = local_name(&e);
                    handler.start(&e, &local, ctx)?;
                }
                Event::Empty(e) => {
                    let local = local_name(&e);
                    handler.start(&e, &local, ctx)?;
                    handler.end(&local, ctx)?;
                }
                Event::End(e) => {
                    let ln = e.local_name();
                    handler.end(ln.as_ref(), ctx)?;
                }
                Event::Text(t) => handler.text(&t.xml10_content()),
                Event::CData(c) => handler.text(&c.xml10_content()),
                Event::GeneralRef(r) => {
                    scratch.clear();
                    push_ref(&mut scratch, &r);
                    handler.text(&scratch);
                }
                Event::Comment(c) => handler.comment(&c.xml10_content(), ctx),
                Event::Eof => break,
                _ => {}
            }
            buf.clear();
            ctx.tick()?;
        }
        Ok(())
    })
}

/// `vsDataEUtranCellFDD` → `EUtranCellFDD`.
pub(crate) fn strip_vs_data(name: &str) -> &str {
    match name.strip_prefix("vsData") {
        Some(rest) if !rest.is_empty() => rest,
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_buf_joins() {
        let mut f = FieldBuf::new();
        f.push_join("a", "1", ";");
        f.push_join("b", "x", ";");
        f.push_join("a", "2", ";");
        assert_eq!(
            f.into_vec(),
            vec![("a".into(), "1;2".into()), ("b".into(), "x".into())]
        );
    }

    #[test]
    fn vs_strip() {
        assert_eq!(strip_vs_data("vsDataEUtranCellFDD"), "EUtranCellFDD");
        assert_eq!(strip_vs_data("vsData"), "vsData");
        assert_eq!(strip_vs_data("Other"), "Other");
    }
}
