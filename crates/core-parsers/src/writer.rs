//! File writers: delimited text (CSV/TSV) with a bounded LRU file-handle pool,
//! and a formatted multi-sheet XLSX workbook.

use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use rust_xlsxwriter::{Format, Workbook, Worksheet};

use crate::error::ParserError;
use crate::output::{OutputConfig, OutputFormat, QuotingMode};
use crate::sink::RowSink;

/// Default maximum number of simultaneously open output files.
pub const DEFAULT_MAX_OPEN_FILES: usize = 64;

/// Excel hard limits.
const XLSX_MAX_ROWS: u32 = 1_048_576;
const XLSX_MAX_COLS: usize = 16_384;
const XLSX_MAX_CELL_CHARS: usize = 32_767;

/// True for plain decimal / scientific numbers (`42`, `-1.5`, `3e8`).
pub fn is_numeric(value: &str) -> bool {
    let v = value.trim();
    !v.is_empty()
        && v.len() == value.len()
        && v.bytes().any(|b| b.is_ascii_digit())
        && v.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'.' | b'e' | b'E'))
        && v.parse::<f64>().is_ok()
}

/// Encodes fields/rows for delimited text output.
#[derive(Debug, Clone)]
pub struct DelimitedEncoder {
    delimiter: u8,
    quote: u8,
    quoting: QuotingMode,
    line_ending: &'static [u8],
    null_value: String,
}

impl DelimitedEncoder {
    pub fn new(config: &OutputConfig) -> Result<Self, ParserError> {
        let d = config.effective_delimiter();
        if !d.is_ascii() || !config.quote_char.is_ascii() {
            return Err(ParserError::InvalidConfig(
                "delimiter and quote character must be ASCII".into(),
            ));
        }
        Ok(Self {
            delimiter: d as u8,
            quote: config.quote_char as u8,
            quoting: config.quoting,
            line_ending: config.line_ending.as_str().as_bytes(),
            null_value: config.null_value.clone(),
        })
    }

    fn needs_quotes(&self, value: &str) -> bool {
        value
            .bytes()
            .any(|b| b == self.delimiter || b == self.quote || b == b'\n' || b == b'\r')
    }

    /// Append one encoded field.
    pub fn encode_field(&self, out: &mut Vec<u8>, value: Option<&str>) {
        let (text, is_null) = match value {
            Some(v) => (v, false),
            None => (self.null_value.as_str(), true),
        };
        let quote = match self.quoting {
            QuotingMode::Always => true,
            QuotingMode::Minimal => self.needs_quotes(text),
            QuotingMode::NonNumeric => {
                if is_null && text.is_empty() {
                    false
                } else {
                    !is_numeric(text) || self.needs_quotes(text)
                }
            }
        };
        if quote {
            out.push(self.quote);
            for &b in text.as_bytes() {
                if b == self.quote {
                    out.push(self.quote);
                }
                out.push(b);
            }
            out.push(self.quote);
        } else {
            out.extend_from_slice(text.as_bytes());
        }
    }

    /// Append one encoded record including the line terminator.
    pub fn encode_row<S: AsRef<str>>(&self, out: &mut Vec<u8>, values: &[Option<S>]) {
        for (i, v) in values.iter().enumerate() {
            if i > 0 {
                out.push(self.delimiter);
            }
            self.encode_field(out, v.as_ref().map(AsRef::as_ref));
        }
        out.extend_from_slice(self.line_ending);
    }

    /// Append an encoded header line (headers are never treated as null).
    pub fn encode_header(&self, out: &mut Vec<u8>, columns: &[String]) {
        let vals: Vec<Option<&str>> = columns.iter().map(|c| Some(c.as_str())).collect();
        self.encode_row(out, &vals);
    }
}

/// Assigns unique file names, case-insensitively (macOS/Windows safe).
#[derive(Debug, Default)]
struct NameAllocator {
    used: HashSet<String>,
}

