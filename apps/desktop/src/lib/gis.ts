import type { GisColumnMapping, GisSector } from "./types";

export type MappingKey = "site_id" | "cell_name" | "lat" | "lon" | "azimuth" | "beamwidth" | "radius_m" | "band" | "technology" | "pci" | "status";

export const MAPPING_FIELDS: { key: MappingKey; label: string; required?: boolean; pattern: RegExp }[] = [
  { key: "site_id", label: "Site", pattern: /^(site(_?(id|name|code))?|enodeb(_?(id|name))?|gnodeb(_?(id|name))?|nodeb(_?name)?|bts(_?name)?|me(_?name)?|ne(_?name)?|bsc_?site)$/i },
  { key: "cell_name", label: "Cell", pattern: /^(cell(_?(name|id))?|sector(_?(name|id))?|eutrancell(fdd|tdd)?(id)?|nrcell(du|cu)?(id)?|utrancell(id)?|cellname|ci)$/i },
  { key: "lat", label: "Latitude", required: true, pattern: /^(lat|latitude|y|lat_?deg|lat_?wgs84)$/i },
  { key: "lon", label: "Longitude", required: true, pattern: /^(lon|lng|long|longitude|x|lon_?deg|lon_?wgs84)$/i },
  { key: "azimuth", label: "Azimuth", pattern: /^(az|azi|azimuth|azimut|bearing|antenna_?azimuth|dir(ection)?)$/i },
  { key: "beamwidth", label: "Beamwidth", pattern: /^(bw|beam_?width|beamwidth|hbw|h_?beamwidth|horizontal_?beamwidth)$/i },
  { key: "radius_m", label: "Radius (m)", pattern: /^(radius(_?m)?|range(_?m)?|length(_?m)?)$/i },
  { key: "band", label: "Band", pattern: /^(band|freq(uency)?(_?band)?|earfcn|arfcn|uarfcn|dl_?earfcn|ssb_?arfcn|layer)$/i },
  { key: "technology", label: "Technology", pattern: /^(tech|technology|rat|system|network_?type)$/i },
  { key: "pci", label: "PCI / PSC", pattern: /^(pci|psc|bsic|phy_?cell_?id|physical_?cell_?id)$/i },
  { key: "status", label: "Status", pattern: /^(status|state|admin_?state|administrative_?state|operational_?state)$/i },
];

/** Best-effort column → mapping guess from header names. */
export function guessMapping(columns: string[]): Partial<GisColumnMapping> {
  const out: Partial<GisColumnMapping> = {};
  const used = new Set<string>();
  for (const f of MAPPING_FIELDS) {
    const hit = columns.find((c) => !used.has(c) && f.pattern.test(c.trim().replace(/[\s.-]+/g, "_")));
    if (hit) {
      out[f.key] = hit;
      used.add(hit);
    }
  }
  return out;
}

/** Drop empty strings so the backend's auto-detection fills the gaps. */
export function cleanMapping(m: Partial<GisColumnMapping>): Partial<GisColumnMapping> {
  const out: Partial<GisColumnMapping> = {};
  for (const [k, v] of Object.entries(m) as [keyof GisColumnMapping, unknown][]) {
    if (v === "" || v === undefined) continue;
    (out as Record<string, unknown>)[k] = v;
  }
  return out;
}

export const PALETTE: [number, number, number][] = [
  [99, 102, 241],
  [6, 182, 212],
  [245, 158, 11],
  [16, 185, 129],
  [239, 68, 68],
  [139, 92, 246],
  [236, 72, 153],
  [132, 204, 22],
  [14, 165, 233],
  [249, 115, 22],
  [100, 116, 139],
  [234, 179, 8],
];

const TECH_COLORS: Record<string, [number, number, number]> = {
  "2G": [245, 158, 11],
  GSM: [245, 158, 11],
  "3G": [16, 185, 129],
  UMTS: [16, 185, 129],
  WCDMA: [16, 185, 129],
  "4G": [99, 102, 241],
  LTE: [99, 102, 241],
  "5G": [236, 72, 153],
  NR: [236, 72, 153],
};

export type ColorBy = "technology" | "band";

export function categoryOf(s: GisSector, by: ColorBy): string {
  return (by === "technology" ? s.technology : s.band) ?? "Unknown";
}

/** Stable color per category (well-known technologies get fixed colors). */
export function colorForCategory(cat: string, categories: string[], by: ColorBy): [number, number, number] {
  if (by === "technology") {
    const fixed = TECH_COLORS[cat.toUpperCase()];
    if (fixed) return fixed;
  }
  if (cat === "Unknown") return [148, 148, 160];
  const i = Math.max(0, categories.indexOf(cat));
  return PALETTE[i % PALETTE.length]!;
}

export const rgbCss = ([r, g, b]: [number, number, number], a = 1) => `rgba(${r}, ${g}, ${b}, ${a})`;
