//! ZTE CM dumps: BulkCM-style XML and tabular Excel/CSV exports.
//!
//! XML variants (all streamed):
//! - `<mo className="EUtranCellFDD" ldn="..."><attr name="cellLocalId">1</attr></mo>`
//!   (also `<moi>`; nested `<mo>` elements produce their own rows; non-`attr`
//!   leaf children are flattened as `parent_child` columns),
//! - `<MeLocalDn>` sets an `ME_LOCAL_DN` context column for following objects,
//! - NBI tables: `<ObjectType>X</ObjectType><FieldName><N i="1">A</N></FieldName>
//!   <FieldValue><Cm Dn="..."><V i="1">v</V></Cm></FieldValue>`.
//!
//! Tabular variants: `.xlsx`/`.xlsm`/`.xls`/`.xlsb` workbooks (one MO per
//! sheet, first non-empty row is the header) via `calamine`, and `.csv`
//! (one MO per file named after the file stem, delimiter auto-detected).

use std::collections::HashMap;

use calamine::{Data, Reader};
use quick_xml::events::BytesStart;

use super::{attribute, attribute_any, attributes, run_xml, FieldBuf, XmlHandler};
use crate::driver::{impl_telecom_parser, FormatScanner, ScanCtx};
use crate::error::ParserError;
use crate::vendor::VendorFormat;

/// ZTE BulkCM XML + tabular (XLSX/CSV) parser.
#[derive(Debug, Clone, Copy, Default)]
pub struct ZteCmParser;

impl FormatScanner for ZteCmParser {
    fn format(&self) -> VendorFormat {
        VendorFormat::ZteCm
    }

    fn meta_columns(&self) -> &'static [&'static str] {
        &["FILENAME", "DATETIME"]
    }

    fn key_columns(&self) -> &'static [&'static str] {
        &["ME_LOCAL_DN", "LDN", "MOI", "USERLABEL"]
    }

    fn scan(&self, ctx: &mut ScanCtx<'_>) -> Result<(), ParserError> {
        match ctx.source.extension().as_str() {
            "xlsx" | "xlsm" | "xls" | "xlsb" | "ods" => scan_workbook(ctx),
            "csv" | "txt" if !looks_like_xml(ctx)? => scan_csv(ctx),
            _ => {
                let mut h = ZteXmlHandler::default();
                run_xml(ctx, &mut h)
            }
        }
    }
}

impl_telecom_parser!(ZteCmParser);

fn looks_like_xml(ctx: &ScanCtx<'_>) -> Result<bool, ParserError> {
    let head = ctx.source.read_head(512)?;
    let head = crate::sources::strip_utf8_bom(&head);
    Ok(String::from_utf8_lossy(head).trim_start().starts_with('<'))
}

fn cell_to_string(d: &Data) -> String {
    match d {
        Data::Float(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", *f as i64),
        other => other.to_string().trim().to_string(),
    }
}

fn unique_headers(raw: Vec<String>) -> Vec<String> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    raw.into_iter()
        .enumerate()
        .map(|(i, h)| {
            let base = if h.trim().is_empty() {
                format!("COL{}", i + 1)
            } else {
                h.trim().to_string()
            };
            let n = seen.entry(base.to_lowercase()).or_insert(0);
            *n += 1;
            if *n == 1 {
                base
            } else {
                format!("{base}_{n}")
            }
        })
        .collect()
}

fn scan_workbook(ctx: &mut ScanCtx<'_>) -> Result<(), ParserError> {
    let path = ctx
        .source
        .local_path()
        .ok_or_else(|| ctx.malformed("workbook", "spreadsheet is not available as a local file"))?
        .to_path_buf();
    let mut wb = calamine::open_workbook_auto(&path)
        .map_err(|e| ctx.malformed("workbook", e.to_string()))?;
    for sheet in wb.sheet_names() {
        ctx.check_cancel()?;
        let range = wb
            .worksheet_range(&sheet)
            .map_err(|e| ctx.malformed(format!("sheet {sheet}"), e.to_string()))?;
        let mut rows = range.rows();
        let header = loop {
            match rows.next() {
                None => break None,
                Some(r) if r.iter().all(|c| cell_to_string(c).is_empty()) => continue,
                Some(r) => break Some(unique_headers(r.iter().map(cell_to_string).collect())),
            }
        };
        let Some(header) = header else { continue };
        let mo = sheet.trim().to_string();
        if !ctx.wants(&mo) {
            continue;
        }
        for r in rows {
            let values: Vec<String> = r.iter().map(cell_to_string).collect();
            if values.iter().all(String::is_empty) {
                continue;
            }
            let mut fields = Vec::with_capacity(header.len() + 1);
            fields.push(("FILENAME".to_string(), ctx.file_name().to_string()));
            fields.push(("DATETIME".to_string(), ctx.meta_value("DATETIME")));
            for (h, v) in header.iter().zip(values) {
                fields.push((h.clone(), v));
            }
            ctx.emit(&mo, fields)?;
        }
    }
    ctx.add_bytes(ctx.source.size_hint());
    Ok(())
}

