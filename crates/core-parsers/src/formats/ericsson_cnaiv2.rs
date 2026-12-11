//! Ericsson CNAIv2 block exports (`.export` / `.txt`).
//!
//! ```text
//! .domain RNW
//! .set subnetwork ONRM_ROOT
//! .set bsc BSC01
//! cell CELL01
//!     bspwr 47
//!     cgi 214-07-1000-11
//! channel_group 0
//!     hop ON
//! ```
//!
//! - Block headers are dotted directives (`.set <class> <id>`, `.<class> <id>`)
//!   or non-indented `<class> <id>` lines; indented `PARAM VALUE` (or
//!   `PARAM=VALUE`) lines are parameters of the current block.
//! - Container classes form a hierarchy (`subnetwork` > `msc` > `bsc`/`rnc` >
//!   `site` > cells > channel groups / relations); every row carries its
//!   ancestors' identifiers as upper-case columns (`SUBNETWORK`, `BSC`, ...).
//! - Each block with parameters is a row in the table named after its class.
//! - `.domain` sets a `DOMAIN` column; `.date` sets `DATETIME`.
//! - Comma-separated exports starting with a `subnetwork,` header are read as
//!   a table (MO from an `object`/`class`/`mo` column when present).

use super::FieldBuf;
use crate::driver::{impl_telecom_parser, util::datetime_from_file_name, FormatScanner, ScanCtx};
use crate::error::ParserError;
use crate::vendor::VendorFormat;

/// Streaming Ericsson CNAIv2 parser.
#[derive(Debug, Clone, Copy, Default)]
pub struct EricssonCnaiV2Parser;

impl FormatScanner for EricssonCnaiV2Parser {
    fn format(&self) -> VendorFormat {
        VendorFormat::EricssonCnaiV2
    }

    fn meta_columns(&self) -> &'static [&'static str] {
        &["FILENAME", "DATETIME"]
    }

    fn key_columns(&self) -> &'static [&'static str] {
        &["DOMAIN", "MSC", "BSC", "RNC", "SITE", "CELL", "UTRAN_CELL"]
    }

    fn scan(&self, ctx: &mut ScanCtx<'_>) -> Result<(), ParserError> {
        let head = ctx.source.read_head(4096)?;
        let first = String::from_utf8_lossy(crate::sources::strip_utf8_bom(&head));
        let first = first
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if first.starts_with("subnetwork,") {
            let mo_col = |headers: &[String], values: &[String]| -> Option<String> {
                headers
                    .iter()
                    .position(|h| {
                        matches!(
                            h.to_ascii_lowercase().as_str(),
                            "object" | "class" | "mo" | "moc"
                        )
                    })
                    .and_then(|i| values.get(i))
                    .filter(|v| !v.is_empty())
                    .cloned()
            };
            return super::zte_cm::scan_csv_table(ctx, Some(&mo_col));
        }
        if let Some(dt) = datetime_from_file_name(ctx.file_name()) {
            ctx.set_meta("DATETIME", dt);
        }
        ctx.open(|r, ctx| {
            let mut st = CnaiState::default();
            let mut line = Vec::with_capacity(1024);
            loop {
                line.clear();
                let n = r.read_until(b'\n', &mut line).map_err(|e| {
                    ctx.malformed(format!("line {}", st.line_no + 1), e.to_string())
                })?;
                if n == 0 {
                    break;
                }
                st.line_no += 1;
                let bytes = if st.line_no == 1 {
                    crate::sources::strip_utf8_bom(&line)
                } else {
                    &line
                };
                let text = String::from_utf8_lossy(bytes);
                st.feed(text.trim_end_matches(['\r', '\n']), ctx)?;
                ctx.tick()?;
            }
            st.flush(ctx)
        })
    }
}

impl_telecom_parser!(EricssonCnaiV2Parser);

/// Hierarchy level of a CNAI class (lower = closer to the root).
fn level_of(class: &str) -> u8 {
    match class {
        "subnetwork" | "subnet" => 0,
        "msc" | "mgw" | "mss" => 1,
        "bsc" | "rnc" | "bss" | "rbs_bsc" => 2,
        "site" | "bts" | "nodeb" | "rbs" | "tg" => 3,
        "channel_group" | "chgr" | "trx" | "neighbour" | "neighbor" | "utran_relation"
        | "gsm_relation" | "relation" | "outer_cell" | "external_cell" => 5,
        _ => 4,
    }
}

