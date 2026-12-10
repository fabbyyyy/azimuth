//! Shared two-pass streaming driver used by every vendor parser.
//!
//! Pass 1 (*discovery*) streams every source and records, per MO, the union of
//! columns in first-seen order plus per-file metadata (e.g. footer timestamps).
//! Sources are scanned in parallel and merged in input order, so the result is
//! deterministic.
//!
//! The output plan is then computed once from [`OutputConfig`]: MO filters,
//! meta-column toggle, column include/exclude, ordering and casing.
//!
//! Pass 2 (*emission*) streams the sources again and writes rows aligned with
//! the final schema into a [`RowSink`].

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

use rayon::prelude::*;

use crate::error::ParserError;
use crate::output::{matches_pattern, ColumnOrder, OutputConfig};
use crate::parser::{check_cancelled, ParseCancelToken, ParseRequest, ProgressSink};
use crate::report::{
    InspectReport, MoInspection, MoSummary, ParsePhase, ParseProgress, ParseSummary,
};
use crate::sink::RowSink;
use crate::sources::{expand_inputs, InputSource, SourceOptions, SourceSet, SNIFF_BYTES};
use crate::vendor::VendorFormat;
use crate::writer::FileOutputSink;

/// A `(column, value)` pair produced by a scanner.
pub(crate) type Field = (String, String);

/// Identity columns kept first by [`ColumnOrder::AlphabeticalKeysFirst`].
pub const DEFAULT_KEY_COLUMNS: [&str; 10] = [
    "FILENAME",
    "DATETIME",
    "SUBNETWORK",
    "MECONTEXT",
    "MANAGEDELEMENT",
    "DN",
    "MO_ID",
    "NE_NAME",
    "NODE_NAME",
    "CLASS",
];

/// Receives records from a scanner.
pub(crate) trait RecordVisitor {
    /// Whether records for `mo` are wanted (lets scanners skip work).
    fn wants(&self, mo: &str) -> bool;
    fn record(&mut self, mo: &str, fields: Vec<Field>) -> Result<(), ParserError>;
}

/// Format-specific streaming scanner.
pub(crate) trait FormatScanner: Send + Sync {
    fn format(&self) -> VendorFormat;

    /// Per-file metadata columns controlled by `include_meta_columns`.
    fn meta_columns(&self) -> &'static [&'static str];

    /// Extra identity columns (exact names) kept first when sorting.
    fn key_columns(&self) -> &'static [&'static str] {
        &[]
    }

    /// Pattern-based identity columns (e.g. BulkCM `*_id`).
    fn is_key_column(&self, name: &str) -> bool {
        let _ = name;
        false
    }

    /// Whether this scanner handles the source (name + head bytes).
    fn accepts(&self, source: &InputSource, head: &[u8]) -> bool {
        crate::sources::detect_format_from(source.logical_name(), head) == Some(self.format())
    }

    /// Stream one source, emitting records through `ctx`.
    fn scan(&self, ctx: &mut ScanCtx<'_>) -> Result<(), ParserError>;
}

/// Per-source scanning context.
pub(crate) struct ScanCtx<'a> {
    pub source: &'a InputSource,
    pub config: &'a OutputConfig,
    /// True during pass 1.
    pub discovering: bool,
    /// Per-source metadata (pass 1 fills it; pass 2 starts from pass-1 values).
    pub meta: BTreeMap<String, String>,
    visitor: &'a mut dyn RecordVisitor,
    cancel: &'a ParseCancelToken,
    counter: Arc<AtomicU64>,
    reporter: &'a (dyn Fn(u64) + Sync),
    reported: u64,
    ticks: u32,
    pub rows: u64,
}

impl<'a> ScanCtx<'a> {
    fn new(
        source: &'a InputSource,
        config: &'a OutputConfig,
        discovering: bool,
        meta: BTreeMap<String, String>,
        visitor: &'a mut dyn RecordVisitor,
        cancel: &'a ParseCancelToken,
        reporter: &'a (dyn Fn(u64) + Sync),
    ) -> Self {
        Self {
            source,
            config,
            discovering,
            meta,
            visitor,
            cancel,
            counter: Arc::new(AtomicU64::new(0)),
            reporter,
            reported: 0,
            ticks: 0,
            rows: 0,
        }
    }

