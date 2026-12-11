import {
  ChevronRight,
  Columns3,
  Database,
  Eye,
  FileInput,
  FilePlus2,
  FileSpreadsheet,
  FileText,
  FolderPlus,
  Layers,
  Play,
  RefreshCw,
  Save,
  ScanSearch,
  Search,
  Sheet,
  Sparkles,
  Table2,
  Trash2,
  TriangleAlert,
  Upload,
  X,
} from "lucide-react";
import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import { ModuleLayout } from "@/components/ModuleShell";
import { Button, IconButton } from "@/components/ui/Button";
import {
  Badge,
  Banner,
  Checkbox,
  ConfirmButton,
  DataTable,
  EmptyState,
  Field,
  Input,
  ListInput,
  Panel,
  PathInput,
  Popover,
  RadioCards,
  RowActions,
  SectionLabel,
  Segmented,
  Select,
  Spinner,
  Stat,
  SegmentedTabs,
  Switch,
  type RadioCardOption,
} from "@/components/ui/controls";
import { Modal } from "@/components/ui/Modal";
import { StatusBadge } from "@/components/ui/StatusBadge";
import { useAction } from "@/hooks/useAction";
import { useDismiss } from "@/hooks/useDismiss";
import { fetchIfTerminal, useJobWatcher } from "@/hooks/useJobWatcher";
import { usePersistentState } from "@/hooks/usePersistentState";
import { useApp } from "@/lib/appContext";
import { MODULE_BY_ID } from "@/lib/modules";
import { api, FILTERS, inTauri, pickFile, pickFiles, pickFolder } from "@/lib/tauri";
import {
  DEFAULT_OUTPUT_CONFIG,
  outputIsDelimited,
  outputWritesDuckDb,
  outputWritesFiles,
  type BuiltinPreset,
  type ColumnCasing,
  type ColumnOrder,
  type DatasetInfo,
  type FormatDetection,
  type ImportSummary,
  type InspectReport,
  type JobInfo,
  type JobStatus,
  type LineEnding,
  type OutputConfig,
  type OutputFormat,
  type ParseSummary,
  type QuotingMode,
  type SavedOutputPreset,
  type VendorFormat,
} from "@/lib/types";
import {
  baseName,
  cn,
  formatBytes,
  formatDateTime,
  formatNumber,
  sanitizeIdentifier,
  shortPath,
  tableNameFromPath,
  toInt,
} from "@/lib/utils";

type Tab = "dumps" | "import" | "datasets";

const VENDOR_OPTIONS: { value: VendorFormat; label: string }[] = [
  { value: "auto", label: "Auto-detect" },
  { value: "ericsson_bulk_cm", label: "Ericsson BulkCM XML" },
  { value: "huawei_cfg_mml", label: "Huawei CFGMML" },
  { value: "huawei_g_export", label: "Huawei GExport XML" },
  { value: "nokia_raml", label: "Nokia RAML XML" },
  { value: "zte_cm", label: "ZTE BulkCM / XLS" },
  { value: "ericsson_cnai_v2", label: "Ericsson CNAIv2" },
  { value: "pm_meas_collec", label: "3GPP measCollec XML" },
];

const FILE_FORMATS: RadioCardOption<OutputFormat>[] = [
  { value: "csv", label: "CSV", icon: FileText },
  { value: "tsv", label: "TSV", icon: FileText },
  { value: "parquet", label: "Parquet", icon: Columns3 },
  { value: "xlsx", label: "Excel", icon: Sheet },
];

const DB_FORMATS: RadioCardOption<OutputFormat>[] = [
  { value: "duck_db", label: "DuckDB", icon: Database },
  { value: "csv_and_duck_db", label: "CSV + DuckDB", icon: Database },
  { value: "parquet_and_duck_db", label: "Parquet + DuckDB", icon: Database },
];

const FORMAT_LABEL = Object.fromEntries([...FILE_FORMATS, ...DB_FORMATS].map((f) => [f.value, f.label])) as Record<
  OutputFormat,
  string
>;

const DELIMS: { value: string; label: string }[] = [
  { value: ",", label: "," },
  { value: ";", label: ";" },
  { value: "\t", label: "Tab" },
  { value: "|", label: "|" },
  { value: " ", label: "Space" },
];

/** Advanced output fields, diffed against the defaults to surface hidden changes. */
const ADVANCED_FIELDS: Partial<Record<keyof OutputConfig, string>> = {
  file_prefix: "File prefix",
  file_suffix: "File suffix",
  null_value: "Null value",
  list_separator: "List separator",
  overwrite: "Overwrite existing",
  include_meta_columns: "Meta columns",
  separate_switches: "Separate switches",
  include_mos: "Include MOs",
  exclude_mos: "Exclude MOs",
  include_columns: "Include columns",
  exclude_columns: "Exclude columns",
  max_rows_per_mo: "Max rows per MO",
};

/** Fields that drop data from the output; flagged with a warning tone. */
const FILTER_FIELDS = new Set<keyof OutputConfig>([
  "include_mos",
  "exclude_mos",
  "include_columns",
  "exclude_columns",
  "max_rows_per_mo",
]);

const sameValue = (a: unknown, b: unknown) => JSON.stringify(a ?? null) === JSON.stringify(b ?? null);

/** Client-side approximation of the column casing applied by the parser, for the preview. */
function applyCasing(name: string, casing: ColumnCasing) {
  if (casing === "lowercase") return name.toLowerCase();
  if (casing === "snake_case")
    return name
      .replace(/([A-Z]+)([A-Z][a-z])/g, "$1_$2")
      .replace(/([a-z0-9])([A-Z])/g, "$1_$2")
      .replace(/[\s-]+/g, "_")
      .toLowerCase();
  return name;
}

/** Exactly one Unicode code point (Rust `char`). */
const isSingleChar = (s: string | null | undefined): s is string => typeof s === "string" && [...s].length === 1;

/**
 * Normalize an output config before it crosses the IPC boundary: Rust's
 * `delimiter` / `quote_char` are `char`, so an empty (or multi-char) string
 * would fail deserialization. Falls back to `,` / `"` whenever the value is
 * not usable (including non-delimited formats, where they are ignored).
 */
function normalizeOutputConfig(cfg: OutputConfig): OutputConfig {
  const delimited = outputIsDelimited(cfg.format);
  const delimiter = cfg.format === "tsv" ? "\t" : delimited && isSingleChar(cfg.delimiter) ? cfg.delimiter : ",";
  const quote_char = delimited && isSingleChar(cfg.quote_char) ? cfg.quote_char : '"';
  const max = cfg.max_rows_per_mo;
  return {
    ...cfg,
    delimiter,
    quote_char,
    max_rows_per_mo: max == null || !Number.isFinite(max) ? null : toInt(max, 1, 1),
    snapshot_tag: cfg.snapshot_tag?.trim() || null,
  };
}

/** Last code point of an input value (UTF-16 `.slice(-1)` would split surrogate pairs). */
const lastCodePoint = (v: string) => [...v].at(-1) ?? "";

const JOB_STATUSES: JobStatus[] = ["pending", "running", "completed", "failed", "cancelled"];
const asJobStatus = (s: string | undefined): JobStatus =>
  JOB_STATUSES.includes(s as JobStatus) ? (s as JobStatus) : "running";

// ============================================================================

export function ParseView() {
  const [tab, setTab] = usePersistentState<Tab>("azimuth.parse.tab", "dumps");
  const [datasetCount, setDatasetCount] = useState<number | null>(null);
  const app = useApp();

  // Load the dataset count up front so the tab badge is accurate before the
  // Datasets tab is ever opened.
  const countTicket = useRef(0);
  const refreshCount = useCallback(() => {
    const ticket = ++countTicket.current;
    if (!inTauri() || !app.project) {
      setDatasetCount(null);
      return;
    }
    api
      .listDatasets()
      .then((r) => ticket === countTicket.current && setDatasetCount(r.length))
      .catch(() => ticket === countTicket.current && setDatasetCount(null));
  }, [app.project]);
  useEffect(() => {
    refreshCount();
  }, [refreshCount]);

  return (
    <ModuleLayout
      module={MODULE_BY_ID.parse}
      actions={
        <SegmentedTabs
          size="sm"
          idBase="parse"
          aria-label="Parse mode"
          value={tab}
          onChange={setTab}
          tabs={[
            { value: "dumps", label: "Parse Dumps", icon: FileInput, title: "Parse network dumps" },
            { value: "import", label: "Direct Import", icon: Upload, title: "Direct import (CSV / Parquet)" },
            { value: "datasets", label: "Datasets", icon: Layers, title: "Loaded datasets", count: app.project ? datasetCount : null },
          ]}
        />
      }
    >
      <div role="tabpanel" id={`parse-panel-${tab}`} aria-labelledby={`parse-tab-${tab}`} className="h-full overflow-y-auto">
        {tab === "dumps" && <ParseDumps onDatasetsChanged={refreshCount} />}
        {tab === "import" && <DirectImport onDatasetsChanged={refreshCount} />}
        {tab === "datasets" && <DatasetsTab onCount={setDatasetCount} />}
      </div>
    </ModuleLayout>
  );
}

