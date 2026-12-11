// Typed wrapper around the Tauri IPC bridge. Every backend command lives here
// so the rest of the UI never calls `invoke` with raw strings.
//
// Conventions (see src-tauri/src/commands/mod.rs):
// - top-level invoke arguments are camelCase (`tableName`, `outputPath`, …),
// - payload structs keep the engine's snake_case serde field names.

import { invoke as tauriInvoke, isTauri } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppInfo,
  AutoGenSummary,
  AutocompleteSchema,
  BaselineAuditReport,
  BaselineAuditRequest,
  BaselineRule,
  BaselineSet,
  BuiltinPreset,
  ColumnInfo,
  CsvImportOptions,
  CsvToExcelRequest,
  CsvToExcelSummary,
  DatasetInfo,
  DistinctValue,
  ExportSummary,
  FileHeaderPreview,
  FormatDetection,
  GeodesicMeasurement,
  GisColumnMapping,
  GisDataset,
  GisLayer,
  GisLayerInput,
  GisSector,
  ImportSummary,
  InspectReport,
  JobEvent,
  JobInfo,
  KmlExportSummary,
  KmlOptions,
  OutputConfig,
  ParseRequest,
  ProjectInfo,
  QueryHistoryEntry,
  RecentProject,
  Report,
  ReportCategory,
  ReportInput,
  ReportRunResult,
  RuleImportSummary,
  SavedOutputPreset,
  ScriptRunRequest,
  ScriptRunResult,
  ScriptRuntime,
  SnapshotDiffReport,
  SnapshotDiffRequest,
  SnapshotInfo,
  SqlExportFormat,
  SqlQueryResult,
  TableExportRequest,
  TablePageRequest,
  TablePageResponse,
  TableSummary,
  TelecomLibColumnMap,
  TelecomLibEntry,
  TelecomLibExportFormat,
  TelecomLibFacets,
  TelecomLibFilter,
  TelecomLibImportSummary,
  TelecomLibPage,
  UserPreferences,
  VendorFormat,
  VisualQueryResult,
  VisualQuerySpec,
} from "./types";

export const JOB_EVENT = "azimuth://job-event";

/** True when running inside the Tauri webview (false in a plain browser). */
export const inTauri = (): boolean => isTauri();

export class BackendUnavailableError extends Error {
  constructor(command: string) {
    super(`"${command}" needs the Azimuth desktop runtime (run \`pnpm tauri dev\`).`);
    this.name = "BackendUnavailableError";
  }
}

type Opt<T> = T | null | undefined;

