//! Progress, summary and inspection types emitted by parsers.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::vendor::VendorFormat;

/// Coarse phase of a parse run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParsePhase {
    #[default]
    Discovering,
    Extracting,
    Parsing,
    Writing,
    Loading,
    Finished,
}

/// Incremental progress update emitted during a parse.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ParseProgress {
    pub phase: ParsePhase,
    /// File currently being processed.
    pub current_file: Option<PathBuf>,
    pub files_done: usize,
    pub files_total: usize,
    pub bytes_done: u64,
    pub bytes_total: u64,
    /// Rows emitted so far across all MOs.
    pub rows_emitted: u64,
    /// Optional human-readable log line accompanying the update.
    pub message: Option<String>,
}

impl ParseProgress {
    /// Completion percentage (0..=100), based on bytes when known, else files.
    pub fn percent(&self) -> f64 {
        let ratio = if self.bytes_total > 0 {
            self.bytes_done as f64 / self.bytes_total as f64
        } else if self.files_total > 0 {
            self.files_done as f64 / self.files_total as f64
        } else {
            0.0
        };
        (ratio * 100.0).clamp(0.0, 100.0)
    }
}

/// Statistics for a single MO (output table).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MoSummary {
    pub mo_name: String,
    pub row_count: u64,
    pub columns: Vec<String>,
    /// Output file written for this MO, if any.
    pub output_path: Option<PathBuf>,
    /// DuckDB table loaded for this MO, if any.
    pub table_name: Option<String>,
}

impl MoSummary {
    pub fn column_count(&self) -> usize {
        self.columns.len()
    }
}

/// Final result of a parse run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParseSummary {
    pub vendor: VendorFormat,
    pub files_processed: usize,
    pub files_skipped: Vec<PathBuf>,
    pub bytes_processed: u64,
    pub total_rows: u64,
    pub mos: Vec<MoSummary>,
    pub warnings: Vec<String>,
    pub started_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
}

impl ParseSummary {
    pub fn new(vendor: VendorFormat) -> Self {
        let now = Utc::now();
        Self {
            vendor,
            files_processed: 0,
            files_skipped: Vec::new(),
            bytes_processed: 0,
            total_rows: 0,
            mos: Vec::new(),
            warnings: Vec::new(),
            started_at: now,
            finished_at: now,
        }
    }

    pub fn elapsed_ms(&self) -> i64 {
        (self.finished_at - self.started_at).num_milliseconds()
    }

    /// Throughput in MB/s (0 when elapsed time is zero).
    pub fn throughput_mb_s(&self) -> f64 {
        let ms = self.elapsed_ms();
        if ms <= 0 {
            0.0
        } else {
            (self.bytes_processed as f64 / 1_048_576.0) / (ms as f64 / 1000.0)
        }
    }
}

/// Per-MO information gathered by a lightweight inspect pass.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MoInspection {
    pub mo_name: String,
    pub instance_count: u64,
    pub attributes: Vec<String>,
}

/// Result of inspecting inputs without producing output.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct InspectReport {
    pub detected_format: Option<VendorFormat>,
    pub files: Vec<PathBuf>,
    pub total_bytes: u64,
    pub mos: Vec<MoInspection>,
    /// Free-form header metadata (vendor version, dn prefix, timestamps...).
    pub metadata: BTreeMap<String, String>,
    pub warnings: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_prefers_bytes() {
        let p = ParseProgress {
            bytes_done: 50,
            bytes_total: 200,
            files_done: 1,
            files_total: 1,
            ..Default::default()
        };
        assert_eq!(p.percent(), 25.0);
        let p = ParseProgress {
            files_done: 1,
            files_total: 4,
            ..Default::default()
        };
        assert_eq!(p.percent(), 25.0);
        assert_eq!(ParseProgress::default().percent(), 0.0);
    }
}
