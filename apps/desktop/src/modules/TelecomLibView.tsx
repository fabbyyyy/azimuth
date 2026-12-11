import { BookOpen, ChevronLeft, ChevronRight, Eraser, FileDown, FileUp, Pencil, Plus, RefreshCw, Search, Sparkles, Trash2, X } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { ModuleLayout } from "@/components/ModuleShell";
import { Button } from "@/components/ui/Button";
import { Badge, Banner, ConfirmButton, EmptyState, Field, Input, Select, Spinner, Textarea } from "@/components/ui/controls";
import { Modal } from "@/components/ui/Modal";
import { useAction } from "@/hooks/useAction";
import { useApp } from "@/lib/appContext";
import { MODULE_BY_ID } from "@/lib/modules";
import { api, FILTERS, pickFile, pickSavePath } from "@/lib/tauri";
import type { TelecomLibEntry, TelecomLibExportFormat, TelecomLibFacets, TelecomLibPage } from "@/lib/types";
import { cn, formatNumber, withExtension } from "@/lib/utils";

const PAGE = 100;
const AUTO_SOURCE = "auto-generated";

const EMPTY_ENTRY: TelecomLibEntry = {
  id: "",
  vendor: null,
  technology: null,
  mo_name: "",
  param_name: "",
  data_type: null,
  description: null,
  valid_range: null,
  default_value: null,
  sample_values: null,
  source: "manual",
};

export function TelecomLibView() {
  return (
    <ModuleLayout module={MODULE_BY_ID.telecomlib} requireProject projectWhat="the parameter library">
      <TelecomLib />
    </ModuleLayout>
  );
}

