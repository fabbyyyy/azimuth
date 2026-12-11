import { FileDown, FilePlus2, FileSpreadsheet, FolderOpen, FolderPlus, Globe2, Merge, Play, X } from "lucide-react";
import { useState } from "react";
import { ModuleLayout } from "@/components/ModuleShell";
import { INITIAL_SECTOR_SOURCE, loadSectors, SectorSourceForm, sourceReady, type SectorSourceState } from "@/components/SectorSource";
import { Button } from "@/components/ui/Button";
import { Badge, Banner, EmptyState, Field, Input, Panel, PathInput, Segmented, Spinner, Tabs, Toggle } from "@/components/ui/controls";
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
        <Tabs
          value={tab}
          onChange={setTab}
          tabs={[
            { value: "kml", label: "KML / KMZ Generator", icon: Globe2 },
            { value: "excel", label: "CSV → Excel Combiner", icon: Merge },
          ]}
        />
      }
    >
      <div className="h-full overflow-y-auto">{tab === "kml" ? <KmlGenerator /> : <CsvCombiner />}</div>
    </ModuleLayout>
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
      <Panel title="1 · Input & column mapping" icon={FileSpreadsheet}>
        <div className="p-4">
          <SectorSourceForm value={source} onChange={setSource} />
          {source.kind === "sql" && !app.project && <Banner tone="warn" className="mt-3">SQL input needs an open project.</Banner>}
        </div>
      </Panel>

      <div className="flex flex-col gap-5">
        <Panel title="2 · Options" icon={Globe2}>
          <div className="flex flex-col gap-4 p-4">
            <Field label="Document name">
              <Input value={docName} onChange={(e) => setDocName(e.target.value)} />
            </Field>
            <div className="flex flex-wrap items-end gap-4">
              <Field label="Color sectors by">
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
                  <input type="range" min={10} max={100} value={opacity} onChange={(e) => setOpacity(Number(e.target.value))} className="accent-[var(--accent)]" aria-label="Fill opacity" />
                  <span className="w-9 text-[12px] tabular-nums">{opacity}%</span>
                </div>
              </Field>
              <Field label="Radius override (m)">
                <Input type="number" min={1} value={radiusOverride} onChange={(e) => setRadiusOverride(e.target.value)} placeholder="from data" className="w-32" />
              </Field>
            </div>
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
              <Toggle checked={sitePins} onChange={setSitePins} label="Site pins" hint="One placemark per site" />
              <Toggle checked={groupByBand} onChange={setGroupByBand} label="Folder per band" />
              <Toggle checked={labels} onChange={setLabels} label="Label sectors" />
            </div>
          </div>
        </Panel>

        <Panel title="3 · Output" icon={FileDown}>
          <div className="flex flex-col gap-3 p-4">
            <Segmented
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
            <Button variant="primary" className="self-end" onClick={() => void generate()} disabled={!sourceReady(source) || !outPath.trim() || action.isBusy()}>
              {action.isBusy() ? <Spinner /> : <Play className="size-3.5" />} Generate {format.toUpperCase()}
            </Button>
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
          <ul className="max-h-[340px] divide-y divide-line overflow-y-auto">
            {inputs.map((p) => (
              <li key={p} className="group flex items-center gap-2 px-4 py-1.5">
                <FileSpreadsheet className="size-3.5 shrink-0 text-faint" />
                <span className="truncate font-medium">{baseName(p)}</span>
                <span className="min-w-0 flex-1 truncate font-mono text-[11px] text-faint" title={p}>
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
        <form
          className="flex gap-2 border-t border-line p-3"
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
              <Segmented value={delimiter} onChange={setDelimiter} options={DELIMS} />
            </Field>
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <Toggle checked={autoNumeric} onChange={setAutoNumeric} label="Auto numeric" hint="Numbers become real Excel numbers" />
              <Toggle checked={freeze} onChange={setFreeze} label="Freeze header row" />
              <Toggle checked={autofilter} onChange={setAutofilter} label="Auto-filter" hint="Filter buttons on the header" />
              <Toggle checked={autofit} onChange={setAutofit} label="Auto-fit columns" />
              <Toggle checked={recursive} onChange={setRecursive} label="Include sub-folders" />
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
            <Button variant="primary" className="self-end" onClick={() => void combine()} disabled={inputs.length === 0 || !outPath.trim() || action.isBusy()}>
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
            <div className="selectable border-b border-line px-4 py-2 font-mono text-[11.5px] text-muted">{summary.output_path}</div>
            <table className="w-full text-left text-[12.5px]">
              <thead className="border-b border-line text-[11px] text-muted">
                <tr>
                  <th className="px-4 py-1.5 font-medium">Sheet</th>
                  <th className="px-4 py-1.5 font-medium">Source</th>
                  <th className="px-4 py-1.5 text-right font-medium">Rows</th>
                  <th className="px-4 py-1.5 text-right font-medium">Cols</th>
                  <th className="px-4 py-1.5 font-medium">Delim.</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-line">
                {summary.sheets.map((s) => (
                  <tr key={s.sheet_name}>
                    <td className="px-4 py-1.5 font-medium">
                      {s.sheet_name}
                      {s.truncated && (
                        <Badge tone="warn" className="ml-2">
                          truncated
                        </Badge>
                      )}
                    </td>
                    <td className="max-w-[200px] truncate px-4 py-1.5 font-mono text-[11px] text-muted" title={s.source_file}>
                      {baseName(s.source_file)}
                    </td>
                    <td className="px-4 py-1.5 text-right tabular-nums">{formatNumber(s.rows)}</td>
                    <td className="px-4 py-1.5 text-right tabular-nums">{s.columns}</td>
                    <td className="px-4 py-1.5 font-mono text-[11.5px]">{s.delimiter === "\t" ? "Tab" : s.delimiter === " " ? "Space" : s.delimiter}</td>
                  </tr>
                ))}
              </tbody>
              <tfoot className="border-t border-line text-[12px] font-medium">
                <tr>
                  <td className="px-4 py-1.5" colSpan={2}>
                    {summary.sheets.length} sheets
                  </td>
                  <td className="px-4 py-1.5 text-right tabular-nums">{formatNumber(summary.total_rows)}</td>
                  <td colSpan={2} />
                </tr>
              </tfoot>
            </table>
          </Panel>
        )}
      </div>
    </div>
  );
}