#[derive(Debug, Default)]
struct Block {
    class: String,
    fields: FieldBuf,
    params: usize,
}

#[derive(Debug, Default)]
struct CnaiState {
    line_no: u64,
    domain: Option<String>,
    context: Vec<(String, String)>,
    block: Option<Block>,
}

fn unquote(v: &str) -> String {
    let v = v.trim();
    if v.len() >= 2
        && ((v.starts_with('"') && v.ends_with('"')) || (v.starts_with('\'') && v.ends_with('\'')))
    {
        v[1..v.len() - 1].to_string()
    } else {
        v.to_string()
    }
}

impl CnaiState {
    fn flush(&mut self, ctx: &mut ScanCtx<'_>) -> Result<(), ParserError> {
        if let Some(b) = self.block.take() {
            if b.params > 0 {
                ctx.emit(&b.class, b.fields.into_vec())?;
            }
        }
        Ok(())
    }

    fn header(&mut self, class: &str, id: &str, ctx: &mut ScanCtx<'_>) -> Result<(), ParserError> {
        self.flush(ctx)?;
        let class = class.to_ascii_lowercase();
        let level = level_of(&class);
        self.context
            .retain(|(c, _)| level_of(c) < level && *c != class);
        self.context.push((class.clone(), unquote(id)));
        let mut f = FieldBuf::new();
        f.set("FILENAME", ctx.file_name());
        f.set("DATETIME", ctx.meta_value("DATETIME"));
        if let Some(d) = &self.domain {
            f.set("DOMAIN", d.clone());
        }
        for (c, v) in &self.context {
            f.set(c.to_ascii_uppercase(), v.clone());
        }
        self.block = Some(Block {
            class,
            fields: f,
            params: 0,
        });
        Ok(())
    }

    fn feed(&mut self, line: &str, ctx: &mut ScanCtx<'_>) -> Result<(), ParserError> {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') || t.starts_with("//") || t.starts_with('!') {
            return Ok(());
        }
        let indented = line.starts_with([' ', '\t']);
        if let Some(directive) = t.strip_prefix('.') {
            let mut parts = directive.splitn(2, char::is_whitespace);
            let kw = parts.next().unwrap_or("").to_ascii_lowercase();
            let rest = parts.next().unwrap_or("").trim();
            match kw.as_str() {
                "domain" => {
                    self.flush(ctx)?;
                    self.domain = Some(unquote(rest));
                }
                "date" | "datetime" => ctx.set_meta("DATETIME", unquote(rest)),
                "end" | "endset" => self.flush(ctx)?,
                "set" => {
                    let mut p = rest.splitn(2, char::is_whitespace);
                    let a = p.next().unwrap_or("");
                    match p.next().map(str::trim).filter(|s| !s.is_empty()) {
                        Some(id) => self.header(a, id, ctx)?,
                        None => {
                            let class = self.domain.clone().unwrap_or_else(|| "object".into());
                            self.header(&class, a, ctx)?
                        }
                    }
                }
                "" => {}
                other => self.header(other, rest, ctx)?,
            }
            return Ok(());
        }
        if !indented {
            let mut p = t.splitn(2, char::is_whitespace);
            let class = p.next().unwrap_or("");
            let id = p.next().unwrap_or("").trim();
            if !class.contains('=') {
                return self.header(class, id, ctx);
            }
        }
        // Parameter line.
        let (name, value) = match t.split_once('=') {
            Some((k, v)) if !k.trim().contains(char::is_whitespace) => (k.trim(), v),
            _ => match t.split_once(char::is_whitespace) {
                Some((k, v)) => (k, v),
                None => (t, ""),
            },
        };
        let sep = ctx.list_separator().to_string();
        if let Some(b) = self.block.as_mut() {
            b.fields.push_join(name.to_string(), unquote(value), &sep);
            b.params += 1;
        }
        Ok(())
    }
}
