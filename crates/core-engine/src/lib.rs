//! # azimuth-engine
//!
//! Embedded DuckDB project workspace and background job runner shared by the
//! Azimuth CLI and desktop application.
//!
//! - [`WorkspaceManager`] owns app-level metadata (recent projects, saved output
//!   presets, preferences) and the active project's `.duckdb` connection.
//! - [`JobManager`] runs long tasks on the Tokio blocking pool with cooperative
//!   cancellation, live progress broadcast and persistence into `_azimuth_jobs`.

pub mod error;
pub mod jobs;
pub mod schema;
pub mod workspace;

pub use error::{EngineError, EngineResult};
pub use jobs::{
    JobContext, JobEvent, JobEventKind, JobHandle, JobInfo, JobManager, JobStatus, LogLevel,
    LogLine, ProgressUpdate,
};
pub use workspace::{
    default_config_dir, AppMetadata, ProjectInfo, RecentProject, SavedOutputPreset,
    UserPreferences, WorkspaceManager,
};

/// Re-export of the parser contract.
pub use azimuth_parsers as parsers;
/// Re-export so downstream crates use the exact same DuckDB version.
pub use duckdb;

/// Engine crate version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