    /// Open the source as a streaming reader (counted for progress).
    pub fn open<T>(
        &mut self,
        f: impl FnOnce(&mut dyn BufRead, &mut ScanCtx<'a>) -> Result<T, ParserError>,
    ) -> Result<T, ParserError> {
        let source = self.source;
        let counter = self.counter.clone();
        let out = source.with_counted_reader(&counter, |r| f(r, self));
        self.report();
        out
    }

    /// Cheap progress/cancel hook; call once per element/line/record.
    #[inline]
    pub fn tick(&mut self) -> Result<(), ParserError> {
        self.ticks = self.ticks.wrapping_add(1);
        if self.ticks & 0x3FF == 0 {
            check_cancelled(self.cancel)?;
            self.report();
        }
        Ok(())
    }

    /// Check the cancel token right now.
    pub fn check_cancel(&self) -> Result<(), ParserError> {
        check_cancelled(self.cancel)
    }

    /// Report raw bytes read since the last report.
    pub fn report(&mut self) {
        let now = self.counter.load(Ordering::Relaxed);
        if now > self.reported {
            (self.reporter)(now - self.reported);
            self.reported = now;
        }
    }

    /// Account for bytes read outside [`open`](Self::open) (e.g. spreadsheets).
    pub fn add_bytes(&mut self, n: u64) {
        self.counter.fetch_add(n, Ordering::Relaxed);
        self.report();
    }

    pub fn wants(&self, mo: &str) -> bool {
        self.visitor.wants(mo)
    }

    /// Emit one record.
    pub fn emit(&mut self, mo: &str, fields: Vec<Field>) -> Result<(), ParserError> {
        self.rows += 1;
        if self.visitor.wants(mo) {
            self.visitor.record(mo, fields)?;
        }
        self.tick()
    }

    pub fn file_name(&self) -> &str {
        self.source.base_name()
    }

    pub fn meta_value(&self, key: &str) -> String {
        self.meta.get(key).cloned().unwrap_or_default()
    }

    pub fn set_meta(&mut self, key: &str, value: impl Into<String>) {
        self.meta.insert(key.to_string(), value.into());
    }

    pub fn list_separator(&self) -> &str {
        &self.config.list_separator
    }

    /// Build a `Malformed` error for this source.
    pub fn malformed(
        &self,
        location: impl Into<String>,
        message: impl Into<String>,
    ) -> ParserError {
        ParserError::Malformed {
            path: self.source.path(),
            location: location.into(),
            message: message.into(),
        }
    }
}

/// Discovered schema of one MO.
#[derive(Debug, Clone, Default)]
pub(crate) struct MoDiscovery {
    pub name: String,
    pub columns: Vec<String>,
    seen: HashSet<String>,
    pub count: u64,
}

/// Pass-1 collector.
#[derive(Debug, Default)]
pub(crate) struct Discovery {
    pub mos: Vec<MoDiscovery>,
    index: HashMap<String, usize>,
    filter: Option<(Vec<String>, Vec<String>)>,
}

impl Discovery {
    fn with_filter(config: Option<&OutputConfig>) -> Self {
        Self {
            filter: config.map(|c| (c.include_mos.clone(), c.exclude_mos.clone())),
            ..Default::default()
        }
    }

    fn entry(&mut self, mo: &str) -> &mut MoDiscovery {
        let i = match self.index.get(mo) {
            Some(&i) => i,
            None => {
                self.index.insert(mo.to_string(), self.mos.len());
                self.mos.push(MoDiscovery {
                    name: mo.to_string(),
                    ..Default::default()
                });
                self.mos.len() - 1
            }
        };
        &mut self.mos[i]
    }