function TelecomLib() {
  const app = useApp();
  const action = useAction();
  const [facets, setFacets] = useState<TelecomLibFacets>({ vendors: [], technologies: [], mo_names: [] });
  const [page, setPage] = useState<TelecomLibPage | null>(null);
  const [search, setSearch] = useState("");
  const [debounced, setDebounced] = useState("");
  const [vendor, setVendor] = useState("");
  const [tech, setTech] = useState("");
  const [mo, setMo] = useState("");
  const [source, setSource] = useState("");
  const [offset, setOffset] = useState(0);
  const [editing, setEditing] = useState<TelecomLibEntry | null>(null);
  const [autoOpen, setAutoOpen] = useState(false);

  useEffect(() => {
    const t = window.setTimeout(() => {
      setDebounced(search.trim());
      setOffset(0);
    }, 250);
    return () => window.clearTimeout(t);
  }, [search]);

  const loadFacets = useCallback(() => {
    void api.telecomLibFacets().then(setFacets).catch(() => {});
  }, []);

  const load = useCallback(async () => {
    const r = await action.run("load", () =>
      api.searchTelecomLib({
        search: debounced || null,
        vendor: vendor || null,
        technology: tech || null,
        mo_name: mo || null,
        source: source || null,
        offset,
        limit: PAGE,
      }),
    );
    if (r) setPage(r);
  }, [action.run, debounced, vendor, tech, mo, source, offset]);

  useEffect(() => void load(), [load]);
  useEffect(loadFacets, [loadFacets]);

  const refreshAll = () => {
    loadFacets();
    void load();
  };

  const importFile = async () => {
    const path = await pickFile({ title: "Import parameters from CSV or Excel", filters: FILTERS.tabular });
    if (!path) return;
    const r = await action.run("import", () => api.importTelecomLibFile(path, null));
    if (r) {
      app.notify(`Imported ${formatNumber(r.inserted)} new, ${formatNumber(r.updated)} updated, ${formatNumber(r.skipped)} skipped`);
      refreshAll();
    }
  };

  const exportAs = async (format: TelecomLibExportFormat) => {
    const path = await pickSavePath({ title: "Export TelecomLib", defaultPath: `telecomlib.${format}`, filters: format === "csv" ? FILTERS.csv : FILTERS.xlsx });
    if (!path) return;
    const r = await action.run("export", () => api.exportTelecomLib(withExtension(path, format), format));
    if (r) app.notify(`Exported ${formatNumber(r.rows_written)} parameters → ${r.path}`);
  };

  const remove = async (id: string) => {
    const ok = await action.run("delete", () => api.deleteTelecomLibParameter(id));
    if (ok !== undefined) refreshAll();
  };

  const clear = async (src: string | null) => {
    const n = await action.run("clear", () => api.clearTelecomLib(src));
    if (n !== undefined) {
      app.notify(`Removed ${formatNumber(n)} parameters`);
      refreshAll();
    }
  };

  const total = page?.total ?? 0;
  const filterSelect = (value: string, set: (v: string) => void, options: string[], label: string) => (
    <Select
      value={value}
      onChange={(e) => {
        set(e.target.value);
        setOffset(0);
      }}
      className="w-[160px]"
      aria-label={label}
    >
      <option value="">All {label.toLowerCase()}</option>
      {options.map((o) => (
        <option key={o} value={o}>
          {o}
        </option>
      ))}
    </Select>
  );

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex flex-wrap items-center gap-2 border-b border-line px-5 py-2.5">
        <div className="relative w-64">
          <Search className="absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" />
          <Input value={search} onChange={(e) => setSearch(e.target.value)} placeholder="Search parameter, MO, description" className="w-full pl-8" />
        </div>
        {filterSelect(vendor, setVendor, facets.vendors, "Vendors")}
        {filterSelect(tech, setTech, facets.technologies, "Technologies")}
        {filterSelect(mo, setMo, facets.mo_names, "MOs")}
        <Select
          value={source}
          onChange={(e) => {
            setSource(e.target.value);
            setOffset(0);
          }}
          className="w-[140px]"
          aria-label="Source"
        >
          <option value="">Any source</option>
          <option value="manual">Manual</option>
          <option value={AUTO_SOURCE}>Auto-generated</option>
        </Select>
        {(vendor || tech || mo || source || search) && (
          <Button
            size="sm"
            variant="ghost"
            onClick={() => {
              setVendor("");
              setTech("");
              setMo("");
              setSource("");
              setSearch("");
            }}
          >
            <X className="size-3.5" /> Reset
          </Button>
        )}
        <div className="ml-auto flex flex-wrap gap-1.5">
          <Button size="sm" variant="primary" onClick={() => setEditing({ ...EMPTY_ENTRY })}>
            <Plus className="size-3.5" /> Add parameter
          </Button>
          <Button size="sm" onClick={() => void importFile()} disabled={action.isBusy("import")}>
            {action.isBusy("import") ? <Spinner /> : <FileUp className="size-3.5" />} Import CSV/Excel
          </Button>
          <Button size="sm" onClick={() => setAutoOpen(true)}>
            <Sparkles className="size-3.5" /> Auto-generate
          </Button>
          <Button size="sm" onClick={() => void exportAs("csv")} disabled={action.isBusy("export")}>
            <FileDown className="size-3.5" /> CSV
          </Button>
          <Button size="sm" onClick={() => void exportAs("xlsx")} disabled={action.isBusy("export")}>
            <FileDown className="size-3.5" /> Excel
          </Button>
          <Button size="icon" variant="ghost" onClick={refreshAll} aria-label="Refresh">
            {action.isBusy("load") ? <Spinner /> : <RefreshCw className="size-3.5" />}
          </Button>
        </div>
      </div>
      {action.error && <Banner className="mx-5 mt-3" onClose={() => action.setError(null)}>{action.error}</Banner>}

      <div className="min-h-0 flex-1 overflow-auto">
        <table className="w-full min-w-[1200px] text-left text-[12.5px]">
          <thead className="sticky top-0 z-10 border-b border-line bg-subtle text-[11px] text-muted">
            <tr>
              <th className="px-3 py-2 font-medium">Vendor</th>
              <th className="px-3 py-2 font-medium">Tech</th>
              <th className="px-3 py-2 font-medium">MO</th>
              <th className="px-3 py-2 font-medium">Parameter</th>
              <th className="px-3 py-2 font-medium">Type</th>
              <th className="px-3 py-2 font-medium">Valid range</th>
              <th className="px-3 py-2 font-medium">Default</th>
              <th className="px-3 py-2 font-medium">Sample values</th>
              <th className="px-3 py-2 font-medium">Description</th>
              <th className="px-3 py-2 font-medium">Source</th>
              <th className="w-[84px] px-3 py-2" />
            </tr>
          </thead>
          <tbody className="divide-y divide-line">
            {page?.entries.map((e) => (
              <tr key={e.id} className="group align-top hover:bg-hover/50">
                <td className="px-3 py-1.5">{e.vendor ?? <span className="text-faint">—</span>}</td>
                <td className="px-3 py-1.5">{e.technology ?? <span className="text-faint">—</span>}</td>
                <td className="selectable px-3 py-1.5 font-mono text-[12px]">{e.mo_name}</td>
                <td className="selectable px-3 py-1.5 font-mono text-[12px] font-medium">{e.param_name}</td>
                <td className="px-3 py-1.5 text-muted">{e.data_type ?? "—"}</td>
                <td className="selectable px-3 py-1.5 font-mono text-[11.5px]">{e.valid_range ?? "—"}</td>
                <td className="selectable px-3 py-1.5 font-mono text-[11.5px]">{e.default_value ?? "—"}</td>
                <td className="selectable max-w-[200px] truncate px-3 py-1.5 font-mono text-[11.5px] text-muted" title={e.sample_values ?? ""}>
                  {e.sample_values ?? "—"}
                </td>
                <td className="selectable max-w-[320px] px-3 py-1.5 text-muted">
                  <span className="line-clamp-2">{e.description ?? "—"}</span>
                </td>
                <td className="px-3 py-1.5">
                  <Badge tone={e.source === AUTO_SOURCE ? "live" : "accent"}>{e.source ?? "manual"}</Badge>
                </td>
                <td className="px-3 py-1">
                  <div className="flex justify-end gap-0.5 opacity-60 group-hover:opacity-100">
                    <Button size="icon" variant="ghost" onClick={() => setEditing({ ...e })} aria-label={`Edit ${e.param_name}`}>
                      <Pencil className="size-3.5" />
                    </Button>
                    <ConfirmButton size="icon" onConfirm={() => void remove(e.id)} title="Delete parameter" confirmLabel="Del?">
                      <Trash2 className="size-3.5" />
                    </ConfirmButton>
                  </div>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
        {page && page.entries.length === 0 && (
          <EmptyState
            icon={BookOpen}
            title={total === 0 && !debounced && !vendor && !tech && !mo && !source ? "Your parameter library is empty" : "No parameters match"}
            action={
              <>
                <Button variant="primary" onClick={() => setAutoOpen(true)}>
                  <Sparkles className="size-3.5" /> Auto-generate from dumps
                </Button>
                <Button onClick={() => void importFile()}>
                  <FileUp className="size-3.5" /> Import CSV/Excel
                </Button>
              </>
            }
          >
            Build a searchable reference of vendor MOs and parameters: import a vendor document, add entries manually, or let Azimuth
            profile the tables you already loaded.
          </EmptyState>
        )}
      </div>

      <div className="flex items-center gap-3 border-t border-line bg-panel px-5 py-1.5 text-[12px] text-muted">
        <span>
          {total > 0 ? (
            <>
              <b className="text-fg">{formatNumber(offset + 1)}</b>–<b className="text-fg">{formatNumber(Math.min(offset + PAGE, total))}</b> of{" "}
              <b className="text-fg">{formatNumber(total)}</b> parameters
            </>
          ) : (
            "0 parameters"
          )}
        </span>
        <ConfirmButton size="sm" onConfirm={() => void clear(AUTO_SOURCE)} confirmLabel="Remove all auto-generated?" title="Remove auto-generated entries">
          <Eraser className="size-3.5" /> Clear auto-generated
        </ConfirmButton>
        <div className="ml-auto flex items-center gap-1">
          <Button size="icon" variant="ghost" disabled={offset === 0} onClick={() => setOffset((o) => Math.max(0, o - PAGE))} aria-label="Previous page">
            <ChevronLeft className="size-3.5" />
          </Button>
          <span className="w-24 text-center tabular-nums">
            Page {Math.floor(offset / PAGE) + 1} / {Math.max(1, Math.ceil(total / PAGE))}
          </span>
          <Button size="icon" variant="ghost" disabled={offset + PAGE >= total} onClick={() => setOffset((o) => o + PAGE)} aria-label="Next page">
            <ChevronRight className="size-3.5" />
          </Button>
        </div>
      </div>

      {editing && (
        <EntryEditor
          entry={editing}
          facets={facets}
          onClose={() => setEditing(null)}
          onSaved={(e) => {
            setEditing(null);
            app.notify(`Saved ${e.mo_name}.${e.param_name}`);
            refreshAll();
          }}
        />
      )}
      {autoOpen && (
        <AutoGenerate
          facets={facets}
          onClose={() => setAutoOpen(false)}
          onDone={() => {
            setAutoOpen(false);
            refreshAll();
          }}
        />
      )}
    </div>
  );
}

function EntryEditor({
  entry,
  facets,
  onClose,
  onSaved,
}: {
  entry: TelecomLibEntry;
  facets: TelecomLibFacets;
  onClose: () => void;
  onSaved: (e: TelecomLibEntry) => void;
}) {
  const action = useAction();
  const [e, setE] = useState<TelecomLibEntry>(entry);
  const set = (p: Partial<TelecomLibEntry>) => setE((x) => ({ ...x, ...p }));
  const opt = (v: string) => (v.trim() ? v : null);
  const save = async () => {
    const r = await action.run("save", () => api.upsertTelecomLibParameter({ ...e, mo_name: e.mo_name.trim(), param_name: e.param_name.trim() }));
    if (r) onSaved(r);
  };
  return (
    <Modal open onClose={onClose} className="max-w-[640px]" labelledBy="tl-editor-title">
      <form
        onSubmit={(ev) => {
          ev.preventDefault();
          void save();
        }}
      >
        <div className="flex items-center border-b border-line px-5 py-3">
          <h2 id="tl-editor-title" className="text-[14px] font-semibold">
            {entry.id ? "Edit parameter" : "Add parameter"}
          </h2>
          <Button variant="ghost" size="icon" className="ml-auto" onClick={onClose} aria-label="Close">
            <X className="size-4" />
          </Button>
        </div>
        <div className="grid grid-cols-2 gap-3 px-5 py-4">
          <Field label="MO name *">
            <Input data-autofocus mono value={e.mo_name} onChange={(x) => set({ mo_name: x.target.value })} list="tl-mos" required />
          </Field>
          <Field label="Parameter *">
            <Input mono value={e.param_name} onChange={(x) => set({ param_name: x.target.value })} required />
          </Field>
          <Field label="Vendor">
            <Input value={e.vendor ?? ""} onChange={(x) => set({ vendor: opt(x.target.value) })} list="tl-vendors" />
          </Field>
          <Field label="Technology">
            <Input value={e.technology ?? ""} onChange={(x) => set({ technology: opt(x.target.value) })} list="tl-techs" placeholder="LTE, NR, UMTS…" />
          </Field>
          <Field label="Data type">
            <Input value={e.data_type ?? ""} onChange={(x) => set({ data_type: opt(x.target.value) })} placeholder="INTEGER, ENUM…" />
          </Field>
          <Field label="Valid range">
            <Input mono value={e.valid_range ?? ""} onChange={(x) => set({ valid_range: opt(x.target.value) })} placeholder="0..100" />
          </Field>
          <Field label="Default value">
            <Input mono value={e.default_value ?? ""} onChange={(x) => set({ default_value: opt(x.target.value) })} />
          </Field>
          <Field label="Sample values">
            <Input mono value={e.sample_values ?? ""} onChange={(x) => set({ sample_values: opt(x.target.value) })} />
          </Field>
          <Field label="Description" className="col-span-2">
            <Textarea value={e.description ?? ""} onChange={(x) => set({ description: opt(x.target.value) })} />
          </Field>
          <datalist id="tl-mos">{facets.mo_names.map((m) => <option key={m} value={m} />)}</datalist>
          <datalist id="tl-vendors">{facets.vendors.map((m) => <option key={m} value={m} />)}</datalist>
          <datalist id="tl-techs">{facets.technologies.map((m) => <option key={m} value={m} />)}</datalist>
        </div>
        {action.error && <Banner className="mx-5 mb-3">{action.error}</Banner>}
        <div className="flex justify-end gap-2 border-t border-line bg-subtle/50 px-5 py-3">
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button type="submit" variant="primary" disabled={!e.mo_name.trim() || !e.param_name.trim() || action.isBusy()}>
            {action.isBusy() && <Spinner />} Save
          </Button>
        </div>
      </form>
    </Modal>
  );
}

function AutoGenerate({ facets, onClose, onDone }: { facets: TelecomLibFacets; onClose: () => void; onDone: () => void }) {
  const app = useApp();
  const action = useAction();
  const [vendor, setVendor] = useState("");
  const [tech, setTech] = useState("");
  const run = async () => {
    const r = await action.run("gen", () => api.autogenerateTelecomLib(vendor.trim() || null, tech.trim() || null));
    if (r) {
      app.notify(`Profiled ${r.tables_scanned} tables / ${formatNumber(r.columns_scanned)} columns: ${formatNumber(r.inserted)} new, ${formatNumber(r.updated)} refreshed`);
      onDone();
    }
  };
  return (
    <Modal open onClose={onClose} className="max-w-[520px]" labelledBy="tl-auto-title">
      <div className="flex items-center border-b border-line px-5 py-3">
        <h2 id="tl-auto-title" className="flex items-center gap-2 text-[14px] font-semibold">
          <Sparkles className="size-4 text-accent" /> Auto-generate from loaded dumps
        </h2>
        <Button variant="ghost" size="icon" className="ml-auto" onClick={onClose} aria-label="Close">
          <X className="size-4" />
        </Button>
      </div>
      <div className="flex flex-col gap-3 px-5 py-4">
        <p className="text-[12.5px] text-muted">
          Scans every MO table in the project, infers each column's type, value range and sample values, and stores them as{" "}
          <Badge tone="live">auto-generated</Badge> entries. Manually curated entries are never overwritten.
        </p>
        <div className="grid grid-cols-2 gap-3">
          <Field label="Vendor label" hint="Optional tag for the new entries">
            <Input data-autofocus value={vendor} onChange={(e) => setVendor(e.target.value)} list="ag-vendors" placeholder="e.g. Ericsson" />
          </Field>
          <Field label="Technology label">
            <Input value={tech} onChange={(e) => setTech(e.target.value)} list="ag-techs" placeholder="e.g. LTE" />
          </Field>
          <datalist id="ag-vendors">{facets.vendors.map((m) => <option key={m} value={m} />)}</datalist>
          <datalist id="ag-techs">{facets.technologies.map((m) => <option key={m} value={m} />)}</datalist>
        </div>
        {action.error && <Banner>{action.error}</Banner>}
      </div>
      <div className={cn("flex justify-end gap-2 border-t border-line bg-subtle/50 px-5 py-3")}>
        <Button variant="ghost" onClick={onClose}>
          Cancel
        </Button>
        <Button variant="primary" onClick={() => void run()} disabled={action.isBusy()}>
          {action.isBusy() ? <Spinner /> : <Sparkles className="size-3.5" />} Generate
        </Button>
      </div>
    </Modal>
  );
}
