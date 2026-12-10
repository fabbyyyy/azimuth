// Types mirroring the Rust structs serialized by the Tauri backend
// (`azimuth-engine` / `azimuth-parsers`). Field names stay snake_case.

export type VendorFormat =
  | "auto"
  | "ericsson_bulk_cm"
  | "huawei_cfg_mml"
  | "huawei_g_export"
  | "nokia_raml"
  | "zte_cm"
  | "ericsson_cnai_v2"
  | "pm_meas_collec";

export type DataDomain = "cm" | "pm";

export interface VendorFormatInfo {
  id: Exclude<VendorFormat, "auto">;
  label: string;
  vendor: string | null;
  domain: DataDomain | null;
}

export interface AppInfo {
  name: string;
  version: string;
  engine_version: string;
  parsers_version: string;
  tauri_version: string;
  os: string;
  arch: string;
  config_dir: string;
  vendor_formats: VendorFormatInfo[];
}

export interface RecentProject {
  name: string;
  path: string;
  last_opened_at: string;
  exists: boolean;
}

export interface ProjectInfo {
  name: string;
  path: string;
  created_at: string | null;
  opened_at: string;
  size_bytes: number;
  schema_version: number;
  suspended: boolean;
}

// ---- Output configuration -------------------------------------------------

export type OutputFormat =
  | "csv"
  | "tsv"
  | "parquet"
  | "xlsx"
  | "duck_db"
  | "csv_and_duck_db"
  | "parquet_and_duck_db";
export type QuotingMode = "minimal" | "always" | "non_numeric";
export type LineEnding = "lf" | "crlf";
export type ColumnOrder = "discovered" | "alphabetical" | "alphabetical_keys_first";
export type ColumnCasing = "original" | "lowercase" | "snake_case";

export interface OutputConfig {
  format: OutputFormat;
  delimiter: string;
  quote_char: string;
  quoting: QuotingMode;
  line_ending: LineEnding;
  utf8_bom: boolean;
  column_order: ColumnOrder;
  column_casing: ColumnCasing;
  null_value: string;
  list_separator: string;
  include_mos: string[];
  exclude_mos: string[];
  include_columns: string[];
  exclude_columns: string[];
  max_rows_per_mo: number | null;
  file_prefix: string;
  file_suffix: string;
  overwrite: boolean;
  snapshot_tag: string | null;
}

export interface SavedOutputPreset {
  id: string;
  name: string;
  description: string | null;
  builtin: boolean;
  config: OutputConfig;
  created_at: string | null;
  updated_at: string | null;
}

// ---- Jobs -----------------------------------------------------------------

export type JobStatus = "pending" | "running" | "completed" | "failed" | "cancelled";
export type LogLevel = "debug" | "info" | "warn" | "error";

export interface LogLine {
  ts: string;
  level: LogLevel;
  message: string;
}

export interface JobInfo {
  id: string;
  job_type: string;
  title: string;
  status: JobStatus;
  progress: number;
  message: string | null;
  current_file: string | null;
  processed_items: number;
  total_items: number | null;
  processed_bytes: number;
  total_bytes: number | null;
  speed_mb_s: number;
  elapsed_ms: number;
  created_at: string;
  started_at: string | null;
  finished_at: string | null;
  cancel_requested: boolean;
  error: string | null;
  result: unknown;
  metadata: unknown;
  logs: LogLine[];
}

export type JobEventKind =
  | "created"
  | "started"
  | "progress"
  | "log"
  | "cancel_requested"
  | "completed"
  | "failed"
  | "cancelled";

export interface JobEvent {
  kind: JobEventKind;
  job_id: string;
  job_type: string;
  title: string;
  status: JobStatus;
  progress: number;
  message: string | null;
  current_file: string | null;
  processed_items: number;
  total_items: number | null;
  processed_bytes: number;
  total_bytes: number | null;
  speed_mb_s: number;
  elapsed_ms: number;
  log: LogLine | null;
  error: string | null;
  timestamp: string;
}

export const isTerminal = (s: JobStatus) =>
  s === "completed" || s === "failed" || s === "cancelled";