    fn merge(&mut self, other: Discovery) {
        for mo in other.mos {
            let e = self.entry(&mo.name);
            e.count += mo.count;
            for c in mo.columns {
                if e.seen.insert(c.clone()) {
                    e.columns.push(c);
                }
            }
        }
    }
}

impl RecordVisitor for Discovery {
    fn wants(&self, mo: &str) -> bool {
        match &self.filter {
            None => true,
            Some((inc, exc)) => {
                (inc.is_empty() || inc.iter().any(|p| matches_pattern(p, mo)))
                    && !exc.iter().any(|p| matches_pattern(p, mo))
            }
        }
    }

    fn record(&mut self, mo: &str, fields: Vec<Field>) -> Result<(), ParserError> {
        let e = self.entry(mo);
        e.count += 1;
        for (k, _) in fields {
            if !e.seen.contains(&k) {
                e.seen.insert(k.clone());
                e.columns.push(k);
            }
        }
        Ok(())
    }
}

/// Final output schema of one MO.
#[derive(Debug, Clone)]
pub(crate) struct MoPlan {
    pub name: String,
    pub columns: Vec<String>,
    map: HashMap<String, usize>,
}

#[derive(Debug, Default)]
pub(crate) struct Plan {
    pub mos: Vec<MoPlan>,
    index: HashMap<String, usize>,
}

fn key_rank(scanner: &dyn FormatScanner, name: &str) -> Option<usize> {
    let eq = |k: &&str| k.eq_ignore_ascii_case(name);
    if let Some(i) = scanner.meta_columns().iter().position(eq) {
        return Some(i);
    }
    if let Some(i) = DEFAULT_KEY_COLUMNS.iter().position(eq) {
        return Some(100 + i);
    }
    if let Some(i) = scanner.key_columns().iter().position(eq) {
        return Some(200 + i);
    }
    scanner.is_key_column(name).then_some(1000)
}

fn is_meta(scanner: &dyn FormatScanner, name: &str) -> bool {
    scanner
        .meta_columns()
        .iter()
        .any(|m| m.eq_ignore_ascii_case(name))
}

/// Compute the output plan from discovered schemas and the output config.
pub(crate) fn build_plan(
    scanner: &dyn FormatScanner,
    discovery: &Discovery,
    config: &OutputConfig,
) -> Plan {
    let mut plan = Plan::default();
    for mo in &discovery.mos {
        if !config.is_mo_selected(&mo.name) {
            continue;
        }
        // (original, output name, key rank)
        let mut cols: Vec<(String, String, Option<usize>)> = Vec::new();
        for c in &mo.columns {
            let meta = is_meta(scanner, c);
            if meta && !config.include_meta_columns {
                continue;
            }
            let out = config.transform_column(c);
            let rank = key_rank(scanner, c);
            if rank.is_none()
                && !config.include_columns.is_empty()
                && !config
                    .include_columns
                    .iter()
                    .any(|p| matches_pattern(p, c) || matches_pattern(p, &out))
            {
                continue;
            }
            if config
                .exclude_columns
                .iter()
                .any(|p| matches_pattern(p, c) || matches_pattern(p, &out))
            {
                continue;
            }
            cols.push((c.clone(), out, rank));
        }
        match config.column_order {
            ColumnOrder::Discovered => {}
            ColumnOrder::Alphabetical => {
                cols.sort_by_cached_key(|c| c.1.to_lowercase());
            }
            ColumnOrder::AlphabeticalKeysFirst => {
                let (mut keys, mut rest): (Vec<_>, Vec<_>) =
                    cols.into_iter().partition(|c| c.2.is_some());
                keys.sort_by_key(|c| c.2.unwrap_or(usize::MAX));
                rest.sort_by_cached_key(|c| c.1.to_lowercase());
                keys.extend(rest);
                cols = keys;
            }
        }
        // Case-insensitive de-duplication of output names (DuckDB/Excel safe).
        let mut used: HashSet<String> = HashSet::new();
        let mut columns = Vec::with_capacity(cols.len());
        let mut map = HashMap::with_capacity(cols.len());
        for (orig, out, _) in cols {
            let mut name = out.clone();
            let mut n = 2;
            while !used.insert(name.to_lowercase()) {
                name = format!("{out}_{n}");
                n += 1;
            }
            map.insert(orig, columns.len());
            columns.push(name);
        }
        plan.index.insert(mo.name.clone(), plan.mos.len());
        plan.mos.push(MoPlan {
            name: mo.name.clone(),
            columns,
            map,
        });
    }
    plan
}

/// Pass-2 visitor aligning records with the plan and writing to a sink.
struct Emitter<'p> {
    plan: &'p Plan,
    sink: &'p mut dyn RowSink,
    rows: Vec<u64>,
    truncated: Vec<std::cell::Cell<bool>>,
    max_rows: Option<u64>,
    separator: String,
    total_rows: u64,
}

