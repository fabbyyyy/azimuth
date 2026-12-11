//! # azimuth-parsers
//!
//! Streaming telecom CM/PM parsers and the shared parsing contract for Azimuth.
//!
//! - [`ParserRegistry`] detects formats (also inside `.gz`/`.zip`/`.7z`) and
//!   runs the right parser,
//! - every parser is a two-pass streaming [`TelecomParser`] (schema discovery,
//!   then aligned row emission) honouring the full [`OutputConfig`],
//! - rows go to a [`RowSink`]: [`FileOutputSink`] (CSV/TSV/XLSX),
//!   [`MemorySink`], [`TeeSink`] or any engine-provided sink (DuckDB/Parquet).
//!
//! Supported formats: Ericsson BulkCM, Huawei CFGMML, Huawei GExport, Nokia
//! RAML, ZTE (XML + XLSX/CSV), Ericsson CNAIv2 and 3GPP `measCollec` PM.

pub mod bench;
mod driver;
pub mod error;
pub mod formats;
pub mod output;
pub mod parser;
pub mod registry;
pub mod report;
pub mod sink;
pub mod sources;
pub mod vendor;
pub mod writer;

pub use driver::DEFAULT_KEY_COLUMNS;
pub use error::ParserError;
pub use formats::{
    EricssonBulkCmParser, EricssonCnaiV2Parser, HuaweiCfgMmlParser, HuaweiGExportParser,
    NokiaRamlParser, PmMeasCollecParser, ZteCmParser,
};
pub use output::{
    ColumnCasing, ColumnOrder, LineEnding, OutputConfig, OutputFormat, OutputPreset, QuotingMode,
};
pub use parser::{
    check_cancelled, new_cancel_token, ParseCancelToken, ParseRequest, ProgressSink, TelecomParser,
};
pub use registry::ParserRegistry;
pub use report::{InspectReport, MoInspection, MoSummary, ParsePhase, ParseProgress, ParseSummary};
pub use sink::{MemorySink, MemoryTable, RowSink, TeeSink};
pub use sources::{
    detect_format_from, expand_inputs, expand_inputs_cancellable, InputSource, SourceOptions,
    SourceSet, DEFAULT_MAX_ENTRY_BYTES,
};
pub use vendor::{DataDomain, VendorFormat};
pub use writer::FileOutputSink;

/// Crate version, useful for stamping outputs and `--version` banners.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
