import { Field, Input, Select } from "@/components/ui/controls";
import { MAPPING_FIELDS } from "@/lib/gis";
import type { GisColumnMapping } from "@/lib/types";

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
  return (
    <div className={compact ? "grid grid-cols-2 gap-2" : "grid grid-cols-2 gap-3 md:grid-cols-3"}>
      {MAPPING_FIELDS.map((f) => {
        const value = (mapping[f.key] as string | null | undefined) ?? "";
        return (
          <Field key={f.key} label={`${f.label}${f.required ? " *" : ""}`}>
            {columns.length ? (
              <Select value={value} onChange={(e) => onChange({ ...mapping, [f.key]: e.target.value || null })} className="h-7 font-mono text-[11.5px]">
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
          </Field>
        );
      })}
      <Field label="Default beamwidth °">
        <Input
          type="number"
          min={1}
          max={360}
          value={mapping.default_beamwidth ?? ""}
          onChange={(e) => onChange({ ...mapping, default_beamwidth: e.target.value ? Number(e.target.value) : null })}
          placeholder="65"
          className="h-7"
        />
      </Field>
      <Field label="Default radius (m)">
        <Input
          type="number"
          min={1}
          value={mapping.default_radius_m ?? ""}
          onChange={(e) => onChange({ ...mapping, default_radius_m: e.target.value ? Number(e.target.value) : null })}
          placeholder="300"
          className="h-7"
        />
      </Field>
    </div>
  );
}