/** Maps every registered command (src-tauri/src/lib.rs) to its args and return type. */
interface Commands {
  // ---- app ---------------------------------------------------------------
  get_app_info: { args: void; ret: AppInfo };
  get_builtin_presets: { args: void; ret: BuiltinPreset[] };
  list_projects: { args: void; ret: RecentProject[] };
  get_active_project: { args: void; ret: ProjectInfo | null };
  create_project: { args: { path: string; name?: Opt<string> }; ret: ProjectInfo };
  open_project: { args: { path: string }; ret: ProjectInfo };
  close_project: { args: void; ret: null };
  remove_recent_project: { args: { path: string }; ret: RecentProject[] };
  list_output_presets: { args: void; ret: SavedOutputPreset[] };
  save_output_preset: {
    args: { name: string; description?: Opt<string>; config: OutputConfig };
    ret: SavedOutputPreset;
  };
  delete_output_preset: { args: { id: string }; ret: null };
  get_preferences: { args: void; ret: UserPreferences };
  update_preferences: { args: { preferences: UserPreferences }; ret: UserPreferences };
  // ---- jobs --------------------------------------------------------------
  list_jobs: { args: void; ret: JobInfo[] };
  get_job: { args: { id: string }; ret: JobInfo };
  cancel_job: { args: { id: string }; ret: boolean };
  clear_finished_jobs: { args: void; ret: number };
  start_self_test_job: { args: { rows?: Opt<number> }; ret: string };
  // ---- parse -------------------------------------------------------------
  detect_format: { args: { inputs: string[] }; ret: FormatDetection };
  inspect_inputs: { args: { inputs: string[]; vendor?: Opt<VendorFormat> }; ret: InspectReport };
  start_parse_job: { args: { request: ParseRequest }; ret: string };
  import_csv_table: {
    args: { path: string; tableName: string; options?: Opt<Partial<CsvImportOptions>> };
    ret: ImportSummary;
  };
  import_parquet_table: {
    args: {
      path: string;
      tableName: string;
      moName?: Opt<string>;
      vendor?: Opt<string>;
      snapshotTag?: Opt<string>;
    };
    ret: ImportSummary;
  };
  list_datasets: { args: void; ret: DatasetInfo[] };
  delete_dataset: { args: { tableName: string; dropTable: boolean }; ret: boolean };
  list_snapshots: { args: void; ret: SnapshotInfo[] };
  inspect_file_headers: {
    args: { path: string; delimiter?: Opt<string>; sheet?: Opt<string> };
    ret: FileHeaderPreview;
  };
  // ---- explorer ----------------------------------------------------------
  list_tables: { args: void; ret: TableSummary[] };
  get_table_schema: { args: { tableName: string }; ret: ColumnInfo[] };
  query_table_page: { args: { request: Partial<TablePageRequest> & { table_name: string } }; ret: TablePageResponse };
  column_distinct_values: {
    args: { tableName: string; column: string; limit?: Opt<number> };
    ret: DistinctValue[];
  };
  export_table_csv: {
    args: { request: Partial<TableExportRequest> & { table_name: string }; outputPath: string };
    ret: ExportSummary;
  };
  export_table_xlsx: {
    args: { request: Partial<TableExportRequest> & { table_name: string }; outputPath: string };
    ret: ExportSummary;
  };
  // ---- sql ---------------------------------------------------------------
  execute_sql: { args: { sql: string; maxRows?: Opt<number> }; ret: SqlQueryResult };
  list_query_history: { args: { limit?: Opt<number> }; ret: QueryHistoryEntry[] };
  clear_query_history: { args: void; ret: number };
  get_autocomplete_schema: { args: void; ret: AutocompleteSchema };
  build_visual_query: { args: { spec: VisualQuerySpec }; ret: string };
  run_visual_query: { args: { spec: VisualQuerySpec; maxRows?: Opt<number> }; ret: VisualQueryResult };
  export_sql_result: {
    args: { sql: string; outputPath: string; format: SqlExportFormat };
    ret: ExportSummary;
  };
  // ---- reports -----------------------------------------------------------
  list_report_categories: { args: void; ret: ReportCategory[] };
  create_report_category: { args: { name: string; parentId?: Opt<string> }; ret: ReportCategory };
  rename_report_category: { args: { id: string; name: string }; ret: null };
  delete_report_category: { args: { id: string }; ret: null };
  list_reports: { args: { categoryId?: Opt<string> }; ret: Report[] };
  get_report: { args: { id: string }; ret: Report };
  create_report: { args: { input: ReportInput }; ret: Report };
  update_report: { args: { id: string; input: ReportInput }; ret: Report };
  delete_report: { args: { id: string }; ret: null };
  run_report: { args: { id: string; maxRows?: Opt<number> }; ret: ReportRunResult };
  export_report: {
    args: { id: string; outputPath: string; format: SqlExportFormat };
    ret: ExportSummary;
  };
  // ---- scripts -----------------------------------------------------------
  detect_script_runtimes: { args: void; ret: ScriptRuntime[] };
  run_local_script: { args: { request: Partial<ScriptRunRequest> }; ret: ScriptRunResult };
  start_script_job: { args: { request: Partial<ScriptRunRequest> }; ret: string };
  // ---- telecomlib --------------------------------------------------------
  search_telecomlib: { args: { filter?: Opt<Partial<TelecomLibFilter>> }; ret: TelecomLibPage };
  telecomlib_facets: { args: void; ret: TelecomLibFacets };
  get_telecomlib_parameter: { args: { id: string }; ret: TelecomLibEntry };
  upsert_telecomlib_parameter: { args: { entry: TelecomLibEntry }; ret: TelecomLibEntry };
  delete_telecomlib_parameter: { args: { id: string }; ret: boolean };
  clear_telecomlib: { args: { source?: Opt<string> }; ret: number };
  import_telecomlib_file: {
    args: { path: string; mapping?: Opt<Partial<TelecomLibColumnMap>> };
    ret: TelecomLibImportSummary;
  };
  autogenerate_telecomlib: {
    args: { vendor?: Opt<string>; technology?: Opt<string> };
    ret: AutoGenSummary;
  };
  export_telecomlib: { args: { path: string; format: TelecomLibExportFormat }; ret: ExportSummary };
  // ---- baseline ----------------------------------------------------------
  list_baseline_sets: { args: void; ret: BaselineSet[] };
  create_baseline_set: {
    args: { name: string; vendor?: Opt<string>; description?: Opt<string> };
    ret: BaselineSet;
  };
  delete_baseline_set: { args: { id: string }; ret: null };
  list_baseline_rules: { args: { setId: string }; ret: BaselineRule[] };
  upsert_baseline_rule: { args: { rule: BaselineRule }; ret: BaselineRule };
  delete_baseline_rule: { args: { id: string }; ret: null };
  import_baseline_rules_file: { args: { setId: string; path: string }; ret: RuleImportSummary };
  run_baseline_audit: { args: { request: BaselineAuditRequest }; ret: BaselineAuditReport };
  export_baseline_audit_xlsx: { args: { report: BaselineAuditReport; outputPath: string }; ret: string };
  run_snapshot_diff: { args: { request: SnapshotDiffRequest }; ret: SnapshotDiffReport };
  export_snapshot_diff_xlsx: { args: { report: SnapshotDiffReport; outputPath: string }; ret: string };
  // ---- gis & utilities ---------------------------------------------------
  load_gis_from_csv: {
    args: { path: string; mapping?: Opt<Partial<GisColumnMapping>>; delimiter?: Opt<string> };
    ret: GisDataset;
  };
  load_gis_from_xlsx: {
    args: { path: string; sheet?: Opt<string>; mapping?: Opt<Partial<GisColumnMapping>> };
    ret: GisDataset;
  };
  load_gis_from_sql: { args: { sql: string; mapping?: Opt<Partial<GisColumnMapping>> }; ret: GisDataset };
  list_gis_layers: { args: void; ret: GisLayer[] };
  save_gis_layer: { args: { layer: GisLayerInput }; ret: GisLayer };
  load_gis_layer: { args: { id: string }; ret: GisDataset };
  delete_gis_layer: { args: { id: string }; ret: null };
  measure_geodesic: {
    args: { lat1: number; lon1: number; lat2: number; lon2: number };
    ret: GeodesicMeasurement;
  };
  generate_kml_kmz: {
    args: { sectors: GisSector[]; options?: Opt<Partial<KmlOptions>>; outputPath: string };
    ret: KmlExportSummary;
  };
  reveal_path: { args: { path: string }; ret: null };
  combine_csvs_to_excel: { args: { request: Partial<CsvToExcelRequest> & { inputs: string[]; output_path: string } }; ret: CsvToExcelSummary };
}