impl RecordVisitor for Emitter<'_> {
    fn wants(&self, mo: &str) -> bool {
        match self.plan.index.get(mo) {
            None => false,
            Some(&i) => match self.max_rows {
                Some(m) if self.rows[i] >= m => {
                    // Another record exists beyond the cap.
                    self.truncated[i].set(true);
                    false
                }
                _ => true,
            },
        }
    }

    fn record(&mut self, mo: &str, fields: Vec<Field>) -> Result<(), ParserError> {
        let Some(&i) = self.plan.index.get(mo) else {
            return Ok(());
        };
        if let Some(m) = self.max_rows {
            if self.rows[i] >= m {
                self.truncated[i].set(true);
                return Ok(());
            }
        }
        let p = &self.plan.mos[i];
        let mut values: Vec<Option<String>> = vec![None; p.columns.len()];
        for (k, v) in fields {
            if let Some(&c) = p.map.get(&k) {
                match &mut values[c] {
                    Some(existing) => {
                        existing.push_str(&self.separator);
                        existing.push_str(&v);
                    }
                    slot @ None => *slot = Some(v),
                }
            }
        }
        self.sink.write_row(&p.name, &values)?;
        self.rows[i] += 1;
        self.total_rows += 1;
        Ok(())
    }
}

/// Pass-1 result of one source: its schema and metadata.
type ScannedSource = (Discovery, BTreeMap<String, String>);

/// Outcome of pass 1 over a set of sources.
pub(crate) struct DiscoveryRun {
    pub discovery: Discovery,
    /// Per-source metadata, `None` for sources that failed.
    pub meta: Vec<Option<BTreeMap<String, String>>>,
    pub failures: Vec<(usize, ParserError)>,
}

/// Pass 1 over `sources` (parallel, merged in order).
pub(crate) fn discover(
    scanner: &dyn FormatScanner,
    sources: &[InputSource],
    config: &OutputConfig,
    filter_mos: bool,
    cancel: &ParseCancelToken,
    on_bytes: &(dyn Fn(u64) + Sync),
    on_file: &(dyn Fn(usize) + Sync),
) -> Result<DiscoveryRun, ParserError> {
    let scan_one = |i: usize, source: &InputSource| {
        on_file(i);
        let mut disc = Discovery::with_filter(filter_mos.then_some(config));
        let res = {
            let mut ctx = ScanCtx::new(
                source,
                config,
                true,
                BTreeMap::new(),
                &mut disc,
                cancel,
                on_bytes,
            );
            scanner.scan(&mut ctx).map(|_| ctx.meta)
        };
        res.map(|meta| (disc, meta))
    };
    let results: Vec<Result<ScannedSource, ParserError>> = if sources.len() > 1 {
        sources
            .par_iter()
            .enumerate()
            .map(|(i, s)| scan_one(i, s))
            .collect()
    } else {
        sources
            .iter()
            .enumerate()
            .map(|(i, s)| scan_one(i, s))
            .collect()
    };
    check_cancelled(cancel)?;
    let mut run = DiscoveryRun {
        discovery: Discovery::default(),
        meta: Vec::with_capacity(sources.len()),
        failures: Vec::new(),
    };
    for (i, r) in results.into_iter().enumerate() {
        match r {
            Ok((d, meta)) => {
                run.discovery.merge(d);
                run.meta.push(Some(meta));
            }
            Err(ParserError::Cancelled) => return Err(ParserError::Cancelled),
            Err(e) => {
                run.meta.push(None);
                run.failures.push((i, e));
            }
        }
    }
    Ok(run)
}

