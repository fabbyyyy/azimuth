import {
  ChevronDown,
  ChevronRight,
  Database,
  Eye,
  FileInput,
  FilePlus2,
  FileSpreadsheet,
  FolderPlus,
  Layers,
  Play,
  RefreshCw,
  Save,
  ScanSearch,
  Search,
  Sparkles,
  Table2,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ModuleLayout } from "@/components/ModuleShell";
import { Button } from "@/components/ui/Button";
import {
  Badge,
  Banner,
  ConfirmButton,
  EmptyState,
  Field,
  Input,
  ListInput,
  Panel,
  PathInput,
  Segmented,
  Select,
  Spinner,
  Tabs,
  Toggle,
} from "@/components/ui/controls";
import { useAction } from "@/hooks/useAction";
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

const FORMAT_OPTIONS: { value: OutputFormat; label: string; hint: string }[] = [
  { value: "csv", label: "CSV", hint: "One delimited file per MO" },
  { value: "tsv", label: "TSV", hint: "Tab-separated, one file per MO" },
  { value: "parquet", label: "Parquet", hint: "Columnar files for analytics" },
  { value: "xlsx", label: "Excel", hint: "One workbook, a sheet per MO" },
  { value: "duck_db", label: "DuckDB", hint: "Load into the project database" },
  { value: "csv_and_duck_db", label: "CSV + DuckDB", hint: "Files and project tables" },
  { value: "parquet_and_duck_db", label: "Parquet + DuckDB", hint: "Files and project tables" },
];

const DELIMS: { value: string; label: string }[] = [
  { value: ",", label: "," },
  { value: ";", label: ";" },
  { value: "\t", label: "Tab" },
  { value: "|", label: "|" },
  { value: " ", label: "Space" },
];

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

// ============================================================================

