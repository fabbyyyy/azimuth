// Types mirroring the Rust structs serialized by the Tauri backend
// (`azimuth-engine` / `azimuth-parsers` / `src-tauri/src/commands`).
// Field names stay snake_case exactly as serde emits them; `PathBuf` and
// `DateTime<Utc>` travel as strings, `char` as one-character strings.

/** Arbitrary JSON value (`serde_json::Value`). */
export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };

// ===========================================================================
// Vendors & app
// ===========================================================================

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

export interface UserPreferences {
  theme: string;
  default_output_dir: string | null;
  default_vendor: VendorFormat;
  default_preset_id: string | null;
  extra: Record<string, Json>;
}

// ===========================================================================
// Output configuration (core-parsers/src/output.rs)
// ===========================================================================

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
  /** Single character (`char`). */
  delimiter: string;
  /** Single character (`char`). */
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
  separate_switches: boolean;
  include_meta_columns: boolean;
}

export const DEFAULT_OUTPUT_CONFIG: OutputConfig = {
  format: "csv",
  delimiter: ",",
  quote_char: '"',
  quoting: "minimal",
  line_ending: "lf",
  utf8_bom: false,
  column_order: "discovered",
  column_casing: "original",
  null_value: "",
  list_separator: ";",
  include_mos: [],
  exclude_mos: [],
  include_columns: [],
  exclude_columns: [],
  max_rows_per_mo: null,
  file_prefix: "",
  file_suffix: "",
  overwrite: true,
  snapshot_tag: null,
  separate_switches: false,
  include_meta_columns: true,
};

export const outputWritesFiles = (f: OutputFormat) => f !== "duck_db";
export const outputWritesDuckDb = (f: OutputFormat) =>
  f === "duck_db" || f === "csv_and_duck_db" || f === "parquet_and_duck_db";
export const outputIsDelimited = (f: OutputFormat) => f === "csv" || f === "tsv" || f === "csv_and_duck_db";

export type OutputPresetId =
  | "standard_csv"
  | "excel_latam_semicolon"
  | "space_delimited_sorted"
  | "parquet_analytics"
  | "duck_db_direct"
  | "excel_workbook";