export type CommandName = keyof Commands;
type ArgsOf<C extends CommandName> = Commands[C]["args"];
type RetOf<C extends CommandName> = Commands[C]["ret"];

/** Normalizes backend errors (serialized as strings) into `Error`s. */
function toError(err: unknown): Error {
  if (err instanceof Error) return err;
  if (typeof err === "string") return new Error(err);
  try {
    return new Error(JSON.stringify(err));
  } catch {
    return new Error(String(err));
  }
}

export async function call<C extends CommandName>(
  command: C,
  ...args: ArgsOf<C> extends void ? [] : [ArgsOf<C>]
): Promise<RetOf<C>> {
  if (!inTauri()) throw new BackendUnavailableError(command);
  try {
    return await tauriInvoke<RetOf<C>>(command, (args[0] ?? {}) as Record<string, unknown>);
  } catch (err) {
    throw toError(err);
  }
}

export const api = {
  // app
  getAppInfo: () => call("get_app_info"),
  getBuiltinPresets: () => call("get_builtin_presets"),
  listProjects: () => call("list_projects"),
  getActiveProject: () => call("get_active_project"),
  createProject: (path: string, name?: string) => call("create_project", { path, name: name ?? null }),
  openProject: (path: string) => call("open_project", { path }),
  closeProject: () => call("close_project"),
  removeRecentProject: (path: string) => call("remove_recent_project", { path }),
  listOutputPresets: () => call("list_output_presets"),
  saveOutputPreset: (name: string, config: OutputConfig, description?: string | null) =>
    call("save_output_preset", { name, config, description: description ?? null }),
  deleteOutputPreset: (id: string) => call("delete_output_preset", { id }),
  getPreferences: () => call("get_preferences"),
  updatePreferences: (preferences: UserPreferences) => call("update_preferences", { preferences }),
  // jobs
  listJobs: () => call("list_jobs"),
  getJob: (id: string) => call("get_job", { id }),
  cancelJob: (id: string) => call("cancel_job", { id }),
  clearFinishedJobs: () => call("clear_finished_jobs"),
  startSelfTestJob: (rows?: number) => call("start_self_test_job", { rows: rows ?? null }),
  // parse
  detectFormat: (inputs: string[]) => call("detect_format", { inputs }),
  inspectInputs: (inputs: string[], vendor?: VendorFormat | null) =>
    call("inspect_inputs", { inputs, vendor: vendor ?? null }),
  startParseJob: (request: ParseRequest) => call("start_parse_job", { request }),
  importCsvTable: (path: string, tableName: string, options?: Partial<CsvImportOptions>) =>
    call("import_csv_table", { path, tableName, options: options ?? null }),
  importParquetTable: (
    path: string,
    tableName: string,
    opts: { moName?: string | null; vendor?: string | null; snapshotTag?: string | null } = {},
  ) =>
    call("import_parquet_table", {
      path,
      tableName,
      moName: opts.moName ?? null,
      vendor: opts.vendor ?? null,
      snapshotTag: opts.snapshotTag ?? null,
    }),
  listDatasets: () => call("list_datasets"),
  deleteDataset: (tableName: string, dropTable: boolean) => call("delete_dataset", { tableName, dropTable }),
  listSnapshots: () => call("list_snapshots"),
  inspectFileHeaders: (path: string, delimiter?: string | null, sheet?: string | null) =>
    call("inspect_file_headers", { path, delimiter: delimiter ?? null, sheet: sheet ?? null }),
  // explorer
  listTables: () => call("list_tables"),
  getTableSchema: (tableName: string) => call("get_table_schema", { tableName }),
  queryTablePage: (request: Partial<TablePageRequest> & { table_name: string }) =>
    call("query_table_page", { request }),
  columnDistinctValues: (tableName: string, column: string, limit?: number) =>
    call("column_distinct_values", { tableName, column, limit: limit ?? null }),
  exportTableCsv: (request: Partial<TableExportRequest> & { table_name: string }, outputPath: string) =>
    call("export_table_csv", { request, outputPath }),
  exportTableXlsx: (request: Partial<TableExportRequest> & { table_name: string }, outputPath: string) =>
    call("export_table_xlsx", { request, outputPath }),
  // sql
  executeSql: (sql: string, maxRows?: number) => call("execute_sql", { sql, maxRows: maxRows ?? null }),
  listQueryHistory: (limit?: number) => call("list_query_history", { limit: limit ?? null }),
  clearQueryHistory: () => call("clear_query_history"),
  getAutocompleteSchema: () => call("get_autocomplete_schema"),
  buildVisualQuery: (spec: VisualQuerySpec) => call("build_visual_query", { spec }),
  runVisualQuery: (spec: VisualQuerySpec, maxRows?: number) =>
    call("run_visual_query", { spec, maxRows: maxRows ?? null }),
  exportSqlResult: (sql: string, outputPath: string, format: SqlExportFormat) =>
    call("export_sql_result", { sql, outputPath, format }),
  // reports
  listReportCategories: () => call("list_report_categories"),
  createReportCategory: (name: string, parentId?: string | null) =>
    call("create_report_category", { name, parentId: parentId ?? null }),
  renameReportCategory: (id: string, name: string) => call("rename_report_category", { id, name }),
  deleteReportCategory: (id: string) => call("delete_report_category", { id }),
  listReports: (categoryId?: string | null) => call("list_reports", { categoryId: categoryId ?? null }),
  getReport: (id: string) => call("get_report", { id }),
  createReport: (input: ReportInput) => call("create_report", { input }),
  updateReport: (id: string, input: ReportInput) => call("update_report", { id, input }),
  deleteReport: (id: string) => call("delete_report", { id }),
  runReport: (id: string, maxRows?: number) => call("run_report", { id, maxRows: maxRows ?? null }),
  exportReport: (id: string, outputPath: string, format: SqlExportFormat) =>
    call("export_report", { id, outputPath, format }),
  // scripts
  detectScriptRuntimes: () => call("detect_script_runtimes"),
  runLocalScript: (request: Partial<ScriptRunRequest>) => call("run_local_script", { request }),
  startScriptJob: (request: Partial<ScriptRunRequest>) => call("start_script_job", { request }),
  // telecomlib
  searchTelecomLib: (filter?: Partial<TelecomLibFilter>) => call("search_telecomlib", { filter: filter ?? null }),
  telecomLibFacets: () => call("telecomlib_facets"),
  getTelecomLibParameter: (id: string) => call("get_telecomlib_parameter", { id }),
  upsertTelecomLibParameter: (entry: TelecomLibEntry) => call("upsert_telecomlib_parameter", { entry }),
  deleteTelecomLibParameter: (id: string) => call("delete_telecomlib_parameter", { id }),
  clearTelecomLib: (source?: string | null) => call("clear_telecomlib", { source: source ?? null }),
  importTelecomLibFile: (path: string, mapping?: Partial<TelecomLibColumnMap> | null) =>
    call("import_telecomlib_file", { path, mapping: mapping ?? null }),
  autogenerateTelecomLib: (vendor?: string | null, technology?: string | null) =>
    call("autogenerate_telecomlib", { vendor: vendor ?? null, technology: technology ?? null }),
  exportTelecomLib: (path: string, format: TelecomLibExportFormat) => call("export_telecomlib", { path, format }),
  // baseline
  listBaselineSets: () => call("list_baseline_sets"),
  createBaselineSet: (name: string, vendor?: string | null, description?: string | null) =>
    call("create_baseline_set", { name, vendor: vendor ?? null, description: description ?? null }),
  deleteBaselineSet: (id: string) => call("delete_baseline_set", { id }),
  listBaselineRules: (setId: string) => call("list_baseline_rules", { setId }),
  upsertBaselineRule: (rule: BaselineRule) => call("upsert_baseline_rule", { rule }),
  deleteBaselineRule: (id: string) => call("delete_baseline_rule", { id }),
  importBaselineRulesFile: (setId: string, path: string) => call("import_baseline_rules_file", { setId, path }),
  runBaselineAudit: (request: BaselineAuditRequest) => call("run_baseline_audit", { request }),
  exportBaselineAuditXlsx: (report: BaselineAuditReport, outputPath: string) =>
    call("export_baseline_audit_xlsx", { report, outputPath }),
  runSnapshotDiff: (request: SnapshotDiffRequest) => call("run_snapshot_diff", { request }),
  exportSnapshotDiffXlsx: (report: SnapshotDiffReport, outputPath: string) =>
    call("export_snapshot_diff_xlsx", { report, outputPath }),
  // gis & utilities
  loadGisFromCsv: (path: string, mapping?: Partial<GisColumnMapping> | null, delimiter?: string | null) =>
    call("load_gis_from_csv", { path, mapping: mapping ?? null, delimiter: delimiter ?? null }),
  loadGisFromXlsx: (path: string, sheet?: string | null, mapping?: Partial<GisColumnMapping> | null) =>
    call("load_gis_from_xlsx", { path, sheet: sheet ?? null, mapping: mapping ?? null }),
  loadGisFromSql: (sql: string, mapping?: Partial<GisColumnMapping> | null) =>
    call("load_gis_from_sql", { sql, mapping: mapping ?? null }),
  listGisLayers: () => call("list_gis_layers"),
  saveGisLayer: (layer: GisLayerInput) => call("save_gis_layer", { layer }),
  loadGisLayer: (id: string) => call("load_gis_layer", { id }),
  deleteGisLayer: (id: string) => call("delete_gis_layer", { id }),
  measureGeodesic: (lat1: number, lon1: number, lat2: number, lon2: number) =>
    call("measure_geodesic", { lat1, lon1, lat2, lon2 }),
  generateKmlKmz: (sectors: GisSector[], outputPath: string, options?: Partial<KmlOptions> | null) =>
    call("generate_kml_kmz", { sectors, options: options ?? null, outputPath }),
  combineCsvsToExcel: (request: Partial<CsvToExcelRequest> & { inputs: string[]; output_path: string }) =>
    call("combine_csvs_to_excel", { request }),
};

