import { FilePlus2, FileSpreadsheet, FolderOpen, FolderPlus, Globe2, Merge, Play, X } from "lucide-react";
import { useState, type ReactNode } from "react";
import { ModuleLayout } from "@/components/ModuleShell";
import { INITIAL_SECTOR_SOURCE, loadSectors, SectorSourceForm, sourceReady, type SectorSourceState } from "@/components/SectorSource";
import { Button } from "@/components/ui/Button";
import { IconButton } from "@/components/ui/Button";
import {
  Badge,
  Banner,
  DataTable,
  EmptyState,
  Field,
  Input,
  Panel,
  PathInput,
  RowActions,
  SectionLabel,
  Segmented,
  SegmentedTabs,
  Spinner,
  Switch,
} from "@/components/ui/controls";
import { errMsg, useAction } from "@/hooks/useAction";
import { usePersistentState } from "@/hooks/usePersistentState";
import { useApp } from "@/lib/appContext";
import { MODULE_BY_ID } from "@/lib/modules";
import { api, FILTERS, pickFiles, pickFolder, pickSavePath, revealPath } from "@/lib/tauri";
import type { CsvToExcelSummary, GisDataset, KmlColorBy, KmlExportSummary } from "@/lib/types";
import { baseName, formatBytes, formatDuration, formatNumber, shortPath, withExtension } from "@/lib/utils";

export function UtilitiesView() {
  const [tab, setTab] = usePersistentState<"kml" | "excel">("azimuth.utilities.tab", "kml");
  return (
    <ModuleLayout
      module={MODULE_BY_ID.utilities}
      tabs={
        <div className="flex shrink-0 items-center border-b border-line-subtle px-6 py-2">
          <SegmentedTabs
            idBase="utilities"
            aria-label="Utility"
            value={tab}
            onChange={setTab}
            tabs={[
              { value: "kml", label: "KML / KMZ Generator", icon: Globe2 },
              { value: "excel", label: "CSV → Excel Combiner", icon: Merge },
            ]}
          />
        </div>
      }
    >
      <div
        id={`utilities-panel-${tab}`}
        role="tabpanel"
        aria-labelledby={`utilities-tab-${tab}`}
        className="h-full overflow-y-auto"
      >
        {tab === "kml" ? <KmlGenerator /> : <CsvCombiner />}
      </div>
    </ModuleLayout>
  );
}

/** Panel title with a numbered step badge. */
function StepTitle({ n, children }: { n: number; children: ReactNode }) {
  return (
    <span className="flex items-center gap-2">
      <span
        aria-hidden
        className="flex size-[18px] shrink-0 items-center justify-center rounded-full bg-accent-soft text-[10.5px] font-semibold text-accent tabular-nums"
      >
        {n}
      </span>
      <span className="sr-only">Step {n}: </span>
      {children}
    </span>
  );
}

/** Quiet settings list: rows separated by hairlines on a subtle surface. */
function SettingsList({ children }: { children: ReactNode }) {
  return (
    <div className="flex flex-col divide-y divide-line-subtle rounded-[var(--radius-control)] border border-line-subtle bg-subtle [&>*]:px-3 [&>*]:py-2.5">
      {children}
    </div>
  );
}

// ============================================================================
// KML / KMZ
// ============================================================================