/// Sources selected for one scanner, plus what was skipped and why.
#[derive(Debug, Default)]
pub(crate) struct Selection {
    pub sources: Vec<InputSource>,
    pub warnings: Vec<String>,
    pub skipped: Vec<PathBuf>,
}

/// Keep sources this scanner should handle. With `strict`, only sources that
/// positively sniff as this format are kept; otherwise sources that sniff as
/// no known format are attempted too.
pub(crate) fn select_sources(
    scanner: &dyn FormatScanner,
    set: SourceSet,
    strict: bool,
) -> Selection {
    let mut keep = Vec::new();
    let mut warnings = set.warnings;
    let mut skipped = Vec::new();
    for s in set.sources {
        let head = match s.read_head(SNIFF_BYTES) {
            Ok(h) => h,
            Err(e) => {
                warnings.push(format!("skipped {}: {e}", s.display_name()));
                skipped.push(s.path());
                continue;
            }
        };
        if scanner.accepts(&s, &head) {
            keep.push(s);
            continue;
        }
        let other = crate::sources::detect_format_from(s.logical_name(), &head);
        if !strict && other.is_none() {
            keep.push(s);
        } else {
            let why = match other {
                Some(f) => format!("detected as {}", f.label()),
                None => "unrecognised format".to_string(),
            };
            warnings.push(format!(
                "skipped {} ({why}; parsing as {})",
                s.display_name(),
                scanner.format().label()
            ));
            skipped.push(s.path());
        }
    }
    Selection {
        sources: keep,
        warnings,
        skipped,
    }
}

