import type { ReactNode } from "react";
import { Input, SectionLabel, Select } from "@/components/ui/controls";
import { MAPPING_FIELDS } from "@/lib/gis";
import type { GisColumnMapping } from "@/lib/types";
import { cn } from "@/lib/utils";

function MappingRow({ label, required, children }: { label: string; required?: boolean; children: ReactNode }) {
  return (
    <label className="flex min-w-0 flex-col gap-1">
      <span className="flex items-center gap-1 text-[11px] leading-none font-medium text-muted">
        {label}
        {required && (
          <span className="text-danger" aria-hidden>
            *
          </span>
        )}
        {required && <span className="sr-only">(required)</span>}
      </span>
      {children}
    </label>
  );
}

/** Column-mapping form for sector sources (CSV / Excel / SQL). */
export function GisMappingEditor({
  columns,
  mapping,
  onChange,
  compact,
}: {
  columns: string[];
  mapping: Partial<GisColumnMapping>;
  onChange: (m: Partial<GisColumnMapping>) => void;
  compact?: boolean;
}) {
  const grid = compact ? "grid grid-cols-2 gap-x-2 gap-y-2.5" : "grid grid-cols-2 gap-x-3 gap-y-3 md:grid-cols-3";
  return (
    <div className="flex flex-col gap-3 rounded-[var(--radius-control)] bg-subtle p-3">
      <SectionLabel aside={columns.length ? <span className="text-[11px] text-faint tabular-nums">{columns.length} columns</span> : <span className="text-[11px] text-faint">type names or inspect</span>}>
        Columns
      </SectionLabel>
      <div className={grid}>
        {MAPPING_FIELDS.map((f) => {
          const value = (mapping[f.key] as string | null | undefined) ?? "";
          return (
            <MappingRow key={f.key} label={f.label} required={f.required}>
              {columns.length ? (
                <Select
                  value={value}
                  onChange={(e) => onChange({ ...mapping, [f.key]: e.target.value || null })}
                  className={cn("h-7 font-mono text-[11.5px]", !value && "text-faint")}
                >
                  <option value="">{f.required ? "auto-detect" : "auto / none"}</option>
                  {value && !columns.includes(value) && <option value={value}>{value}</option>}
                  {columns.map((c) => (
                    <option key={c} value={c}>
                      {c}
                    </option>
                  ))}
                </Select>
              ) : (
                <Input mono value={value} onChange={(e) => onChange({ ...mapping, [f.key]: e.target.value || null })} placeholder="auto" className="h-7" />
              )}
            </MappingRow>
          );
        })}
      </div>
      <SectionLabel className="mt-1">Defaults</SectionLabel>
      <div className={grid}>
        <MappingRow label="Beamwidth °">
          <Input
            type="number"
            min={1}
            max={360}
            value={mapping.default_beamwidth ?? ""}
            onChange={(e) => onChange({ ...mapping, default_beamwidth: e.target.value ? Number(e.target.value) : null })}
            placeholder="65"
            className="h-7 tabular-nums"
          />
        </MappingRow>
        <MappingRow label="Radius (m)">
          <Input
            type="number"
            min={1}
            value={mapping.default_radius_m ?? ""}
            onChange={(e) => onChange({ ...mapping, default_radius_m: e.target.value ? Number(e.target.value) : null })}
            placeholder="300"
            className="h-7 tabular-nums"
          />
        </MappingRow>
      </div>
    </div>
  );
}
