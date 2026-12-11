import { ChevronDown, ChevronRight, ScanSearch } from "lucide-react";
import { useState } from "react";
import { GisMappingEditor } from "@/components/GisMappingEditor";
import { Button } from "@/components/ui/Button";
import { Badge, Banner, Field, PathInput, Segmented, Select, Spinner, Textarea } from "@/components/ui/controls";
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

  const inspect = async (path = value.path, sheetOverride?: string | null, reset = false) => {
    if (!path.trim()) return;
    setBusy(true);
    setError(null);
    try {
      const p = await api.inspectFileHeaders(path.trim(), null);
      setPreview(p);
      setColumns(p.columns);
      const guessed = guessMapping(p.columns);
      onChange({
        ...value,
        path,
        kind: p.file_kind === "excel" ? "xlsx" : "csv",
        sheet: sheetOverride ?? p.sheet ?? value.sheet,
        mapping: reset ? guessed : { ...guessed, ...cleanMapping(value.mapping) },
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
      const r = await api.executeSql(`SELECT * FROM (${value.sql.replace(/;\s*$/, "")}) AS q LIMIT 1`, 1);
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
      <Segmented
        size="sm"
        value={value.kind}
        onChange={(k) => {
          onChange({ ...value, kind: k });
          setColumns([]);
          setPreview(null);
        }}
        options={[
          { value: "csv", label: "CSV" },
          { value: "xlsx", label: "Excel" },
          { value: "sql", label: "DuckDB SQL" },
        ]}
      />
      {value.kind === "sql" ? (
        <Field label="SQL returning one row per cell">
          <Textarea mono value={value.sql} onChange={(e) => onChange({ ...value, sql: e.target.value })} className="min-h-[84px]" spellCheck={false} />
        </Field>
      ) : (
        <Field label={value.kind === "xlsx" ? "Excel workbook" : "CSV file"}>
          <PathInput value={value.path} onChange={(p) => onChange({ ...value, path: p })} onBrowse={() => void browse()} placeholder="/path/to/sites.csv" />
        </Field>
      )}
      <div className="flex flex-wrap items-center gap-2">
        <Button size="sm" onClick={() => void (value.kind === "sql" ? inspectSql() : inspect())} disabled={busy || !sourceReady(value)}>
          {busy ? <Spinner /> : <ScanSearch className="size-3.5" />} {value.kind === "sql" ? "Detect columns" : "Inspect headers"}
        </Button>
        {columns.length > 0 && <Badge tone="ok">{columns.length} columns</Badge>}
        {preview?.delimiter && <Badge>delimiter “{preview.delimiter === "\t" ? "Tab" : preview.delimiter}”</Badge>}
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
        <div className="max-h-[120px] overflow-auto rounded-md border border-line">
          <table className="font-mono text-[10.5px]">
            <thead className="sticky top-0 bg-subtle text-muted">
              <tr>
                {preview.columns.map((c) => (
                  <th key={c} className="border-r border-line px-1.5 py-1 text-left font-medium whitespace-nowrap">
                    {c}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {preview.preview_rows.slice(0, 5).map((r, i) => (
                <tr key={i} className="border-t border-line">
                  {r.map((v, j) => (
                    <td key={j} className="max-w-[140px] truncate border-r border-line px-1.5 py-0.5 whitespace-nowrap">
                      {v}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      <button
        type="button"
        onClick={() => setShowMapping((s) => !s)}
        className={cn("flex items-center gap-1.5 self-start text-[12px] font-medium text-muted hover:text-fg")}
      >
        {showMapping ? <ChevronDown className="size-3.5" /> : <ChevronRight className="size-3.5" />}
        Column mapping {mapped > 0 ? `(${mapped} mapped)` : "(auto-detect)"}
      </button>
      {showMapping && <GisMappingEditor columns={columns} mapping={value.mapping} onChange={(m) => onChange({ ...value, mapping: m })} compact={compact} />}
    </div>
  );
}