export interface BuiltinPreset {
  id: OutputPresetId;
  label: string;
  preset: OutputPresetId;
  config: OutputConfig;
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

// ===========================================================================
// Jobs (core-engine/src/jobs.rs)
// ===========================================================================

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

export const isTerminal = (s: JobStatus) => s === "completed" || s === "failed" || s === "cancelled";

// ===========================================================================
// Parse & import (core-parsers report.rs / parser.rs, core-engine ingest.rs)
// ===========================================================================

export interface FormatDetection {
  format: Exclude<VendorFormat, "auto"> | null;
  label: string | null;
  vendor: string | null;
}

export interface MoInspection {
  mo_name: string;
  instance_count: number;
  attributes: string[];
}

export interface InspectReport {
  detected_format: VendorFormat | null;
  files: string[];
  total_bytes: number;
  mos: MoInspection[];
  metadata: Record<string, string>;
  warnings: string[];
}

export interface ParseRequest {
  inputs: string[];
  output_dir: string | null;
  vendor: VendorFormat;
  output: OutputConfig;
}

export interface MoSummary {
  mo_name: string;
  row_count: number;
  columns: string[];
  output_path: string | null;
  table_name: string | null;
}

export interface ParseSummary {
  vendor: VendorFormat;
  files_processed: number;
  files_skipped: string[];
  bytes_processed: number;
  total_rows: number;
  mos: MoSummary[];
  warnings: string[];
  started_at: string;
  finished_at: string;
}

export interface CsvImportOptions {
  delimiter: string | null;
  header: boolean;
  auto_detect: boolean;
  replace: boolean;
  snapshot_tag: string | null;
  vendor: string | null;
  mo_name: string | null;
}

export interface DatasetInfo {
  id: string;
  table_name: string;
  mo_name: string;
  vendor: string | null;
  snapshot_tag: string | null;
  row_count: number;
  column_count: number;
  source_files: string[];
  imported_at: string;
  table_exists: boolean;
}

export interface ImportSummary {
  table_name: string;
  rows_imported: number;
  total_rows: number;
  column_count: number;
  replaced: boolean;
  duration_ms: number;
  dataset: DatasetInfo;
}

export interface SnapshotInfo {
  snapshot_tag: string | null;
  dataset_count: number;
  total_rows: number;
  table_names: string[];
  mo_names: string[];
  vendors: string[];
  last_imported_at: string;
}

export type TabularFileKind = "delimited" | "excel";

export interface FileHeaderPreview {
  path: string;
  file_kind: TabularFileKind;
  delimiter: string | null;
  sheet_names: string[];
  sheet: string | null;
  columns: string[];
  preview_rows: string[][];
}

// ===========================================================================
// Data Explorer (core-engine explorer.rs / sql_util.rs)
// ===========================================================================

export interface TableSummary {
  name: string;
  table_type: string;
  row_count: number;
  column_count: number;
  mo_name: string | null;
  vendor: string | null;
  snapshot_tag: string | null;
  imported_at: string | null;
}

export interface ColumnInfo {
  name: string;
  data_type: string;
  nullable: boolean;
  ordinal: number;
}

export type SortDirection = "asc" | "desc";

export interface SortSpec {
  column: string;
  direction: SortDirection;
}

export type FilterOp =
  | "contains"
  | "eq"
  | "neq"
  | "starts_with"
  | "gt"
  | "lt"
  | "gte"
  | "lte"
  | "is_null"
  | "not_null";

export interface ColumnFilter {
  column: string;
  op: FilterOp;
  value: string | null;
}

export interface TablePageRequest {
  table_name: string;
  offset: number;
  limit: number;
  sort: SortSpec[];
  filters: ColumnFilter[];
  global_search: string | null;
}

export interface TablePageResponse {
  table_name: string;
  columns: ColumnInfo[];
  rows: Json[][];
  total_rows: number;
  filtered_rows: number;
  offset: number;
  limit: number;
  duration_ms: number;
}

export interface TableExportRequest {
  table_name: string;
  sort: SortSpec[];
  filters: ColumnFilter[];
  global_search: string | null;
  columns: string[];
  delimiter: string | null;
  include_bom: boolean;
  max_rows: number | null;
}

export interface DistinctValue {
  value: Json;
  count: number;
}

export interface ExportSummary {
  path: string;
  format: string;
  rows_written: number;
  bytes: number;
  truncated: boolean;
  duration_ms: number;
}

// ===========================================================================
// SQL Studio (core-engine sql_studio.rs)
// ===========================================================================

export interface ColumnMeta {
  name: string;
  data_type: string;
}
export type SqlColumn = ColumnMeta;

export interface SqlQueryResult {
  sql: string;
  statement_kind: string;
  columns: SqlColumn[];
  rows: Json[][];
  row_count: number;
  truncated: boolean;
  affected_rows: number | null;
  duration_ms: number;
}

export interface QueryHistoryEntry {
  id: string;
  sql_text: string;
  executed_at: string;
  duration_ms: number | null;
  row_count: number | null;
  status: string;
  error_msg: string | null;
}

export interface AutocompleteColumn {
  name: string;
  data_type: string;
}

export interface AutocompleteTable {
  name: string;
  kind: string;
  internal: boolean;
  columns: AutocompleteColumn[];
}

export interface AutocompleteSchema {
  tables: AutocompleteTable[];
  keywords: string[];
  functions: string[];
}

export type JoinType = "INNER" | "LEFT" | "RIGHT" | "FULL";
export type AggregateFn = "COUNT" | "SUM" | "AVG" | "MIN" | "MAX" | "COUNT_DISTINCT";
export type VisualFilterOp = "=" | "!=" | ">" | ">=" | "<" | "<=" | "LIKE" | "IN" | "IS NULL" | "IS NOT NULL";

export interface VisualJoin {
  join_type: JoinType;
  table: string;
  left_table: string | null;
  left_col: string;
  right_col: string;
}

export interface VisualSelectColumn {
  table: string | null;
  column: string;
  aggregate: AggregateFn | null;
  alias: string | null;
}

export interface VisualFilter {
  table: string | null;
  column: string;
  op: VisualFilterOp;
  value: string | null;
  values: string[];
}

export interface ColumnRef {
  table: string | null;
  column: string;
}

export interface VisualOrderBy {
  table: string | null;
  column: string;
  direction: SortDirection;
}

export interface VisualQuerySpec {
  base_table: string;
  joins: VisualJoin[];
  select_columns: VisualSelectColumn[];
  filters: VisualFilter[];
  group_by: ColumnRef[];
  order_by: VisualOrderBy[];
  limit: number | null;
}

export interface VisualQueryResult {
  sql: string;
  result: SqlQueryResult;
}

export type SqlExportFormat = "csv" | "xlsx" | "parquet" | "json";

// ===========================================================================
// Reports (core-engine reports.rs)
// ===========================================================================

export interface ReportCategory {
  id: string;
  name: string;
  parent_id: string | null;
  sort_order: number;
  created_at: string;
  report_count: number;
}

export type ReportType = "table" | "chart" | "composite";
export type ChartType = "bar" | "line" | "area" | "pie" | "scatter";

export interface ChartConfig {
  chart_type: ChartType;
  x_column: string;
  y_columns: string[];
  series_column: string | null;
  title: string | null;
  stacked: boolean;
}

export interface TableReportConfig {
  page_size: number;
  columns: string[];
  column_labels: Record<string, string>;
}

export type WidgetKind = "kpi" | "chart" | "table";

export interface GridLayout {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface DashboardWidget {
  id: string;
  title: string;
  kind: WidgetKind;
  sql_query: string;
  grid: GridLayout;
  chart: ChartConfig | null;
  unit: string | null;
}

export interface Report {
  id: string;
  category_id: string | null;
  name: string;
  report_type: ReportType;
  description: string | null;
  sql_query: string;
  config: Json;
  created_at: string;
  updated_at: string;
}

export interface ReportInput {
  category_id: string | null;
  name: string;
  report_type: ReportType;
  description: string | null;
  sql_query: string;
  /** `TableReportConfig`, `ChartConfig` or `{ widgets: DashboardWidget[] }`. */
  config: Json;
}

export interface WidgetResult {
  id: string;
  title: string;
  kind: WidgetKind;
  grid: GridLayout;
  chart: ChartConfig | null;
  unit: string | null;
  result: SqlQueryResult | null;
  kpi_value: Json | null;
  error: string | null;
}

export interface ReportRunResult {
  report_id: string;
  report_name: string;
  report_type: ReportType;
  duration_ms: number;
  result: SqlQueryResult | null;
  table_config: TableReportConfig | null;
  chart: ChartConfig | null;
  widgets: WidgetResult[];
}

// ===========================================================================
// Scripts (core-engine scripts.rs)
// ===========================================================================

export type ScriptLanguage = "python" | "shell";

export interface ScriptRuntime {
  name: string;
  language: ScriptLanguage;
  path: string | null;
  available: boolean;
  version: string | null;
  duckdb_installed: boolean;
  duckdb_version: string | null;
}

export interface ScriptRunRequest {
  language: ScriptLanguage;
  code: string | null;
  file_path: string | null;
  args: string[];
  interpreter: string | null;
  write_access: boolean;
  timeout_secs: number | null;
  env: Record<string, string>;
  working_dir: string | null;
}

export interface ScriptRunResult {
  interpreter: string;
  exit_code: number | null;
  success: boolean;
  stdout: string;
  stderr: string;
  stdout_truncated: boolean;
  stderr_truncated: boolean;
  duration_ms: number;
  timed_out: boolean;
  cancelled: boolean;
  db_released: boolean;
  db_path: string | null;
}

// ===========================================================================
// TelecomLib (core-engine telecomlib.rs)
// ===========================================================================

export interface TelecomLibEntry {
  /** Empty string inserts a new entry. */
  id: string;
  vendor: string | null;
  technology: string | null;
  mo_name: string;
  param_name: string;
  data_type: string | null;
  description: string | null;
  valid_range: string | null;
  default_value: string | null;
  sample_values: string | null;
  source: string | null;
}

export interface TelecomLibFilter {
  vendor: string | null;
  technology: string | null;
  mo_name: string | null;
  source: string | null;
  search: string | null;
  offset: number;
  limit: number;
}

export interface TelecomLibPage {
  entries: TelecomLibEntry[];
  total: number;
  offset: number;
  limit: number;
}

export interface TelecomLibColumnMap {
  vendor: string | null;
  technology: string | null;
  mo_name: string | null;
  param_name: string | null;
  data_type: string | null;
  description: string | null;
  valid_range: string | null;
  default_value: string | null;
}

export interface TelecomLibImportSummary {
  total_rows: number;
  inserted: number;
  updated: number;
  skipped: number;
  mapping: TelecomLibColumnMap;
  duration_ms: number;
}

export interface AutoGenSummary {
  tables_scanned: number;
  columns_scanned: number;
  inserted: number;
  updated: number;
  tables: string[];
  duration_ms: number;
}

export interface TelecomLibFacets {
  vendors: string[];
  technologies: string[];
  mo_names: string[];
}

export type TelecomLibExportFormat = "csv" | "xlsx";

// ===========================================================================
// Baseline audit & snapshot diff (core-engine baseline.rs)
// ===========================================================================

export interface BaselineSet {
  id: string;
  name: string;
  vendor: string | null;
  description: string | null;
  created_at: string;
  rule_count: number;
}

export type RuleOperator =
  | "eq"
  | "neq"
  | "gt"
  | "gte"
  | "lt"
  | "lte"
  | "in"
  | "not_in"
  | "range"
  | "regex"
  | "contains"
  | "not_null";

export type Severity = "critical" | "warning" | "info";

export interface BaselineRule {
  /** Empty string inserts a new rule. */
  id: string;
  set_id: string;
  mo_name: string;
  param_name: string;
  operator: string;
  expected_value: string | null;
  severity: string;
  filter_expr: string | null;
  description: string | null;
}

export interface BaselineAuditRequest {
  set_id: string;
  snapshot_tag: string | null;
  table_overrides: Record<string, string>;
  key_columns: string[];
  max_discrepancies: number | null;
}

export interface SeverityCounts {
  critical: number;
  warning: number;
  info: number;
}

export interface MoAuditSummary {
  mo_name: string;
  table_name: string | null;
  rules: number;
  passed: number;
  failed: number;
  skipped: number;
  discrepancies: number;
}

export interface AuditSummary {
  total_rules: number;
  evaluated_rules: number;
  passed_rules: number;
  failed_rules: number;
  skipped_rules: number;
  missing_mo_rules: number;
  total_checked_rows: number;
  total_discrepancies: number;
  failed_rules_by_severity: SeverityCounts;
  discrepancies_by_severity: SeverityCounts;
  per_mo: MoAuditSummary[];
}

export type RuleStatus = "passed" | "failed" | "skipped";

export interface RuleResult {
  rule_id: string;
  mo_name: string;
  param_name: string;
  operator: string;
  expected_value: string | null;
  severity: string;
  status: RuleStatus;
  table_name: string | null;
  checked_rows: number;
  failed_rows: number;
  message: string | null;
}

export interface Discrepancy {
  rule_id: string;
  mo_name: string;
  table_name: string;
  key_id: string;
  param_name: string;
  operator: string;
  expected_value: string | null;
  actual_value: string | null;
  severity: string;
  description: string | null;
}

export interface BaselineAuditReport {
  set_id: string;
  set_name: string;
  snapshot_tag: string | null;
  executed_at: string;
  duration_ms: number;
  summary: AuditSummary;
  rule_results: RuleResult[];
  discrepancies: Discrepancy[];
  truncated: boolean;
}

export interface RuleImportSummary {
  total_rows: number;
  imported: number;
  skipped: number;
  errors: string[];
}

export interface SnapshotDiffRequest {
  left_table: string;
  right_table: string;
  key_columns: string[];
  compare_columns: string[];
  ignore_columns: string[];
  max_rows: number | null;
}

export interface DiffRow {
  key: string;
  values: Json[];
}

export interface CellChange {
  key: string;
  column: string;
  left_value: string | null;
  right_value: string | null;
}

export interface ColumnChangeCount {
  column: string;
  changed: number;
}

export interface SnapshotDiffReport {
  left_table: string;
  right_table: string;
  key_columns: string[];
  compared_columns: string[];
  left_only_columns: string[];
  right_only_columns: string[];
  left_columns: string[];
  right_columns: string[];
  left_row_count: number;
  right_row_count: number;
  added_count: number;
  removed_count: number;
  changed_count: number;
  unchanged_count: number;
  cell_change_count: number;
  column_changes: ColumnChangeCount[];
  added_rows: DiffRow[];
  removed_rows: DiffRow[];
  cell_changes: CellChange[];
  truncated: boolean;
  duration_ms: number;
}

// ===========================================================================
// GIS & utilities (core-engine gis.rs / utilities.rs, src-tauri gis.rs)
// ===========================================================================

export interface GisColumnMapping {
  site_id: string | null;
  cell_name: string | null;
  lat: string | null;
  lon: string | null;
  azimuth: string | null;
  beamwidth: string | null;
  radius_m: string | null;
  band: string | null;
  technology: string | null;
  pci: string | null;
  status: string | null;
  extra: string[];
  include_all_attributes: boolean;
  default_beamwidth: number | null;
  default_radius_m: number | null;
}

export const EMPTY_GIS_MAPPING: GisColumnMapping = {
  site_id: null,
  cell_name: null,
  lat: null,
  lon: null,
  azimuth: null,
  beamwidth: null,
  radius_m: null,
  band: null,
  technology: null,
  pci: null,
  status: null,
  extra: [],
  include_all_attributes: true,
  default_beamwidth: null,
  default_radius_m: null,
};

export interface GisSector {
  site_id: string;
  cell_name: string;
  lat: number;
  lon: number;
  azimuth: number | null;
  beamwidth: number;
  radius_m: number;
  band: string | null;
  technology: string | null;
  pci: string | null;
  status: string | null;
  attributes: Record<string, string>;
  /** Closed WGS84 ring of `[lon, lat]`. */
  polygon: [number, number][];
}

export interface GisBounds {
  min_lat: number;
  min_lon: number;
  max_lat: number;
  max_lon: number;
}

export interface GisDataset {
  sectors: GisSector[];
  bounds: GisBounds | null;
  /** `[lat, lon]`. */
  center: [number, number] | null;
  bands: string[];
  technologies: string[];
  site_count: number;
  total_rows: number;
  skipped_rows: number;
  warnings: string[];
  mapping: GisColumnMapping;
}

export type GisSourceType = "csv" | "xlsx" | "sql" | "table";

export interface GisLayer {
  id: string;
  name: string;
  source_type: string;
  source_ref: string | null;
  mapping: Json;
  style: Json;
  created_at: string;
}

export interface GisLayerInput {
  id: string | null;
  name: string;
  source_type: GisSourceType;
  source_ref: string | null;
  mapping: Json;
  style: Json;
}

export interface GeodesicMeasurement {
  distance_m: number;
  distance_km: number;
  initial_bearing_deg: number;
  reverse_bearing_deg: number;
}

export type KmlColorBy = "technology" | "band";

export interface KmlOptions {
  document_name: string;
  group_by_band: boolean;
  include_site_placemarks: boolean;
  label_sectors: boolean;
  color_by: KmlColorBy;
  custom_colors: Record<string, string>;
  fill_opacity: number;
  line_width: number;
  radius_override_m: number | null;
  segments: number;
  altitude_m: number;
}

export interface KmlExportSummary {
  path: string;
  format: string;
  sector_count: number;
  site_count: number;
  folder_count: number;
  style_count: number;
  bytes: number;
}

export interface CsvToExcelRequest {
  inputs: string[];
  output_path: string;
  /** `auto`, `,`, `;`, `\t`/`tab`, ` `/`space`, `|`. */
  delimiter: string;
  auto_numeric: boolean;
  recursive: boolean;
  freeze_header: boolean;
  autofilter: boolean;
  autofit: boolean;
}

export interface CsvSheetSummary {
  sheet_name: string;
  source_file: string;
  rows: number;
  columns: number;
  delimiter: string;
  truncated: boolean;
}

export interface CsvToExcelSummary {
  output_path: string;
  sheets: CsvSheetSummary[];
  total_rows: number;
  bytes: number;
  duration_ms: number;
}