/// Run both passes over already-selected sources into `sink`.
pub(crate) fn run_with_sink(
    scanner: &dyn FormatScanner,
    selection: Selection,
    config: &OutputConfig,
    sink: &mut dyn RowSink,
    progress: ProgressSink<'_>,
    cancel: &ParseCancelToken,
) -> Result<ParseSummary, ParserError> {
    config.validate()?;
    let Selection {
        sources,
        mut warnings,
        mut skipped,
    } = selection;
    let mut summary = ParseSummary::new(scanner.format());
    check_cancelled(cancel)?;
    if sources.is_empty() {
        return Err(ParserError::UnsupportedFormat(format!(
            "no input files could be parsed as {}{}",
            scanner.format().label(),
            warnings
                .first()
                .map(|w| format!(" ({w})"))
                .unwrap_or_default()
        )));
    }
    let n = sources.len();
    let total: u64 = sources.iter().map(InputSource::size_hint).sum();
    let bytes_total = total.saturating_mul(2).max(1);

    // ---- Pass 1: discovery ------------------------------------------------
    let done = AtomicU64::new(0);
    let files_done = AtomicUsize::new(0);
    let names: Vec<PathBuf> = sources.iter().map(InputSource::path).collect();
    progress(ParseProgress {
        phase: ParsePhase::Discovering,
        files_total: n,
        bytes_total,
        message: Some(format!(
            "Discovering schema in {n} file(s) as {}",
            scanner.format().label()
        )),
        ..Default::default()
    });
    let on_bytes = |delta: u64| {
        let d = done.fetch_add(delta, Ordering::Relaxed) + delta;
        progress(ParseProgress {
            phase: ParsePhase::Discovering,
            files_total: n,
            files_done: files_done.load(Ordering::Relaxed),
            bytes_done: d.min(total),
            bytes_total,
            ..Default::default()
        });
    };
    let on_file = |i: usize| {
        let f = files_done.fetch_add(1, Ordering::Relaxed);
        progress(ParseProgress {
            phase: ParsePhase::Discovering,
            current_file: Some(names[i].clone()),
            files_total: n,
            files_done: f,
            bytes_done: done.load(Ordering::Relaxed).min(total),
            bytes_total,
            ..Default::default()
        });
    };
    let run = discover(scanner, &sources, config, true, cancel, &on_bytes, &on_file)?;
    let mut first_error = None;
    let failed: HashSet<usize> = run.failures.iter().map(|(i, _)| *i).collect();
    for (i, e) in run.failures {
        warnings.push(format!("skipped {}: {e}", sources[i].display_name()));
        skipped.push(sources[i].path());
        first_error.get_or_insert(e);
    }
    if failed.len() == n {
        return Err(first_error.unwrap_or(ParserError::Other("all inputs failed".into())));
    }

    // ---- Plan ---------------------------------------------------------------
    let plan = build_plan(scanner, &run.discovery, config);
    for mo in &plan.mos {
        sink.register_mo(&mo.name, &mo.columns)?;
    }

    // ---- Pass 2: emission ---------------------------------------------------
    let mut emitter = Emitter {
        plan: &plan,
        sink: &mut *sink,
        rows: vec![0; plan.mos.len()],
        truncated: vec![std::cell::Cell::new(false); plan.mos.len()],
        max_rows: config.max_rows_per_mo.map(|m| m as u64),
        separator: config.list_separator.clone(),
        total_rows: 0,
    };
    let done2 = AtomicU64::new(0);
    let mut processed = 0usize;
    let mut bytes_processed = 0u64;
    let rows_seen = AtomicU64::new(0);
    for (i, source) in sources.iter().enumerate() {
        if failed.contains(&i) {
            continue;
        }
        check_cancelled(cancel)?;
        progress(ParseProgress {
            phase: ParsePhase::Parsing,
            current_file: Some(source.path()),
            files_total: n,
            files_done: processed,
            bytes_done: total + done2.load(Ordering::Relaxed).min(total),
            bytes_total,
            rows_emitted: emitter.total_rows,
            message: Some(format!("Parsing {}", source.display_name())),
        });
        let on_bytes2 = |delta: u64| {
            let d = done2.fetch_add(delta, Ordering::Relaxed) + delta;
            progress(ParseProgress {
                phase: ParsePhase::Parsing,
                current_file: Some(names[i].clone()),
                files_total: n,
                files_done: processed,
                bytes_done: total + d.min(total),
                bytes_total,
                rows_emitted: rows_seen.load(Ordering::Relaxed),
                message: None,
            });
        };
        let meta = run.meta[i].clone().unwrap_or_default();
        let res = {
            let mut ctx = ScanCtx::new(
                source,
                config,
                false,
                meta,
                &mut emitter,
                cancel,
                &on_bytes2,
            );
            scanner.scan(&mut ctx)
        };
        rows_seen.store(emitter.total_rows, Ordering::Relaxed);
        match res {
            Ok(()) => {
                processed += 1;
                bytes_processed += source.size_hint();
            }
            Err(ParserError::Cancelled) => return Err(ParserError::Cancelled),
            Err(e) => {
                warnings.push(format!(
                    "error while emitting {} (partial rows kept): {e}",
                    source.display_name()
                ));
                skipped.push(source.path());
            }
        }
    }
    let rows = std::mem::take(&mut emitter.rows);
    let truncated = std::mem::take(&mut emitter.truncated);
    let total_rows = emitter.total_rows;
    drop(emitter);

    // ---- Finish -------------------------------------------------------------
    progress(ParseProgress {
        phase: ParsePhase::Writing,
        files_total: n,
        files_done: processed,
        bytes_done: bytes_total,
        bytes_total,
        rows_emitted: total_rows,
        message: Some("Finalising outputs".into()),
        ..Default::default()
    });
    sink.finish()?;
    warnings.extend(sink.take_warnings());
    for (i, mo) in plan.mos.iter().enumerate() {
        if truncated[i].get() {
            warnings.push(format!(
                "MO '{}' truncated at {} rows (max_rows_per_mo)",
                mo.name, rows[i]
            ));
        }
        summary.mos.push(MoSummary {
            mo_name: mo.name.clone(),
            row_count: rows[i],
            columns: mo.columns.clone(),
            output_path: sink.output_path(&mo.name),
            table_name: None,
        });
    }
    summary.files_processed = processed;
    summary.files_skipped = skipped;
    summary.bytes_processed = bytes_processed;
    summary.total_rows = total_rows;
    summary.warnings = warnings;
    summary.finished_at = chrono::Utc::now();
    progress(ParseProgress {
        phase: ParsePhase::Finished,
        files_total: n,
        files_done: processed,
        bytes_done: bytes_total,
        bytes_total,
        rows_emitted: total_rows,
        message: Some(format!(
            "Parsed {total_rows} rows into {} MO(s)",
            summary.mos.len()
        )),
        ..Default::default()
    });
    Ok(summary)
}

