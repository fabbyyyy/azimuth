//! Huawei CFGMML text exports (`ADD CELL:LOCALCELLID=0, CELLNAME="A";`).
//!
//! - Statements may span several lines and end with `;` outside quotes.
//! - `ADD`/`SET` rows go to the MO table; `MOD`, `ACT`, `DEA`, `BLK`, `UBL`
//!   and `UIN` rows go to `<MO>_<VERB>` tables (Huawei MML convention).
//! - Quoted values may contain commas, spaces, semicolons and `=`.
//! - Header comments (`//Export start time:`, `//For BAM version:`,
//!   `//OMU IP:`, `//System BSCID:`, `//MBSC Mode:`, `//NE Name:`,
//!   `//System Name:`, `//Date:`/`//Time:`) become metadata columns.
//! - With `separate_switches`, `PARAM=A-1&B-0` becomes `PARAM_A`, `PARAM_B`.

use super::FieldBuf;
use crate::driver::{impl_telecom_parser, util::datetime_from_file_name, FormatScanner, ScanCtx};
use crate::error::ParserError;
use crate::vendor::VendorFormat;

/// Streaming Huawei CFGMML parser.
#[derive(Debug, Clone, Copy, Default)]
pub struct HuaweiCfgMmlParser;

const META: [&str; 7] = [
    "FILENAME",
    "DATETIME",
    "NE_NAME",
    "BSCID",
    "BAM_VERSION",
    "OMU_IP",
    "MBSC_MODE",
];

const VERBS_WITH_SUFFIX: [&str; 6] = ["MOD", "ACT", "DEA", "BLK", "UBL", "UIN"];

impl FormatScanner for HuaweiCfgMmlParser {
    fn format(&self) -> VendorFormat {
        VendorFormat::HuaweiCfgMml
    }

    fn meta_columns(&self) -> &'static [&'static str] {
        &META
    }

    fn scan(&self, ctx: &mut ScanCtx<'_>) -> Result<(), ParserError> {
        if let Some(dt) = datetime_from_file_name(ctx.file_name()) {
            ctx.set_meta("DATETIME", dt);
        } else if ctx.discovering {
            ctx.set_meta("DATETIME", "");
        }
        ctx.open(|r, ctx| {
            let mut st = MmlState::default();
            let mut line = Vec::with_capacity(4096);
            loop {
                line.clear();
                let n = r.read_until(b'\n', &mut line).map_err(|e| {
                    ctx.malformed(format!("line {}", st.line_no + 1), e.to_string())
                })?;
                if n == 0 {
                    break;
                }
                st.line_no += 1;
                let text = String::from_utf8_lossy(&line);
                st.feed_line(&text, ctx)?;
                ctx.tick()?;
            }
            if !st.stmt.trim().is_empty() {
                // Unterminated final statement: process it anyway.
                let stmt = std::mem::take(&mut st.stmt);
                st.process(&stmt, ctx)?;
            }
            Ok(())
        })
    }
}

impl_telecom_parser!(HuaweiCfgMmlParser);

#[derive(Default)]
struct MmlState {
    stmt: String,
    in_quotes: bool,
    in_block_comment: bool,
    line_no: u64,
    date: Option<String>,
    time: Option<String>,
}