fn detect_delimiter(first_line: &str) -> u8 {
    b",;\t|"
        .iter()
        .copied()
        .max_by_key(|d| first_line.bytes().filter(|b| b == d).count())
        .unwrap_or(b',')
}

/// Derives an MO name from `(headers, values)` of a tabular row.
pub(crate) type MoNamer<'a> = &'a dyn Fn(&[String], &[String]) -> Option<String>;

/// Generic CSV table scan: one MO per file (also used by CNAIv2 CSV).
pub(crate) fn scan_csv_table(
    ctx: &mut ScanCtx<'_>,
    mo_from_row: Option<MoNamer<'_>>,
) -> Result<(), ParserError> {
    let stem = {
        let n = ctx.source.logical_name();
        n.rsplit_once('.').map(|(s, _)| s).unwrap_or(n).to_string()
    };
    ctx.open(|r, ctx| {
        let delim = {
            let buf = r
                .fill_buf()
                .map_err(|e| ctx.malformed("header", e.to_string()))?;
            let text = String::from_utf8_lossy(&buf[..buf.len().min(8192)]);
            detect_delimiter(text.lines().next().unwrap_or(""))
        };
        let mut rdr = csv::ReaderBuilder::new()
            .delimiter(delim)
            .flexible(true)
            .has_headers(true)
            .from_reader(r);
        let headers: Vec<String> = unique_headers(
            rdr.headers()
                .map_err(|e| ctx.malformed("header", e.to_string()))?
                .iter()
                .map(|h| h.trim_start_matches('\u{FEFF}').to_string())
                .collect(),
        );
        let mut record = csv::StringRecord::new();
        let mut line = 1u64;
        loop {
            line += 1;
            let more = rdr
                .read_record(&mut record)
                .map_err(|e| ctx.malformed(format!("record {line}"), e.to_string()))?;
            if !more {
                break;
            }
            let values: Vec<String> = record.iter().map(|v| v.trim().to_string()).collect();
            if values.iter().all(String::is_empty) {
                continue;
            }
            let mo = mo_from_row
                .and_then(|f| f(&headers, &values))
                .unwrap_or_else(|| stem.clone());
            let mut fields = Vec::with_capacity(headers.len() + 2);
            fields.push(("FILENAME".to_string(), ctx.file_name().to_string()));
            fields.push(("DATETIME".to_string(), ctx.meta_value("DATETIME")));
            for (h, v) in headers.iter().zip(values) {
                fields.push((h.clone(), v));
            }
            ctx.emit(&mo, fields)?;
        }
        Ok(())
    })
}

fn scan_csv(ctx: &mut ScanCtx<'_>) -> Result<(), ParserError> {
    scan_csv_table(ctx, None)
}

