import { MapboxOverlay } from "@deck.gl/mapbox";
import { LineLayer, PolygonLayer, ScatterplotLayer } from "@deck.gl/layers";
import { Map as MapLibreMap, setWorkerUrl, type IControl, type MapOptions } from "maplibre-gl";
import "maplibre-gl/dist/maplibre-gl.css";
import maplibreWorkerUrl from "maplibre-gl/dist/maplibre-gl-worker.mjs?url";
import {
  Crosshair,
  FileDown,
  Layers,
  LoaderCircle,
  Map as MapIcon,
  MapPin,
  Play,
  RefreshCw,
  Ruler,
  Save,
  Search,
  Trash2,
  X,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ModuleLayout } from "@/components/ModuleShell";
import { INITIAL_SECTOR_SOURCE, loadSectors, SectorSourceForm, sourceReady, sourceRefOf, sourceTypeOf, type SectorSourceState } from "@/components/SectorSource";
import { Button } from "@/components/ui/Button";
import { Badge, Banner, ConfirmButton, Input, Panel, Segmented, Spinner } from "@/components/ui/controls";
import { useAction } from "@/hooks/useAction";
import { usePersistentState } from "@/hooks/usePersistentState";
import { useApp } from "@/lib/appContext";
import { categoryOf, cleanMapping, colorForCategory, rgbCss, type ColorBy } from "@/lib/gis";
import { MODULE_BY_ID } from "@/lib/modules";
import { api, FILTERS, pickSavePath } from "@/lib/tauri";
import type { GeodesicMeasurement, GisDataset, GisLayer, GisSector, Json } from "@/lib/types";
import { cn, formatNumber } from "@/lib/utils";

setWorkerUrl(maplibreWorkerUrl);

type Basemap = "offline" | "dark" | "light" | "satellite";
type StyleSpec = Exclude<MapOptions["style"], string | undefined>;

// ---- Basemaps -------------------------------------------------------------------

function graticule(): GeoJSON.FeatureCollection {
  const features: GeoJSON.Feature[] = [];
  for (let lon = -180; lon <= 180; lon += 1) {
    features.push({
      type: "Feature",
      properties: { major: lon % 10 === 0 },
      geometry: { type: "LineString", coordinates: [[lon, -85], [lon, 0], [lon, 85]] },
    });
  }
  for (let lat = -85; lat <= 85; lat += 1) {
    features.push({
      type: "Feature",
      properties: { major: lat % 10 === 0 },
      geometry: { type: "LineString", coordinates: [[-180, lat], [0, lat], [180, lat]] },
    });
  }
  return { type: "FeatureCollection", features };
}
const GRATICULE = graticule();

function rasterStyle(tiles: string[], attribution: string, bg: string): StyleSpec {
  return {
    version: 8,
    sources: { base: { type: "raster", tiles, tileSize: 256, attribution, maxzoom: 19 } },
    layers: [
      { id: "bg", type: "background", paint: { "background-color": bg } },
      { id: "base", type: "raster", source: "base" },
    ],
  };
}

function styleFor(basemap: Basemap, isDark: boolean): StyleSpec {
  switch (basemap) {
    case "dark":
      return rasterStyle(
        ["a", "b", "c", "d"].map((s) => `https://${s}.basemaps.cartocdn.com/dark_all/{z}/{x}/{y}.png`),
        "© OpenStreetMap contributors © CARTO",
        "#0b0b0d",
      );
    case "light":
      return rasterStyle(
        ["a", "b", "c", "d"].map((s) => `https://${s}.basemaps.cartocdn.com/light_all/{z}/{x}/{y}.png`),
        "© OpenStreetMap contributors © CARTO",
        "#f2f2f2",
      );
    case "satellite":
      return rasterStyle(
        ["https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}"],
        "Tiles © Esri — Source: Esri, Maxar, Earthstar Geographics",
        "#0b0b0d",
      );
    default:
      return {
        version: 8,
        sources: { grid: { type: "geojson", data: GRATICULE } },
        layers: [
          { id: "bg", type: "background", paint: { "background-color": isDark ? "#0e0e12" : "#f4f4f6" } },
          {
            id: "grid-minor",
            type: "line",
            source: "grid",
            filter: ["==", ["get", "major"], false],
            minzoom: 4,
            paint: { "line-color": isDark ? "#1f1f27" : "#e2e2e8", "line-width": 0.6 },
          },
          {
            id: "grid-major",
            type: "line",
            source: "grid",
            filter: ["==", ["get", "major"], true],
            paint: { "line-color": isDark ? "#2c2c36" : "#cfcfd8", "line-width": 1 },
          },
        ],
      };
  }
}

