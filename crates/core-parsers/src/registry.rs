//! [`ParserRegistry`]: format detection and dispatch to the vendor parsers.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::driver::{self, FormatScanner, Selection};
use crate::error::ParserError;
use crate::formats::{
    EricssonBulkCmParser, EricssonCnaiV2Parser, HuaweiCfgMmlParser, HuaweiGExportParser,
    NokiaRamlParser, PmMeasCollecParser, ZteCmParser,
};
use crate::parser::{ParseCancelToken, ParseRequest, ProgressSink, TelecomParser};
use crate::report::{InspectReport, ParsePhase, ParseProgress, ParseSummary};
use crate::sink::RowSink;
use crate::sources::{
    expand_inputs, expand_inputs_cancellable, InputSource, SourceOptions, SourceSet, SNIFF_BYTES,
};
use crate::vendor::VendorFormat;

static BULKCM: EricssonBulkCmParser = EricssonBulkCmParser;
static CFGMML: HuaweiCfgMmlParser = HuaweiCfgMmlParser;
static GEXPORT: HuaweiGExportParser = HuaweiGExportParser;
static RAML: NokiaRamlParser = NokiaRamlParser;
static ZTE: ZteCmParser = ZteCmParser;
static CNAI: EricssonCnaiV2Parser = EricssonCnaiV2Parser;
static PM: PmMeasCollecParser = PmMeasCollecParser;

struct Entry {
    scanner: &'static dyn FormatScanner,
    parser: &'static dyn TelecomParser,
}

/// Registry of every built-in streaming parser.
pub struct ParserRegistry {
    entries: Vec<Entry>,
    options: SourceOptions,
}

impl Default for ParserRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for ParserRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ParserRegistry")
            .field("formats", &self.formats())
            .field("options", &self.options)
            .finish()
    }
}

impl ParserRegistry {
    /// Registry with all 7 parsers and default [`SourceOptions`].
    pub fn new() -> Self {
        let entries = vec![
            Entry {
                scanner: &BULKCM,
                parser: &BULKCM,
            },
            Entry {
                scanner: &CFGMML,
                parser: &CFGMML,
            },
            Entry {
                scanner: &GEXPORT,
                parser: &GEXPORT,
            },
            Entry {
                scanner: &RAML,
                parser: &RAML,
            },
            Entry {
                scanner: &ZTE,
                parser: &ZTE,
            },
            Entry {
                scanner: &CNAI,
                parser: &CNAI,
            },
            Entry {
                scanner: &PM,
                parser: &PM,
            },
        ];
        Self {
            entries,
            options: SourceOptions::default(),
        }
    }

    /// Use custom input-expansion options (entry size limit, spool dir, ...).
    pub fn with_source_options(mut self, options: SourceOptions) -> Self {
        self.options = options;
        self
    }

    pub fn source_options(&self) -> &SourceOptions {
        &self.options
    }

    /// Formats handled by this registry.
    pub fn formats(&self) -> Vec<VendorFormat> {
        self.entries.iter().map(|e| e.scanner.format()).collect()
    }