function KmlGenerator() {
  const app = useApp();
  const action = useAction();
  const [source, setSource] = usePersistentState<SectorSourceState>("azimuth.utilities.kmlSource", INITIAL_SECTOR_SOURCE);
  const [outPath, setOutPath] = usePersistentState("azimuth.utilities.kmlOut", "");
  const [format, setFormat] = usePersistentState<"kmz" | "kml">("azimuth.utilities.kmlFormat", "kmz");
  const [docName, setDocName] = useState("Azimuth Sectors");
  const [colorBy, setColorBy] = useState<KmlColorBy>("technology");
  const [sitePins, setSitePins] = useState(true);
  const [groupByBand, setGroupByBand] = useState(false);
  const [labels, setLabels] = useState(false);
  const [opacity, setOpacity] = useState(55);
  const [radiusOverride, setRadiusOverride] = useState("");
  const [loaded, setLoaded] = useState<GisDataset | null>(null);
  const [summary, setSummary] = useState<KmlExportSummary | null>(null);

  const pickOut = async () => {
    const p = await pickSavePath({ title: "Save Google Earth file", defaultPath: outPath || `sectors.${format}`, filters: format === "kmz" ? [FILTERS.kml[0]!] : [FILTERS.kml[1]!] });
    if (p) setOutPath(withExtension(p.replace(/\.km[lz]$/i, ""), format));
  };

  const generate = async () => {
    setSummary(null);
    const result = await action.run("gen", async () => {
      const ds = await loadSectors(source);
      setLoaded(ds);
      if (ds.sectors.length === 0) throw new Error("No valid sectors found — check the latitude/longitude mapping.");
      return api.generateKmlKmz(ds.sectors, withExtension(outPath.trim().replace(/\.km[lz]$/i, ""), format), {
        document_name: docName.trim() || "Azimuth Sectors",
        color_by: colorBy,
        include_site_placemarks: sitePins,
        group_by_band: groupByBand,
        label_sectors: labels,
        fill_opacity: opacity / 100,
        radius_override_m: radiusOverride ? Number(radiusOverride) : null,
      });
    });
    if (result) {
      setSummary(result);
      app.notify(`${result.format.toUpperCase()} generated with ${result.sector_count} sectors`);
    }
  };

  return (
    <div className="grid max-w-[1180px] grid-cols-1 gap-5 px-6 py-5 lg:grid-cols-[minmax(0,1.1fr)_minmax(0,1fr)]">
      <Panel title={<StepTitle n={1}>Input &amp; column mapping</StepTitle>}>
        <div className="p-4">
          <SectorSourceForm value={source} onChange={setSource} />
          {source.kind === "sql" && !app.project && <Banner tone="warn" className="mt-3">SQL input needs an open project.</Banner>}
        </div>
      </Panel>

      <div className="flex flex-col gap-5">
        <Panel title={<StepTitle n={2}>Options</StepTitle>}>
          <div className="flex flex-col gap-4 p-4">
            <Field label="Document name">
              <Input value={docName} onChange={(e) => setDocName(e.target.value)} />
            </Field>
            <div className="flex flex-wrap items-end gap-4">
              <Field label="Color sectors by" className="w-auto">
                <Segmented
                  value={colorBy}
                  onChange={setColorBy}
                  options={[
                    { value: "technology", label: "Technology" },
                    { value: "band", label: "Band" },
                  ]}
                />
              </Field>
              <Field label="Fill opacity">
                <div className="flex h-8 items-center gap-2">
                  <input
                    type="range"
                    min={10}
                    max={100}
                    value={opacity}
                    onChange={(e) => setOpacity(Number(e.target.value))}
                    className="w-28 accent-[var(--accent)]"
                    aria-label="Fill opacity"
                  />
                  <div className="relative">
                    <Input
                      type="number"
                      min={10}
                      max={100}
                      step={5}
                      value={opacity}
                      onChange={(e) => {
                        const v = Number(e.target.value);
                        if (Number.isFinite(v)) setOpacity(Math.min(100, Math.max(10, Math.round(v))));
                      }}
                      className="w-[64px] pr-6 text-right tabular-nums"
                      aria-label="Fill opacity percent"
                    />
                    <span aria-hidden className="pointer-events-none absolute top-1/2 right-2 -translate-y-1/2 text-[11.5px] text-faint">
                      %
                    </span>
                  </div>
                </div>
              </Field>
              <Field label="Radius override (m)">
                <Input type="number" min={1} value={radiusOverride} onChange={(e) => setRadiusOverride(e.target.value)} placeholder="from data" className="w-32" />
              </Field>
            </div>
            <SettingsList>
              <Switch layout="row" checked={sitePins} onChange={setSitePins} label="Site pins" hint="One placemark per site" />
              <Switch layout="row" checked={groupByBand} onChange={setGroupByBand} label="Folder per band" hint="Group sectors into one folder per frequency band" />
              <Switch layout="row" checked={labels} onChange={setLabels} label="Label sectors" hint="Show the cell name next to each wedge" />
            </SettingsList>
          </div>
        </Panel>

        <Panel title={<StepTitle n={3}>Output</StepTitle>}>
          <div className="flex flex-col gap-3 p-4">
            <Segmented
              aria-label="Output format"
              value={format}
              onChange={(f) => {
                setFormat(f);
                if (outPath) setOutPath(withExtension(outPath.replace(/\.km[lz]$/i, ""), f));
              }}
              options={[
                { value: "kmz", label: ".kmz (compressed)" },
                { value: "kml", label: ".kml (plain XML)" },
              ]}
            />
            <PathInput kind="save" value={outPath} onChange={setOutPath} onBrowse={() => void pickOut()} placeholder={`/path/to/sectors.${format}`} />
            {action.error && <Banner onClose={() => action.setError(null)}>{action.error}</Banner>}
            {loaded && loaded.warnings.length > 0 && <Banner tone="warn">{loaded.warnings.slice(0, 3).join(" · ")}</Banner>}
            {summary && (
              <Banner
                tone="success"
                action={
                  <Button size="sm" onClick={() => revealPath(summary.path).catch((e: unknown) => app.notify(`Could not reveal file: ${errMsg(e)}`, "error"))}>
                    <FolderOpen className="size-3.5" /> Reveal
                  </Button>
                }
              >
                <b>{baseName(summary.path)}</b> — {summary.sector_count} sectors, {summary.site_count} sites, {summary.folder_count} folders, {summary.style_count} styles ·{" "}
                {formatBytes(summary.bytes)}
                {loaded && loaded.skipped_rows > 0 && <> · {loaded.skipped_rows} input rows skipped</>}
              </Banner>
            )}
          </div>
          <div className="flex items-center gap-3 rounded-b-[var(--radius-panel)] border-t border-line-subtle bg-subtle px-4 py-3">
            <span className="min-w-0 flex-1 truncate text-[11.5px] text-faint">
              {!sourceReady(source) ? "Choose an input in step 1." : !outPath.trim() ? "Choose where to save the file." : `Ready to write ${format.toUpperCase()}.`}
            </span>
            <Button variant="primary" onClick={() => void generate()} disabled={!sourceReady(source) || !outPath.trim() || action.isBusy()}>
              {action.isBusy() ? <Spinner /> : <Play className="size-3.5" />} Generate {format.toUpperCase()}
            </Button>
          </div>
        </Panel>
      </div>
    </div>
  );
}