/** Subscribe to live job events. Resolves to a no-op unlisten outside Tauri. */
export async function onJobEvent(handler: (event: JobEvent) => void): Promise<UnlistenFn> {
  if (!inTauri()) return () => {};
  return listen<JobEvent>(JOB_EVENT, (e) => handler(e.payload));
}

// ---- Native dialogs ---------------------------------------------------------

export interface FileFilter {
  name: string;
  extensions: string[];
}

export const FILTERS = {
  project: [{ name: "Azimuth project (DuckDB)", extensions: ["duckdb"] }],
  dumps: [
    { name: "Network dumps & archives", extensions: ["xml", "gz", "zip", "7z", "txt", "mml", "csv", "xls", "xlsx", "bulkcm"] },
    { name: "All files", extensions: ["*"] },
  ],
  csv: [{ name: "CSV / text", extensions: ["csv", "tsv", "txt"] }],
  parquet: [{ name: "Parquet", extensions: ["parquet"] }],
  tabular: [
    { name: "CSV or Excel", extensions: ["csv", "tsv", "txt", "xlsx", "xls"] },
    { name: "All files", extensions: ["*"] },
  ],
  xlsx: [{ name: "Excel workbook", extensions: ["xlsx"] }],
  kml: [
    { name: "Google Earth KMZ", extensions: ["kmz"] },
    { name: "Google Earth KML", extensions: ["kml"] },
  ],
  scripts: [{ name: "Scripts", extensions: ["py", "sh"] }],
} satisfies Record<string, FileFilter[]>;

