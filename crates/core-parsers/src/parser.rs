//! The [`TelecomParser`] trait implemented by every vendor parser.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::error::ParserError;
use crate::output::OutputConfig;
use crate::report::{InspectReport, ParseProgress, ParseSummary};
use crate::sink::RowSink;
use crate::vendor::VendorFormat;

/// Cooperative cancellation flag shared between the caller and a parser.
pub type ParseCancelToken = Arc<AtomicBool>;

/// Create a fresh, un-cancelled token.
pub fn new_cancel_token() -> ParseCancelToken {
    Arc::new(AtomicBool::new(false))
}

/// Callback receiving progress updates. Must be cheap: parsers may call it often.
pub type ProgressSink<'a> = &'a (dyn Fn(ParseProgress) + Send + Sync);

/// Everything a parser needs to run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParseRequest {
    /// Files, folders or archives to parse.
    pub inputs: Vec<PathBuf>,
    /// Directory for file outputs (ignored for DuckDB-only output).
    pub output_dir: Option<PathBuf>,
    /// Format override; `Auto` lets the parser registry sniff.
    pub vendor: VendorFormat,
    pub output: OutputConfig,
}

impl ParseRequest {
    pub fn new(inputs: Vec<PathBuf>) -> Self {
        Self {
            inputs,
            output_dir: None,
            vendor: VendorFormat::Auto,
            output: OutputConfig::default(),
        }
    }
}

/// A streaming parser for one vendor format.
///
/// Implementations must:
/// - stream input instead of loading whole files in memory,
/// - poll the cancel token regularly and return [`ParserError::Cancelled`],
/// - report progress through the provided sink.
pub trait TelecomParser: Send + Sync {
    /// Format handled by this parser.
    fn format(&self) -> VendorFormat;

    /// Cheap check on a path and its first bytes.
    fn can_parse(&self, path: &Path, head: &[u8]) -> bool {
        let _ = path;
        VendorFormat::sniff(head) == Some(self.format())
    }

    /// Lightweight pass listing MOs/attributes without writing output.
    fn inspect(
        &self,
        inputs: &[PathBuf],
        cancel: &ParseCancelToken,
    ) -> Result<InspectReport, ParserError>;

    /// Full parse producing output according to `request.output`.
    fn parse(
        &self,
        request: &ParseRequest,
        progress: ProgressSink<'_>,
        cancel: &ParseCancelToken,
    ) -> Result<ParseSummary, ParserError>;

    /// Full parse streaming schema-aligned rows into `sink` instead of files
    /// (`request.output_dir` is ignored). Used by `azimuth-engine` to load
    /// DuckDB / Parquet directly.
    fn parse_with_sink(
        &self,
        request: &ParseRequest,
        sink: &mut dyn RowSink,
        progress: ProgressSink<'_>,
        cancel: &ParseCancelToken,
    ) -> Result<ParseSummary, ParserError> {
        let _ = (request, sink, progress, cancel);
        Err(ParserError::NotImplemented("parse_with_sink"))
    }
}

/// Helper for implementations: returns `Err(Cancelled)` once the token is set.
pub fn check_cancelled(cancel: &ParseCancelToken) -> Result<(), ParserError> {
    if cancel.load(Ordering::Relaxed) {
        Err(ParserError::Cancelled)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct DummyParser;

    impl TelecomParser for DummyParser {
        fn format(&self) -> VendorFormat {
            VendorFormat::HuaweiCfgMml
        }

        fn inspect(
            &self,
            inputs: &[PathBuf],
            _: &ParseCancelToken,
        ) -> Result<InspectReport, ParserError> {
            Ok(InspectReport {
                detected_format: Some(self.format()),
                files: inputs.to_vec(),
                ..Default::default()
            })
        }

        fn parse(
            &self,
            request: &ParseRequest,
            progress: ProgressSink<'_>,
            cancel: &ParseCancelToken,
        ) -> Result<ParseSummary, ParserError> {
            let mut summary = ParseSummary::new(self.format());
            for (i, f) in request.inputs.iter().enumerate() {
                check_cancelled(cancel)?;
                progress(ParseProgress {
                    current_file: Some(f.clone()),
                    files_done: i + 1,
                    files_total: request.inputs.len(),
                    ..Default::default()
                });
                summary.files_processed += 1;
            }
            Ok(summary)
        }
    }

    #[test]
    fn trait_object_works_and_cancels() {
        let parser: Box<dyn TelecomParser> = Box::new(DummyParser);
        let req = ParseRequest::new(vec!["a.txt".into(), "b.txt".into()]);
        let seen = Mutex::new(Vec::new());
        let sink = |p: ParseProgress| seen.lock().unwrap().push(p.percent());
        let token = new_cancel_token();
        let summary = parser.parse(&req, &sink, &token).unwrap();
        assert_eq!(summary.files_processed, 2);
        assert_eq!(*seen.lock().unwrap(), vec![50.0, 100.0]);

        token.store(true, Ordering::Relaxed);
        assert!(parser
            .parse(&req, &sink, &token)
            .unwrap_err()
            .is_cancelled());
        assert!(parser.can_parse(Path::new("x.txt"), b"ADD CELL:ID=1;\n"));
    }
}
