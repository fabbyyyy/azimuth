use std::path::PathBuf;

/// Errors produced by Azimuth parsers.
#[derive(Debug, thiserror::Error)]
pub enum ParserError {
    #[error("I/O error on {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("could not detect a supported vendor format for {0}")]
    UnknownFormat(PathBuf),

    #[error("unsupported format: {0}")]
    UnsupportedFormat(String),

    #[error("malformed input in {path} at {location}: {message}")]
    Malformed {
        path: PathBuf,
        location: String,
        message: String,
    },

    #[error("archive error in {path}: {message}")]
    Archive { path: PathBuf, message: String },

    #[error("output error: {0}")]
    Output(String),

    #[error("invalid output configuration: {0}")]
    InvalidConfig(String),

    #[error("parsing was cancelled")]
    Cancelled,

    #[error("not yet implemented: {0}")]
    NotImplemented(&'static str),

    #[error("{0}")]
    Other(String),
}

impl ParserError {
    /// Wrap an [`std::io::Error`] with the path it relates to.
    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }

    /// True when the error represents a user-initiated cancellation.
    pub fn is_cancelled(&self) -> bool {
        matches!(self, Self::Cancelled)
    }
}

pub type ParserResult<T> = Result<T, ParserError>;
