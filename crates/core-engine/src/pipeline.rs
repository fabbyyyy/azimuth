//! End-to-end parse → output pipeline.
//!
//! [`parse_and_ingest`] is the single entry point used by the CLI and the
//! desktop app. It validates a [`ParseRequest`] and routes it to the right
//! combination of sinks in **one streaming pass**:
//!
//! | [`OutputFormat`]      | Sink(s)                                            |
//! |-----------------------|----------------------------------------------------|
//! | `Csv` / `Tsv` / `Xlsx`| [`FileOutputSink`] in `output_dir`                 |
//! | `DuckDb`              | [`DuckDbRowSink`] into the active project          |
//! | `CsvAndDuckDb`        | [`TeeSink`] of [`FileOutputSink`] + [`DuckDbRowSink`] |
//! | `Parquet`             | [`DuckDbRowSink`] into a scratch in-memory DuckDB, then `COPY … (FORMAT PARQUET, COMPRESSION ZSTD)` |
//! | `ParquetAndDuckDb`    | [`DuckDbRowSink`] into the project, then ZSTD Parquet export |
//!
//! [`DuckDbRowSink`] buffers rows per MO and streams them in batches through
//! DuckDB's native `Appender`. The whole load runs inside one transaction on a
//! cloned connection, so a cancelled or failed parse leaves the project
//! database untouched.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use azimuth_parsers::{
    FileOutputSink, InspectReport, OutputFormat, ParseCancelToken, ParsePhase, ParseProgress,
    ParseRequest, ParseSummary, ParserError, ParserRegistry, ProgressSink, RowSink, TeeSink,
    VendorFormat,
};
use duckdb::{appender_params_from_iter, params, Connection};
use serde::{Deserialize, Serialize};

use crate::error::{EngineError, EngineResult};
use crate::ingest::register_dataset;
use crate::sql_util::{
    dedupe_headers, quote_ident, quote_literal, quote_path, sanitize_table_name, table_columns,
    table_exists, validate_table_name,
};
use crate::workspace::{ConnectionLease, WorkspaceManager};

/// Rows buffered per MO before they are appended to DuckDB.
pub const DEFAULT_BATCH_ROWS: usize = 4096;

/// A table loaded by a [`DuckDbRowSink`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadedTable {
    pub mo_name: String,
    pub table_name: String,
    /// Rows appended by this run.
    pub rows_loaded: u64,
    /// Final column names in DuckDB (deduplicated case-insensitively).
    pub columns: Vec<String>,
    /// The table was (re)created by this run (`false` = appended to an existing table).
    pub replaced: bool,
}

/// Shared view of the tables loaded by a [`DuckDbRowSink`]; stays readable
/// after the sink was moved into a [`TeeSink`].
pub type LoadedTables = Arc<Mutex<Vec<LoadedTable>>>;

/// Receives the sink's pinned connection when the sink is dropped, so
/// post-load steps (vendor backfill, Parquet export) run on the very same
/// connection before the workspace lease is released.
pub type ConnectionSlot = Arc<Mutex<Option<ConnectionLease>>>;

/// Options for [`DuckDbRowSink`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuckDbSinkOptions {
    /// Suffix tables with this snapshot tag and record it in the catalog.
    pub snapshot_tag: Option<String>,
    /// Vendor recorded in `_azimuth_datasets`.
    pub vendor: Option<String>,
    /// Source files recorded in `_azimuth_datasets`.
    pub source_files: Vec<String>,
    /// Replace existing tables (`true`) or append to them (`false`).
    pub overwrite: bool,
    /// Rows buffered per MO between appender flushes.
    pub batch_rows: usize,
    /// Register every MO in `_azimuth_datasets` (requires a project schema).
    pub register_datasets: bool,
}

impl Default for DuckDbSinkOptions {
    fn default() -> Self {
        Self {
            snapshot_tag: None,
            vendor: None,
            source_files: Vec::new(),
            overwrite: true,
            batch_rows: DEFAULT_BATCH_ROWS,
            register_datasets: true,
        }
    }
}

struct TableState {
    mo_name: String,
    table_name: String,
    /// Registered (parser) column count; rows are aligned with it.
    width: usize,
    /// Exact DuckDB spelling of each registered column.
    target_columns: Vec<String>,
    buffer: Vec<Vec<Option<String>>>,
    rows: u64,
    replaced: bool,
}

