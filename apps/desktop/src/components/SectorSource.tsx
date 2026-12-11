import { ChevronRight, Database, FileSpreadsheet, FileText, ScanSearch } from "lucide-react";
import { useId, useState } from "react";
import { GisMappingEditor } from "@/components/GisMappingEditor";
import { Button } from "@/components/ui/Button";
import { Badge, Banner, Field, PathInput, SectionLabel, SegmentedTabs, Select, Spinner, Textarea } from "@/components/ui/controls";
import { errMsg } from "@/hooks/useAction";
import { cleanMapping, guessMapping } from "@/lib/gis";
import { api, FILTERS, pickFile } from "@/lib/tauri";
import type { FileHeaderPreview, GisColumnMapping, GisDataset, GisSourceType } from "@/lib/types";
import { cn } from "@/lib/utils";

export type SectorSourceKind = "csv" | "xlsx" | "sql";

export interface SectorSourceState {
  kind: SectorSourceKind;
  path: string;
  sheet: string | null;
  sql: string;
  mapping: Partial<GisColumnMapping>;
}

export const INITIAL_SECTOR_SOURCE: SectorSourceState = {
  kind: "csv",
  path: "",
  sheet: null,
  sql: "SELECT *\nFROM sites",
  mapping: {},
};

/** Load sectors for a source definition through the matching backend command. */
export function loadSectors(s: SectorSourceState): Promise<GisDataset> {
  const mapping = cleanMapping(s.mapping);
  if (s.kind === "csv") return api.loadGisFromCsv(s.path.trim(), mapping, null);
  if (s.kind === "xlsx") return api.loadGisFromXlsx(s.path.trim(), s.sheet, mapping);
  return api.loadGisFromSql(s.sql, mapping);
}

export function sourceTypeOf(s: SectorSourceState): GisSourceType {
  return s.kind;
}

export function sourceRefOf(s: SectorSourceState): string {
  return s.kind === "sql" ? s.sql : s.path.trim();
}

export function sourceReady(s: SectorSourceState): boolean {
  return s.kind === "sql" ? s.sql.trim().length > 0 : s.path.trim().length > 0;
}

/** Drop mapped column names that do not exist in `columns` (e.g. after switching sheets). */
function keepKnownColumns(m: Partial<GisColumnMapping>, columns: string[]): Partial<GisColumnMapping> {
  const known = new Set(columns);
  const out: Partial<GisColumnMapping> = {};
  for (const [k, v] of Object.entries(m) as [keyof GisColumnMapping, unknown][]) {
    if (typeof v === "string" && !known.has(v)) continue;
    if (k === "extra" && Array.isArray(v)) {
      out.extra = (v as string[]).filter((c) => known.has(c));
      continue;
    }
    (out as Record<string, unknown>)[k] = v;
  }
  return out;
}