    /// The parser for a concrete format.
    pub fn parser(&self, format: VendorFormat) -> Option<&'static dyn TelecomParser> {
        self.entry(format).map(|e| e.parser)
    }

    fn entry(&self, format: VendorFormat) -> Option<&Entry> {
        self.entries.iter().find(|e| e.scanner.format() == format)
    }

    fn scanner(&self, format: VendorFormat) -> Result<&'static dyn FormatScanner, ParserError> {
        self.entry(format)
            .map(|e| e.scanner)
            .ok_or_else(|| ParserError::UnsupportedFormat(format!("no parser for {format}")))
    }

    /// Expand inputs (folders, archives) into sources.
    pub fn expand(&self, inputs: &[PathBuf]) -> Result<SourceSet, ParserError> {
        expand_inputs(inputs, &self.options)
    }

    /// [`ParserRegistry::expand`] that aborts promptly when `cancel` is set.
    pub fn expand_cancellable(
        &self,
        inputs: &[PathBuf],
        cancel: &ParseCancelToken,
    ) -> Result<SourceSet, ParserError> {
        expand_inputs_cancellable(inputs, &self.options, Some(cancel))
    }

    /// Detect the format of one source (sniffing inside archives).
    pub fn detect_source(&self, source: &InputSource) -> Option<VendorFormat> {
        let head = source.read_head(SNIFF_BYTES).ok()?;
        self.entries
            .iter()
            .find(|e| e.scanner.accepts(source, &head))
            .map(|e| e.scanner.format())
    }

    /// Detect the dominant format across all inputs.
    pub fn detect_format(&self, inputs: &[PathBuf]) -> Result<VendorFormat, ParserError> {
        let set = self.expand(inputs)?;
        let (format, _) = self.dominant_format(&set);
        format
            .ok_or_else(|| ParserError::UnknownFormat(inputs.first().cloned().unwrap_or_default()))
    }

    /// Per-source detection results.
    pub fn detect_sources(&self, set: &SourceSet) -> Vec<(PathBuf, Option<VendorFormat>)> {
        set.sources
            .iter()
            .map(|s| (s.path(), self.detect_source(s)))
            .collect()
    }

    fn dominant_format(
        &self,
        set: &SourceSet,
    ) -> (Option<VendorFormat>, Vec<Option<VendorFormat>>) {
        let detected: Vec<Option<VendorFormat>> =
            set.sources.iter().map(|s| self.detect_source(s)).collect();
        let mut counts: HashMap<VendorFormat, (usize, usize)> = HashMap::new();
        for (i, f) in detected.iter().enumerate() {
            if let Some(f) = f {
                let e = counts.entry(*f).or_insert((0, i));
                e.0 += 1;
            }
        }
        let best = counts
            .into_iter()
            .max_by(|a, b| a.1 .0.cmp(&b.1 .0).then(b.1 .1.cmp(&a.1 .1)))
            .map(|(f, _)| f);
        (best, detected)
    }

    /// Resolve the scanner and the sources it should parse.
    fn resolve(
        &self,
        inputs: &[PathBuf],
        vendor: VendorFormat,
        cancel: &ParseCancelToken,
    ) -> Result<(&'static dyn FormatScanner, Selection), ParserError> {
        let set = self.expand_cancellable(inputs, cancel)?;
        if vendor != VendorFormat::Auto {
            let scanner = self.scanner(vendor)?;
            return Ok((scanner, driver::select_sources(scanner, set, false)));
        }
        let (best, detected) = self.dominant_format(&set);
        let Some(format) = best else {
            return Err(ParserError::UnknownFormat(
                inputs.first().cloned().unwrap_or_default(),
            ));
        };
        let scanner = self.scanner(format)?;
        let mut warnings = set.warnings;
        let mut skipped = Vec::new();
        let mut keep = Vec::new();
        for (s, d) in set.sources.into_iter().zip(detected) {
            match d {
                Some(f) if f == format => keep.push(s),
                Some(f) => {
                    warnings.push(format!(
                        "skipped {} (detected as {}, run uses {})",
                        s.display_name(),
                        f.label(),
                        format.label()
                    ));
                    skipped.push(s.path());
                }
                None => {
                    warnings.push(format!(
                        "skipped {} (unrecognised format)",
                        s.display_name()
                    ));
                    skipped.push(s.path());
                }
            }
        }
        Ok((
            scanner,
            Selection {
                sources: keep,
                warnings,
                skipped,
            },
        ))
    }

    /// Lightweight schema inspection (no output written).
    pub fn inspect(
        &self,
        inputs: &[PathBuf],
        vendor: VendorFormat,
        cancel: &ParseCancelToken,
    ) -> Result<InspectReport, ParserError> {
        let (scanner, selection) = self.resolve(inputs, vendor, cancel)?;
        driver::run_inspect(scanner, selection.sources, selection.warnings, cancel)
    }

    /// Parse to files in `request.output_dir` according to `request.output`.
    pub fn parse(
        &self,
        request: &ParseRequest,
        progress: ProgressSink<'_>,
        cancel: &ParseCancelToken,
    ) -> Result<ParseSummary, ParserError> {
        request.output.validate()?;
        let mut sink = driver::file_sink_for(request)?;
        self.parse_with_sink(request, &mut sink, progress, cancel)
    }

    /// Parse and stream aligned rows into `sink` (DuckDB, Parquet, memory...).
    pub fn parse_with_sink(
        &self,
        request: &ParseRequest,
        sink: &mut dyn RowSink,
        progress: ProgressSink<'_>,
        cancel: &ParseCancelToken,
    ) -> Result<ParseSummary, ParserError> {
        progress(ParseProgress {
            phase: ParsePhase::Extracting,
            message: Some("Expanding inputs and detecting formats".into()),
            ..Default::default()
        });
        let (scanner, selection) = self.resolve(&request.inputs, request.vendor, cancel)?;
        driver::run_with_sink(scanner, selection, &request.output, sink, progress, cancel)
    }
}