/// [`RowSink`] streaming schema-aligned rows into DuckDB `VARCHAR` tables.
///
/// Tables are named with [`sanitize_table_name`]`(mo_name, snapshot_tag)`
/// (deduplicated case-insensitively). Everything happens in one transaction
/// that is committed by [`RowSink::finish`] and rolled back if the sink is
/// dropped before (error or cancellation).
pub struct DuckDbRowSink {
    /// `Some` until the sink is dropped (then moved into `slot`).
    conn: Option<ConnectionLease>,
    slot: ConnectionSlot,
    options: DuckDbSinkOptions,
    tables: Vec<TableState>,
    index: HashMap<String, usize>,
    used_names: HashSet<String>,
    loaded: LoadedTables,
    in_tx: bool,
    finished: bool,
}

fn out_err(e: impl std::fmt::Display) -> ParserError {
    ParserError::Output(format!("DuckDB: {e}"))
}

impl DuckDbRowSink {
    /// Create a sink writing through `conn` (typically a `try_clone` of the
    /// project connection, or an in-memory scratch database).
    pub fn new(conn: Connection, options: DuckDbSinkOptions) -> Self {
        Self::with_lease(ConnectionLease::untracked(conn), options)
    }

    fn with_lease(conn: ConnectionLease, options: DuckDbSinkOptions) -> Self {
        let options = DuckDbSinkOptions {
            batch_rows: options.batch_rows.max(1),
            snapshot_tag: options
                .snapshot_tag
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty()),
            ..options
        };
        Self {
            conn: Some(conn),
            slot: Arc::new(Mutex::new(None)),
            options,
            tables: Vec::new(),
            index: HashMap::new(),
            used_names: HashSet::new(),
            loaded: Arc::new(Mutex::new(Vec::new())),
            in_tx: false,
            finished: false,
        }
    }

    /// Sink writing into the active project of `ws` on a leased (pinned)
    /// connection. The workspace refuses to close / switch / suspend the
    /// project until the lease is released; take it back with
    /// [`DuckDbRowSink::connection_slot`] after dropping the sink.
    pub fn for_workspace(ws: &WorkspaceManager, options: DuckDbSinkOptions) -> EngineResult<Self> {
        Ok(Self::with_lease(ws.lease_connection()?, options))
    }

    /// Slot that receives this sink's connection (lease) when it is dropped.
    pub fn connection_slot(&self) -> ConnectionSlot {
        self.slot.clone()
    }

    fn conn(&self) -> &Connection {
        self.conn
            .as_ref()
            .expect("connection is present until drop")
    }

    /// Handle to the loaded-table list (filled by [`RowSink::finish`]).
    pub fn loaded_tables(&self) -> LoadedTables {
        self.loaded.clone()
    }

    fn begin(&mut self) -> Result<(), ParserError> {
        if !self.in_tx {
            self.conn()
                .execute_batch("BEGIN TRANSACTION")
                .map_err(out_err)?;
            self.in_tx = true;
        }
        Ok(())
    }

    fn allocate_name(&mut self, mo_name: &str) -> Result<String, ParserError> {
        let base = sanitize_table_name(mo_name, self.options.snapshot_tag.as_deref());
        let mut name = base.clone();
        let mut n = 2;
        while !self.used_names.insert(name.to_lowercase()) {
            name = format!("{base}_{n}");
            n += 1;
        }
        validate_table_name(&name).map_err(out_err)?;
        Ok(name)
    }

    fn flush_table(&mut self, i: usize) -> Result<(), ParserError> {
        let t = &mut self.tables[i];
        if t.buffer.is_empty() {
            return Ok(());
        }
        let refs: Vec<&str> = t.target_columns.iter().map(String::as_str).collect();
        let mut app = self
            .conn
            .as_ref()
            .expect("connection is present until drop")
            .appender_with_columns(&t.table_name, &refs)
            .map_err(out_err)?;
        let width = t.width;
        for row in &t.buffer {
            app.append_row(appender_params_from_iter(
                (0..width).map(|c| row.get(c).and_then(|v| v.as_deref())),
            ))
            .map_err(out_err)?;
        }
        app.flush().map_err(out_err)?;
        t.buffer.clear();
        Ok(())
    }
}

