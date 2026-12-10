//! # azimuth-parsers
//!
//! Shared parsing contract for Azimuth: vendor formats, output configuration,
//! progress/summary types, errors and the [`TelecomParser`] trait that every
//! streaming CM/PM parser implements.
//!
//! Concrete vendor parsers (Ericsson BulkCM, Huawei CFGMML/GExport, Nokia RAML,
//! ZTE, CNAIv2, 3GPP measCollec) plug into this contract in Phase 1.

pub mod error;
pub mod output;
pub mod parser;
pub mod report;
pub mod vendor;

pub use error::ParserError;
pub use output::{
    ColumnCasing, ColumnOrder, LineEnding, OutputConfig, OutputFormat, OutputPreset, QuotingMode,
};
pub use parser::{
    check_cancelled, new_cancel_token, ParseCancelToken, ParseRequest, ProgressSink, TelecomParser,
};
pub use report::{InspectReport, MoInspection, MoSummary, ParsePhase, ParseProgress, ParseSummary};
pub use vendor::{DataDomain, VendorFormat};

/// Crate version, useful for stamping outputs and `--version` banners.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