#[derive(Debug, Default)]
struct MoRec {
    mo: String,
    fields: FieldBuf,
    path: Vec<String>,
    has_child: Vec<bool>,
    attr_name: Option<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
enum Capture {
    #[default]
    None,
    MeLocalDn,
    ObjectType,
    N(String),
    V(String),
}

#[derive(Debug, Default)]
struct ZteXmlHandler {
    me_local_dn: Option<String>,
    recs: Vec<MoRec>,
    capture: Capture,
    text: String,
    // NBI table state
    object_type: Option<String>,
    field_names: HashMap<String, String>,
    /// Inside an NBI `<FieldName>` block, where `<N i="..">` declares columns
    /// (elsewhere `<n>` is an ordinary MO parameter).
    in_field_name: bool,
    cm: Option<FieldBuf>,
}

impl ZteXmlHandler {
    fn base_fields(&self, ctx: &ScanCtx<'_>) -> FieldBuf {
        let mut f = FieldBuf::new();
        f.set("FILENAME", ctx.file_name());
        f.set("DATETIME", ctx.meta_value("DATETIME"));
        if let Some(dn) = &self.me_local_dn {
            f.set("ME_LOCAL_DN", dn.clone());
        }
        f
    }
}

impl XmlHandler for ZteXmlHandler {
    fn start(
        &mut self,
        e: &BytesStart<'_>,
        local: &str,
        ctx: &mut ScanCtx<'_>,
    ) -> Result<(), ParserError> {
        let lower = local.to_ascii_lowercase();
        match lower.as_str() {
            "filefooter" | "fileheader" => {
                if let Some(dt) = attribute_any(e, &["dateTime", "datetime"]) {
                    if lower == "filefooter" || ctx.meta_value("DATETIME").is_empty() {
                        ctx.set_meta("DATETIME", dt);
                    }
                }
                return Ok(());
            }
            "melocaldn" => {
                self.capture = Capture::MeLocalDn;
                self.text.clear();
                return Ok(());
            }
            "mo" | "moi" => {
                if let Some(class) =
                    attribute_any(e, &["className", "class", "moClass", "moc", "type"])
                {
                    let mut fields = self.base_fields(ctx);
                    for (k, v) in attributes(e) {
                        if ["className", "class", "moClass", "moc", "type"]
                            .iter()
                            .any(|c| c.eq_ignore_ascii_case(&k))
                        {
                            continue;
                        }
                        fields.set(k.to_ascii_uppercase(), v);
                    }
                    if let Some(parent) = self.recs.last_mut() {
                        if let Some(last) = parent.has_child.last_mut() {
                            *last = true;
                        }
                    }
                    self.recs.push(MoRec {
                        mo: class,
                        fields,
                        ..Default::default()
                    });
                    return Ok(());
                }
            }
            "objecttype" => {
                self.capture = Capture::ObjectType;
                self.text.clear();
                return Ok(());
            }
            "fieldname" => {
                self.field_names.clear();
                self.in_field_name = true;
                return Ok(());
            }
            "n" if self.in_field_name => {
                self.capture = Capture::N(attribute(e, "i").unwrap_or_default());
                self.text.clear();
                return Ok(());
            }
            "cm" => {
                let mut f = self.base_fields(ctx);
                for (k, v) in attributes(e) {
                    f.set(k.to_ascii_uppercase(), v);
                }
                self.cm = Some(f);
                return Ok(());
            }
            "v" if self.cm.is_some() => {
                self.capture = Capture::V(attribute(e, "i").unwrap_or_default());
                self.text.clear();
                return Ok(());
            }
            _ => {}
        }
        if let Some(rec) = self.recs.last_mut() {
            if matches!(lower.as_str(), "attr" | "attribute" | "param" | "p") {
                if let Some(name) = attribute(e, "name") {
                    rec.attr_name = Some(name);
                    self.text.clear();
                    return Ok(());
                }
            }
            if let Some(last) = rec.has_child.last_mut() {
                *last = true;
            }
            rec.path.push(local.to_string());
            rec.has_child.push(false);
            self.text.clear();
        }
        Ok(())
    }

    fn end(&mut self, local: &str, ctx: &mut ScanCtx<'_>) -> Result<(), ParserError> {
        let sep = ctx.list_separator().to_string();
        match std::mem::take(&mut self.capture) {
            Capture::MeLocalDn => {
                self.me_local_dn = Some(self.text.trim().to_string());
                return Ok(());
            }
            Capture::ObjectType => {
                self.object_type = Some(self.text.trim().to_string());
                return Ok(());
            }
            Capture::N(i) => {
                self.field_names.insert(i, self.text.trim().to_string());
                return Ok(());
            }
            Capture::V(i) => {
                let name = self
                    .field_names
                    .get(&i)
                    .cloned()
                    .unwrap_or_else(|| format!("V{i}"));
                if let Some(cm) = self.cm.as_mut() {
                    cm.push_join(name, self.text.trim(), &sep);
                }
                return Ok(());
            }
            Capture::None => {}
        }
        let lower = local.to_ascii_lowercase();
        if lower == "fieldname" && self.in_field_name {
            self.in_field_name = false;
            return Ok(());
        }
        if lower == "cm" {
            if let Some(cm) = self.cm.take() {
                let mo = self.object_type.clone().unwrap_or_else(|| "OBJECT".into());
                ctx.emit(&mo, cm.into_vec())?;
            }
            return Ok(());
        }
        let Some(rec) = self.recs.last_mut() else {
            return Ok(());
        };
        if let Some(name) = rec.attr_name.take() {
            rec.fields.push_join(name, self.text.trim(), &sep);
            self.text.clear();
            return Ok(());
        }
        if let Some(name) = rec.path.pop() {
            let had_child = rec.has_child.pop().unwrap_or(false);
            if !had_child {
                let key = if rec.path.is_empty() {
                    name
                } else {
                    format!("{}_{}", rec.path.join("_"), name)
                };
                rec.fields.push_join(key, self.text.trim(), &sep);
            }
            self.text.clear();
            return Ok(());
        }
        if matches!(lower.as_str(), "mo" | "moi") {
            if let Some(rec) = self.recs.pop() {
                ctx.emit(&rec.mo, rec.fields.into_vec())?;
            }
        }
        Ok(())
    }

    fn text(&mut self, text: &str) {
        if self.capture != Capture::None || !self.recs.is_empty() {
            self.text.push_str(text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delimiter_detection() {
        assert_eq!(detect_delimiter("a;b;c"), b';');
        assert_eq!(detect_delimiter("a,b,c"), b',');
        assert_eq!(detect_delimiter("a\tb"), b'\t');
    }

    #[test]
    fn headers_unique() {
        assert_eq!(
            unique_headers(vec!["A".into(), "a".into(), "".into()]),
            vec!["A", "a_2", "COL3"]
        );
    }
}