async function dialog() {
  if (!inTauri()) throw new BackendUnavailableError("dialog");
  return import("@tauri-apps/plugin-dialog");
}

/** Pick one file; `null` when cancelled. */
export async function pickFile(opts: { title?: string; filters?: FileFilter[]; defaultPath?: string } = {}) {
  const { open } = await dialog();
  const picked = await open({ title: opts.title, multiple: false, directory: false, filters: opts.filters, defaultPath: opts.defaultPath });
  return typeof picked === "string" ? picked : null;
}

/** Pick several files; empty array when cancelled. */
export async function pickFiles(opts: { title?: string; filters?: FileFilter[] } = {}): Promise<string[]> {
  const { open } = await dialog();
  const picked = await open({ title: opts.title, multiple: true, directory: false, filters: opts.filters });
  if (!picked) return [];
  return Array.isArray(picked) ? picked : [picked];
}

/** Pick a folder; `null` when cancelled. */
export async function pickFolder(opts: { title?: string; defaultPath?: string } = {}) {
  const { open } = await dialog();
  const picked = await open({ title: opts.title, multiple: false, directory: true, defaultPath: opts.defaultPath });
  return typeof picked === "string" ? picked : null;
}

/** Native save dialog; `null` when cancelled. */
export async function pickSavePath(opts: { title?: string; defaultPath?: string; filters?: FileFilter[] } = {}) {
  const { save } = await dialog();
  return save({ title: opts.title, defaultPath: opts.defaultPath, filters: opts.filters });
}

export async function pickNewProjectPath(defaultName: string): Promise<string | null> {
  const safe = defaultName.trim().replace(/[^\w\- ]+/g, "_") || "azimuth-project";
  return pickSavePath({ title: "Create Azimuth project", defaultPath: `${safe}.duckdb`, filters: FILTERS.project });
}

export async function pickExistingProject(): Promise<string | null> {
  return pickFile({ title: "Open Azimuth project", filters: FILTERS.project });
}

/**
 * Reveal a file or folder in the OS file manager (Finder / Explorer / Linux file
 * manager) via the dedicated `reveal_path` backend command. Rejects with an
 * `Error` when the path cannot be revealed — callers should surface it.
 */
export async function revealPath(path: string): Promise<void> {
  await call("reveal_path", { path });
}