impl NameAllocator {
    fn allocate(&mut self, mut make: impl FnMut(Option<usize>) -> String) -> String {
        let mut n = None;
        loop {
            let candidate = make(n);
            if self.used.insert(candidate.to_lowercase()) {
                return candidate;
            }
            n = Some(n.map_or(2, |x| x + 1));
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileState {
    /// Registered, not yet created on disk.
    Pending,
    /// Created (header written); may or may not currently hold a handle.
    Created,
    /// Existing file kept because `overwrite == false`.
    Skipped,
}

struct MoFile {
    path: PathBuf,
    columns: usize,
    header: Vec<u8>,
    state: FileState,
    slot: Option<usize>,
}

struct Slot {
    mo: usize,
    writer: BufWriter<File>,
    last_used: u64,
}

/// CSV/TSV writer with one file per MO and a bounded pool of open handles.
struct DelimitedSink {
    dir: PathBuf,
    config: OutputConfig,
    encoder: DelimitedEncoder,
    files: Vec<MoFile>,
    index: HashMap<String, usize>,
    names: NameAllocator,
    slots: Vec<Option<Slot>>,
    max_open: usize,
    clock: u64,
    row_buf: Vec<u8>,
    warnings: Vec<String>,
    skipped: Vec<PathBuf>,
    reopened: u64,
}

impl DelimitedSink {
    fn new(dir: PathBuf, config: &OutputConfig) -> Result<Self, ParserError> {
        Ok(Self {
            encoder: DelimitedEncoder::new(config)?,
            dir,
            config: config.clone(),
            files: Vec::new(),
            index: HashMap::new(),
            names: NameAllocator::default(),
            slots: Vec::new(),
            max_open: DEFAULT_MAX_OPEN_FILES,
            clock: 0,
            row_buf: Vec::with_capacity(4096),
            warnings: Vec::new(),
            skipped: Vec::new(),
            reopened: 0,
        })
    }

    fn file_name(config: &OutputConfig, mo: &str, n: Option<usize>) -> String {
        let base = match n {
            Some(n) => format!("{mo}_{n}"),
            None => mo.to_string(),
        };
        config
            .file_name_for(&base)
            .unwrap_or_else(|| format!("{base}.csv"))
    }

    fn register(&mut self, mo: &str, columns: &[String]) -> Result<(), ParserError> {
        if let Some(&i) = self.index.get(mo) {
            if self.files[i].columns != columns.len() {
                return Err(ParserError::Output(format!(
                    "MO '{mo}' registered twice with different columns"
                )));
            }
            return Ok(());
        }
        let config = &self.config;
        let name = self.names.allocate(|n| Self::file_name(config, mo, n));
        let path = self.dir.join(name);
        let mut header = Vec::new();
        if self.config.utf8_bom {
            header.extend_from_slice("\u{FEFF}".as_bytes());
        }
        self.encoder.encode_header(&mut header, columns);
        let state = if !self.config.overwrite && path.exists() {
            self.warnings.push(format!(
                "kept existing file {} (overwrite disabled); MO '{mo}' not written",
                path.display()
            ));
            self.skipped.push(path.clone());
            FileState::Skipped
        } else {
            FileState::Pending
        };
        self.index.insert(mo.to_string(), self.files.len());
        self.files.push(MoFile {
            path,
            columns: columns.len(),
            header,
            state,
            slot: None,
        });
        Ok(())
    }

    /// Return the slot index holding an open writer for `mo`.
    fn acquire(&mut self, mo: usize) -> Result<usize, ParserError> {
        self.clock += 1;
        if let Some(s) = self.files[mo].slot {
            if let Some(slot) = self.slots[s].as_mut() {
                slot.last_used = self.clock;
            }
            return Ok(s);
        }
        // Find a free slot or evict the least recently used one.
        let slot_idx = if let Some(free) = self.slots.iter().position(Option::is_none) {
            free
        } else if self.slots.len() < self.max_open.max(1) {
            self.slots.push(None);
            self.slots.len() - 1
        } else {
            let victim = self
                .slots
                .iter()
                .enumerate()
                .filter_map(|(i, s)| s.as_ref().map(|s| (i, s.last_used)))
                .min_by_key(|&(_, t)| t)
                .map(|(i, _)| i)
                .unwrap_or(0);
            self.close_slot(victim)?;
            victim
        };
        let file = &mut self.files[mo];
        let writer = match file.state {
            FileState::Pending => {
                let f = File::create(&file.path).map_err(|e| ParserError::io(&file.path, e))?;
                let mut w = BufWriter::with_capacity(64 * 1024, f);
                w.write_all(&file.header)
                    .map_err(|e| ParserError::io(&file.path, e))?;
                file.state = FileState::Created;
                w
            }
            FileState::Created => {
                self.reopened += 1;
                let f = OpenOptions::new()
                    .append(true)
                    .open(&file.path)
                    .map_err(|e| ParserError::io(&file.path, e))?;
                BufWriter::with_capacity(64 * 1024, f)
            }
            FileState::Skipped => unreachable!("skipped files are never opened"),
        };
        file.slot = Some(slot_idx);
        self.slots[slot_idx] = Some(Slot {
            mo,
            writer,
            last_used: self.clock,
        });
        Ok(slot_idx)
    }

    fn close_slot(&mut self, idx: usize) -> Result<(), ParserError> {
        if let Some(mut slot) = self.slots[idx].take() {
            let path = &self.files[slot.mo].path;
            slot.writer.flush().map_err(|e| ParserError::io(path, e))?;
            self.files[slot.mo].slot = None;
        }
        Ok(())
    }

    fn write(&mut self, mo: &str, values: &[Option<String>]) -> Result<(), ParserError> {
        let i = *self
            .index
            .get(mo)
            .ok_or_else(|| ParserError::Output(format!("MO '{mo}' was not registered")))?;
        if self.files[i].state == FileState::Skipped {
            return Ok(());
        }
        if values.len() != self.files[i].columns {
            return Err(ParserError::Output(format!(
                "row for '{mo}' has {} values, expected {}",
                values.len(),
                self.files[i].columns
            )));
        }
        self.row_buf.clear();
        self.encoder.encode_row(&mut self.row_buf, values);
        let slot = self.acquire(i)?;
        let s = self.slots[slot].as_mut().expect("slot just acquired");
        s.writer
            .write_all(&self.row_buf)
            .map_err(|e| ParserError::io(&self.files[i].path, e))
    }

    fn finish(&mut self) -> Result<Vec<PathBuf>, ParserError> {
        for i in 0..self.slots.len() {
            self.close_slot(i)?;
        }
        // Header-only files for registered MOs that received no rows.
        for f in &mut self.files {
            if f.state == FileState::Pending {
                let mut file = File::create(&f.path).map_err(|e| ParserError::io(&f.path, e))?;
                file.write_all(&f.header)
                    .map_err(|e| ParserError::io(&f.path, e))?;
                f.state = FileState::Created;
            }
        }
        Ok(self
            .files
            .iter()
            .filter(|f| f.state == FileState::Created)
            .map(|f| f.path.clone())
            .collect())
    }
}

struct SheetState {
    sheet: Worksheet,
    columns: usize,
    next_row: u32,
    truncated: bool,
}

/// Formatted multi-sheet Excel workbook (one sheet per MO).
struct XlsxSink {
    path: PathBuf,
    config: OutputConfig,
    sheets: Vec<SheetState>,
    index: HashMap<String, usize>,
    names: NameAllocator,
    header_format: Format,
    skip: bool,
    warnings: Vec<String>,
    finished: bool,
}

/// Excel rejects sheet names that start or end with `'`; leading/trailing
/// blanks are trimmed too. Must run *after* every truncation.
fn trim_sheet_edges(s: &str) -> &str {
    s.trim_matches([' ', '\''])
}

/// Make a valid, ≤31-char Excel sheet name.
pub fn sanitize_sheet_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if matches!(c, '[' | ']' | ':' | '*' | '?' | '/' | '\\') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = trim_sheet_edges(&cleaned);
    let cleaned = if cleaned.is_empty() { "Sheet" } else { cleaned };
    let cleaned = if cleaned.eq_ignore_ascii_case("history") {
        "History_"
    } else {
        cleaned
    };
    let truncated: String = cleaned.chars().take(31).collect();
    match trim_sheet_edges(&truncated) {
        "" => "Sheet".to_string(),
        t => t.to_string(),
    }
}

fn truncated_with_suffix(base: &str, n: Option<usize>) -> String {
    match n {
        None => base.to_string(),
        Some(n) => {
            let suffix = format!("~{n}");
            let keep = 31usize.saturating_sub(suffix.chars().count());
            let head: String = base.chars().take(keep).collect();
            let head = match trim_sheet_edges(&head) {
                "" => "Sheet",
                h => h,
            };
            format!("{head}{suffix}")
        }
    }
}

impl XlsxSink {
    fn new(dir: &Path, config: &OutputConfig) -> Self {
        let path = dir.join(format!(
            "{}parsed_output{}.xlsx",
            config.file_prefix, config.file_suffix
        ));
        let mut warnings = Vec::new();
        let skip = !config.overwrite && path.exists();
        if skip {
            warnings.push(format!(
                "kept existing workbook {} (overwrite disabled)",
                path.display()
            ));
        }
        Self {
            path,
            config: config.clone(),
            sheets: Vec::new(),
            index: HashMap::new(),
            names: NameAllocator::default(),
            header_format: Format::new().set_bold(),
            skip,
            warnings,
            finished: false,
        }
    }

    fn xerr(e: rust_xlsxwriter::XlsxError) -> ParserError {
        ParserError::Output(format!("xlsx: {e}"))
    }

    fn register(&mut self, mo: &str, columns: &[String]) -> Result<(), ParserError> {
        if self.index.contains_key(mo) {
            return Ok(());
        }
        let base = sanitize_sheet_name(mo);
        let name = self.names.allocate(|n| truncated_with_suffix(&base, n));
        let mut sheet = Worksheet::new();
        sheet.set_name(&name).map_err(Self::xerr)?;
        let ncols = columns.len().min(XLSX_MAX_COLS);
        if columns.len() > XLSX_MAX_COLS {
            self.warnings.push(format!(
                "sheet '{name}': {} columns exceed Excel's limit; extra columns dropped",
                columns.len()
            ));
        }
        for (c, col) in columns.iter().take(ncols).enumerate() {
            sheet
                .write_string_with_format(0, c as u16, col, &self.header_format)
                .map_err(Self::xerr)?;
        }
        sheet.set_freeze_panes(1, 0).map_err(Self::xerr)?;
        self.index.insert(mo.to_string(), self.sheets.len());
        self.sheets.push(SheetState {
            sheet,
            columns: columns.len(),
            next_row: 1,
            truncated: false,
        });
        Ok(())
    }

    fn write(&mut self, mo: &str, values: &[Option<String>]) -> Result<(), ParserError> {
        let i = *self
            .index
            .get(mo)
            .ok_or_else(|| ParserError::Output(format!("MO '{mo}' was not registered")))?;
        let st = &mut self.sheets[i];
        if values.len() != st.columns {
            return Err(ParserError::Output(format!(
                "row for '{mo}' has {} values, expected {}",
                values.len(),
                st.columns
            )));
        }
        if self.skip {
            return Ok(());
        }
        if st.next_row >= XLSX_MAX_ROWS {
            if !st.truncated {
                st.truncated = true;
                self.warnings.push(format!(
                    "sheet for '{mo}' truncated at Excel's {XLSX_MAX_ROWS} row limit"
                ));
            }
            return Ok(());
        }
        let row = st.next_row;
        for (c, v) in values.iter().take(XLSX_MAX_COLS).enumerate() {
            let text = match v {
                Some(v) => v.as_str(),
                None if self.config.null_value.is_empty() => continue,
                None => self.config.null_value.as_str(),
            };
            let col = c as u16;
            let numeric = is_numeric(text)
                && text.len() <= 15
                && !(text.len() > 1 && text.starts_with('0') && !text.starts_with("0."))
                && !(text.len() > 2 && text.starts_with("-0") && !text.starts_with("-0."));
            if numeric {
                if let Ok(n) = text.parse::<f64>() {
                    st.sheet.write_number(row, col, n).map_err(Self::xerr)?;
                    continue;
                }
            }
            if text.chars().count() > XLSX_MAX_CELL_CHARS {
                let cut: String = text.chars().take(XLSX_MAX_CELL_CHARS).collect();
                st.sheet.write_string(row, col, cut).map_err(Self::xerr)?;
            } else {
                st.sheet.write_string(row, col, text).map_err(Self::xerr)?;
            }
        }
        st.next_row += 1;
        Ok(())
    }

    fn finish(&mut self) -> Result<Vec<PathBuf>, ParserError> {
        if self.finished || self.skip {
            self.finished = true;
            return Ok(Vec::new());
        }
        self.finished = true;
        let mut workbook = Workbook::new();
        if self.sheets.is_empty() {
            let mut empty = Worksheet::new();
            empty.set_name("Summary").map_err(Self::xerr)?;
            empty
                .write_string(0, 0, "No rows were produced")
                .map_err(Self::xerr)?;
            workbook.push_worksheet(empty);
        }
        for mut st in std::mem::take(&mut self.sheets) {
            let last_col = st.columns.clamp(1, XLSX_MAX_COLS) as u16 - 1;
            let last_row = st.next_row.saturating_sub(1);
            if st.columns > 0 {
                st.sheet
                    .autofilter(0, 0, last_row, last_col)
                    .map_err(Self::xerr)?;
            }
            if st.next_row <= 5_000 {
                st.sheet.autofit();
            }
            workbook.push_worksheet(st.sheet);
        }
        workbook.save(&self.path).map_err(Self::xerr)?;
        Ok(vec![self.path.clone()])
    }
}

enum SinkImpl {
    Delimited(Box<DelimitedSink>),
    Xlsx(Box<XlsxSink>),
}

/// [`RowSink`] producing files in an output directory according to
/// [`OutputConfig`]: one CSV/TSV per MO, or one XLSX workbook.
pub struct FileOutputSink {
    inner: SinkImpl,
}

impl FileOutputSink {
    /// Create a sink writing into `output_dir` (created if missing).
    ///
    /// Fails for formats that are not file-based text/Excel outputs
    /// (`Parquet`, `DuckDb`, `ParquetAndDuckDb` are handled by `azimuth-engine`).
    pub fn new(output_dir: impl Into<PathBuf>, config: &OutputConfig) -> Result<Self, ParserError> {
        config.validate()?;
        let dir = output_dir.into();
        std::fs::create_dir_all(&dir).map_err(|e| ParserError::io(&dir, e))?;
        let inner = match config.format {
            OutputFormat::Csv | OutputFormat::Tsv | OutputFormat::CsvAndDuckDb => {
                SinkImpl::Delimited(Box::new(DelimitedSink::new(dir, config)?))
            }
            OutputFormat::Xlsx => SinkImpl::Xlsx(Box::new(XlsxSink::new(&dir, config))),
            other => {
                return Err(ParserError::UnsupportedFormat(format!(
                    "output format {other:?} is not file-based in azimuth-parsers; \
                     use azimuth-engine with ParserRegistry::parse_with_sink"
                )))
            }
        };
        Ok(Self { inner })
    }

    /// Change the maximum number of simultaneously open files (default 64).
    pub fn with_max_open_files(mut self, n: usize) -> Self {
        if let SinkImpl::Delimited(d) = &mut self.inner {
            d.max_open = n.max(1);
        }
        self
    }

    /// Existing files left untouched because `overwrite` is disabled.
    pub fn skipped_files(&self) -> Vec<PathBuf> {
        match &self.inner {
            SinkImpl::Delimited(d) => d.skipped.clone(),
            SinkImpl::Xlsx(x) if x.skip => vec![x.path.clone()],
            SinkImpl::Xlsx(_) => Vec::new(),
        }
    }

    /// How many times an evicted file had to be reopened in append mode.
    pub fn reopen_count(&self) -> u64 {
        match &self.inner {
            SinkImpl::Delimited(d) => d.reopened,
            SinkImpl::Xlsx(_) => 0,
        }
    }

    /// Number of currently open file handles.
    pub fn open_files(&self) -> usize {
        match &self.inner {
            SinkImpl::Delimited(d) => d.slots.iter().filter(|s| s.is_some()).count(),
            SinkImpl::Xlsx(_) => 0,
        }
    }
}

impl RowSink for FileOutputSink {
    fn register_mo(&mut self, mo_name: &str, columns: &[String]) -> Result<(), ParserError> {
        match &mut self.inner {
            SinkImpl::Delimited(d) => d.register(mo_name, columns),
            SinkImpl::Xlsx(x) => x.register(mo_name, columns),
        }
    }

    fn write_row(&mut self, mo_name: &str, values: &[Option<String>]) -> Result<(), ParserError> {
        match &mut self.inner {
            SinkImpl::Delimited(d) => d.write(mo_name, values),
            SinkImpl::Xlsx(x) => x.write(mo_name, values),
        }
    }

    fn finish(&mut self) -> Result<Vec<PathBuf>, ParserError> {
        match &mut self.inner {
            SinkImpl::Delimited(d) => d.finish(),
            SinkImpl::Xlsx(x) => x.finish(),
        }
    }

    fn output_path(&self, mo_name: &str) -> Option<PathBuf> {
        match &self.inner {
            SinkImpl::Delimited(d) => d.index.get(mo_name).and_then(|&i| {
                let f = &d.files[i];
                (f.state != FileState::Skipped).then(|| f.path.clone())
            }),
            SinkImpl::Xlsx(x) => (x.index.contains_key(mo_name) && !x.skip).then(|| x.path.clone()),
        }
    }

    fn take_warnings(&mut self) -> Vec<String> {
        match &mut self.inner {
            SinkImpl::Delimited(d) => std::mem::take(&mut d.warnings),
            SinkImpl::Xlsx(x) => std::mem::take(&mut x.warnings),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::LineEnding;

    fn enc(cfg: &OutputConfig, vals: &[Option<&str>]) -> String {
        let e = DelimitedEncoder::new(cfg).unwrap();
        let mut out = Vec::new();
        e.encode_row(&mut out, vals);
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn minimal_quoting_per_delimiter() {
        let cfg = OutputConfig::default();
        assert_eq!(
            enc(&cfg, &[Some("a"), Some("b,c"), Some("say \"hi\"")]),
            "a,\"b,c\",\"say \"\"hi\"\"\"\n"
        );
        let cfg = OutputConfig {
            delimiter: ' ',
            ..Default::default()
        };
        assert_eq!(enc(&cfg, &[Some("a b"), Some("c")]), "\"a b\" c\n");
        let cfg = OutputConfig {
            delimiter: ';',
            ..Default::default()
        };
        assert_eq!(enc(&cfg, &[Some("a,b"), Some("c;d")]), "a,b;\"c;d\"\n");
    }

    #[test]
    fn always_and_non_numeric() {
        let cfg = OutputConfig {
            quoting: QuotingMode::Always,
            null_value: "NULL".into(),
            ..Default::default()
        };
        assert_eq!(enc(&cfg, &[Some("1"), None]), "\"1\",\"NULL\"\n");
        let cfg = OutputConfig {
            quoting: QuotingMode::NonNumeric,
            line_ending: LineEnding::Crlf,
            ..Default::default()
        };
        assert_eq!(enc(&cfg, &[Some("1.5"), Some("x"), None]), "1.5,\"x\",\r\n");
    }

    #[test]
    fn numeric_detection() {
        assert!(is_numeric("42"));
        assert!(is_numeric("-1.5e3"));
        assert!(!is_numeric("inf"));
        assert!(!is_numeric(""));
        assert!(!is_numeric(" 1"));
        assert!(!is_numeric("1-1"));
    }

    #[test]
    fn sheet_names() {
        assert_eq!(sanitize_sheet_name("a/b:c"), "a_b_c");
        assert_eq!(sanitize_sheet_name(&"x".repeat(40)).len(), 31);
        assert_eq!(
            truncated_with_suffix(&"x".repeat(31), Some(2))
                .chars()
                .count(),
            31
        );
    }

    #[test]
    fn sheet_names_trim_after_truncation_and_drop_controls() {
        // Apostrophe lands exactly at char 31 after truncation.
        let name = format!("{}'abc", "x".repeat(30));
        let s = sanitize_sheet_name(&name);
        assert_eq!(s, "x".repeat(30));
        assert!(!s.ends_with('\''));
        assert_eq!(sanitize_sheet_name(" 'foo' "), "foo");
        assert_eq!(sanitize_sheet_name("a\tb\nc\r\0"), "a_b_c__");
        assert_eq!(sanitize_sheet_name("''"), "Sheet");
        assert_eq!(sanitize_sheet_name("   "), "Sheet");
        // Space at char 31 is trimmed too.
        assert_eq!(
            sanitize_sheet_name(&format!("{} tail", "y".repeat(30))),
            "y".repeat(30)
        );
        // Suffixed variant also trims the truncated head.
        let base = format!("{}'zz", "q".repeat(28));
        assert_eq!(
            truncated_with_suffix(&base, Some(2)),
            format!("{}~2", "q".repeat(28))
        );
        assert_eq!(truncated_with_suffix("'", Some(3)), "Sheet~3");
    }

    #[test]
    fn name_allocator_is_case_insensitive() {
        let mut a = NameAllocator::default();
        assert_eq!(
            a.allocate(|n| n.map_or("Cell.csv".into(), |n| format!("Cell_{n}.csv"))),
            "Cell.csv"
        );
        assert_eq!(
            a.allocate(|n| n.map_or("CELL.csv".into(), |n| format!("CELL_{n}.csv"))),
            "CELL_2.csv"
        );
    }
}