// ============================================================================
// CSV → Excel
// ============================================================================

const DELIMS = [
  { value: "auto", label: "Auto" },
  { value: ",", label: "," },
  { value: ";", label: ";" },
  { value: "tab", label: "Tab" },
  { value: "|", label: "|" },
  { value: "space", label: "Space" },
];

function CsvCombiner() {
  const app = useApp();
  const action = useAction();
  const [inputs, setInputs] = usePersistentState<string[]>("azimuth.utilities.csvInputs", []);
  const [outPath, setOutPath] = usePersistentState("azimuth.utilities.xlsxOut", "");
  const [delimiter, setDelimiter] = useState("auto");
  const [autoNumeric, setAutoNumeric] = useState(true);
  const [freeze, setFreeze] = useState(true);
  const [autofilter, setAutofilter] = useState(true);
  const [autofit, setAutofit] = useState(true);
  const [recursive, setRecursive] = useState(false);
  const [draft, setDraft] = useState("");
  const [summary, setSummary] = useState<CsvToExcelSummary | null>(null);

  const add = (paths: string[]) => setInputs((cur) => [...cur, ...paths.filter((p) => p && !cur.includes(p))]);

  const combine = async () => {
    setSummary(null);
    const r = await action.run("combine", () =>
      api.combineCsvsToExcel({
        inputs,
        output_path: withExtension(outPath.trim(), "xlsx"),
        delimiter,
        auto_numeric: autoNumeric,
        recursive,
        freeze_header: freeze,
        autofilter,
        autofit,
      }),
    );
    if (r) {
      setSummary(r);
      app.notify(`Workbook written: ${r.sheets.length} sheets, ${formatNumber(r.total_rows)} rows`);
    }
  };

  return (
    <div className="grid max-w-[1180px] grid-cols-1 gap-5 px-6 py-5 lg:grid-cols-[minmax(0,1fr)_minmax(0,1fr)]">
      <Panel
        title="CSV files"
        icon={FileSpreadsheet}
        aside={
          <>
            <Button size="sm" onClick={() => void pickFiles({ title: "Add CSV files", filters: FILTERS.csv }).then(add)}>
              <FilePlus2 className="size-3.5" /> Add files
            </Button>
            <Button size="sm" onClick={() => void pickFolder({ title: "Add a folder of CSV files" }).then((p) => p && add([p]))}>
              <FolderPlus className="size-3.5" /> Add folder
            </Button>
          </>
        }
      >
        {inputs.length === 0 ? (
          <EmptyState icon={Merge} title="Add CSV files or folders">
            Each file becomes one worksheet named after the file. Folders include every <code className="font-mono">.csv</code>,{" "}
            <code className="font-mono">.tsv</code> and <code className="font-mono">.txt</code> inside.
          </EmptyState>
        ) : (
          <ul className="max-h-[340px] divide-y divide-line-subtle overflow-y-auto">
            {inputs.map((p) => (
              <li key={p} className="group flex min-h-9 items-center gap-2 px-4 py-1 hover:bg-hover">
                <FileSpreadsheet className="size-3.5 shrink-0 text-faint" />
                <span className="truncate font-medium">{baseName(p)}</span>
                <span className="min-w-0 flex-1 truncate font-mono text-[11px] text-faint" title={p}>
                  {shortPath(p, 3)}
                </span>
                <RowActions>
                  <IconButton size="xs" label={`Remove ${baseName(p)}`} onClick={() => setInputs((c) => c.filter((x) => x !== p))}>
                    <X className="size-3.5" />
                  </IconButton>
                </RowActions>
              </li>
            ))}
          </ul>
        )}
        <form
          className="flex gap-2 border-t border-line-subtle p-3"
          onSubmit={(e) => {
            e.preventDefault();
            add(draft.split(/\n/).map((s) => s.trim()));
            setDraft("");
          }}
        >
          <Input mono value={draft} onChange={(e) => setDraft(e.target.value)} placeholder="…or paste a path and press Enter" className="flex-1" />
          {inputs.length > 0 && (
            <Button variant="ghost" onClick={() => setInputs([])}>
              Clear
            </Button>
          )}
        </form>
      </Panel>

      <div className="flex flex-col gap-5">
        <Panel title="Options" icon={Merge}>
          <div className="flex flex-col gap-4 p-4">
            <Field label="Input delimiter">
              <Segmented aria-label="Input delimiter" value={delimiter} onChange={setDelimiter} options={DELIMS} />
            </Field>
            <div className="flex flex-col gap-2">
              <SectionLabel>Workbook</SectionLabel>
              <SettingsList>
                <Switch layout="row" checked={autoNumeric} onChange={setAutoNumeric} label="Auto numeric" hint="Numbers become real Excel numbers" />
                <Switch layout="row" checked={freeze} onChange={setFreeze} label="Freeze header row" hint="Keep the header visible while scrolling" />
                <Switch layout="row" checked={autofilter} onChange={setAutofilter} label="Auto-filter" hint="Filter buttons on the header" />
                <Switch layout="row" checked={autofit} onChange={setAutofit} label="Auto-fit columns" hint="Size columns to their content" />
                <Switch layout="row" checked={recursive} onChange={setRecursive} label="Include sub-folders" hint="Scan added folders recursively" />
              </SettingsList>
            </div>
            <Field label="Output workbook">
              <PathInput
                kind="save"
                value={outPath}
                onChange={setOutPath}
                onBrowse={() => void pickSavePath({ title: "Save workbook", defaultPath: outPath || "combined.xlsx", filters: FILTERS.xlsx }).then((p) => p && setOutPath(withExtension(p, "xlsx")))}
                placeholder="/path/to/combined.xlsx"
              />
            </Field>
            {action.error && <Banner onClose={() => action.setError(null)}>{action.error}</Banner>}
          </div>
          <div className="flex items-center gap-3 rounded-b-[var(--radius-panel)] border-t border-line-subtle bg-subtle px-4 py-3">
            <span className="min-w-0 flex-1 truncate text-[11.5px] text-faint tabular-nums">
              {inputs.length === 0 ? "Add at least one CSV file or folder." : `${inputs.length} input${inputs.length === 1 ? "" : "s"} queued`}
            </span>
            <Button variant="primary" onClick={() => void combine()} disabled={inputs.length === 0 || !outPath.trim() || action.isBusy()}>
              {action.isBusy() ? <Spinner /> : <Merge className="size-3.5" />} Combine into Excel
            </Button>
          </div>
        </Panel>

        {summary && (
          <Panel
            title="Workbook written"
            icon={FileSpreadsheet}
            aside={
              <>
                <Badge tone="ok">{formatBytes(summary.bytes)}</Badge>
                <Badge>{formatDuration(summary.duration_ms)}</Badge>
                <Button size="sm" onClick={() => revealPath(summary.output_path).catch((e: unknown) => app.notify(`Could not reveal file: ${errMsg(e)}`, "error"))}>
                  <FolderOpen className="size-3.5" /> Reveal
                </Button>
              </>
            }
          >
            <div className="selectable truncate border-b border-line-subtle px-4 py-2 font-mono text-[11.5px] text-muted" title={summary.output_path}>
              {summary.output_path}
            </div>
            <DataTable
              className="max-h-[360px] rounded-t-none rounded-b-[var(--radius-panel)] border-0"
              tableClassName="[&_td:first-child]:pl-4 [&_th:first-child]:pl-4 [&_td:last-child]:pr-4 [&_th:last-child]:pr-4 [&_tfoot_td]:h-9 [&_tfoot_td]:px-3 [&_tfoot_td]:bg-subtle [&_tfoot_td]:sticky [&_tfoot_td]:bottom-0 [&_tfoot_td]:border-t [&_tfoot_td]:border-line"
            >
              <thead>
                <tr>
                  <th>Sheet</th>
                  <th>Source</th>
                  <th className="text-right">Rows</th>
                  <th className="text-right">Cols</th>
                  <th>Delim.</th>
                </tr>
              </thead>
              <tbody>
                {summary.sheets.map((s) => (
                  <tr key={s.sheet_name}>
                    <td className="font-medium">
                      <span className="flex items-center gap-2">
                        <span className="truncate">{s.sheet_name}</span>
                        {s.truncated && <Badge tone="warn">truncated</Badge>}
                      </span>
                    </td>
                    <td className="max-w-[200px] truncate font-mono text-[11px] text-muted" title={s.source_file}>
                      {baseName(s.source_file)}
                    </td>
                    <td className="text-right tabular-nums">{formatNumber(s.rows)}</td>
                    <td className="text-right tabular-nums">{s.columns}</td>
                    <td className="font-mono text-[11.5px]">{s.delimiter === "\t" ? "Tab" : s.delimiter === " " ? "Space" : s.delimiter}</td>
                  </tr>
                ))}
              </tbody>
              <tfoot className="text-[12px] font-medium">
                <tr>
                  <td colSpan={2}>
                    {summary.sheets.length} sheets
                  </td>
                  <td className="text-right tabular-nums">{formatNumber(summary.total_rows)}</td>
                  <td colSpan={2} />
                </tr>
              </tfoot>
            </DataTable>
          </Panel>
        )}
      </div>
    </div>
  );
}