export function ParseView() {
  const [tab, setTab] = usePersistentState<Tab>("azimuth.parse.tab", "dumps");
  const [datasetCount, setDatasetCount] = useState<number | null>(null);
  const app = useApp();

  return (
    <ModuleLayout
      module={MODULE_BY_ID.parse}
      tabs={
        <Tabs
          value={tab}
          onChange={setTab}
          tabs={[
            { value: "dumps", label: "Parse Network Dumps", icon: FileInput },
            { value: "import", label: "Direct Import (CSV/Parquet)", icon: Upload },
            { value: "datasets", label: "Loaded Datasets", icon: Layers, badge: app.project ? datasetCount ?? undefined : undefined },
          ]}
        />
      }
    >
      <div className="h-full overflow-y-auto">
        {tab === "dumps" && <ParseDumps onDatasetsChanged={() => setDatasetCount(null)} />}
        {tab === "import" && <DirectImport />}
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
  const [presetName, setPresetName] = useState("");
  const [savingPreset, setSavingPreset] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [lastJob, setLastJob] = useState<{ id: string; status?: string; summary?: ParseSummary; error?: string | null } | null>(null);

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

  const savePreset = async () => {
    if (!presetName.trim()) return;
    if (presetCharProblem) {
      action.setError(presetCharProblem);
      return;
    }
    const ok = await action.run("preset", () => api.saveOutputPreset(presetName.trim(), normalizeOutputConfig(cfg), null));
    if (ok) {
      app.notify(`Preset "${ok.name}" saved`);
      setPresetName("");
      setSavingPreset(false);
      setActivePreset(ok.id);
      void loadPresets();
    }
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

  const sampleMo = inspect?.mos[0]?.mo_name ?? "EUtranCellFDD";
  const fileName = (() => {
    if (!writesFiles) return null;
    const safe = sampleMo.replace(/[^\p{L}\p{N}_-]/gu, "_");
    if (cfg.format === "xlsx") return `${cfg.file_prefix}parsed_output${cfg.file_suffix}.xlsx`;
    const ext =
      (cfg.format === "csv" || cfg.format === "csv_and_duck_db") && cfg.delimiter === "\t"
        ? "tsv"
        : cfg.format === "tsv"
          ? "tsv"
          : cfg.format.startsWith("parquet")
            ? "parquet"
            : "csv";
    return `${cfg.file_prefix}${safe}${cfg.file_suffix}.${ext}`;
  })();
  const tablePreview = writesDb
    ? `${sanitizeIdentifier(sampleMo)}${cfg.snapshot_tag?.trim() ? `__${sanitizeIdentifier(cfg.snapshot_tag).replace(/^t_/, "")}` : ""}`
    : null;

  const isCustomDelim = !DELIMS.some((d) => d.value === cfg.delimiter);

  return (
    <div className="grid max-w-[1280px] grid-cols-1 gap-5 px-6 py-5 xl:grid-cols-[minmax(0,1fr)_minmax(0,1.15fr)]">
      {/* ---------------- Inputs ---------------- */}
      <div className="flex min-w-0 flex-col gap-5">
        <Panel
          title="Inputs"
          icon={FileInput}
          aside={
            <>
              <Button
                size="sm"
                onClick={() => void pickFiles({ title: "Add network dumps", filters: FILTERS.dumps }).then(addPaths).catch((e) => action.setError(String(e)))}
              >
                <FilePlus2 className="size-3.5" /> Add files
              </Button>
              <Button
                size="sm"
                onClick={() => void pickFolder({ title: "Add a folder of dumps" }).then((p) => p && addPaths([p])).catch((e) => action.setError(String(e)))}
              >
                <FolderPlus className="size-3.5" /> Add folder
              </Button>
            </>
          }
        >
          <div
            className={cn(
              "m-3 rounded-lg border border-dashed transition-colors",
              dragging ? "border-accent bg-accent-soft" : "border-line-strong",
            )}
          >
            {inputs.length === 0 ? (
              <EmptyState icon={Upload} title={dragging ? "Drop to add" : "Drop files, folders or archives here"} className="py-8">
                Ericsson, Huawei, Nokia, ZTE and 3GPP PM dumps. <code className="font-mono">.zip</code>,{" "}
                <code className="font-mono">.gz</code> and <code className="font-mono">.7z</code> archives are extracted on the fly.
              </EmptyState>
            ) : (
              <ul className="max-h-[220px] divide-y divide-line overflow-y-auto">
                {inputs.map((p) => (
                  <li key={p} className="group flex items-center gap-2 px-3 py-1.5">
                    <FileInput className="size-3.5 shrink-0 text-faint" />
                    <span className="truncate font-medium">{baseName(p)}</span>
                    <span className="selectable min-w-0 flex-1 truncate font-mono text-[11px] text-faint" title={p}>
                      {shortPath(p, 3)}
                    </span>
                    <button
                      type="button"
                      onClick={() => setInputs((c) => c.filter((x) => x !== p))}
                      className="flex size-6 items-center justify-center rounded text-faint opacity-0 group-hover:opacity-100 hover:bg-hover hover:text-fg"
                      aria-label={`Remove ${baseName(p)}`}
                    >
                      <X className="size-3.5" />
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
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
            <Input mono value={pathDraft} onChange={(e) => setPathDraft(e.target.value)} placeholder="…or paste a path and press Enter" className="flex-1" />
            {inputs.length > 0 && (
              <Button size="md" variant="ghost" onClick={() => setInputs([])}>
                Clear
              </Button>
            )}
          </form>
          <div className="flex flex-wrap items-end gap-3 border-t border-line px-3 py-3">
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
            <div className="flex h-8 items-center gap-2">
              {detection?.format ? (
                <Badge tone="ok" title="Detected from file headers">
                  <Sparkles className="size-3" /> {detection.label}
                </Badge>
              ) : inputs.length > 0 && inTauri() ? (
                <Badge tone="warn">Not recognised</Badge>
              ) : null}
              {detection?.format && vendor !== "auto" && vendor !== detection.format && <Badge tone="warn">Override active</Badge>}
            </div>
            <div className="ml-auto flex gap-2">
              <Button size="md" disabled={inputs.length === 0 || action.isBusy("detect")} onClick={() => void action.run("detect", () => api.detectFormat(inputs)).then((d) => d && setDetection(d))}>
                <ScanSearch className="size-3.5" /> Detect
              </Button>
              <Button size="md" disabled={inputs.length === 0 || action.isBusy("inspect")} onClick={() => void doInspect()}>
                {action.isBusy("inspect") ? <Spinner /> : <Eye className="size-3.5" />} Inspect before parsing
              </Button>
            </div>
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
            savingPreset ? (
              <form
                className="flex items-center gap-1.5"
                onSubmit={(e) => {
                  e.preventDefault();
                  void savePreset();
                }}
              >
                <Input autoFocus value={presetName} onChange={(e) => setPresetName(e.target.value)} placeholder="Preset name" className="h-7 w-40" />
                <Button
                  size="sm"
                  type="submit"
                  variant="primary"
                  disabled={!presetName.trim() || !!presetCharProblem || action.isBusy("preset")}
                  title={presetCharProblem ?? undefined}
                >
                  Save
                </Button>
                <Button size="sm" variant="ghost" onClick={() => setSavingPreset(false)}>
                  Cancel
                </Button>
              </form>
            ) : (
              <Button size="sm" onClick={() => setSavingPreset(true)} disabled={!inTauri()}>
                <Save className="size-3.5" /> Save as preset
              </Button>
            )
          }
        >
          {savingPreset && presetCharProblem && (
            <Banner tone="warn" className="mx-4 mt-3">
              {presetCharProblem}
            </Banner>
          )}
          {/* Presets */}
          <div className="flex flex-wrap gap-1.5 border-b border-line px-4 py-3">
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
            {builtins.length === 0 && saved.length === 0 && <span className="text-[12px] text-faint">Presets load from the desktop backend.</span>}
          </div>

          <div className="flex flex-col gap-4 px-4 py-4">
            <Field label="Output format">
              <div className="grid grid-cols-2 gap-1.5 sm:grid-cols-4">
                {FORMAT_OPTIONS.map((f) => (
                  <button
                    key={f.value}
                    type="button"
                    title={f.hint}
                    onClick={() => patch({ format: f.value })}
                    className={cn(
                      "flex h-12 flex-col items-start justify-center rounded-md border px-2.5 text-left",
                      cfg.format === f.value ? "border-accent bg-accent-soft" : "border-line hover:bg-hover",
                    )}
                  >
                    <span className="text-[12.5px] font-medium">{f.label}</span>
                    <span className="truncate text-[10.5px] text-faint">{f.hint}</span>
                  </button>
                ))}
              </div>
            </Field>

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

            {delimited && cfg.format !== "tsv" && (
              <Field label="Delimiter">
                <div className="flex flex-wrap items-center gap-2">
                  <Segmented
                    value={isCustomDelim ? "__custom" : cfg.delimiter}
                    onChange={(v) => patch({ delimiter: v === "__custom" ? "~" : v })}
                    options={[...DELIMS, { value: "__custom", label: "Custom" }]}
                  />
                  {isCustomDelim && (
                    <Input value={cfg.delimiter} onChange={(e) => patch({ delimiter: lastCodePoint(e.target.value) })} className="w-12 text-center font-mono" aria-label="Custom delimiter" />
                  )}
                </div>
              </Field>
            )}

            {delimited && (
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <Toggle checked={cfg.utf8_bom} onChange={(v) => patch({ utf8_bom: v })} label="UTF-8 BOM" hint="Makes Excel detect accents and special characters correctly." />
                <Field label="Line ending">
                  <Segmented<LineEnding>
                    size="sm"
                    value={cfg.line_ending}
                    onChange={(v) => patch({ line_ending: v })}
                    options={[
                      { value: "lf", label: "LF (Unix)" },
                      { value: "crlf", label: "CRLF (Windows)" },
                    ]}
                  />
                </Field>
              </div>
            )}

            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <Field label="Column order">
                <Select value={cfg.column_order} onChange={(e) => patch({ column_order: e.target.value as ColumnOrder })}>
                  <option value="discovered">As discovered</option>
                  <option value="alphabetical">Alphabetical</option>
                  <option value="alphabetical_keys_first">Alphabetical, keys first</option>
                </Select>
              </Field>
              <Field label="Column casing">
                <Select value={cfg.column_casing} onChange={(e) => patch({ column_casing: e.target.value as ColumnCasing })}>
                  <option value="original">Original</option>
                  <option value="lowercase">lowercase</option>
                  <option value="snake_case">snake_case</option>
                </Select>
              </Field>
            </div>

            <div className="rounded-md border border-line bg-subtle/60 px-3 py-2.5">
              <div className="text-[11px] font-medium text-muted">Output preview</div>
              <div className="mt-1 flex flex-col gap-0.5 font-mono text-[12px]">
                {fileName && (
                  <span className="selectable truncate">
                    <FileSpreadsheet className="mr-1.5 inline size-3.5 text-accent" />
                    {outputDir ? `${shortPath(outputDir, 2)}/` : ""}
                    {fileName}
                  </span>
                )}
                {tablePreview && (
                  <span className="selectable truncate">
                    <Database className="mr-1.5 inline size-3.5 text-live" />
                    {tablePreview} <span className="text-faint">(DuckDB table)</span>
                  </span>
                )}
              </div>
            </div>

            {/* Advanced */}
            <button
              type="button"
              onClick={() => setShowAdvanced((s) => !s)}
              className="flex items-center gap-1.5 self-start text-[12px] font-medium text-muted hover:text-fg"
            >
              {showAdvanced ? <ChevronDown className="size-3.5" /> : <ChevronRight className="size-3.5" />}
              Advanced output options
            </button>
            {showAdvanced && (
              <div className="flex flex-col gap-4 border-l-2 border-line pl-4">
                {delimited && (
                  <div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
                    <Field label="Quote char">
                      <Input value={cfg.quote_char} onChange={(e) => patch({ quote_char: lastCodePoint(e.target.value) || '"' })} className="font-mono" />
                    </Field>
                    <Field label="Quoting" className="col-span-1 sm:col-span-2">
                      <Segmented<QuotingMode>
                        size="sm"
                        value={cfg.quoting}
                        onChange={(v) => patch({ quoting: v })}
                        options={[
                          { value: "minimal", label: "Minimal" },
                          { value: "always", label: "Always" },
                          { value: "non_numeric", label: "Non-numeric" },
                        ]}
                      />
                    </Field>
                  </div>
                )}
                <div className="grid grid-cols-2 gap-3">
                  <Field label="Null value" hint="Text written for missing values">
                    <Input mono value={cfg.null_value} onChange={(e) => patch({ null_value: e.target.value })} placeholder="(empty)" />
                  </Field>
                  <Field label="List separator" hint="Joins multi-valued attributes">
                    <Input mono value={cfg.list_separator} onChange={(e) => patch({ list_separator: e.target.value })} />
                  </Field>
                  <Field label="File prefix">
                    <Input mono value={cfg.file_prefix} onChange={(e) => patch({ file_prefix: e.target.value })} placeholder="e.g. ERI_" />
                  </Field>
                  <Field label="File suffix">
                    <Input mono value={cfg.file_suffix} onChange={(e) => patch({ file_suffix: e.target.value })} placeholder="e.g. _20261201" />
                  </Field>
                </div>
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                  <Toggle checked={cfg.overwrite} onChange={(v) => patch({ overwrite: v })} label="Overwrite existing" hint="Replace files / tables with the same name" />
                  <Toggle checked={cfg.include_meta_columns} onChange={(v) => patch({ include_meta_columns: v })} label="Include meta columns" hint="FILENAME, DATETIME and vendor header fields" />
                  <Toggle checked={cfg.separate_switches} onChange={(v) => patch({ separate_switches: v })} label="Separate Huawei switches" hint="FLAG1-1&FLAG2-0 → one column per switch" />
                </div>
                <div className="text-[11px] font-semibold tracking-wider text-faint uppercase">Filtering</div>
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                  <Field label="Include MOs" hint="Comma-separated names or globs (EUtran*)">
                    <ListInput value={cfg.include_mos} onChange={(v) => patch({ include_mos: v })} placeholder="all" />
                  </Field>
                  <Field label="Exclude MOs">
                    <ListInput value={cfg.exclude_mos} onChange={(v) => patch({ exclude_mos: v })} placeholder="none" />
                  </Field>
                  <Field label="Include columns">
                    <ListInput value={cfg.include_columns} onChange={(v) => patch({ include_columns: v })} placeholder="all" />
                  </Field>
                  <Field label="Exclude columns">
                    <ListInput value={cfg.exclude_columns} onChange={(v) => patch({ exclude_columns: v })} placeholder="none" />
                  </Field>
                  <Field label="Max rows per MO" hint="Quick sampling cap (empty = no limit)">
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
            )}
          </div>

          <div className="flex flex-col gap-2 border-t border-line bg-subtle/50 px-4 py-3">
            {action.error && <Banner onClose={() => action.setError(null)}>{action.error}</Banner>}
            {problems.length > 0 && inputs.length > 0 && (
              <ul className="list-inside list-disc text-[12px] text-warn">
                {problems.map((p) => (
                  <li key={p}>{p}</li>
                ))}
              </ul>
            )}
            <div className="flex items-center gap-3">
              <span className="text-[12px] text-muted">
                {inputs.length} input{inputs.length === 1 ? "" : "s"} · {FORMAT_OPTIONS.find((f) => f.value === cfg.format)?.label}
              </span>
              <Button variant="primary" className="ml-auto" disabled={problems.length > 0 || action.isBusy("parse")} onClick={() => void runParse()}>
                {action.isBusy("parse") ? <Spinner /> : <Play className="size-3.5" />} Run parse
              </Button>
            </div>
          </div>
        </Panel>
      </div>
    </div>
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
        "group inline-flex h-7 items-center rounded-full border text-[12px]",
        active ? "border-accent bg-accent-soft font-medium text-fg" : "border-line text-muted hover:bg-hover hover:text-fg",
      )}
    >
      <button type="button" onClick={onClick} className="flex h-full items-center gap-1 pr-1 pl-3">
        {saved && <Save className="size-3 text-faint" />}
        {label}
      </button>
      {onDelete ? (
        <button
          type="button"
          onClick={onDelete}
          className="mr-1 flex size-5 items-center justify-center rounded-full text-faint opacity-0 group-hover:opacity-100 hover:bg-danger/10 hover:text-danger"
          aria-label={`Delete preset ${label}`}
        >
          <X className="size-3" />
        </button>
      ) : (
        <span className="w-2" />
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
  const mos = report.mos.filter((m) => m.mo_name.toLowerCase().includes(q.toLowerCase()));
  const totalRows = report.mos.reduce((a, m) => a + m.instance_count, 0);
  return (
    <Panel
      title="Inspection"
      icon={Eye}
      aside={
        <>
          <span className="text-[11.5px] text-muted">
            {report.files.length} files · {formatBytes(report.total_bytes)} · {report.mos.length} MOs · {formatNumber(totalRows)} rows
          </span>
          <Button size="icon" variant="ghost" onClick={onClose} aria-label="Close inspection">
            <X className="size-3.5" />
          </Button>
        </>
      }
    >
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
          <Search className="absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" />
          <Input value={q} onChange={(e) => setQ(e.target.value)} placeholder="Filter MOs" className="w-full pl-8" />
        </div>
        <Button size="md" disabled={picked.size === 0} onClick={() => onIncludeMos([...picked])} title="Set 'Include MOs' to the selected MOs">
          Parse only selected ({picked.size})
        </Button>
      </div>
      <ul className="m-3 max-h-[320px] divide-y divide-line overflow-y-auto rounded-md border border-line">
        {mos.map((m) => (
          <li key={m.mo_name}>
            <div className="flex items-center gap-2 px-3 py-1.5">
              <input
                type="checkbox"
                checked={picked.has(m.mo_name)}
                onChange={(e) =>
                  setPicked((s) => {
                    const n = new Set(s);
                    if (e.target.checked) n.add(m.mo_name);
                    else n.delete(m.mo_name);
                    return n;
                  })
                }
                className="accent-[var(--accent)]"
                aria-label={`Select ${m.mo_name}`}
              />
              <button type="button" onClick={() => setOpen(open === m.mo_name ? null : m.mo_name)} className="flex min-w-0 flex-1 items-center gap-2 text-left">
                {open === m.mo_name ? <ChevronDown className="size-3.5 text-faint" /> : <ChevronRight className="size-3.5 text-faint" />}
                <span className="truncate font-medium">{m.mo_name}</span>
                <span className="ml-auto shrink-0 text-[11.5px] text-muted tabular-nums">
                  {formatNumber(m.instance_count)} rows · {m.attributes.length} cols
                </span>
              </button>
            </div>
            {open === m.mo_name && (
              <div className="selectable flex flex-wrap gap-1 bg-subtle/60 px-9 py-2">
                {m.attributes.map((a) => (
                  <code key={a} className="rounded border border-line bg-panel px-1.5 font-mono text-[11px]">
                    {a}
                  </code>
                ))}
              </div>
            )}
          </li>
        ))}
        {mos.length === 0 && <li className="px-3 py-4 text-center text-[12px] text-faint">No MOs match.</li>}
      </ul>
    </Panel>
  );
}

function LastJobCard({ job }: { job: { id: string; status?: string; summary?: ParseSummary; error?: string | null } }) {
  const app = useApp();
  const s = job.summary;
  return (
    <Panel
      title="Last parse"
      icon={Play}
      aside={
        <Badge tone={job.status === "completed" ? "ok" : job.status === "failed" ? "danger" : job.status === "cancelled" ? "warn" : "live"}>
          {job.status === "running" || !job.status ? <Spinner className="size-3" /> : null}
          {job.status ?? "running"}
        </Badge>
      }
    >
      {job.error && <Banner className="m-3">{job.error}</Banner>}
      {!s && !job.error && (
        <div className="flex items-center gap-2 px-4 py-3 text-[12.5px] text-muted">
          Running… <Button size="sm" variant="ghost" onClick={app.openJobs}>Show progress</Button>
        </div>
      )}
      {s && (
        <div className="flex flex-col gap-2 p-3">
          <div className="flex flex-wrap gap-3 text-[12px] text-muted">
            <span>
              <b className="text-fg">{formatNumber(s.total_rows)}</b> rows
            </span>
            <span>
              <b className="text-fg">{s.mos.length}</b> MOs
            </span>
            <span>
              <b className="text-fg">{s.files_processed}</b> files · {formatBytes(s.bytes_processed)}
            </span>
            {s.files_skipped.length > 0 && <span className="text-warn">{s.files_skipped.length} skipped</span>}
          </div>
          {s.warnings.length > 0 && <Banner tone="warn">{s.warnings.slice(0, 4).join(" · ")}</Banner>}
          <ul className="max-h-[240px] divide-y divide-line overflow-y-auto rounded-md border border-line">
            {s.mos.map((m) => (
              <li key={m.mo_name} className="flex items-center gap-2 px-3 py-1.5 text-[12px]">
                <span className="truncate font-medium">{m.mo_name}</span>
                <span className="text-muted tabular-nums">{formatNumber(m.row_count)}</span>
                <span className="min-w-0 flex-1 truncate font-mono text-[11px] text-faint" title={m.output_path ?? ""}>
                  {m.output_path ? baseName(m.output_path) : ""}
                </span>
                {m.table_name && (
                  <Button size="sm" variant="ghost" onClick={() => app.navigate("explorer", { kind: "explorer-table", table: m.table_name! })}>
                    <Table2 className="size-3.5" /> Explore
                  </Button>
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

function DirectImport() {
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
    }
  };

  return (
    <div className="flex max-w-[860px] flex-col gap-5 px-6 py-5">
      <Panel title="Import a file into the project database" icon={Upload}>
        <div className="flex flex-col gap-4 p-4">
          <Segmented
            value={kind}
            onChange={(v) => {
              setKind(v);
              setResult(null);
            }}
            options={[
              { value: "csv", label: "CSV / delimited text" },
              { value: "parquet", label: "Parquet" },
            ]}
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
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
            <Field label="Table name">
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
            <Field label="Snapshot tag">
              <Input value={snapshotTag} onChange={(e) => setSnapshotTag(e.target.value)} placeholder="optional" />
            </Field>
            <Field label="Vendor">
              <Input value={vendor} onChange={(e) => setVendor(e.target.value)} placeholder="optional, e.g. Ericsson" />
            </Field>
            <Field label="MO name" hint="Recorded in the catalog (defaults to table)">
              <Input value={moName} onChange={(e) => setMoName(e.target.value)} placeholder="optional" />
            </Field>
            {kind === "csv" && (
              <Field label="Delimiter">
                <Select value={delimiter} onChange={(e) => setDelimiter(e.target.value)}>
                  <option value="auto">Auto-detect</option>
                  <option value=",">Comma ,</option>
                  <option value=";">Semicolon ;</option>
                  <option value={"\t"}>Tab</option>
                  <option value="|">Pipe |</option>
                  <option value=" ">Space</option>
                </Select>
              </Field>
            )}
          </div>
          {kind === "csv" && (
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
              <Toggle checked={header} onChange={setHeader} label="First row is header" />
              <Toggle checked={autoDetect} onChange={setAutoDetect} label="Infer column types" hint="Off loads every column as text" />
              <Field label="If the table exists">
                <Segmented
                  size="sm"
                  value={replace ? "replace" : "append"}
                  onChange={(v) => setReplace(v === "replace")}
                  options={[
                    { value: "replace", label: "Replace" },
                    { value: "append", label: "Append" },
                  ]}
                />
              </Field>
            </div>
          )}
          {action.error && <Banner onClose={() => action.setError(null)}>{action.error}</Banner>}
          <div className="flex justify-end">
            <Button variant="primary" disabled={!path.trim() || action.isBusy()} onClick={() => void run()}>
              {action.isBusy() ? <Spinner /> : <Upload className="size-3.5" />} Import
            </Button>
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
  const [dropTables, setDropTables] = useState(true);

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

  const filtered = (rows ?? []).filter((d) =>
    `${d.table_name} ${d.mo_name} ${d.vendor ?? ""} ${d.snapshot_tag ?? ""}`.toLowerCase().includes(q.toLowerCase()),
  );

  const remove = async (d: DatasetInfo) => {
    const ok = await action.run("delete", () => api.deleteDataset(d.table_name, dropTables));
    if (ok !== undefined) {
      app.notify(`Removed ${d.table_name}${dropTables ? " (table dropped)" : " from catalog"}`);
      void load();
    }
  };

  return (
    <div className="flex flex-col gap-3 px-6 py-5">
      <div className="flex flex-wrap items-center gap-2">
        <div className="relative w-72">
          <Search className="absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" />
          <Input value={q} onChange={(e) => setQ(e.target.value)} placeholder="Search table, MO, vendor, snapshot" className="w-full pl-8" />
        </div>
        <Toggle checked={dropTables} onChange={setDropTables} label="Delete also drops the DuckDB table" className="ml-2" />
        <Button size="md" className="ml-auto" onClick={() => void load()} disabled={action.isBusy("load")}>
          {action.isBusy("load") ? <Spinner /> : <RefreshCw className="size-3.5" />} Refresh
        </Button>
      </div>
      {action.error && <Banner onClose={() => action.setError(null)}>{action.error}</Banner>}
      <div className="overflow-hidden rounded-lg border border-line bg-panel">
        <table className="w-full text-left text-[12.5px]">
          <thead className="border-b border-line bg-subtle text-[11px] text-muted">
            <tr>
              <th className="px-3 py-2 font-medium">Table</th>
              <th className="px-3 py-2 font-medium">MO</th>
              <th className="px-3 py-2 font-medium">Vendor</th>
              <th className="px-3 py-2 font-medium">Snapshot</th>
              <th className="px-3 py-2 text-right font-medium">Rows</th>
              <th className="px-3 py-2 text-right font-medium">Cols</th>
              <th className="px-3 py-2 font-medium">Imported</th>
              <th className="w-[170px] px-3 py-2" />
            </tr>
          </thead>
          <tbody className="divide-y divide-line">
            {filtered.map((d) => (
              <tr key={d.id} className="group hover:bg-hover/50">
                <td className="selectable px-3 py-1.5 font-mono text-[12px]">
                  {d.table_name}
                  {!d.table_exists && (
                    <Badge tone="warn" className="ml-2">
                      missing
                    </Badge>
                  )}
                </td>
                <td className="px-3 py-1.5">{d.mo_name}</td>
                <td className="px-3 py-1.5 text-muted">{d.vendor ?? "—"}</td>
                <td className="px-3 py-1.5">{d.snapshot_tag ? <Badge tone="accent">{d.snapshot_tag}</Badge> : <span className="text-faint">—</span>}</td>
                <td className="px-3 py-1.5 text-right tabular-nums">{formatNumber(d.row_count)}</td>
                <td className="px-3 py-1.5 text-right tabular-nums">{formatNumber(d.column_count)}</td>
                <td className="px-3 py-1.5 text-muted" title={d.source_files.join("\n")}>
                  {formatDateTime(d.imported_at)}
                </td>
                <td className="px-3 py-1.5">
                  <div className="flex justify-end gap-1">
                    <Button
                      size="sm"
                      variant="ghost"
                      disabled={!d.table_exists}
                      onClick={() => app.navigate("explorer", { kind: "explorer-table", table: d.table_name })}
                    >
                      <Table2 className="size-3.5" /> Explore
                    </Button>
                    <ConfirmButton size="icon" onConfirm={() => void remove(d)} title="Delete dataset">
                      <Trash2 className="size-3.5" />
                    </ConfirmButton>
                  </div>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
        {rows && filtered.length === 0 && (
          <EmptyState icon={Layers} title={rows.length === 0 ? "No datasets yet" : "No matches"}>
            {rows.length === 0 ? "Parse a dump with DuckDB output or import a CSV/Parquet file to populate the project." : "Try a different search."}
          </EmptyState>
        )}
        {!rows && action.isBusy("load") && (
          <div className="flex items-center justify-center gap-2 p-8 text-muted">
            <Spinner /> Loading…
          </div>
        )}
      </div>
    </div>
  );
}