// ---- View -------------------------------------------------------------------------

export function GisView() {
  return (
    <ModuleLayout module={MODULE_BY_ID.gis}>
      <Gis />
    </ModuleLayout>
  );
}

interface SiteDot {
  site_id: string;
  lon: number;
  lat: number;
  cells: number;
}

function Gis() {
  const app = useApp();
  const action = useAction();
  const [source, setSource] = usePersistentState<SectorSourceState>("azimuth.gis.source", INITIAL_SECTOR_SOURCE);
  const [dataset, setDataset] = useState<GisDataset | null>(null);
  const [layers, setLayers] = useState<GisLayer[]>([]);
  const [layerName, setLayerName] = useState("");
  const [activeLayer, setActiveLayer] = useState<string | null>(null);
  const [colorBy, setColorBy] = usePersistentState<ColorBy>("azimuth.gis.colorBy", "technology");
  const [basemap, setBasemap] = usePersistentState<Basemap>("azimuth.gis.basemap", "offline");
  const [hidden, setHidden] = useState<Set<string>>(new Set());
  const [selected, setSelected] = useState<GisSector | null>(null);
  const [query, setQuery] = useState("");
  const [measuring, setMeasuring] = useState(false);
  const [measurePts, setMeasurePts] = useState<[number, number][]>([]);
  const [measurement, setMeasurement] = useState<GeodesicMeasurement | null>(null);
  const [tileError, setTileError] = useState(false);
  const [panel, setPanel] = useState<"load" | "layers">("load");

  const mapHost = useRef<HTMLDivElement>(null);
  const mapRef = useRef<MapLibreMap | null>(null);
  const overlayRef = useRef<MapboxOverlay | null>(null);
  const measuringRef = useRef(measuring);
  measuringRef.current = measuring;

  // ---- Saved layers
  const loadLayers = useCallback(async () => {
    if (!app.project) return;
    try {
      setLayers(await api.listGisLayers());
    } catch {
      /* project may not be open */
    }
  }, [app.project]);
  useEffect(() => void loadLayers(), [loadLayers]);

  // ---- Map lifecycle
  useEffect(() => {
    if (!mapHost.current) return;
    const map = new MapLibreMap({
      container: mapHost.current,
      style: styleFor(basemap, app.isDark),
      center: [-70, -15],
      zoom: 3,
      attributionControl: { compact: true },
      maxPitch: 0,
      dragRotate: false,
    });
    const overlay = new MapboxOverlay({ interleaved: false, layers: [] });
    map.addControl(overlay as unknown as IControl);
    map.on("error", (e) => {
      const msg = String(e.error?.message ?? "");
      if (/tile|fetch|load|network|status/i.test(msg)) setTileError(true);
    });
    map.on("click", (e) => {
      if (!measuringRef.current) return;
      const pt: [number, number] = [e.lngLat.lng, e.lngLat.lat];
      setMeasurePts((pts) => (pts.length >= 2 ? [pt] : [...pts, pt]));
    });
    mapRef.current = map;
    overlayRef.current = overlay;
    return () => {
      // Detach the deck.gl overlay through MapLibre (which calls its onRemove →
      // finalize) before tearing the map down; finalizing it manually as well
      // double-disposes deck.gl v9 resources.
      try {
        map.removeControl(overlay as unknown as IControl);
      } catch {
        /* map already torn down */
      }
      map.remove();
      mapRef.current = null;
      overlayRef.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Basemap / theme switch. Skipped on first mount: the map is created with
  // the current style already, so a second `setStyle` would just reload it.
  const styleMountedRef = useRef(false);
  useEffect(() => {
    if (!styleMountedRef.current) {
      styleMountedRef.current = true;
      return;
    }
    setTileError(false);
    mapRef.current?.setStyle(styleFor(basemap, app.isDark));
  }, [basemap, app.isDark]);

  useEffect(() => {
    const canvas = mapRef.current?.getCanvas();
    if (canvas) canvas.style.cursor = measuring ? "crosshair" : "";
    if (!measuring) {
      setMeasurePts([]);
      setMeasurement(null);
    }
  }, [measuring]);

  // Geodesic measurement through the backend.
  useEffect(() => {
    if (measurePts.length !== 2) {
      setMeasurement(null);
      return;
    }
    const [[lon1, lat1], [lon2, lat2]] = measurePts as [[number, number], [number, number]];
    void api
      .measureGeodesic(lat1, lon1, lat2, lon2)
      .then(setMeasurement)
      .catch((e: Error) => action.setError(e.message));
  }, [measurePts, action.setError]);

  // ---- Derived data
  const categories = useMemo(() => {
    if (!dataset) return [] as string[];
    return [...new Set(dataset.sectors.map((s) => categoryOf(s, colorBy)))].sort();
  }, [dataset, colorBy]);

  const visible = useMemo(() => (dataset?.sectors ?? []).filter((s) => !hidden.has(categoryOf(s, colorBy))), [dataset, hidden, colorBy]);

  const sites = useMemo<SiteDot[]>(() => {
    const m = new Map<string, SiteDot>();
    for (const s of visible) {
      const cur = m.get(s.site_id);
      if (cur) cur.cells += 1;
      else m.set(s.site_id, { site_id: s.site_id, lon: s.lon, lat: s.lat, cells: 1 });
    }
    return [...m.values()];
  }, [visible]);

  const counts = useMemo(() => {
    const c = new Map<string, number>();
    for (const s of dataset?.sectors ?? []) {
      const k = categoryOf(s, colorBy);
      c.set(k, (c.get(k) ?? 0) + 1);
    }
    return c;
  }, [dataset, colorBy]);

  // ---- deck.gl layers
  useEffect(() => {
    const overlay = overlayRef.current;
    if (!overlay) return;
    const sectorLayer = new PolygonLayer<GisSector>({
      id: "sectors",
      data: visible,
      getPolygon: (d) => d.polygon,
      getFillColor: (d) => {
        const [r, g, b] = colorForCategory(categoryOf(d, colorBy), categories, colorBy);
        return selected && d.cell_name === selected.cell_name && d.site_id === selected.site_id ? [r, g, b, 235] : [r, g, b, 140];
      },
      getLineColor: (d) => (selected && d.cell_name === selected.cell_name && d.site_id === selected.site_id ? [255, 255, 255, 255] : [20, 20, 28, 160]),
      getLineWidth: (d) => (selected && d.cell_name === selected.cell_name && d.site_id === selected.site_id ? 2.5 : 0.6),
      lineWidthUnits: "pixels",
      stroked: true,
      filled: true,
      pickable: true,
      autoHighlight: true,
      highlightColor: [255, 255, 255, 70],
      updateTriggers: { getFillColor: [colorBy, categories, selected], getLineColor: [selected], getLineWidth: [selected] },
      onClick: (info) => {
        if (measuringRef.current) return false;
        if (info.object) setSelected(info.object);
        return true;
      },
    });
    const siteLayer = new ScatterplotLayer<SiteDot>({
      id: "sites",
      data: sites,
      getPosition: (d) => [d.lon, d.lat],
      getRadius: 3,
      radiusUnits: "pixels",
      radiusMinPixels: 2.5,
      getFillColor: app.isDark ? [236, 236, 239, 230] : [24, 24, 27, 220],
      getLineColor: app.isDark ? [11, 11, 13, 255] : [255, 255, 255, 255],
      lineWidthMinPixels: 1,
      stroked: true,
      pickable: true,
      onClick: (info) => {
        if (measuringRef.current || !info.object) return false;
        const first = visible.find((s) => s.site_id === info.object!.site_id);
        if (first) setSelected(first);
        return true;
      },
    });
    const measureLayers =
      measurePts.length > 0
        ? [
            new LineLayer<{ from: [number, number]; to: [number, number] }>({
              id: "measure-line",
              data: measurePts.length === 2 ? [{ from: measurePts[0]!, to: measurePts[1]! }] : [],
              getSourcePosition: (d) => d.from,
              getTargetPosition: (d) => d.to,
              getColor: [250, 204, 21, 255],
              getWidth: 2.5,
              widthUnits: "pixels",
            }),
            new ScatterplotLayer<[number, number]>({
              id: "measure-pts",
              data: measurePts,
              getPosition: (d) => d,
              getRadius: 5,
              radiusUnits: "pixels",
              getFillColor: [250, 204, 21, 255],
              getLineColor: [0, 0, 0, 255],
              stroked: true,
              lineWidthMinPixels: 1.5,
            }),
          ]
        : [];
    overlay.setProps({
      layers: [sectorLayer, siteLayer, ...measureLayers],
      getTooltip: ({ object, layer }) => {
        if (!object || measuringRef.current) return null;
        if (layer?.id === "sites") {
          const d = object as SiteDot;
          return { html: `<b>${escapeHtml(d.site_id)}</b><br/>${d.cells} cell${d.cells === 1 ? "" : "s"}`, style: tooltipStyle(app.isDark) };
        }
        if (layer?.id === "sectors") {
          const d = object as GisSector;
          const rows = [
            ["Site", d.site_id],
            ["Azimuth", d.azimuth == null ? "omni" : `${d.azimuth}°`],
            ["Band", d.band ?? "—"],
            ["Tech", d.technology ?? "—"],
            ...(d.pci ? [["PCI", d.pci]] : []),
          ];
          return {
            html: `<b>${escapeHtml(d.cell_name)}</b><br/>${rows.map(([k, v]) => `<span style="opacity:.65">${k}</span> ${escapeHtml(String(v))}`).join("<br/>")}`,
            style: tooltipStyle(app.isDark),
          };
        }
        return null;
      },
    });
  }, [visible, sites, colorBy, categories, selected, measurePts, app.isDark]);

  // ---- Actions
  const fit = (d: GisDataset | null = dataset) => {
    const map = mapRef.current;
    if (!map || !d?.bounds) return;
    const b = d.bounds;
    if (b.min_lat === b.max_lat && b.min_lon === b.max_lon) map.flyTo({ center: [b.min_lon, b.min_lat], zoom: 14 });
    else map.fitBounds([[b.min_lon, b.min_lat], [b.max_lon, b.max_lat]], { padding: 48, duration: 600, maxZoom: 16 });
  };

  const applyDataset = (d: GisDataset, msg: string) => {
    setDataset(d);
    setSelected(null);
    setHidden(new Set());
    fit(d);
    app.notify(`${msg}: ${formatNumber(d.sectors.length)} sectors on ${formatNumber(d.site_count)} sites${d.skipped_rows ? ` (${d.skipped_rows} rows skipped)` : ""}`);
  };

  const load = async () => {
    const d = await action.run("load", () => loadSectors(source));
    if (d) {
      setActiveLayer(null);
      applyDataset(d, "Loaded");
      setSource((s) => ({ ...s, mapping: { ...cleanMapping(d.mapping), default_beamwidth: s.mapping.default_beamwidth ?? null, default_radius_m: s.mapping.default_radius_m ?? null } }));
    }
  };

  const saveLayer = async () => {
    if (!layerName.trim()) return;
    const l = await action.run("save", () =>
      api.saveGisLayer({
        id: null,
        name: layerName.trim(),
        source_type: sourceTypeOf(source),
        source_ref: sourceRefOf(source),
        mapping: cleanMapping(source.mapping) as unknown as Json,
        style: { color_by: colorBy, basemap },
      }),
    );
    if (l) {
      app.notify(`Layer "${l.name}" saved`);
      setLayerName("");
      setActiveLayer(l.id);
      void loadLayers();
    }
  };

  const openLayer = async (l: GisLayer) => {
    const d = await action.run("layer", () => api.loadGisLayer(l.id));
    if (d) {
      setActiveLayer(l.id);
      const style = (l.style ?? {}) as { color_by?: ColorBy };
      if (style.color_by === "band" || style.color_by === "technology") setColorBy(style.color_by);
      applyDataset(d, `Layer "${l.name}"`);
    }
  };

  const deleteLayer = async (id: string) => {
    const ok = await action.run("del", () => api.deleteGisLayer(id));
    if (ok !== undefined) {
      if (activeLayer === id) setActiveLayer(null);
      void loadLayers();
    }
  };

  const exportKml = async () => {
    if (!dataset) return;
    const path = await pickSavePath({ title: "Export sectors to Google Earth", defaultPath: "sectors.kmz", filters: FILTERS.kml });
    if (!path) return;
    const out = /\.km[lz]$/i.test(path) ? path : `${path}.kmz`;
    const r = await action.run("kml", () => api.generateKmlKmz(visible, out, { color_by: colorBy, include_site_placemarks: true }));
    if (r) app.notify(`${r.format.toUpperCase()} written: ${r.sector_count} sectors, ${r.site_count} sites → ${r.path}`);
  };

  const search = (e: React.FormEvent) => {
    e.preventDefault();
    const q = query.trim().toLowerCase();
    if (!q || !dataset) return;
    const hit =
      dataset.sectors.find((s) => s.cell_name.toLowerCase() === q || s.site_id.toLowerCase() === q) ??
      dataset.sectors.find((s) => s.cell_name.toLowerCase().includes(q) || s.site_id.toLowerCase().includes(q));
    if (!hit) {
      app.notify(`No site or cell matches “${query}”`, "info");
      return;
    }
    setSelected(hit);
    mapRef.current?.flyTo({ center: [hit.lon, hit.lat], zoom: Math.max(mapRef.current.getZoom(), 15), duration: 900 });
  };

  const searchOptions = useMemo(() => {
    if (!dataset) return [];
    const set = new Set<string>();
    for (const s of dataset.sectors) {
      set.add(s.site_id);
      set.add(s.cell_name);
      if (set.size > 4000) break;
    }
    return [...set];
  }, [dataset]);

  return (
    <div className="flex h-full min-h-0">
      {/* Control panel */}
      <aside className="flex w-[330px] shrink-0 flex-col overflow-y-auto border-r border-line bg-panel">
        <div className="border-b border-line p-3">
          <Segmented
            value={panel}
            onChange={setPanel}
            className="w-full"
            options={[
              { value: "load", label: "Load sectors" },
              { value: "layers", label: `Saved layers (${layers.length})` },
            ]}
          />
        </div>
        {panel === "load" ? (
          <div className="flex flex-col gap-3 border-b border-line p-3">
            <SectorSourceForm value={source} onChange={setSource} compact />
            <Button variant="primary" onClick={() => void load()} disabled={!sourceReady(source) || action.isBusy("load") || (source.kind === "sql" && !app.project)}>
              {action.isBusy("load") ? <Spinner /> : <Play className="size-3.5" />} Load onto map
            </Button>
            {source.kind === "sql" && !app.project && <span className="text-[11.5px] text-warn">SQL sources need an open project.</span>}
            {app.project && (
              <form
                className="flex gap-1.5"
                onSubmit={(e) => {
                  e.preventDefault();
                  void saveLayer();
                }}
              >
                <Input value={layerName} onChange={(e) => setLayerName(e.target.value)} placeholder="Layer name" className="min-w-0 flex-1" />
                <Button type="submit" size="md" disabled={!layerName.trim() || !sourceReady(source)}>
                  <Save className="size-3.5" /> Save layer
                </Button>
              </form>
            )}
          </div>
        ) : (
          <div className="flex flex-col gap-1 border-b border-line p-2">
            {!app.project && <div className="px-2 py-3 text-[12px] text-faint">Open a project to save and reuse layers.</div>}
            {layers.map((l) => (
              <div key={l.id} className={cn("group flex items-center gap-2 rounded-md px-2 py-1.5", activeLayer === l.id ? "bg-hover" : "hover:bg-hover/60")}>
                <Layers className={cn("size-3.5 shrink-0", activeLayer === l.id ? "text-accent" : "text-faint")} />
                <button type="button" onClick={() => void openLayer(l)} className="flex min-w-0 flex-1 flex-col text-left">
                  <span className="truncate font-medium">{l.name}</span>
                  <span className="truncate font-mono text-[10.5px] text-faint">
                    {l.source_type} · {l.source_ref}
                  </span>
                </button>
                {action.isBusy("layer") && activeLayer === l.id && <LoaderCircle className="size-3.5 animate-spin" />}
                <span className="opacity-0 group-hover:opacity-100">
                  <ConfirmButton size="icon" onConfirm={() => void deleteLayer(l.id)} title="Delete layer" confirmLabel="Del?">
                    <Trash2 className="size-3.5" />
                  </ConfirmButton>
                </span>
              </div>
            ))}
            {app.project && layers.length === 0 && <div className="px-2 py-3 text-[12px] text-faint">No saved layers. Load sectors and click “Save layer”.</div>}
            {app.project && (
              <Button size="sm" variant="ghost" className="self-start" onClick={() => void loadLayers()}>
                <RefreshCw className="size-3.5" /> Refresh
              </Button>
            )}
          </div>
        )}

        {action.error && <Banner className="m-3" onClose={() => action.setError(null)}>{action.error}</Banner>}

        {dataset && (
          <div className="flex flex-col gap-3 p-3">
            <form onSubmit={search} className="relative">
              <Search className="absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" />
              <Input value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Find site or cell, press Enter" className="w-full pl-8" list="gis-search" />
              <datalist id="gis-search">
                {searchOptions.slice(0, 2000).map((o) => (
                  <option key={o} value={o} />
                ))}
              </datalist>
            </form>
            <div className="flex items-center gap-2">
              <span className="text-[11.5px] font-medium text-muted">Color by</span>
              <Segmented
                size="sm"
                value={colorBy}
                onChange={(v) => {
                  setColorBy(v);
                  setHidden(new Set());
                }}
                options={[
                  { value: "technology", label: "Technology" },
                  { value: "band", label: "Band" },
                ]}
              />
            </div>
            <div className="flex flex-col gap-0.5">
              {categories.map((c) => {
                const off = hidden.has(c);
                return (
                  <button
                    key={c}
                    type="button"
                    onClick={() =>
                      setHidden((h) => {
                        const n = new Set(h);
                        if (n.has(c)) n.delete(c);
                        else n.add(c);
                        return n;
                      })
                    }
                    className={cn("flex items-center gap-2 rounded px-1.5 py-1 text-left text-[12px] hover:bg-hover", off && "opacity-40")}
                    title={off ? "Show" : "Hide"}
                  >
                    <span className="size-3 rounded-sm border border-black/10" style={{ background: rgbCss(colorForCategory(c, categories, colorBy), 0.85) }} />
                    <span className="flex-1 truncate">{c}</span>
                    <span className="text-[11px] text-faint tabular-nums">{formatNumber(counts.get(c) ?? 0)}</span>
                  </button>
                );
              })}
            </div>
            <div className="flex flex-wrap gap-1.5 text-[11.5px] text-muted">
              <Badge>{formatNumber(visible.length)} sectors</Badge>
              <Badge>{formatNumber(sites.length)} sites</Badge>
              {dataset.skipped_rows > 0 && <Badge tone="warn">{dataset.skipped_rows} skipped</Badge>}
            </div>
            {dataset.warnings.length > 0 && <Banner tone="warn">{dataset.warnings.slice(0, 3).join(" · ")}</Banner>}
            <Button onClick={() => void exportKml()} disabled={action.isBusy("kml") || visible.length === 0}>
              {action.isBusy("kml") ? <Spinner /> : <FileDown className="size-3.5" />} Export KML / KMZ
            </Button>
          </div>
        )}
      </aside>

      {/* Map */}
      <div className="relative min-w-0 flex-1">
        <div ref={mapHost} className="absolute inset-0" />

        <div className="absolute top-3 left-3 z-10 flex flex-col gap-2">
          <Segmented
            size="sm"
            className="shadow-pop"
            value={basemap}
            onChange={setBasemap}
            options={[
              { value: "offline", label: "Offline grid" },
              { value: "dark", label: "Dark" },
              { value: "light", label: "Light" },
              { value: "satellite", label: "Satellite" },
            ]}
          />
          {tileError && basemap !== "offline" && (
            <Banner tone="warn" className="max-w-[300px] bg-elevated shadow-pop" onClose={() => setTileError(false)}>
              Some map tiles could not load (offline?). Switch to “Offline grid” anytime.
            </Banner>
          )}
        </div>

        <div className="absolute top-3 right-3 z-10 flex flex-col items-end gap-2">
          <div className="flex gap-1.5">
            <Button size="sm" className="shadow-pop" onClick={() => fit()} disabled={!dataset?.bounds}>
              <Crosshair className="size-3.5" /> Fit
            </Button>
            <Button size="sm" variant={measuring ? "primary" : "secondary"} className="shadow-pop" onClick={() => setMeasuring((m) => !m)}>
              <Ruler className="size-3.5" /> Measure
            </Button>
          </div>
          {measuring && (
            <div className="w-[230px] rounded-lg border border-line bg-elevated p-3 text-[12px] shadow-pop">
              {measurement ? (
                <div className="flex flex-col gap-1">
                  <div className="text-[18px] font-semibold tabular-nums">
                    {measurement.distance_m < 1000 ? `${measurement.distance_m.toFixed(0)} m` : `${measurement.distance_km.toFixed(3)} km`}
                  </div>
                  <div className="flex justify-between text-muted">
                    <span>Azimuth A→B</span>
                    <span className="font-mono text-fg">{measurement.initial_bearing_deg.toFixed(1)}°</span>
                  </div>
                  <div className="flex justify-between text-muted">
                    <span>Back azimuth B→A</span>
                    <span className="font-mono text-fg">{measurement.reverse_bearing_deg.toFixed(1)}°</span>
                  </div>
                  <span className="mt-1 text-[11px] text-faint">Click again to start a new measurement.</span>
                </div>
              ) : (
                <span className="text-muted">{measurePts.length === 0 ? "Click the first point on the map." : "Click the second point."}</span>
              )}
            </div>
          )}
        </div>

        {!dataset && (
          <div className="pointer-events-none absolute inset-0 z-[5] flex items-center justify-center">
            <div className="pointer-events-auto max-w-[360px] rounded-xl border border-line bg-elevated/95 p-5 text-center shadow-pop">
              <MapIcon className="mx-auto size-6 text-accent" />
              <div className="mt-2 text-[13.5px] font-medium">Load sectors to draw the network</div>
              <p className="mt-1 text-[12.5px] text-muted">
                Pick a CSV, Excel sheet or DuckDB query with site coordinates and azimuths. Wedges are built from azimuth, beamwidth and radius.
              </p>
            </div>
          </div>
        )}

        {selected && (
          <div className="animate-pop-in absolute right-3 bottom-3 z-10 flex max-h-[60%] w-[300px] flex-col overflow-hidden rounded-lg border border-line bg-elevated shadow-pop">
            <div className="flex items-center gap-2 border-b border-line px-3 py-2">
              <MapPin className="size-3.5 text-accent" />
              <span className="selectable min-w-0 flex-1 truncate font-medium">{selected.cell_name}</span>
              <Button size="icon" variant="ghost" onClick={() => setSelected(null)} aria-label="Close inspector">
                <X className="size-3.5" />
              </Button>
            </div>
            <Panel className="rounded-none border-0">
              <dl className="max-h-[360px] divide-y divide-line overflow-y-auto text-[12px]">
                {(
                  [
                    ["Site", selected.site_id],
                    ["Latitude", selected.lat.toFixed(6)],
                    ["Longitude", selected.lon.toFixed(6)],
                    ["Azimuth", selected.azimuth == null ? "omni" : `${selected.azimuth}°`],
                    ["Beamwidth", `${selected.beamwidth}°`],
                    ["Radius", `${selected.radius_m} m`],
                    ["Band", selected.band ?? "—"],
                    ["Technology", selected.technology ?? "—"],
                    ["PCI / PSC", selected.pci ?? "—"],
                    ["Status", selected.status ?? "—"],
                    ...Object.entries(selected.attributes),
                  ] as [string, string][]
                ).map(([k, v]) => (
                  <div key={k} className="flex gap-3 px-3 py-1.5">
                    <dt className="w-24 shrink-0 truncate text-muted" title={k}>
                      {k}
                    </dt>
                    <dd className="selectable min-w-0 flex-1 truncate font-mono text-[11.5px]" title={v}>
                      {v}
                    </dd>
                  </div>
                ))}
              </dl>
            </Panel>
          </div>
        )}
      </div>
    </div>
  );
}

function escapeHtml(s: string) {
  return s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
}

function tooltipStyle(isDark: boolean): Partial<CSSStyleDeclaration> {
  return {
    background: isDark ? "#17171b" : "#ffffff",
    color: isDark ? "#ececef" : "#18181b",
    border: `1px solid ${isDark ? "#2f2f37" : "#d4d4da"}`,
    borderRadius: "6px",
    fontSize: "12px",
    padding: "6px 8px",
    fontFamily: "Inter Variable, Inter, system-ui, sans-serif",
    boxShadow: "0 8px 24px -8px rgba(0,0,0,.35)",
  };
}