/// Pass-1-only inspection of already-selected sources.
pub(crate) fn run_inspect(
    scanner: &dyn FormatScanner,
    sources: Vec<InputSource>,
    mut warnings: Vec<String>,
    cancel: &ParseCancelToken,
) -> Result<InspectReport, ParserError> {
    let config = OutputConfig::default();
    let noop = |_: u64| {};
    let noop_file = |_: usize| {};
    let run = discover(scanner, &sources, &config, false, cancel, &noop, &noop_file)?;
    for (i, e) in &run.failures {
        warnings.push(format!("failed {}: {e}", sources[*i].display_name()));
    }
    let mut metadata = BTreeMap::new();
    if let Some(first) = run.meta.iter().flatten().next() {
        metadata.extend(first.clone());
    }
    metadata.insert("vendor_format".into(), scanner.format().id().into());
    metadata.insert("source_count".into(), sources.len().to_string());
    Ok(InspectReport {
        detected_format: Some(scanner.format()),
        files: sources.iter().map(InputSource::path).collect(),
        total_bytes: sources.iter().map(InputSource::size_hint).sum(),
        mos: run
            .discovery
            .mos
            .into_iter()
            .map(|m| MoInspection {
                mo_name: m.name,
                instance_count: m.count,
                attributes: m.columns,
            })
            .collect(),
        metadata,
        warnings,
    })
}

/// Expand + select + parse into a sink (used by every `TelecomParser`).
pub(crate) fn parse_inputs_with_sink(
    scanner: &dyn FormatScanner,
    request: &ParseRequest,
    options: &SourceOptions,
    sink: &mut dyn RowSink,
    progress: ProgressSink<'_>,
    cancel: &ParseCancelToken,
) -> Result<ParseSummary, ParserError> {
    progress(ParseProgress {
        phase: ParsePhase::Extracting,
        message: Some("Expanding inputs".into()),
        ..Default::default()
    });
    let set = expand_inputs(&request.inputs, options)?;
    let selection = select_sources(scanner, set, false);
    run_with_sink(scanner, selection, &request.output, sink, progress, cancel)
}

/// Build a [`FileOutputSink`] for `request` (requires `output_dir`).
pub(crate) fn file_sink_for(request: &ParseRequest) -> Result<FileOutputSink, ParserError> {
    let dir = request.output_dir.as_ref().ok_or_else(|| {
        ParserError::InvalidConfig("output_dir is required for file outputs".into())
    })?;
    FileOutputSink::new(dir, &request.output)
}

/// Expand + select + inspect (used by every `TelecomParser`).
pub(crate) fn inspect_inputs(
    scanner: &dyn FormatScanner,
    inputs: &[PathBuf],
    options: &SourceOptions,
    cancel: &ParseCancelToken,
) -> Result<InspectReport, ParserError> {
    let set = expand_inputs(inputs, options)?;
    let selection = select_sources(scanner, set, false);
    run_inspect(scanner, selection.sources, selection.warnings, cancel)
}

/// `TelecomParser::can_parse` helper.
pub(crate) fn can_parse_path(scanner: &dyn FormatScanner, path: &Path, head: &[u8]) -> bool {
    crate::sources::detect_format_from(&path.to_string_lossy(), head) == Some(scanner.format())
}