impl RowSink for DuckDbRowSink {
    fn register_mo(&mut self, mo_name: &str, columns: &[String]) -> Result<(), ParserError> {
        if let Some(&i) = self.index.get(mo_name) {
            if self.tables[i].width != columns.len() {
                return Err(ParserError::Output(format!(
                    "MO '{mo_name}' registered twice with different columns"
                )));
            }
            return Ok(());
        }
        if columns.is_empty() {
            return Err(ParserError::Output(format!(
                "MO '{mo_name}' has no columns"
            )));
        }
        self.begin()?;
        let table_name = self.allocate_name(mo_name)?;
        let cols = dedupe_headers(columns.to_vec());
        let exists = table_exists(self.conn(), &table_name).map_err(out_err)?;
        let replaced = self.options.overwrite || !exists;
        if replaced {
            let defs: Vec<String> = cols
                .iter()
                .map(|c| format!("{} VARCHAR", quote_ident(c)))
                .collect();
            self.conn()
                .execute_batch(&format!(
                    "CREATE OR REPLACE TABLE {} ({})",
                    quote_ident(&table_name),
                    defs.join(", ")
                ))
                .map_err(out_err)?;
        } else {
            let existing: HashSet<String> = table_columns(self.conn(), &table_name)
                .map_err(out_err)?
                .into_iter()
                .map(|c| c.name.to_lowercase())
                .collect();
            for c in &cols {
                if !existing.contains(&c.to_lowercase()) {
                    self.conn()
                        .execute_batch(&format!(
                            "ALTER TABLE {} ADD COLUMN {} VARCHAR",
                            quote_ident(&table_name),
                            quote_ident(c)
                        ))
                        .map_err(out_err)?;
                }
            }
        }
        let table_cols = table_columns(self.conn(), &table_name).map_err(out_err)?;
        let target_columns = cols
            .iter()
            .map(|c| {
                table_cols
                    .iter()
                    .find(|t| t.name.eq_ignore_ascii_case(c))
                    .map(|t| t.name.clone())
                    .unwrap_or_else(|| c.clone())
            })
            .collect();
        self.index.insert(mo_name.to_string(), self.tables.len());
        self.tables.push(TableState {
            mo_name: mo_name.to_string(),
            table_name,
            width: columns.len(),
            target_columns,
            buffer: Vec::with_capacity(self.options.batch_rows.min(DEFAULT_BATCH_ROWS)),
            rows: 0,
            replaced,
        });
        Ok(())
    }