impl MmlState {
    fn feed_line(&mut self, raw: &str, ctx: &mut ScanCtx<'_>) -> Result<(), ParserError> {
        let line = raw.trim_end_matches(['\r', '\n']);
        let trimmed = line.trim();
        if self.stmt.is_empty() && !self.in_quotes && !self.in_block_comment {
            if trimmed.is_empty() {
                return Ok(());
            }
            if let Some(c) = trimmed.strip_prefix("//") {
                self.header_comment(c, ctx);
                return Ok(());
            }
            if trimmed.starts_with('#') || trimmed.starts_with("+++") || trimmed.starts_with("---")
            {
                return Ok(());
            }
        }
        // Comments (`//` to end of line, `/* ... */` possibly spanning lines)
        // are recognised anywhere outside quotes, so trailing comments after
        // `;` — even ones containing `"` — never leak into the next statement.
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            if self.in_block_comment {
                if c == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    self.in_block_comment = false;
                }
                continue;
            }
            match c {
                '"' => {
                    self.in_quotes = !self.in_quotes;
                    self.stmt.push(c);
                }
                '/' if !self.in_quotes && chars.peek() == Some(&'/') => break,
                '/' if !self.in_quotes && chars.peek() == Some(&'*') => {
                    chars.next();
                    self.in_block_comment = true;
                }
                ';' if !self.in_quotes => {
                    let stmt = std::mem::take(&mut self.stmt);
                    self.process(&stmt, ctx)?;
                }
                _ => self.stmt.push(c),
            }
        }
        if !self.stmt.trim().is_empty() {
            self.stmt.push(' ');
        } else {
            self.stmt.clear();
        }
        Ok(())
    }

    fn header_comment(&mut self, content: &str, ctx: &mut ScanCtx<'_>) {
        let content = content.trim();
        let Some((key, value)) = content.split_once([':', '=']) else {
            return;
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim().to_string();
        if value.is_empty() {
            return;
        }
        let target = match key.as_str() {
            "export start time" | "export time" | "export end time" | "datetime" | "date time" => {
                if key == "export end time" && !ctx.meta_value("DATETIME").is_empty() {
                    return;
                }
                "DATETIME"
            }
            "date" => {
                self.date = Some(value);
                let dt = format!(
                    "{} {}",
                    self.date.as_deref().unwrap_or(""),
                    self.time.as_deref().unwrap_or("")
                );
                ctx.set_meta("DATETIME", dt.trim());
                return;
            }
            "time" => {
                self.time = Some(value);
                let dt = format!(
                    "{} {}",
                    self.date.as_deref().unwrap_or(""),
                    self.time.as_deref().unwrap_or("")
                );
                ctx.set_meta("DATETIME", dt.trim());
                return;
            }
            k if k.contains("bam version") || k == "version" || k == "ne version" => "BAM_VERSION",
            k if k.contains("omu ip") || k == "ip" || k == "ne ip" => "OMU_IP",
            k if k.contains("bscid") || k == "bsc id" => "BSCID",
            k if k.contains("mbsc mode") => "MBSC_MODE",
            "ne" | "ne name" | "nename" | "ne_name" | "system name" | "node name" => "NE_NAME",
            _ => return,
        };
        ctx.set_meta(target, value);
    }

    fn process(&mut self, stmt: &str, ctx: &mut ScanCtx<'_>) -> Result<(), ParserError> {
        let s = stmt.trim();
        if s.is_empty() || s.starts_with("//") {
            return Ok(());
        }
        let (verb, rest) = match s.split_once(char::is_whitespace) {
            Some((v, r)) => (v.to_ascii_uppercase(), r.trim_start()),
            None => return Ok(()),
        };
        let (mo_part, params) = match split_outside_quotes(rest, ':', 1).as_slice() {
            [mo, params] => (mo.trim().to_string(), params.to_string()),
            [mo] => (mo.trim().to_string(), String::new()),
            _ => return Ok(()),
        };
        if mo_part.is_empty()
            || !mo_part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
        {
            return Ok(());
        }
        let mo = match verb.as_str() {
            "ADD" | "SET" => mo_part,
            v if VERBS_WITH_SUFFIX.contains(&v) => format!("{mo_part}_{v}"),
            _ => return Ok(()),
        };
        if !ctx.wants(&mo) {
            ctx.rows += 1;
            return ctx.tick();
        }
        let sep = ctx.list_separator().to_string();
        let switches = ctx.config.separate_switches;
        let mut fields = FieldBuf::new();
        fields.set("FILENAME", ctx.file_name());
        fields.set("DATETIME", ctx.meta_value("DATETIME"));
        for m in &META[2..] {
            if let Some(v) = ctx.meta.get(*m) {
                fields.set(*m, v.clone());
            }
        }
        for token in split_outside_quotes(&params, ',', usize::MAX) {
            let token = token.trim();
            if token.is_empty() {
                continue;
            }
            let (k, v) = match token.split_once('=') {
                Some((k, v)) => (k.trim(), unquote(v.trim())),
                None => (token, String::new()),
            };
            if k.is_empty() {
                continue;
            }
            fields.push_param(k.to_string(), v, &sep, switches);
        }
        ctx.emit(&mo, fields.into_vec())
    }
}

/// Split on `sep` outside double quotes, at most `max_splits` times.
fn split_outside_quotes(s: &str, sep: char, max_splits: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_q = false;
    let mut splits = 0;
    for c in s.chars() {
        if c == '"' {
            in_q = !in_q;
            cur.push(c);
        } else if c == sep && !in_q && splits < max_splits {
            out.push(std::mem::take(&mut cur));
            splits += 1;
        } else {
            cur.push(c);
        }
    }
    out.push(cur);
    out
}

fn unquote(v: &str) -> String {
    if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') {
        v[1..v.len() - 1].to_string()
    } else {
        v.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_aware_split() {
        let parts = split_outside_quotes(r#"A=1, B="x, y; z", C=3"#, ',', usize::MAX);
        assert_eq!(parts.len(), 3);
        assert_eq!(
            unquote(parts[1].trim().split_once('=').unwrap().1),
            "x, y; z"
        );
        let parts = split_outside_quotes(r#"CELL:NAME="a:b""#, ':', 1);
        assert_eq!(parts, vec!["CELL".to_string(), "NAME=\"a:b\"".to_string()]);
    }
}
