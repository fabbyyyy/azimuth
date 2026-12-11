//! # azimuth-engine
//!
//! Embedded DuckDB project workspace and background job runner shared by the
//! Azimuth CLI and desktop application.
//!
//! - [`WorkspaceManager`] owns app-level metadata (recent projects, saved output
//!   presets, preferences) and the active project's `.duckdb` connection.
//! - [`JobManager`] runs long tasks on the Tokio blocking pool with cooperative
//!   cancellation, live progress broadcast and persistence into `_azimuth_jobs`.
//!
//! Analytics modules (all operate on the active project through a
//! [`WorkspaceManager`]):
//!
//! - [`ingest`]: CSV/Parquet/Appender ingestion, Parquet export, dataset catalog.
//! - [`explorer`]: table catalog, paginated/filtered/sorted pages, CSV/XLSX export.
//! - [`sql_studio`]: SQL execution with history, autocomplete, visual query builder.
//! - [`reports`]: report categories, table/chart/composite dashboard reports.
//! - [`scripts`]: Python/shell Script Studio with DB lock release.
//! - [`telecomlib`]: parameter library CRUD, import and auto-generation.
//! - [`baseline`]: baseline audit rule sets and snapshot diff, Excel reports.
//! - [`gis`]: sector datasets, saved layers and geodesic math.
//! - [`pipeline`]: end-to-end parse → CSV/XLSX/Parquet/DuckDB in one streaming pass.
//! - [`utilities`]: KML/KMZ generator and CSV → Excel combiner.
//! - [`sql_util`]: identifier quoting, value conversion and file helpers.

pub mod baseline;
pub mod error;
pub mod explorer;
pub mod gis;
pub mod ingest;
pub mod jobs;
pub mod pipeline;
pub mod reports;
pub mod schema;
pub mod scripts;
pub mod sql_studio;
pub mod sql_util;
pub mod telecomlib;
pub mod utilities;
pub mod workspace;

pub use error::{EngineError, EngineResult};
pub use jobs::{
    JobContext, JobEvent, JobEventKind, JobHandle, JobInfo, JobManager, JobStatus, LogLevel,
    LogLine, ProgressUpdate,
};
pub use pipeline::{
    detect_inputs_format, inspect_inputs, parse_and_ingest, DuckDbRowSink, DuckDbSinkOptions,
    LoadedTable, LoadedTables,
};
pub use sql_util::{quote_ident, quote_literal, sanitize_table_name, ColumnInfo, ExportSummary};
pub use workspace::{
    default_config_dir, AppMetadata, ConnectionLease, ProjectInfo, RecentProject,
    SavedOutputPreset, UserPreferences, WorkspaceManager,
};

/// Re-export of the parser contract.
pub use azimuth_parsers as parsers;
/// Re-export so downstream crates use the exact same DuckDB version.
pub use duckdb;

/// Engine crate version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