// ============================================================================
// Parse network dumps
// ============================================================================

function ParseDumps({ onDatasetsChanged }: { onDatasetsChanged: () => void }) {
  const app = useApp();
  const action = useAction();
  const [inputs, setInputs] = usePersistentState<string[]>("azimuth.parse.inputs", []);
  const [vendor, setVendor] = usePersistentState<VendorFormat>("azimuth.parse.vendor", "auto");
  const [config, setConfig] = usePersistentState<OutputConfig>("azimuth.parse.config", DEFAULT_OUTPUT_CONFIG);
  const [outputDir, setOutputDir] = usePersistentState<string>("azimuth.parse.outputDir", "");
  // Whether the user explicitly picked a vendor / output config in this view.
  // Until they do, the saved preferences (Settings) provide the defaults.
  const [vendorExplicit, setVendorExplicit] = usePersistentState("azimuth.parse.vendorExplicit", false);
  const [configExplicit, setConfigExplicit] = usePersistentState("azimuth.parse.configExplicit", false);
  const [pathDraft, setPathDraft] = useState("");
  const [detection, setDetection] = useState<FormatDetection | null>(null);
  const [inspect, setInspect] = useState<InspectReport | null>(null);
  const [builtins, setBuiltins] = useState<BuiltinPreset[]>([]);
  const [saved, setSaved] = useState<SavedOutputPreset[]>([]);
  const [activePreset, setActivePreset] = useState<string | null>(null);
  const [showAdvanced, setShowAdvanced] = usePersistentState("azimuth.parse.advanced", false);
  const [savingPreset, setSavingPreset] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [lastJob, setLastJob] = useState<{ id: string; status?: string; summary?: ParseSummary; error?: string | null } | null>(null);
  const advancedId = useId();

  const cfg: OutputConfig = useMemo(() => ({ ...DEFAULT_OUTPUT_CONFIG, ...config }), [config]);
  const patch = (p: Partial<OutputConfig>) => {
    setActivePreset(null);
    setConfigExplicit(true);
    setConfig((c) => ({ ...DEFAULT_OUTPUT_CONFIG, ...c, ...p }));
  };

  const loadPresets = useCallback(async () => {
    if (!inTauri()) return;
    try {
      const [b, s] = await Promise.all([api.getBuiltinPresets(), api.listOutputPresets()]);
      setBuiltins(b);
      setSaved(s.filter((p) => !p.builtin));
    } catch {
      /* shown on demand */
    }
  }, []);
  useEffect(() => void loadPresets(), [loadPresets]);

  // Seed defaults from user preferences: output directory (when empty), vendor
  // and output preset (unless the user explicitly chose something else here).
  useEffect(() => {
    if (!inTauri()) return;
    let stale = false;
    void (async () => {
      try {
        const prefs = await api.getPreferences();
        if (stale) return;
        if (prefs.default_output_dir) setOutputDir((cur) => cur || prefs.default_output_dir!);
        if (!vendorExplicit && prefs.default_vendor) setVendor(prefs.default_vendor);
        const presetId = prefs.default_preset_id;
        if (!configExplicit && presetId) {
          const [b, s] = await Promise.all([api.getBuiltinPresets(), api.listOutputPresets()]);
          if (stale) return;
          const preset = b.find((x) => x.id === presetId)?.config ?? s.find((x) => x.id === presetId)?.config;
          if (preset) {
            setConfig((c) => ({ ...DEFAULT_OUTPUT_CONFIG, ...preset, snapshot_tag: c.snapshot_tag ?? preset.snapshot_tag }));
            setActivePreset(presetId);
          }
        }
      } catch {
        /* preferences are optional */
      }
    })();
    return () => {
      stale = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const addPaths = useCallback(
    (paths: string[]) => {
      if (paths.length === 0) return;
      setInputs((cur) => [...cur, ...paths.filter((p) => !cur.includes(p))]);
      setDetection(null);
      setInspect(null);
    },
    [setInputs],
  );

  // Native drag & drop (Tauri intercepts HTML5 file drops and gives real paths).
  useEffect(() => {
    if (!inTauri()) return;
    let unlisten: (() => void) | undefined;
    let disposed = false;
    void import("@tauri-apps/api/webview").then(({ getCurrentWebview }) =>
      getCurrentWebview()
        .onDragDropEvent((e) => {
          const p = e.payload;
          if (p.type === "enter" || p.type === "over") setDragging(true);
          else if (p.type === "leave") setDragging(false);
          else if (p.type === "drop") {
            setDragging(false);
            addPaths(p.paths);
          }
        })
        .then((fn) => {
          if (disposed) fn();
          else unlisten = fn;
        }),
    );
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [addPaths]);

  // Auto-detect whenever the input list changes.
  useEffect(() => {
    if (!inTauri() || inputs.length === 0) {
      setDetection(null);
      return;
    }
    let stale = false;
    api
      .detectFormat(inputs)
      .then((d) => !stale && setDetection(d))
      .catch(() => !stale && setDetection(null));
    return () => {
      stale = true;
    };
  }, [inputs]);

  // Ref mirrors of the running job id so the event filter and the post-start
  // terminal check see it synchronously; `settledRef` prevents handling the
  // same job twice when both the terminal event and `getJob` observe it.
  const lastJobIdRef = useRef<string | null>(null);
  const settledRef = useRef<Set<string>>(new Set());
  const onDatasetsChangedRef = useRef(onDatasetsChanged);
  onDatasetsChangedRef.current = onDatasetsChanged;

  const settleJob = useCallback(
    (job: JobInfo) => {
      if (settledRef.current.has(job.id)) return;
      settledRef.current.add(job.id);
      const summary = (job.result ?? null) as ParseSummary | null;
      setLastJob({ id: job.id, status: job.status, summary: summary ?? undefined, error: job.error });
      if (job.status === "completed") {
        app.notify(summary ? `Parsed ${formatNumber(summary.total_rows)} rows in ${summary.mos.length} MOs` : "Parse completed");
        onDatasetsChangedRef.current();
      } else if (job.status === "failed") app.notify(`Parse failed: ${job.error ?? "unknown error"}`, "error");
    },
    [app.notify],
  );

  useJobWatcher(
    (e) => e.job_id === lastJobIdRef.current,
    (e) => {
      if (settledRef.current.has(e.job_id)) return;
      void api
        .getJob(e.job_id)
        .then(settleJob)
        .catch(() => {
          if (settledRef.current.has(e.job_id)) return;
          settledRef.current.add(e.job_id);
          setLastJob((j) => (j && j.id === e.job_id ? { ...j, status: e.status, error: e.error } : j));
          if (e.status === "completed") onDatasetsChangedRef.current();
        });
    },
  );

  const applyPreset = (id: string, c: OutputConfig) => {
    setConfigExplicit(true);
    setConfig({ ...DEFAULT_OUTPUT_CONFIG, ...c, snapshot_tag: cfg.snapshot_tag ?? c.snapshot_tag });
    setActivePreset(id);
  };

  const onPresetSaved = (preset: SavedOutputPreset) => {
    app.notify(`Preset "${preset.name}" saved`, "success");
    setSavingPreset(false);
    setActivePreset(preset.id);
    void loadPresets();
  };

  const deletePreset = async (id: string) => {
    const ok = await action.run("preset", () => api.deleteOutputPreset(id));
    if (ok !== undefined) {
      if (activePreset === id) setActivePreset(null);
      void loadPresets();
    }
  };

  const doInspect = async () => {
    const r = await action.run("inspect", () => api.inspectInputs(inputs, vendor));
    if (r) setInspect(r);
  };

  const writesFiles = outputWritesFiles(cfg.format);
  const writesDb = outputWritesDuckDb(cfg.format);
  const delimited = outputIsDelimited(cfg.format);
  const effectiveDelim = cfg.format === "tsv" ? "\t" : cfg.delimiter;
  // Presets store the raw delimiter / quote char, so both must be a single
  // character before saving (only relevant for delimited formats; others are
  // normalized to the defaults).
  const presetCharProblem =
    delimited && (!isSingleChar(effectiveDelim) || !isSingleChar(cfg.quote_char))
      ? "Delimiter and quote character must each be exactly one character before saving a preset."
      : null;

  const problems: string[] = [];
  if (inputs.length === 0) problems.push("Add at least one file or folder to parse.");
  if (writesFiles && !outputDir.trim()) problems.push("Choose an output directory for the generated files.");
  if (writesDb && !app.project) problems.push("DuckDB output needs an open project.");
  if (delimited && effectiveDelim === cfg.quote_char) problems.push("Delimiter and quote character must differ.");
  if (delimited && [...effectiveDelim].length !== 1) problems.push("Delimiter must be exactly one character.");
  if (delimited && [...cfg.quote_char].length !== 1) problems.push("Quote character must be exactly one character.");

  const runParse = async () => {
    const id = await action.run("parse", () =>
      api.startParseJob({
        inputs,
        output_dir: writesFiles ? outputDir.trim() : null,
        vendor,
        output: normalizeOutputConfig(cfg),
      }),
    );
    if (id) {
      lastJobIdRef.current = id;
      setLastJob({ id, status: "running" });
      app.openJobs();
      app.notify("Parse job started — follow progress in the Jobs drawer", "info");
      // Small inputs can finish before the terminal event could be matched to
      // this id — settle them immediately.
      const done = await fetchIfTerminal(id);
      if (done) settleJob(done);
    }
  };

  // Real MO name once inputs have been inspected; a generic placeholder otherwise.
  const sampleMo = inspect?.mos[0]?.mo_name ?? null;
  const moToken = sampleMo ? sampleMo.replace(/[^\p{L}\p{N}_-]/gu, "_") : "<MO>";
  const sampleColumn = inspect?.mos[0]?.attributes.find((a) => /[a-z][A-Z]/.test(a)) ?? "administrativeState";
  const fileExt =
    cfg.format === "xlsx"
      ? "xlsx"
      : (cfg.format === "csv" || cfg.format === "csv_and_duck_db") && cfg.delimiter === "\t"
        ? "tsv"
        : cfg.format === "tsv"
          ? "tsv"
          : cfg.format.startsWith("parquet")
            ? "parquet"
            : "csv";
  const fileName = writesFiles
    ? cfg.format === "xlsx"
      ? `${cfg.file_prefix}parsed_output${cfg.file_suffix}.xlsx`
      : `${cfg.file_prefix}${moToken}${cfg.file_suffix}.${fileExt}`
    : null;
  const namingCustomized = cfg.file_prefix !== "" || cfg.file_suffix !== "";
  const snapshotSuffix = cfg.snapshot_tag?.trim() ? `__${sanitizeIdentifier(cfg.snapshot_tag).replace(/^t_/, "")}` : "";
  const tablePreview = writesDb ? `${sampleMo ? sanitizeIdentifier(sampleMo) : "<MO>"}${snapshotSuffix}` : null;
  const showOutputPreview = inputs.length > 0 && (fileName !== null || tablePreview !== null);

  const isCustomDelim = !DELIMS.some((d) => d.value === cfg.delimiter);

  const changedAdvanced = (Object.keys(ADVANCED_FIELDS) as (keyof OutputConfig)[]).filter(
    (k) => !sameValue(cfg[k], DEFAULT_OUTPUT_CONFIG[k]),
  );
  const filtersActive = changedAdvanced.some((k) => FILTER_FIELDS.has(k));

  const pickInputFiles = () =>
    void pickFiles({ title: "Add network dumps", filters: FILTERS.dumps })
      .then(addPaths)
      .catch((e) => action.setError(String(e)));
  const pickInputFolder = () =>
    void pickFolder({ title: "Add a folder of dumps" })
      .then((p) => p && addPaths([p]))
      .catch((e) => action.setError(String(e)));

  return (
    <div className="flex min-h-full flex-col">
      <div className="grid w-full max-w-[1280px] flex-1 grid-cols-1 items-start gap-5 px-6 py-5 lg:grid-cols-[minmax(0,1fr)_minmax(420px,1fr)]">
        {/* ---------------- Inputs ---------------- */}
        <div className="flex min-w-0 flex-col gap-5">
          <Panel
            title={
              <span className="flex items-center gap-2">
                Inputs
                {inputs.length > 0 && (
                  <span className="text-[11.5px] font-normal text-muted tabular-nums">
                    {inputs.length} input{inputs.length === 1 ? "" : "s"}
                  </span>
                )}
              </span>
            }
            icon={FileInput}
            aside={
              <>
                <Button size="sm" onClick={pickInputFiles}>
                  <FilePlus2 className="size-3.5" /> Add files
                </Button>
                <Button size="sm" onClick={pickInputFolder}>
                  <FolderPlus className="size-3.5" /> Add folder
                </Button>
              </>
            }
          >
            {inputs.length === 0 || dragging ? (
              <div
                className={cn(
                  "m-3 rounded-lg border border-dashed transition-colors duration-[120ms]",
                  dragging ? "border-accent bg-accent-soft" : "border-line-strong",
                )}
              >
                <EmptyState icon={Upload} title={dragging ? "Drop to add" : "Drop files, folders or archives here"} className="py-8">
                  Ericsson, Huawei, Nokia, ZTE and 3GPP PM dumps. <code className="font-mono">.zip</code>,{" "}
                  <code className="font-mono">.gz</code> and <code className="font-mono">.7z</code> archives are extracted on the fly.
                </EmptyState>
              </div>
            ) : (
              <div className="m-3 flex flex-col gap-1.5">
                <ul className="max-h-[220px] divide-y divide-line-subtle overflow-y-auto rounded-md bg-subtle">
                  {inputs.map((p) => (
                    <li key={p} className="group flex h-8 items-center gap-2 pr-1 pl-3">
                      <FileInput aria-hidden className="size-3.5 shrink-0 text-faint" />
                      <span className="max-w-[45%] shrink-0 truncate text-[12.5px] font-medium" title={baseName(p)}>
                        {baseName(p)}
                      </span>
                      <span className="selectable min-w-0 flex-1 truncate font-mono text-[11px] text-faint" title={p}>
                        {shortPath(p, 3)}
                      </span>
                      <RowActions>
                        <IconButton
                          size="xs"
                          label={`Remove ${baseName(p)}`}
                          onClick={() => setInputs((c) => c.filter((x) => x !== p))}
                        >
                          <X className="size-3.5" />
                        </IconButton>
                      </RowActions>
                    </li>
                  ))}
                </ul>
                <div className="flex items-center gap-1.5 px-1 text-[11px] text-faint">
                  <Upload aria-hidden className="size-3" /> Drop more files, folders or archives anywhere to add them
                </div>
              </div>
            )}
            <form
              className="flex gap-2 px-3 pb-3"
              onSubmit={(e) => {
                e.preventDefault();
                // Split on newlines only: file paths may legitimately contain commas.
                addPaths(
                  pathDraft
                    .split(/\r?\n/)
                    .map((s) => s.trim())
                    .filter(Boolean),
                );
                setPathDraft("");
              }}
            >
              <Input
                mono
                value={pathDraft}
                onChange={(e) => setPathDraft(e.target.value)}
                placeholder="…or paste a path and press Enter"
                aria-label="Add input path"
                className="flex-1"
              />
              {inputs.length > 0 && (
                <ConfirmButton size="md" onConfirm={() => setInputs([])} confirmLabel="Clear all?" title="Remove every input">
                  Clear
                </ConfirmButton>
              )}
            </form>
            <div className="flex flex-wrap items-end gap-3 border-t border-line-subtle px-3 py-3">
              <Field label="Vendor format" className="w-[220px]">
                <Select
                  value={vendor}
                  onChange={(e) => {
                    setVendorExplicit(true);
                    setVendor(e.target.value as VendorFormat);
                  }}
                >
                  {VENDOR_OPTIONS.map((v) => (
                    <option key={v.value} value={v.value}>
                      {v.label}
                    </option>
                  ))}
                </Select>
              </Field>
              <div className="flex h-8 items-center gap-1.5">
                {detection?.format ? (
                  <Badge tone="ok" title="Detected from file headers">
                    <Sparkles className="size-3" /> {detection.label}
                  </Badge>
                ) : inputs.length > 0 && inTauri() ? (
                  <Badge tone="warn">Not recognised</Badge>
                ) : null}
                {detection?.format && vendor !== "auto" && vendor !== detection.format && <Badge tone="warn">Override active</Badge>}
                <IconButton
                  size="sm"
                  label="Re-detect format"
                  disabled={inputs.length === 0 || action.isBusy("detect")}
                  onClick={() => void action.run("detect", () => api.detectFormat(inputs)).then((d) => d && setDetection(d))}
                >
                  {action.isBusy("detect") ? <Spinner /> : <ScanSearch className="size-3.5" />}
                </IconButton>
              </div>
              <Button size="md" className="ml-auto" disabled={inputs.length === 0 || action.isBusy("inspect")} onClick={() => void doInspect()}>
                {action.isBusy("inspect") ? <Spinner /> : <Eye className="size-3.5" />} Inspect before parsing
              </Button>
            </div>
          </Panel>

          {inspect && <InspectCard report={inspect} onClose={() => setInspect(null)} onIncludeMos={(mos) => patch({ include_mos: mos })} />}

          {lastJob && <LastJobCard job={lastJob} />}
        </div>

        {/* ---------------- Output ---------------- */}
        <div className="flex min-w-0 flex-col gap-5">
          <Panel
            title="Output customization"
            icon={Sparkles}
            aside={
              <Button size="sm" onClick={() => setSavingPreset(true)} disabled={!inTauri()} aria-haspopup="dialog">
                <Save className="size-3.5" /> Save as preset
              </Button>
            }
          >
            <SavePresetModal
              open={savingPreset}
              onClose={() => setSavingPreset(false)}
              config={cfg}
              problem={presetCharProblem}
              existingNames={saved.map((p) => p.name)}
              onSaved={onPresetSaved}
            />

            <div className="flex flex-col divide-y divide-line-subtle">
              {/* 1 · Presets */}
              <section className="flex flex-col gap-2.5 px-4 py-3.5">
                <SectionLabel>Presets</SectionLabel>
                <div className="flex flex-wrap gap-1.5">
                  {builtins.map((p) => (
                    <PresetChip key={p.id} active={activePreset === p.id} onClick={() => applyPreset(p.id, p.config)} label={p.label} />
                  ))}
                  {saved.map((p) => (
                    <PresetChip
                      key={p.id}
                      active={activePreset === p.id}
                      onClick={() => applyPreset(p.id, p.config)}
                      label={p.name}
                      saved
                      onDelete={() => void deletePreset(p.id)}
                    />
                  ))}
                  {activePreset === null && (builtins.length > 0 || saved.length > 0) && (
                    <span
                      aria-current="true"
                      title="Current settings don't match a preset. Use “Save as preset” to keep them."
                      className="inline-flex h-7 items-center rounded-full border border-dashed border-accent/50 bg-accent-soft px-3 text-[12px] font-medium text-fg"
                    >
                      Custom (unsaved)
                    </span>
                  )}
                  {builtins.length === 0 && saved.length === 0 && (
                    <span className="text-[12px] text-faint">Presets load from the desktop backend.</span>
                  )}
                </div>
              </section>

              {/* 2 · Format & destination */}
              <section className="flex flex-col gap-3 px-4 py-3.5">
                <SectionLabel>Format &amp; destination</SectionLabel>
                <div className="flex flex-col gap-1.5">
                  <span className="text-[11.5px] font-medium text-muted">Files</span>
                  <RadioCards
                    aria-label="File output format"
                    value={cfg.format}
                    onChange={(v) => patch({ format: v })}
                    options={FILE_FORMATS}
                    className="grid-cols-[repeat(auto-fit,minmax(104px,1fr))]"
                  />
                </div>
                <div className="flex flex-col gap-1.5">
                  <span className="text-[11.5px] font-medium text-muted">Project database</span>
                  <RadioCards
                    aria-label="Database output format"
                    value={cfg.format}
                    onChange={(v) => patch({ format: v })}
                    options={DB_FORMATS}
                    className="grid-cols-[repeat(auto-fit,minmax(136px,1fr))]"
                  />
                </div>
                {writesFiles && (
                  <Field label="Output directory">
                    <PathInput
                      kind="folder"
                      value={outputDir}
                      onChange={setOutputDir}
                      onBrowse={() => void pickFolder({ title: "Choose output directory" }).then((p) => p && setOutputDir(p))}
                    />
                  </Field>
                )}
                {writesDb && (
                  <Field label="Snapshot tag" hint="Labels this load (e.g. 2026-12-01). Tables get a __tag suffix so snapshots can be diffed.">
                    <Input value={cfg.snapshot_tag ?? ""} onChange={(e) => patch({ snapshot_tag: e.target.value || null })} placeholder="optional, e.g. 2026-12-01" />
                  </Field>
                )}
              </section>

              {/* 3 · Delimited text */}
              {delimited && (
                <section className="flex flex-col gap-3 px-4 py-3.5">
                  <SectionLabel>Delimited text</SectionLabel>
                  {cfg.format !== "tsv" && (
                    <Field label="Delimiter">
                      <div className="flex flex-wrap items-center gap-2">
                        <Segmented
                          size="sm"
                          aria-label="Delimiter"
                          value={isCustomDelim ? "__custom" : cfg.delimiter}
                          onChange={(v) => patch({ delimiter: v === "__custom" ? "~" : v })}
                          options={[...DELIMS, { value: "__custom", label: "Custom" }]}
                        />
                        {isCustomDelim && (
                          <Input
                            value={cfg.delimiter}
                            onChange={(e) => patch({ delimiter: lastCodePoint(e.target.value) })}
                            className="h-7 w-12 text-center font-mono"
                            aria-label="Custom delimiter"
                          />
                        )}
                      </div>
                    </Field>
                  )}
                  <div className="grid grid-cols-1 gap-3 sm:grid-cols-[auto_minmax(0,1fr)]">
                    <Field label="Quote char">
                      <Input
                        value={cfg.quote_char}
                        onChange={(e) => patch({ quote_char: lastCodePoint(e.target.value) || '"' })}
                        className="h-7 w-12 text-center font-mono"
                      />
                    </Field>
                    <Field label="Quoting">
                      <Segmented<QuotingMode>
                        size="sm"
                        aria-label="Quoting mode"
                        value={cfg.quoting}
                        onChange={(v) => patch({ quoting: v })}
                        options={[
                          { value: "minimal", label: "Minimal", title: "Quote only when needed" },
                          { value: "always", label: "Always", title: "Quote every field" },
                          { value: "non_numeric", label: "Non-numeric", title: "Quote text fields only" },
                        ]}
                      />
                    </Field>
                  </div>
                  <div className="flex flex-wrap items-end gap-x-6 gap-y-3">
                    <Field label="Line ending">
                      <Segmented<LineEnding>
                        size="sm"
                        aria-label="Line ending"
                        value={cfg.line_ending}
                        onChange={(v) => patch({ line_ending: v })}
                        options={[
                          { value: "lf", label: "LF", title: "Unix / macOS" },
                          { value: "crlf", label: "CRLF", title: "Windows" },
                        ]}
                      />
                    </Field>
                    <Switch
                      checked={cfg.utf8_bom}
                      onChange={(v) => patch({ utf8_bom: v })}
                      label="UTF-8 BOM"
                      hint="Helps Excel read accents correctly"
                      className="pb-0.5"
                    />
                  </div>
                </section>
              )}

              {/* 4 · Columns */}
              <section className="flex flex-col gap-3 px-4 py-3.5">
                <SectionLabel>Columns</SectionLabel>
                <div className="flex flex-wrap items-end gap-x-6 gap-y-3">
                  <Field label="Order">
                    <Segmented<ColumnOrder>
                      size="sm"
                      aria-label="Column order"
                      value={cfg.column_order}
                      onChange={(v) => patch({ column_order: v })}
                      options={[
                        { value: "discovered", label: "As found", title: "Order in which attributes are discovered" },
                        { value: "alphabetical", label: "A–Z", title: "Alphabetical" },
                        { value: "alphabetical_keys_first", label: "Keys first", title: "Alphabetical, key columns first" },
                      ]}
                    />
                  </Field>
                  <Field label="Casing">
                    <Segmented<ColumnCasing>
                      size="sm"
                      aria-label="Column casing"
                      value={cfg.column_casing}
                      onChange={(v) => patch({ column_casing: v })}
                      options={[
                        { value: "original", label: "Original" },
                        { value: "lowercase", label: "lower" },
                        { value: "snake_case", label: "snake_case" },
                      ]}
                    />
                  </Field>
                </div>
                <div className="flex min-w-0 items-center gap-2 font-mono text-[11.5px]" aria-live="polite">
                  <span className="text-faint">Preview</span>
                  <span className="truncate text-muted">{sampleColumn}</span>
                  <span aria-hidden className="text-faint">
                    →
                  </span>
                  <span className="truncate text-fg">{applyCasing(sampleColumn, cfg.column_casing)}</span>
                </div>
              </section>

              {/* 5 · Advanced */}
              <section className="flex flex-col">
                <button
                  type="button"
                  aria-expanded={showAdvanced}
                  aria-controls={advancedId}
                  onClick={() => setShowAdvanced((s) => !s)}
                  className="flex h-10 items-center gap-2 px-4 text-left text-[12.5px] font-medium text-fg transition-colors duration-[120ms] hover:bg-hover"
                >
                  <ChevronRight
                    aria-hidden
                    className={cn("size-3.5 text-faint transition-transform duration-[160ms]", showAdvanced && "rotate-90")}
                  />
                  Advanced
                  {changedAdvanced.length > 0 && (
                    <Badge
                      tone={filtersActive ? "warn" : "accent"}
                      title={`Changed: ${changedAdvanced.map((k) => ADVANCED_FIELDS[k]).join(", ")}`}
                    >
                      {changedAdvanced.length} changed
                    </Badge>
                  )}
                  <span className="ml-auto truncate text-[11.5px] font-normal text-faint">Naming, behaviour, filtering</span>
                </button>
                {showAdvanced && (
                  <div id={advancedId} className="flex flex-col gap-4 px-4 pt-1 pb-4">
                    <div className="flex flex-col gap-2.5">
                      <SectionLabel>Naming</SectionLabel>
                      <div className="grid grid-cols-2 gap-3">
                        <Field label="File prefix">
                          <Input mono value={cfg.file_prefix} onChange={(e) => patch({ file_prefix: e.target.value })} placeholder="e.g. ERI_" />
                        </Field>
                        <Field label="File suffix">
                          <Input mono value={cfg.file_suffix} onChange={(e) => patch({ file_suffix: e.target.value })} placeholder="e.g. _20261201" />
                        </Field>
                        <Field label="Null value">
                          <Input mono value={cfg.null_value} onChange={(e) => patch({ null_value: e.target.value })} placeholder="(empty)" />
                        </Field>
                        <Field label="List separator" hint="Joins multi-valued attributes">
                          <Input mono value={cfg.list_separator} onChange={(e) => patch({ list_separator: e.target.value })} />
                        </Field>
                      </div>
                      {namingCustomized && fileName && (
                        <p className="flex min-w-0 items-center gap-1.5 text-[11.5px] text-faint">
                          <span className="shrink-0">Files are named</span>
                          <code className="selectable truncate font-mono text-muted">{fileName}</code>
                        </p>
                      )}
                    </div>

                    <div className="flex flex-col gap-2.5">
                      <SectionLabel>Behaviour</SectionLabel>
                      <div className="flex flex-col divide-y divide-line-subtle rounded-md bg-subtle">
                        <Switch
                          layout="row"
                          className="px-3 py-2.5"
                          checked={cfg.overwrite}
                          onChange={(v) => patch({ overwrite: v })}
                          label="Overwrite existing files / tables"
                        />
                        <Switch
                          layout="row"
                          className="px-3 py-2.5"
                          checked={cfg.include_meta_columns}
                          onChange={(v) => patch({ include_meta_columns: v })}
                          label="Include meta columns"
                          hint="FILENAME, DATETIME and vendor header fields"
                        />
                        <Switch
                          layout="row"
                          className="px-3 py-2.5"
                          checked={cfg.separate_switches}
                          onChange={(v) => patch({ separate_switches: v })}
                          label="Separate Huawei switches"
                          hint="FLAG1-1&FLAG2-0 → one column per switch"
                        />
                      </div>
                    </div>

                    <div className="flex flex-col gap-2.5">
                      <SectionLabel aside={filtersActive ? <Badge tone="warn">Rows or columns filtered</Badge> : undefined}>
                        Filtering
                      </SectionLabel>
                      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                        <Field label="Include MOs" hint="Comma-separated names or globs (EUtran*)">
                          <ListInput aria-label="Include MOs" value={cfg.include_mos} onChange={(v) => patch({ include_mos: v })} placeholder="all" />
                        </Field>
                        <Field label="Exclude MOs">
                          <ListInput aria-label="Exclude MOs" value={cfg.exclude_mos} onChange={(v) => patch({ exclude_mos: v })} placeholder="none" />
                        </Field>
                        <Field label="Include columns">
                          <ListInput
                            aria-label="Include columns"
                            value={cfg.include_columns}
                            onChange={(v) => patch({ include_columns: v })}
                            placeholder="all"
                          />
                        </Field>
                        <Field label="Exclude columns">
                          <ListInput
                            aria-label="Exclude columns"
                            value={cfg.exclude_columns}
                            onChange={(v) => patch({ exclude_columns: v })}
                            placeholder="none"
                          />
                        </Field>
                        <Field label="Max rows per MO" hint="Sampling cap">
                          <Input
                            type="number"
                            min={1}
                            step={1}
                            value={cfg.max_rows_per_mo ?? ""}
                            onChange={(e) => {
                              const n = Number(e.target.value);
                              patch({ max_rows_per_mo: e.target.value && Number.isFinite(n) ? toInt(n, 1, 1) : null });
                            }}
                            placeholder="no limit"
                          />
                        </Field>
                      </div>
                    </div>
                  </div>
                )}
              </section>
            </div>
          </Panel>
        </div>
      </div>

      {/* ---------------- Sticky run bar ---------------- */}
      <div className="sticky bottom-0 z-10 border-t border-line bg-surface/95 backdrop-blur-sm">
        {action.error && (
          <div className="max-w-[1280px] px-6 pt-2.5">
            <Banner onClose={() => action.setError(null)}>{action.error}</Banner>
          </div>
        )}
        <div className="flex max-w-[1280px] items-center gap-4 px-6 py-2.5">
          <div className="flex min-w-0 flex-1 flex-col gap-1">
            <div className="flex min-w-0 items-center gap-2 text-[12px]">
              <span className="shrink-0 font-medium text-fg tabular-nums">
                {inputs.length} input{inputs.length === 1 ? "" : "s"}
              </span>
              <span aria-hidden className="text-faint">
                ·
              </span>
              <span className="shrink-0 text-muted">{FORMAT_LABEL[cfg.format]}</span>
              {problems.length > 0 && <ProblemsSummary problems={problems} muted={inputs.length === 0} />}
            </div>
            {showOutputPreview && (
              <div className="flex min-w-0 items-center gap-4 font-mono text-[11.5px] text-muted">
                <span className="shrink-0 font-sans text-faint">Output:</span>
                {fileName && (
                  <span
                    className="selectable flex min-w-0 items-center gap-1.5"
                    title={`${outputDir ? `${outputDir}/` : ""}${fileName}`}
                  >
                    <FileSpreadsheet aria-hidden className="size-3.5 shrink-0 text-accent" />
                    <span className="truncate">
                      {outputDir ? <span className="text-faint">{shortPath(outputDir, 2)}/</span> : null}
                      {fileName}
                    </span>
                  </span>
                )}
                {tablePreview && (
                  <span className="selectable flex min-w-0 items-center gap-1.5" title={`DuckDB table ${tablePreview}`}>
                    <Database aria-hidden className="size-3.5 shrink-0 text-live" />
                    <span className="truncate">{tablePreview}</span>
                  </span>
                )}
              </div>
            )}
          </div>
          <Button
            variant="primary"
            className="shrink-0"
            disabled={problems.length > 0 || action.isBusy("parse")}
            title={problems[0]}
            onClick={() => void runParse()}
          >
            {action.isBusy("parse") ? <Spinner /> : <Play className="size-3.5" />} Run parse
          </Button>
        </div>
      </div>
    </div>
  );
}

const ORDER_LABEL: Record<ColumnOrder, string> = {
  discovered: "As found",
  alphabetical: "A–Z",
  alphabetical_keys_first: "Keys first",
};

const delimName = (d: string) => (d === "\t" ? "Tab" : d === " " ? "Space" : d);

/** Name + optional description for the current output settings. */
function SavePresetModal({
  open,
  onClose,
  config,
  problem,
  existingNames,
  onSaved,
}: {
  open: boolean;
  onClose: () => void;
  config: OutputConfig;
  problem: string | null;
  existingNames: string[];
  onSaved: (preset: SavedOutputPreset) => void;
}) {
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const titleId = useId();

  // Fresh form each time the dialog opens.
  useEffect(() => {
    if (!open) return;
    setName("");
    setDescription("");
    setError(null);
    setBusy(false);
  }, [open]);

  const trimmed = name.trim();
  const duplicate = existingNames.some((n) => n.toLowerCase() === trimmed.toLowerCase());
  const canSave = !!trimmed && !problem && !busy;

  const delimited = outputIsDelimited(config.format);
  const summary: [string, string][] = [
    ["Format", FORMAT_LABEL[config.format] ?? config.format],
    ...(delimited
      ? ([
          ["Delimiter", delimName(config.format === "tsv" ? "\t" : config.delimiter)],
          ["Quoting", config.quoting.replace(/_/g, "-")],
        ] as [string, string][])
      : []),
    ["Order", ORDER_LABEL[config.column_order] ?? config.column_order],
    ["Casing", config.column_casing === "lowercase" ? "lower" : config.column_casing],
  ];

  const submit = async () => {
    if (!canSave) return;
    setBusy(true);
    setError(null);
    try {
      const saved = await api.saveOutputPreset(trimmed, normalizeOutputConfig(config), description.trim() || null);
      onSaved(saved);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal open={open} onClose={onClose} size="sm" labelledBy={titleId}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        <div className="flex items-center justify-between border-b border-line-subtle px-5 py-3">
          <h2 id={titleId} className="text-[14px] font-semibold tracking-[-0.011em]">
            Save as preset
          </h2>
          <IconButton label="Close" onClick={onClose} className="-mr-1.5">
            <X className="size-4" />
          </IconButton>
        </div>
        <div className="flex flex-col gap-3.5 px-5 py-4">
          <Field label="Name" hint={duplicate ? `Replaces the existing preset “${trimmed}”.` : undefined}>
            <Input
              autoFocus
              data-autofocus
              aria-required="true"
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="e.g. Ericsson CM → CSV"
              aria-label="Preset name"
            />
          </Field>
          <Field label="Description">
            <Input value={description} onChange={(e) => setDescription(e.target.value)} placeholder="Optional" />
          </Field>
          <dl className="flex flex-wrap gap-x-4 gap-y-1.5 rounded-[var(--radius-control)] border border-line-subtle bg-subtle px-3 py-2 text-[11.5px]">
            {summary.map(([k, v]) => (
              <div key={k} className="flex items-baseline gap-1.5">
                <dt className="text-faint">{k}</dt>
                <dd className="font-medium text-fg">{v}</dd>
              </div>
            ))}
          </dl>
          {problem && <Banner tone="warn">{problem}</Banner>}
          {error && <Banner onClose={() => setError(null)}>{error}</Banner>}
        </div>
        <div className="flex items-center justify-end gap-2 border-t border-line-subtle px-5 py-3">
          <Button size="md" variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button size="md" type="submit" variant="primary" disabled={!canSave}>
            {busy ? <Spinner /> : <Save className="size-3.5" />} Save preset
          </Button>
        </div>
      </form>
    </Modal>
  );
}

/** First validation problem inline; the rest in a compact popover. */
function ProblemsSummary({ problems, muted }: { problems: string[]; muted?: boolean }) {
  const [open, setOpen] = useState(false);
  const ref = useDismiss<HTMLSpanElement>(open, () => setOpen(false));
  const popId = useId();
  const rest = problems.length - 1;
  return (
    <span ref={ref} className={cn("relative flex min-w-0 items-center gap-1.5", muted ? "text-faint" : "text-warn")}>
      <span aria-hidden className="text-faint">
        ·
      </span>
      {!muted && <TriangleAlert aria-hidden className="size-3.5 shrink-0" />}
      <span className="truncate" role="status">
        {problems[0]}
      </span>
      {rest > 0 && (
        <>
          <button
            type="button"
            aria-expanded={open}
            aria-controls={open ? popId : undefined}
            onClick={() => setOpen((o) => !o)}
            className="shrink-0 rounded-[var(--radius-chip)] px-1 text-[11.5px] font-medium underline-offset-2 hover:underline"
          >
            +{rest} more
          </button>
          <Popover open={open} side="top" align="start" id={popId} className="w-[320px] p-2">
            <ul className="flex flex-col gap-1.5 text-[12px] text-fg">
              {problems.map((p) => (
                <li key={p} className="flex items-start gap-2">
                  <TriangleAlert aria-hidden className="mt-0.5 size-3.5 shrink-0 text-warn" />
                  {p}
                </li>
              ))}
            </ul>
          </Popover>
        </>
      )}
    </span>
  );
}

function PresetChip({
  label,
  active,
  onClick,
  saved,
  onDelete,
}: {
  label: string;
  active: boolean;
  onClick: () => void;
  saved?: boolean;
  onDelete?: () => void;
}) {
  return (
    <span
      className={cn(
        "group inline-flex h-7 items-center rounded-full border text-[12px] transition-colors duration-[120ms]",
        active ? "border-accent/60 bg-accent-soft font-medium text-fg" : "border-line text-muted hover:bg-hover hover:text-fg",
      )}
    >
      <button
        type="button"
        aria-pressed={active}
        onClick={onClick}
        className={cn("flex h-full items-center gap-1 rounded-full pl-3", onDelete ? "pr-1" : "pr-3")}
      >
        {saved && <Save aria-hidden className="size-3 text-faint" />}
        {label}
      </button>
      {onDelete && (
        <RowActions className="mr-0.5">
          <ConfirmButton
            size="icon-xs"
            className="rounded-full"
            title={`Delete preset ${label}`}
            confirmLabel="Delete?"
            onConfirm={onDelete}
          >
            <X className="size-3" />
          </ConfirmButton>
        </RowActions>
      )}
    </span>
  );
}

function InspectCard({
  report,
  onClose,
  onIncludeMos,
}: {
  report: InspectReport;
  onClose: () => void;
  onIncludeMos: (mos: string[]) => void;
}) {
  const [q, setQ] = useState("");
  const [open, setOpen] = useState<string | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const baseId = useId();
  const mos = report.mos.filter((m) => m.mo_name.toLowerCase().includes(q.toLowerCase()));
  const totalRows = report.mos.reduce((a, m) => a + m.instance_count, 0);
  const visiblePicked = mos.filter((m) => picked.has(m.mo_name)).length;
  const allVisible = mos.length > 0 && visiblePicked === mos.length;

  const toggle = (name: string, on: boolean) =>
    setPicked((s) => {
      const n = new Set(s);
      if (on) n.add(name);
      else n.delete(name);
      return n;
    });

  const toggleAllVisible = (on: boolean) =>
    setPicked((s) => {
      const n = new Set(s);
      for (const m of mos) {
        if (on) n.add(m.mo_name);
        else n.delete(m.mo_name);
      }
      return n;
    });

  return (
    <Panel
      title="Inspection"
      icon={Eye}
      aside={
        <IconButton label="Close inspection" onClick={onClose}>
          <X className="size-3.5" />
        </IconButton>
      }
    >
      <div className="flex flex-wrap gap-x-5 gap-y-1 px-3 pt-3">
        <Stat label="Files" value={formatNumber(report.files.length)} />
        <Stat label="Size" value={formatBytes(report.total_bytes)} />
        <Stat label="MOs" value={formatNumber(report.mos.length)} />
        <Stat label="Rows" value={formatNumber(totalRows)} />
      </div>
      {report.warnings.length > 0 && (
        <Banner tone="warn" className="m-3 mb-0">
          {report.warnings.slice(0, 5).join(" · ")}
        </Banner>
      )}
      {Object.keys(report.metadata).length > 0 && (
        <div className="flex flex-wrap gap-1.5 px-3 pt-3">
          {Object.entries(report.metadata)
            .slice(0, 12)
            .map(([k, v]) => (
              <Badge key={k} title={`${k}: ${v}`}>
                <span className="text-faint">{k}</span> {v}
              </Badge>
            ))}
        </div>
      )}
      <div className="flex items-center gap-2 px-3 pt-3">
        <div className="relative flex-1">
          <Search aria-hidden className="absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" />
          <Input value={q} onChange={(e) => setQ(e.target.value)} placeholder="Filter MOs" aria-label="Filter MOs" className="w-full pl-8" />
        </div>
        <Button
          size="md"
          variant={picked.size > 0 ? "primary" : "secondary"}
          disabled={picked.size === 0}
          onClick={() => onIncludeMos([...picked])}
          title="Set 'Include MOs' to the selected MOs"
        >
          Parse only selected ({picked.size})
        </Button>
      </div>
      <div className="m-3 max-h-[320px] overflow-y-auto rounded-md border border-line">
        <div className="sticky top-0 z-[1] flex h-8 items-center gap-2 border-b border-line bg-subtle px-3 text-[11.5px] font-medium text-muted">
          <Checkbox
            aria-label="Select all visible MOs"
            checked={allVisible}
            indeterminate={visiblePicked > 0 && !allVisible}
            disabled={mos.length === 0}
            onChange={toggleAllVisible}
          />
          <span className="pl-5">MO</span>
          <span className="ml-auto">Rows · Cols</span>
        </div>
        <ul className="divide-y divide-line-subtle">
          {mos.map((m) => {
            const expanded = open === m.mo_name;
            const panelId = `${baseId}-${m.mo_name}`;
            return (
              <li key={m.mo_name}>
                <div className="flex h-8 items-center gap-2 px-3 hover:bg-hover">
                  <Checkbox
                    aria-label={`Select ${m.mo_name}`}
                    checked={picked.has(m.mo_name)}
                    onChange={(v) => toggle(m.mo_name, v)}
                  />
                  <button
                    type="button"
                    aria-expanded={expanded}
                    aria-controls={expanded ? panelId : undefined}
                    onClick={() => setOpen(expanded ? null : m.mo_name)}
                    className="flex h-full min-w-0 flex-1 items-center gap-1.5 text-left"
                  >
                    <ChevronRight
                      aria-hidden
                      className={cn("size-3.5 shrink-0 text-faint transition-transform duration-[160ms]", expanded && "rotate-90")}
                    />
                    <span className="truncate text-[12.5px] font-medium">{m.mo_name}</span>
                    <span className="ml-auto shrink-0 text-[11.5px] text-muted tabular-nums">
                      {formatNumber(m.instance_count)} · {m.attributes.length}
                    </span>
                  </button>
                </div>
                {expanded && (
                  <div id={panelId} className="selectable flex flex-wrap gap-1 bg-subtle px-9 py-2">
                    {m.attributes.map((a) => (
                      <code key={a} className="rounded border border-line-subtle bg-surface px-1.5 font-mono text-[11px]">
                        {a}
                      </code>
                    ))}
                  </div>
                )}
              </li>
            );
          })}
          {mos.length === 0 && <li className="px-3 py-4 text-center text-[12px] text-faint">No MOs match.</li>}
        </ul>
      </div>
    </Panel>
  );
}

function LastJobCard({ job }: { job: { id: string; status?: string; summary?: ParseSummary; error?: string | null } }) {
  const app = useApp();
  const s = job.summary;
  return (
    <Panel title="Last parse" icon={Play} aside={<StatusBadge status={asJobStatus(job.status)} />}>
      {job.error && <Banner className="m-3">{job.error}</Banner>}
      {!s && !job.error && (
        <div className="flex items-center gap-2 px-4 py-3 text-[12.5px] text-muted">
          <Spinner /> Running…
          <Button size="sm" variant="ghost" className="ml-auto" onClick={app.openJobs}>
            Show progress
          </Button>
        </div>
      )}
      {s && (
        <div className="flex flex-col gap-3 p-3">
          <div className="flex flex-wrap gap-x-5 gap-y-1">
            <Stat label="Rows" value={formatNumber(s.total_rows)} />
            <Stat label="MOs" value={formatNumber(s.mos.length)} />
            <Stat label="Files" value={formatNumber(s.files_processed)} />
            <Stat label="Size" value={formatBytes(s.bytes_processed)} />
            {s.files_skipped.length > 0 && (
              <Stat
                label="Skipped"
                value={<span className="text-warn">{s.files_skipped.length}</span>}
                title={s.files_skipped.join("\n")}
              />
            )}
          </div>
          {s.warnings.length > 0 && <Banner tone="warn">{s.warnings.slice(0, 4).join(" · ")}</Banner>}
          <ul className="max-h-[240px] divide-y divide-line-subtle overflow-y-auto rounded-md border border-line">
            {s.mos.map((m) => (
              <li
                key={m.mo_name}
                className="grid h-8 grid-cols-[minmax(0,1.2fr)_auto_minmax(0,1fr)_76px] items-center gap-3 pr-1 pl-3 text-[12px]"
              >
                <span className="truncate font-medium" title={m.mo_name}>
                  {m.mo_name}
                </span>
                <span className="text-right text-muted tabular-nums">{formatNumber(m.row_count)}</span>
                <span className="truncate font-mono text-[11px] text-faint" title={m.output_path ?? ""}>
                  {m.output_path ? baseName(m.output_path) : ""}
                </span>
                {m.table_name ? (
                  <Button size="xs" variant="ghost" onClick={() => app.navigate("explorer", { kind: "explorer-table", table: m.table_name! })}>
                    <Table2 className="size-3.5" /> Explore
                  </Button>
                ) : (
                  <span />
                )}
              </li>
            ))}
          </ul>
        </div>
      )}
    </Panel>
  );
}

// ============================================================================
// Direct import
// ============================================================================

function DirectImport({ onDatasetsChanged }: { onDatasetsChanged: () => void }) {
  const app = useApp();
  const action = useAction();
  const [kind, setKind] = useState<"csv" | "parquet">("csv");
  const [path, setPath] = useState("");
  const [tableName, setTableName] = useState("");
  const [tableTouched, setTableTouched] = useState(false);
  const [snapshotTag, setSnapshotTag] = useState("");
  const [vendor, setVendor] = useState("");
  const [moName, setMoName] = useState("");
  const [delimiter, setDelimiter] = useState<string>("auto");
  const [header, setHeader] = useState(true);
  const [autoDetect, setAutoDetect] = useState(true);
  const [replace, setReplace] = useState(true);
  const [result, setResult] = useState<ImportSummary | null>(null);
  const [showMeta, setShowMeta] = useState(false);
  const metaId = useId();

  if (!app.project) {
    return (
      <div className="px-6 py-10">
        <NoProjectInline what="direct imports" />
      </div>
    );
  }

  const choose = async () => {
    const p = await pickFile({ title: `Choose a ${kind.toUpperCase()} file`, filters: kind === "csv" ? FILTERS.csv : FILTERS.parquet });
    if (p) {
      setPath(p);
      if (!tableTouched) setTableName(tableNameFromPath(p));
    }
  };

  const run = async () => {
    const t = tableName.trim() || tableNameFromPath(path);
    const r = await action.run("import", () =>
      kind === "csv"
        ? api.importCsvTable(path.trim(), t, {
            delimiter: delimiter === "auto" ? null : delimiter,
            header,
            auto_detect: autoDetect,
            replace,
            snapshot_tag: snapshotTag.trim() || null,
            vendor: vendor.trim() || null,
            mo_name: moName.trim() || null,
          })
        : api.importParquetTable(path.trim(), t, {
            moName: moName.trim() || null,
            vendor: vendor.trim() || null,
            snapshotTag: snapshotTag.trim() || null,
          }),
    );
    if (r) {
      setResult(r);
      app.notify(`Imported ${formatNumber(r.rows_imported)} rows into ${r.table_name}`);
      onDatasetsChanged();
    }
  };

  const metaSet = [snapshotTag, vendor, moName].filter((v) => v.trim()).length;

  return (
    <div className="flex max-w-[860px] flex-col gap-5 px-6 py-5">
      <Panel title="Import a file into the project database" icon={Upload}>
        <div className="flex flex-col divide-y divide-line-subtle">
          <section className="flex flex-col gap-3 px-4 py-3.5">
            <SectionLabel>Source</SectionLabel>
            <Segmented
              aria-label="File type"
              value={kind}
              onChange={(v) => {
                setKind(v);
                setResult(null);
              }}
              options={[
                { value: "csv", label: "CSV / delimited text", icon: FileText },
                { value: "parquet", label: "Parquet", icon: Columns3 },
              ]}
              className="self-start"
            />
            <Field label="Source file">
              <PathInput
                value={path}
                onChange={(v) => {
                  setPath(v);
                  if (!tableTouched) setTableName(v ? tableNameFromPath(v) : "");
                }}
                onBrowse={() => void choose()}
                placeholder={kind === "csv" ? "/data/cells.csv" : "/data/cells.parquet"}
              />
            </Field>
          </section>

          <section className="flex flex-col gap-3 px-4 py-3.5">
            <SectionLabel>Destination</SectionLabel>
            <div className="flex flex-wrap items-end gap-x-6 gap-y-3">
              <Field label="Table name" className="min-w-[220px] flex-1">
                <Input
                  mono
                  value={tableName}
                  onChange={(e) => {
                    setTableName(e.target.value);
                    setTableTouched(true);
                  }}
                  placeholder="auto from file name"
                />
              </Field>
              {kind === "csv" && (
                <Field label="If the table exists">
                  <Segmented
                    size="sm"
                    aria-label="If the table exists"
                    value={replace ? "replace" : "append"}
                    onChange={(v) => setReplace(v === "replace")}
                    options={[
                      { value: "replace", label: "Replace" },
                      { value: "append", label: "Append" },
                    ]}
                  />
                </Field>
              )}
            </div>
          </section>

          <section className="flex flex-col">
            <button
              type="button"
              aria-expanded={showMeta}
              aria-controls={metaId}
              onClick={() => setShowMeta((s) => !s)}
              className="flex h-10 items-center gap-2 px-4 text-left transition-colors duration-[120ms] hover:bg-hover"
            >
              <ChevronRight
                aria-hidden
                className={cn("size-3.5 text-faint transition-transform duration-[160ms]", showMeta && "rotate-90")}
              />
              <SectionLabel>Catalog metadata</SectionLabel>
              {metaSet > 0 && <Badge tone="accent">{metaSet} set</Badge>}
              <span className="ml-auto text-[11.5px] text-faint">Optional</span>
            </button>
            {showMeta && (
              <div id={metaId} className="grid grid-cols-1 gap-3 px-4 pt-1 pb-4 sm:grid-cols-3">
                <Field label="Snapshot tag">
                  <Input value={snapshotTag} onChange={(e) => setSnapshotTag(e.target.value)} placeholder="optional" />
                </Field>
                <Field label="Vendor">
                  <Input value={vendor} onChange={(e) => setVendor(e.target.value)} placeholder="e.g. Ericsson" />
                </Field>
                <Field label="MO name" hint="Defaults to the table name">
                  <Input value={moName} onChange={(e) => setMoName(e.target.value)} placeholder="optional" />
                </Field>
              </div>
            )}
          </section>

          {kind === "csv" && (
            <section className="flex flex-col gap-3 px-4 py-3.5">
              <SectionLabel>CSV parsing</SectionLabel>
              <Field label="Delimiter" className="w-[200px]">
                <Select value={delimiter} onChange={(e) => setDelimiter(e.target.value)}>
                  <option value="auto">Auto-detect</option>
                  <option value=",">Comma ,</option>
                  <option value=";">Semicolon ;</option>
                  <option value={"\t"}>Tab</option>
                  <option value="|">Pipe |</option>
                  <option value=" ">Space</option>
                </Select>
              </Field>
              <div className="flex flex-col divide-y divide-line-subtle rounded-md bg-subtle">
                <Switch layout="row" className="px-3 py-2.5" checked={header} onChange={setHeader} label="First row is header" />
                <Switch
                  layout="row"
                  className="px-3 py-2.5"
                  checked={autoDetect}
                  onChange={setAutoDetect}
                  label="Infer column types"
                  hint="Off loads every column as text"
                />
              </div>
            </section>
          )}

          <div className="flex flex-col gap-2 bg-subtle/50 px-4 py-3">
            {action.error && <Banner onClose={() => action.setError(null)}>{action.error}</Banner>}
            <div className="flex items-center gap-3">
              <span className="min-w-0 truncate font-mono text-[11.5px] text-muted">
                {path.trim() ? `→ ${tableName.trim() || tableNameFromPath(path)}` : "Choose a source file"}
              </span>
              <Button variant="primary" className="ml-auto" disabled={!path.trim() || action.isBusy()} onClick={() => void run()}>
                {action.isBusy() ? <Spinner /> : <Upload className="size-3.5" />} Import
              </Button>
            </div>
          </div>
        </div>
      </Panel>
      {result && (
        <Banner
          tone="success"
          action={
            <Button size="sm" onClick={() => app.navigate("explorer", { kind: "explorer-table", table: result.table_name })}>
              <Table2 className="size-3.5" /> Open in Explorer
            </Button>
          }
        >
          <b>{result.table_name}</b>: {formatNumber(result.rows_imported)} rows imported ({formatNumber(result.total_rows)} total,{" "}
          {result.column_count} columns) in {result.duration_ms} ms{result.replaced ? " · replaced existing table" : ""}.
        </Banner>
      )}
    </div>
  );
}

function NoProjectInline({ what }: { what: string }) {
  const app = useApp();
  return (
    <EmptyState
      icon={Database}
      title="Open a project first"
      action={
        <>
          <Button variant="primary" onClick={app.createProjectQuick}>
            Create project
          </Button>
          <Button onClick={app.openProjectDialog}>Open project…</Button>
        </>
      }
    >
      {what[0]?.toUpperCase()}
      {what.slice(1)} are stored in the project DuckDB file.
    </EmptyState>
  );
}

// ============================================================================
// Loaded datasets
// ============================================================================

function DatasetsTab({ onCount }: { onCount: (n: number) => void }) {
  const app = useApp();
  const action = useAction();
  const [rows, setRows] = useState<DatasetInfo[] | null>(null);
  const [q, setQ] = useState("");
  // Armed removal: which dataset is awaiting confirmation, and whether the
  // DuckDB table is dropped along with the catalog entry.
  const [confirming, setConfirming] = useState<string | null>(null);
  const [dropTable, setDropTable] = useState(true);

  const load = useCallback(async () => {
    if (!app.project) return;
    const r = await action.run("load", () => api.listDatasets());
    if (r) {
      setRows(r);
      onCount(r.length);
    }
  }, [app.project, action.run, onCount]);
  useEffect(() => void load(), [load]);
  useJobWatcher((e) => e.job_type === "parse" && e.status === "completed", () => void load());

  if (!app.project) {
    return (
      <div className="px-6 py-10">
        <NoProjectInline what="loaded datasets" />
      </div>
    );
  }

  const all = rows ?? [];
  const filtered = all.filter((d) =>
    `${d.table_name} ${d.mo_name} ${d.vendor ?? ""} ${d.snapshot_tag ?? ""}`.toLowerCase().includes(q.toLowerCase()),
  );
  const totalRows = all.reduce((a, d) => a + d.row_count, 0);
  const snapshots = new Set(all.map((d) => d.snapshot_tag).filter(Boolean)).size;
  const missing = all.filter((d) => !d.table_exists).length;

  const remove = async (d: DatasetInfo, drop: boolean) => {
    const ok = await action.run("delete", () => api.deleteDataset(d.table_name, drop));
    if (ok !== undefined) {
      setConfirming(null);
      app.notify(`Removed ${d.table_name}${drop ? " (table dropped)" : " from catalog"}`);
      void load();
    }
  };

  const arm = (d: DatasetInfo) => {
    setDropTable(d.table_exists);
    setConfirming(d.id);
  };

  return (
    <div className="flex h-full min-h-0 flex-col gap-3 px-6 py-5">
      <div className="flex flex-wrap items-center gap-x-5 gap-y-2">
        <div className="relative w-72">
          <Search aria-hidden className="absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" />
          <Input
            value={q}
            onChange={(e) => setQ(e.target.value)}
            placeholder="Search table, MO, vendor, snapshot"
            aria-label="Search datasets"
            className="w-full pl-8"
          />
        </div>
        {rows && (
          <div className="flex flex-wrap gap-x-4 gap-y-1">
            <Stat label="Datasets" value={formatNumber(all.length)} />
            <Stat label="Rows" value={formatNumber(totalRows)} />
            <Stat label="Snapshots" value={formatNumber(snapshots)} />
            {missing > 0 && <Stat label="Missing" value={<span className="text-warn">{missing}</span>} />}
          </div>
        )}
        <Button size="md" className="ml-auto" onClick={() => void load()} disabled={action.isBusy("load")}>
          {action.isBusy("load") ? <Spinner /> : <RefreshCw className="size-3.5" />} Refresh
        </Button>
      </div>
      {action.error && <Banner onClose={() => action.setError(null)}>{action.error}</Banner>}
      {rows && filtered.length > 0 && (
        <DataTable className="min-h-0">
          <thead>
            <tr>
              <th>Table</th>
              <th>MO</th>
              <th>Vendor</th>
              <th>Snapshot</th>
              <th className="text-right">Rows</th>
              <th className="text-right">Cols</th>
              <th>Imported</th>
              <th className="w-[120px]">
                <span className="sr-only">Actions</span>
              </th>
            </tr>
          </thead>
          <tbody>
            {filtered.map((d) =>
              confirming === d.id ? (
                <tr key={d.id} className="bg-danger-soft">
                  <td colSpan={8} className="py-2">
                    <div
                      className="flex flex-wrap items-center gap-x-4 gap-y-2"
                      onKeyDown={(e) => e.key === "Escape" && setConfirming(null)}
                    >
                      <span className="text-[12.5px] text-fg">
                        Remove <code className="font-mono">{d.table_name}</code> from the catalog?
                      </span>
                      <Checkbox
                        checked={dropTable}
                        onChange={setDropTable}
                        disabled={!d.table_exists}
                        label="Also drop the DuckDB table"
                      />
                      <div className="ml-auto flex items-center gap-1.5">
                        <Button size="sm" variant="ghost" onClick={() => setConfirming(null)}>
                          Cancel
                        </Button>
                        <Button
                          size="sm"
                          variant="danger"
                          autoFocus
                          disabled={action.isBusy("delete")}
                          onClick={() => void remove(d, dropTable && d.table_exists)}
                        >
                          {action.isBusy("delete") ? <Spinner /> : <Trash2 className="size-3.5" />}
                          {dropTable && d.table_exists ? "Remove & drop table" : "Remove"}
                        </Button>
                      </div>
                    </div>
                  </td>
                </tr>
              ) : (
                <tr key={d.id} className="group">
                  <td className="selectable font-mono text-[12px]">
                    <span className="flex items-center gap-2">
                      <span className="truncate">{d.table_name}</span>
                      {!d.table_exists && <Badge tone="warn">missing</Badge>}
                    </span>
                  </td>
                  <td>{d.mo_name}</td>
                  <td className="text-muted">{d.vendor ?? "—"}</td>
                  <td>{d.snapshot_tag ? <Badge tone="accent">{d.snapshot_tag}</Badge> : <span className="text-faint">—</span>}</td>
                  <td className="text-right tabular-nums">{formatNumber(d.row_count)}</td>
                  <td className="text-right tabular-nums">{formatNumber(d.column_count)}</td>
                  <td className="whitespace-nowrap text-muted" title={d.source_files.join("\n")}>
                    {formatDateTime(d.imported_at)}
                  </td>
                  <td>
                    <div className="flex items-center justify-end gap-0.5">
                      <Button
                        size="xs"
                        variant="ghost"
                        disabled={!d.table_exists}
                        onClick={() => app.navigate("explorer", { kind: "explorer-table", table: d.table_name })}
                      >
                        <Table2 className="size-3.5" /> Explore
                      </Button>
                      <RowActions>
                        <IconButton size="xs" label={`Remove ${d.table_name}`} onClick={() => arm(d)}>
                          <Trash2 className="size-3.5" />
                        </IconButton>
                      </RowActions>
                    </div>
                  </td>
                </tr>
              ),
            )}
          </tbody>
        </DataTable>
      )}
      {rows && filtered.length === 0 && (
        <div className="rounded-[var(--radius-panel)] border border-line bg-surface">
          <EmptyState icon={Layers} title={rows.length === 0 ? "No datasets yet" : "No matches"}>
            {rows.length === 0 ? "Parse with DuckDB output or import a CSV/Parquet file." : "Try a different search."}
          </EmptyState>
        </div>
      )}
      {!rows && action.isBusy("load") && (
        <div className="flex items-center justify-center gap-2 p-8 text-muted">
          <Spinner /> Loading…
        </div>
      )}
    </div>
  );
}