/// Implement [`TelecomParser`](crate::parser::TelecomParser) for a scanner type.
macro_rules! impl_telecom_parser {
    ($ty:ty) => {
        impl $crate::parser::TelecomParser for $ty {
            fn format(&self) -> $crate::vendor::VendorFormat {
                $crate::driver::FormatScanner::format(self)
            }

            fn can_parse(&self, path: &std::path::Path, head: &[u8]) -> bool {
                $crate::driver::can_parse_path(self, path, head)
            }

            fn inspect(
                &self,
                inputs: &[std::path::PathBuf],
                cancel: &$crate::parser::ParseCancelToken,
            ) -> Result<$crate::report::InspectReport, $crate::error::ParserError> {
                $crate::driver::inspect_inputs(
                    self,
                    inputs,
                    &$crate::sources::SourceOptions::default(),
                    cancel,
                )
            }

            fn parse(
                &self,
                request: &$crate::parser::ParseRequest,
                progress: $crate::parser::ProgressSink<'_>,
                cancel: &$crate::parser::ParseCancelToken,
            ) -> Result<$crate::report::ParseSummary, $crate::error::ParserError> {
                request.output.validate()?;
                let mut sink = $crate::driver::file_sink_for(request)?;
                $crate::driver::parse_inputs_with_sink(
                    self,
                    request,
                    &$crate::sources::SourceOptions::default(),
                    &mut sink,
                    progress,
                    cancel,
                )
            }

            fn parse_with_sink(
                &self,
                request: &$crate::parser::ParseRequest,
                sink: &mut dyn $crate::sink::RowSink,
                progress: $crate::parser::ProgressSink<'_>,
                cancel: &$crate::parser::ParseCancelToken,
            ) -> Result<$crate::report::ParseSummary, $crate::error::ParserError> {
                $crate::driver::parse_inputs_with_sink(
                    self,
                    request,
                    &$crate::sources::SourceOptions::default(),
                    sink,
                    progress,
                    cancel,
                )
            }
        }
    };
}
pub(crate) use impl_telecom_parser;

/// Shared helpers for scanners.
pub(crate) mod util {
    use super::Field;

    /// Split a Huawei switch value `A-1&B-0` into `(PARAM_A, 1), (PARAM_B, 0)`.
    pub fn split_switches(name: &str, value: &str) -> Option<Vec<Field>> {
        if name.to_ascii_uppercase().ends_with("NAME") {
            return None;
        }
        let value = value.trim();
        if value.is_empty() {
            return None;
        }
        let mut out = Vec::new();
        for part in value.split('&') {
            let part = part.trim();
            let (k, v) = part.rsplit_once('-')?;
            let valid_key = k.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            let valid_val = !v.is_empty() && v.chars().all(|c| c.is_ascii_digit());
            if !valid_key || !valid_val {
                return None;
            }
            out.push((format!("{name}_{k}"), v.to_string()));
        }
        Some(out)
    }

    /// `20260101000000` → `2026-01-01 00:00:00` from a file name.
    pub fn datetime_from_file_name(name: &str) -> Option<String> {
        static DIGIT_RUNS: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
        let re = DIGIT_RUNS.get_or_init(|| regex::Regex::new(r"\d+").expect("valid regex"));
        // Prefer a full `YYYYMMDDhhmmss` stamp, else the first `YYYYMMDDhhmm`.
        let runs: Vec<&str> = re.find_iter(name).map(|m| m.as_str()).collect();
        let best = runs
            .iter()
            .rev()
            .find(|r| r.len() == 14)
            .or_else(|| runs.iter().find(|r| r.len() == 12))
            .copied();
        let d = best?;
        let (y, mo, da, h, mi) = (&d[0..4], &d[4..6], &d[6..8], &d[8..10], &d[10..12]);
        let s = if d.len() == 14 { &d[12..14] } else { "00" };
        Some(format!("{y}-{mo}-{da} {h}:{mi}:{s}"))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn switches() {
            assert_eq!(
                split_switches("FLAGS", "A-1&B_2-0").unwrap(),
                vec![
                    ("FLAGS_A".to_string(), "1".to_string()),
                    ("FLAGS_B_2".to_string(), "0".to_string())
                ]
            );
            assert!(split_switches("CELLNAME", "A-1&B-0").is_none());
            assert!(split_switches("DATE", "2026-01-01").is_none());
            assert!(split_switches("X", "plain").is_none());
        }

        #[test]
        fn file_datetimes() {
            assert_eq!(
                datetime_from_file_name("GExport_RNC1_10.1.1.1_20260101123045.xml").unwrap(),
                "2026-01-01 12:30:45"
            );
            assert!(datetime_from_file_name("nodate.xml").is_none());
        }
    }
}