    fn write_row(&mut self, mo_name: &str, values: &[Option<String>]) -> Result<(), ParserError> {
        let i = *self
            .index
            .get(mo_name)
            .ok_or_else(|| ParserError::Output(format!("MO '{mo_name}' was not registered")))?;
        let t = &mut self.tables[i];
        if values.len() != t.width {
            return Err(ParserError::Output(format!(
                "row for '{mo_name}' has {} values, expected {}",
                values.len(),
                t.width
            )));
        }
        t.buffer.push(values.to_vec());
        t.rows += 1;
        if t.buffer.len() >= self.options.batch_rows {
            self.flush_table(i)?;
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<Vec<PathBuf>, ParserError> {
        if self.finished {
            return Ok(Vec::new());
        }
        for i in 0..self.tables.len() {
            self.flush_table(i)?;
        }
        if self.options.register_datasets {
            for t in &self.tables {
                register_dataset(
                    self.conn(),
                    &t.table_name,
                    &t.mo_name,
                    self.options.vendor.as_deref(),
                    self.options.snapshot_tag.as_deref(),
                    &self.options.source_files,
                    !t.replaced,
                )
                .map_err(out_err)?;
            }
        }
        if self.in_tx {
            self.conn().execute_batch("COMMIT").map_err(out_err)?;
            self.in_tx = false;
        }
        self.finished = true;
        let mut loaded = self.loaded.lock().unwrap_or_else(|e| e.into_inner());
        *loaded = self
            .tables
            .iter()
            .map(|t| LoadedTable {
                mo_name: t.mo_name.clone(),
                table_name: t.table_name.clone(),
                rows_loaded: t.rows,
                columns: t.target_columns.clone(),
                replaced: t.replaced,
            })
            .collect();
        Ok(Vec::new())
    }
}

impl Drop for DuckDbRowSink {
    fn drop(&mut self) {
        let Some(conn) = self.conn.take() else {
            return;
        };
        if self.in_tx {
            if let Err(e) = conn.execute_batch("ROLLBACK") {
                tracing::warn!("rolling back unfinished DuckDB load failed: {e}");
            }
        }
        *self.slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(conn);
    }
}

// ---------------------------------------------------------------------------
// Pipeline
// ---------------------------------------------------------------------------

fn require_output_dir(request: &ParseRequest) -> EngineResult<&Path> {
    request.output_dir.as_deref().ok_or_else(|| {
        EngineError::InvalidInput(format!(
            "an output directory is required for {:?} output",
            request.output.format
        ))
    })
}

fn require_project(ws: Option<&WorkspaceManager>) -> EngineResult<&WorkspaceManager> {
    match ws {
        Some(ws) if ws.get_active_project().is_some() => Ok(ws),
        _ => Err(EngineError::NoActiveProject),
    }
}

fn vendor_name(format: VendorFormat) -> Option<String> {
    match format {
        VendorFormat::Auto => None,
        f => Some(f.vendor().unwrap_or(f.label()).to_string()),
    }
}

fn sink_options(request: &ParseRequest, register: bool) -> DuckDbSinkOptions {
    DuckDbSinkOptions {
        snapshot_tag: request.output.snapshot_tag.clone(),
        vendor: vendor_name(request.vendor),
        source_files: request
            .inputs
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
        overwrite: request.output.overwrite,
        batch_rows: DEFAULT_BATCH_ROWS,
        register_datasets: register,
    }
}

/// Fill `table_name` of every MO summary from the loaded tables.
fn attach_tables(summary: &mut ParseSummary, loaded: &LoadedTables) -> Vec<LoadedTable> {
    let loaded = loaded.lock().unwrap_or_else(|e| e.into_inner()).clone();
    for mo in &mut summary.mos {
        if let Some(t) = loaded.iter().find(|t| t.mo_name == mo.mo_name) {
            mo.table_name = Some(t.table_name.clone());
        }
    }
    loaded
}

/// Take back the pinned connection a dropped [`DuckDbRowSink`] left in its slot.
fn take_lease(slot: &ConnectionSlot) -> EngineResult<ConnectionLease> {
    slot.lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .ok_or_else(|| EngineError::Other("DuckDB sink connection was not released".into()))
}

/// Record the detected vendor for datasets registered while the vendor was `Auto`.
fn backfill_vendor(
    conn: &Connection,
    request: &ParseRequest,
    summary: &ParseSummary,
    loaded: &[LoadedTable],
) -> EngineResult<()> {
    if request.vendor != VendorFormat::Auto || loaded.is_empty() {
        return Ok(());
    }
    let Some(vendor) = vendor_name(summary.vendor) else {
        return Ok(());
    };
    let mut stmt = conn.prepare(
        "UPDATE _azimuth_datasets SET vendor = ? WHERE table_name = ? AND vendor IS NULL",
    )?;
    for t in loaded {
        stmt.execute(params![vendor, t.table_name])?;
    }
    Ok(())
}

/// Unique (case-insensitive) Parquet file name for an MO.
fn parquet_file_name(request: &ParseRequest, mo: &str, used: &mut HashSet<String>) -> String {
    let base = request
        .output
        .file_name_for(mo)
        .unwrap_or_else(|| format!("{mo}.parquet"));
    let stem = base.strip_suffix(".parquet").unwrap_or(&base).to_string();
    let mut name = format!("{stem}.parquet");
    let mut n = 2;
    while !used.insert(name.to_lowercase()) {
        name = format!("{stem}_{n}.parquet");
        n += 1;
    }
    name
}

/// Export each loaded table to `{prefix}{mo}{suffix}.parquet` (ZSTD).
fn export_parquet(
    conn: &Connection,
    request: &ParseRequest,
    dir: &Path,
    loaded: &[LoadedTable],
    summary: &mut ParseSummary,
    progress: ProgressSink<'_>,
    cancel: &ParseCancelToken,
) -> EngineResult<()> {
    std::fs::create_dir_all(dir).map_err(|e| EngineError::io(dir, e))?;
    let mut used = HashSet::new();
    let total = loaded.len();
    for (i, t) in loaded.iter().enumerate() {
        azimuth_parsers::check_cancelled(cancel)?;
        let name = parquet_file_name(request, &t.mo_name, &mut used);
        let path = dir.join(&name);
        if path.exists() {
            if !request.output.overwrite {
                summary.warnings.push(format!(
                    "kept existing file {} (overwrite disabled)",
                    path.display()
                ));
                continue;
            }
            std::fs::remove_file(&path).map_err(|e| EngineError::io(&path, e))?;
        }
        progress(ParseProgress {
            phase: ParsePhase::Writing,
            files_done: i,
            files_total: total,
            rows_emitted: summary.total_rows,
            message: Some(format!("Writing {name}")),
            ..Default::default()
        });
        conn.execute_batch(&format!(
            "COPY {} TO {} (FORMAT PARQUET, COMPRESSION ZSTD)",
            quote_ident(&t.table_name),
            quote_path(&path)
        ))?;
        if let Some(mo) = summary.mos.iter_mut().find(|m| m.mo_name == t.mo_name) {
            mo.output_path = Some(path);
        }
    }
    Ok(())
}

/// Scratch in-memory DuckDB whose spill files go to a private temp directory.
struct ScratchDb {
    /// `Some` until drop; closed before the spill directory is removed.
    conn: Option<Connection>,
    spill: PathBuf,
}

impl ScratchDb {
    fn open() -> EngineResult<Self> {
        let conn = Connection::open_in_memory()?;
        let spill = std::env::temp_dir().join(format!("azimuth-spill-{}", uuid::Uuid::new_v4()));
        conn.execute_batch(&format!(
            "SET temp_directory = {}",
            quote_literal(&spill.to_string_lossy())
        ))?;
        Ok(Self {
            conn: Some(conn),
            spill,
        })
    }

    fn conn(&self) -> &Connection {
        self.conn
            .as_ref()
            .expect("scratch connection is present until drop")
    }
}

impl Drop for ScratchDb {
    fn drop(&mut self) {
        // Close DuckDB first so it releases (and stops writing) spill files.
        drop(self.conn.take());
        let _ = std::fs::remove_dir_all(&self.spill);
    }
}

fn finished(summary: &ParseSummary, progress: ProgressSink<'_>, message: String) {
    progress(ParseProgress {
        phase: ParsePhase::Finished,
        files_done: summary.files_processed,
        files_total: summary.files_processed,
        rows_emitted: summary.total_rows,
        message: Some(message),
        ..Default::default()
    });
}

/// Parse `request.inputs` and deliver the result according to
/// `request.output.format` in a single streaming pass.
///
/// - `Csv` / `Tsv` / `Xlsx` / `Parquet` require `request.output_dir`,
/// - `DuckDb` requires an open project in `ws`,
/// - `CsvAndDuckDb` / `ParquetAndDuckDb` require both.
///
/// The returned [`ParseSummary`] has `output_path` and/or `table_name` set on
/// every MO.
pub fn parse_and_ingest(
    ws: Option<&WorkspaceManager>,
    request: &ParseRequest,
    progress: ProgressSink<'_>,
    cancel: &ParseCancelToken,
) -> EngineResult<ParseSummary> {
    request.output.validate()?;
    if request.inputs.is_empty() {
        return Err(EngineError::InvalidInput(
            "no input files were given".into(),
        ));
    }
    let registry = ParserRegistry::default();
    match request.output.format {
        OutputFormat::Csv | OutputFormat::Tsv | OutputFormat::Xlsx => {
            require_output_dir(request)?;
            Ok(registry.parse(request, progress, cancel)?)
        }
        OutputFormat::DuckDb => {
            let ws = require_project(ws)?;
            let mut sink = DuckDbRowSink::for_workspace(ws, sink_options(request, true))?;
            let loaded = sink.loaded_tables();
            let slot = sink.connection_slot();
            let mut summary = registry.parse_with_sink(request, &mut sink, progress, cancel)?;
            drop(sink);
            let lease = take_lease(&slot)?;
            let tables = attach_tables(&mut summary, &loaded);
            backfill_vendor(&lease, request, &summary, &tables)?;
            Ok(summary)
        }
        OutputFormat::CsvAndDuckDb => {
            let dir = require_output_dir(request)?;
            let ws = require_project(ws)?;
            let files = FileOutputSink::new(dir, &request.output)?;
            let db = DuckDbRowSink::for_workspace(ws, sink_options(request, true))?;
            let loaded = db.loaded_tables();
            let slot = db.connection_slot();
            let mut tee = TeeSink::new(vec![Box::new(files), Box::new(db)]);
            let mut summary = registry.parse_with_sink(request, &mut tee, progress, cancel)?;
            drop(tee);
            let lease = take_lease(&slot)?;
            let tables = attach_tables(&mut summary, &loaded);
            backfill_vendor(&lease, request, &summary, &tables)?;
            Ok(summary)
        }
        OutputFormat::Parquet => {
            let dir = require_output_dir(request)?.to_path_buf();
            let scratch = ScratchDb::open()?;
            let mut sink =
                DuckDbRowSink::new(scratch.conn().try_clone()?, sink_options(request, false));
            let loaded = sink.loaded_tables();
            let mut summary = registry.parse_with_sink(request, &mut sink, progress, cancel)?;
            drop(sink);
            let tables = attach_tables(&mut summary, &loaded);
            // Scratch tables are an implementation detail: report files only.
            for mo in &mut summary.mos {
                mo.table_name = None;
            }
            export_parquet(
                scratch.conn(),
                request,
                &dir,
                &tables,
                &mut summary,
                progress,
                cancel,
            )?;
            summary.finished_at = chrono::Utc::now();
            let n = summary
                .mos
                .iter()
                .filter(|m| m.output_path.is_some())
                .count();
            finished(&summary, progress, format!("Wrote {n} Parquet file(s)"));
            Ok(summary)
        }
        OutputFormat::ParquetAndDuckDb => {
            let dir = require_output_dir(request)?.to_path_buf();
            let ws = require_project(ws)?;
            let mut sink = DuckDbRowSink::for_workspace(ws, sink_options(request, true))?;
            let loaded = sink.loaded_tables();
            let slot = sink.connection_slot();
            let mut summary = registry.parse_with_sink(request, &mut sink, progress, cancel)?;
            drop(sink);
            // Backfill + export on the same pinned connection that committed;
            // the lease is released only once both are done.
            let lease = take_lease(&slot)?;
            let tables = attach_tables(&mut summary, &loaded);
            backfill_vendor(&lease, request, &summary, &tables)?;
            export_parquet(
                &lease,
                request,
                &dir,
                &tables,
                &mut summary,
                progress,
                cancel,
            )?;
            drop(lease);
            summary.finished_at = chrono::Utc::now();
            let n = summary
                .mos
                .iter()
                .filter(|m| m.output_path.is_some())
                .count();
            finished(
                &summary,
                progress,
                format!(
                    "Loaded {} table(s) and wrote {n} Parquet file(s)",
                    tables.len()
                ),
            );
            Ok(summary)
        }
    }
}

/// Lightweight schema inspection (MOs, attributes, instance counts).
pub fn inspect_inputs(
    inputs: &[PathBuf],
    vendor: VendorFormat,
    cancel: &ParseCancelToken,
) -> EngineResult<InspectReport> {
    if inputs.is_empty() {
        return Err(EngineError::InvalidInput(
            "no input files were given".into(),
        ));
    }
    Ok(ParserRegistry::default().inspect(inputs, vendor, cancel)?)
}

/// Dominant vendor format across `inputs` (`None` when nothing is recognised).
pub fn detect_inputs_format(inputs: &[PathBuf]) -> EngineResult<Option<VendorFormat>> {
    if inputs.is_empty() {
        return Ok(None);
    }
    match ParserRegistry::default().detect_format(inputs) {
        Ok(f) => Ok(Some(f)),
        Err(ParserError::UnknownFormat(_)) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sink_dedupes_names_and_rolls_back_on_drop() {
        let conn = Connection::open_in_memory().unwrap();
        let opts = DuckDbSinkOptions {
            register_datasets: false,
            batch_rows: 2,
            ..Default::default()
        };
        {
            let mut sink = DuckDbRowSink::new(conn.try_clone().unwrap(), opts.clone());
            sink.register_mo("Cell", &["a".into(), "A".into()]).unwrap();
            sink.write_row("Cell", &[Some("1".into()), None]).unwrap();
            sink.write_row("Cell", &[Some("2".into()), None]).unwrap();
            // Dropped without finish: rolled back.
        }
        assert!(!table_exists(&conn, "Cell").unwrap());

        let mut sink = DuckDbRowSink::new(conn.try_clone().unwrap(), opts);
        sink.register_mo("Cell", &["a".into(), "A".into()]).unwrap();
        sink.register_mo("CELL", &["x".into()]).unwrap();
        for i in 0..5 {
            sink.write_row("Cell", &[Some(i.to_string()), Some("v".into())])
                .unwrap();
        }
        sink.write_row("CELL", &[None]).unwrap();
        assert!(sink.write_row("CELL", &[None, None]).is_err());
        sink.finish().unwrap();
        let loaded = sink.loaded_tables().lock().unwrap().clone();
        assert_eq!(loaded[0].table_name, "Cell");
        assert_eq!(loaded[0].columns, vec!["a", "A_2"]);
        assert_eq!(loaded[1].table_name, "CELL_2");
        let n: i64 = conn
            .query_row("SELECT count(*) FROM \"Cell\"", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 5);
    }

    #[test]
    fn workspace_sink_holds_lease_until_released() {
        let dir = tempfile::tempdir().unwrap();
        let ws = WorkspaceManager::new(dir.path().join("cfg")).unwrap();
        ws.create_project(dir.path().join("proj"), None).unwrap();
        let mut sink = DuckDbRowSink::for_workspace(&ws, DuckDbSinkOptions::default()).unwrap();
        let slot = sink.connection_slot();
        sink.register_mo("Cell", &["a".into()]).unwrap();
        sink.write_row("Cell", &[Some("1".into())]).unwrap();
        sink.finish().unwrap();
        assert_eq!(ws.active_leases(), 1);
        assert!(matches!(
            ws.close_project(),
            Err(EngineError::ProjectBusy(_))
        ));
        drop(sink);
        // Still pinned: the lease moved into the slot for post-load steps.
        assert_eq!(ws.active_leases(), 1);
        assert!(ws.suspend_for_external(|_| ()).is_err());
        let lease = take_lease(&slot).unwrap();
        let n: i64 = lease
            .query_row("SELECT count(*) FROM \"Cell\"", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
        drop(lease);
        assert_eq!(ws.active_leases(), 0);
        assert!(ws.suspend_for_external(|_| ()).is_ok());
        ws.close_project().unwrap();
    }

    #[test]
    fn failed_sink_releases_lease_and_rolls_back() {
        let dir = tempfile::tempdir().unwrap();
        let ws = WorkspaceManager::new(dir.path().join("cfg")).unwrap();
        ws.create_project(dir.path().join("proj"), None).unwrap();
        {
            let mut sink = DuckDbRowSink::for_workspace(&ws, DuckDbSinkOptions::default()).unwrap();
            sink.register_mo("Cell", &["a".into()]).unwrap();
            // Dropped without finish (as on error): slot dropped with it.
        }
        assert_eq!(ws.active_leases(), 0);
        assert!(!ws.with_conn(|c| table_exists(c, "Cell")).unwrap());
        ws.close_project().unwrap();
    }

    #[test]
    fn scratch_db_removes_spill_dir_after_closing() {
        let scratch = ScratchDb::open().unwrap();
        let spill = scratch.spill.clone();
        std::fs::create_dir_all(&spill).unwrap();
        std::fs::write(spill.join("x.tmp"), b"x").unwrap();
        drop(scratch);
        assert!(!spill.exists());
    }

    #[test]
    fn parquet_names_are_unique_case_insensitively() {
        let mut req = ParseRequest::new(vec![]);
        req.output.format = OutputFormat::Parquet;
        req.output.file_prefix = "p_".into();
        let mut used = HashSet::new();
        assert_eq!(parquet_file_name(&req, "Cell", &mut used), "p_Cell.parquet");
        assert_eq!(
            parquet_file_name(&req, "CELL", &mut used),
            "p_CELL_2.parquet"
        );
    }
}
