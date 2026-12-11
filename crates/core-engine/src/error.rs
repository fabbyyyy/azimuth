use std::path::PathBuf;

use azimuth_parsers::ParserError;

/// Errors produced by the Azimuth engine.
#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("database error: {0}")]
    DuckDb(#[from] duckdb::Error),

    #[error("I/O error on {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error(transparent)]
    Parser(#[from] ParserError),

    #[error("no project is open")]
    NoActiveProject,

    #[error("project not found: {0}")]
    ProjectNotFound(PathBuf),

    #[error("project already exists: {0}")]
    ProjectExists(PathBuf),

    #[error("the project database is temporarily released for an external process")]
    ConnectionSuspended,

    #[error(
        "the project database is in use by {0} background parse/import job(s); \
         wait for them to finish or cancel them first"
    )]
    ProjectBusy(usize),

    #[error("job not found: {0}")]
    JobNotFound(String),

    #[error("output preset not found: {0}")]
    PresetNotFound(String),

    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("operation was cancelled")]
    Cancelled,

    #[error("no async runtime available to run background jobs")]
    NoRuntime,

    #[error("{0}")]
    Other(String),
}

impl EngineError {
    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }

    /// True for user-initiated cancellations (engine or parser level).
    pub fn is_cancelled(&self) -> bool {
        matches!(self, Self::Cancelled) || matches!(self, Self::Parser(p) if p.is_cancelled())
    }
}

impl serde::Serialize for EngineError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

pub type EngineResult<T> = Result<T, EngineError>;
