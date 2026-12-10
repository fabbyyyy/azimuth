//! Tauri commands exposed to the frontend, grouped by domain.
//!
//! Conventions:
//! - top-level command arguments are `snake_case` in Rust and **camelCase** on
//!   the JS side (`invoke("get_table_schema", { tableName })`),
//! - payload structs (requests, reports, configs) keep the exact `serde`
//!   field names of `azimuth_engine` (snake_case),
//! - every DuckDB / filesystem call runs on the blocking pool; long work
//!   (parsing, scripts) runs through the [`JobManager`](azimuth_engine::JobManager)
//!   and streams `azimuth://job-event` updates,
//! - errors are returned as plain message strings.

pub mod app;
pub mod baseline;
pub mod explorer;
pub mod gis;
pub mod jobs;
pub mod parse;
pub mod reports;
pub mod scripts;
pub mod sql;
pub mod telecomlib;

use crate::error::{CommandError, CommandResult};
use azimuth_engine::EngineError;

/// Run blocking engine work off the async runtime threads.
pub(crate) async fn blocking<T, F>(f: F) -> CommandResult<T>
where
    F: FnOnce() -> Result<T, EngineError> + Send + 'static,
    T: Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| CommandError::Task(e.to_string()))?
        .map_err(CommandError::from)
}