/** Source picker + header inspection + column mapping. */
export function SectorSourceForm({
  value,
  onChange,
  compact,
}: {
  value: SectorSourceState;
  onChange: (s: SectorSourceState) => void;
  compact?: boolean;
}) {
  const [preview, setPreview] = useState<FileHeaderPreview | null>(null);
  const [columns, setColumns] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [showMapping, setShowMapping] = useState(!compact);
  const baseId = useId();
  const mappingId = `${baseId}-mapping`;

  const inspect = async (path = value.path, sheetOverride?: string | null, reset = false) => {
    if (!path.trim()) return;
    setBusy(true);
    setError(null);
    try {
      // Only reuse the remembered sheet when re-inspecting the same file.
      const sameFile = path.trim() === value.path.trim();
      const sheet = sheetOverride ?? (sameFile && !reset ? value.sheet : null);
      const p = await api.inspectFileHeaders(path.trim(), null, sheet);
      setPreview(p);
      setColumns(p.columns);
      const guessed = guessMapping(p.columns);
      onChange({
        ...value,
        path,
        kind: p.file_kind === "excel" ? "xlsx" : "csv",
        sheet: sheetOverride ?? p.sheet ?? sheet,
        mapping: reset ? guessed : { ...guessed, ...keepKnownColumns(cleanMapping(value.mapping), p.columns) },
      });
      setShowMapping(true);
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setBusy(false);
    }
  };

  const inspectSql = async () => {
    setBusy(true);
    setError(null);
    try {
      // Newlines around the user SQL keep a trailing `-- comment` from
      // swallowing the closing parenthesis.
      const r = await api.executeSql(`SELECT * FROM (\n${value.sql.replace(/;\s*$/, "")}\n) AS _q LIMIT 5`, 5);
      const cols = r.columns.map((c) => c.name);
      setColumns(cols);
      onChange({ ...value, mapping: { ...guessMapping(cols), ...cleanMapping(value.mapping) } });
      setShowMapping(true);
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setBusy(false);
    }
  };

  const browse = async () => {
    const p = await pickFile({ title: "Choose a sector file", filters: value.kind === "xlsx" ? FILTERS.xlsx : FILTERS.tabular });
    if (p) await inspect(p, null, true);
  };

  const mapped = Object.values(cleanMapping(value.mapping)).filter((v) => typeof v === "string").length;

  return (
    <div className="flex flex-col gap-3">
      <SegmentedTabs
        size="sm"
        idBase={`${baseId}-src`}
        aria-label="Sector source"
        className="self-start"
        value={value.kind}
        onChange={(k) => {
          onChange({ ...value, kind: k });
          setColumns([]);
          setPreview(null);
        }}
        tabs={[
          { value: "csv", label: "CSV", icon: FileText },
          { value: "xlsx", label: "Excel", icon: FileSpreadsheet },
          { value: "sql", label: "DuckDB SQL", icon: Database },
        ]}
      />
      <div id={`${baseId}-src-panel-${value.kind}`} role="tabpanel" aria-labelledby={`${baseId}-src-tab-${value.kind}`} className="flex flex-col gap-3">
      {value.kind === "sql" ? (
        <Field label="SQL returning one row per cell">
          <Textarea mono value={value.sql} onChange={(e) => onChange({ ...value, sql: e.target.value })} className="min-h-[84px]" spellCheck={false} />
        </Field>
      ) : (
        <Field label={value.kind === "xlsx" ? "Excel workbook" : "CSV file"}>
          <PathInput
            value={value.path}
            onChange={(p) => {
              // A different file invalidates the previous sheet and column
              // mapping (stale mappings cause "latitude column not found").
              if (p.trim() !== value.path.trim()) {
                setColumns([]);
                setPreview(null);
                onChange({ ...value, path: p, sheet: null, mapping: {} });
              } else onChange({ ...value, path: p });
            }} onBrowse={() => void browse()} placeholder="/path/to/sites.csv" />
        </Field>
      )}
      <div className="flex flex-wrap items-center gap-2">
        <Button size="sm" onClick={() => void (value.kind === "sql" ? inspectSql() : inspect())} disabled={busy || !sourceReady(value)}>
          {busy ? <Spinner /> : <ScanSearch className="size-3.5" />} {value.kind === "sql" ? "Detect columns" : "Inspect headers"}
        </Button>
        {columns.length > 0 && <Badge tone="ok">{columns.length} columns</Badge>}
        {preview?.delimiter && <Badge>delimiter “{preview.delimiter === "\t" ? "Tab" : preview.delimiter}”</Badge>}
      </div>
      </div>
      {value.kind === "xlsx" && preview && preview.sheet_names.length > 1 && (
        <Field label="Sheet">
          <Select
            value={value.sheet ?? preview.sheet ?? ""}
            onChange={(e) => {
              onChange({ ...value, sheet: e.target.value });
              void inspect(value.path, e.target.value);
            }}
          >
            {preview.sheet_names.map((s) => (
              <option key={s}>{s}</option>
            ))}
          </Select>
        </Field>
      )}
      {error && <Banner onClose={() => setError(null)}>{error}</Banner>}
      {preview && preview.preview_rows.length > 0 && (
        <div className="flex flex-col gap-1.5">
          <SectionLabel aside={<span className="text-[11px] text-faint tabular-nums">first {Math.min(5, preview.preview_rows.length)} rows</span>}>Preview</SectionLabel>
          <div className="max-h-[132px] overflow-auto rounded-[var(--radius-control)] border border-line-subtle bg-surface">
            <table className="w-full border-collapse font-mono text-[10.5px]">
              <thead className="sticky top-0 bg-subtle text-muted">
                <tr>
                  {preview.columns.map((c) => (
                    <th key={c} className="border-b border-line-subtle px-2 py-1 text-left font-medium whitespace-nowrap">
                      {c}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {preview.preview_rows.slice(0, 5).map((r, i) => (
                  <tr key={i} className="border-b border-line-subtle last:border-b-0">
                    {r.map((v, j) => (
                      <td key={j} className="max-w-[140px] truncate px-2 py-0.5 whitespace-nowrap">
                        {v}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      )}
      <button
        type="button"
        onClick={() => setShowMapping((s) => !s)}
        aria-expanded={showMapping}
        aria-controls={mappingId}
        className="flex items-center gap-1.5 self-start rounded-[var(--radius-chip)] text-[12px] font-medium text-muted transition-colors duration-[120ms] hover:text-fg"
      >
        <ChevronRight className={cn("size-3.5 transition-transform duration-150", showMapping && "rotate-90")} />
        Column mapping
        <Badge tone={mapped > 0 ? "accent" : "muted"} className="tabular-nums">
          {mapped > 0 ? `${mapped} mapped` : "auto-detect"}
        </Badge>
      </button>
      {showMapping && (
        <div id={mappingId}>
          <GisMappingEditor columns={columns} mapping={value.mapping} onChange={(m) => onChange({ ...value, mapping: m })} compact={compact} />
        </div>
      )}
    </div>
  );
}
