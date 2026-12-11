import {
  ArrowDownUp,
  BookOpen,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ChevronsLeft,
  ChevronsRight,
  Eraser,
  FileDown,
  FileSpreadsheet,
  FileUp,
  Pencil,
  Plus,
  RefreshCw,
  Search,
  Sparkles,
  Trash2,
  X,
} from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { ModuleLayout } from "@/components/ModuleShell";
import { Button, IconButton } from "@/components/ui/Button";
import {
  Badge,
  Banner,
  ConfirmButton,
  DataTable,
  EmptyState,
  Field,
  Input,
  Menu,
  RowActions,
  Select,
  Spinner,
  Stat,
  Textarea,
} from "@/components/ui/controls";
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
    <ModuleLayout module={MODULE_BY_ID.telecomlib} requireProject projectWhat="the parameter library" compact>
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
  const [confirmClear, setConfirmClear] = useState(false);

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
  const lastOffset = Math.max(0, (Math.ceil(total / PAGE) - 1) * PAGE);
  const activeFilters = [vendor, tech, mo, source, search.trim()].filter(Boolean).length;
  const ioBusy = action.isBusy("import") || action.isBusy("export");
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
      <div role="toolbar" aria-label="Parameter library" className="flex flex-wrap items-center gap-2 border-b border-line-subtle bg-surface px-6 py-2">
        <div className="relative w-64">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" />
          <Input value={search} onChange={(e) => setSearch(e.target.value)} placeholder="Search parameter, MO, description" aria-label="Search parameters" className="w-full pl-8" />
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
        {activeFilters > 0 && (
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
            aria-label={`Reset ${activeFilters} filter${activeFilters === 1 ? "" : "s"}`}
          >
            <X className="size-3.5" /> Reset
            <span className="rounded-full bg-accent-soft px-1.5 text-[10.5px] leading-[16px] font-medium text-accent tabular-nums">{activeFilters}</span>
          </Button>
        )}
        <div className="ml-auto flex items-center gap-1.5">
          <Button size="sm" variant="primary" onClick={() => setEditing({ ...EMPTY_ENTRY })}>
            <Plus className="size-3.5" /> Add parameter
          </Button>
          <Button size="sm" onClick={() => setAutoOpen(true)}>
            <Sparkles className="size-3.5" /> Auto-generate
          </Button>
          <Menu
            align="end"
            trigger={(p) => (
              <Button size="sm" {...p} disabled={ioBusy}>
                {ioBusy ? <Spinner /> : <ArrowDownUp className="size-3.5" />} Import / Export
                <ChevronDown className="size-3 text-faint" />
              </Button>
            )}
            items={[
              { label: "Import CSV / Excel…", icon: FileUp, onSelect: () => void importFile() },
              { separator: true },
              { label: "Export CSV…", icon: FileDown, onSelect: () => void exportAs("csv") },
              { label: "Export Excel…", icon: FileSpreadsheet, onSelect: () => void exportAs("xlsx") },
            ]}
          />
          <Menu
            label="More library actions"
            items={[
              {
                label: "Clear auto-generated…",
                icon: Eraser,
                tone: "danger",
                disabled: action.isBusy("clear"),
                onSelect: () => setConfirmClear(true),
              },
            ]}
          />
          <IconButton label="Refresh" onClick={refreshAll}>
            {action.isBusy("load") ? <Spinner /> : <RefreshCw className="size-3.5" />}
          </IconButton>
        </div>
      </div>
      {action.error && <Banner className="mx-6 mt-3" onClose={() => action.setError(null)}>{action.error}</Banner>}

      {page && page.entries.length === 0 ? (
        <div className="flex min-h-0 flex-1 items-center justify-center overflow-auto">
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
        </div>
      ) : (
        <DataTable
          className="min-h-0 flex-1 rounded-none border-0 bg-transparent"
          tableClassName="min-w-[1200px] [&_td]:py-1.5 [&_td]:align-top [&_td:first-child]:pl-6 [&_th:first-child]:pl-6 [&_td:last-child]:pr-6 [&_th:last-child]:pr-6"
        >
          <thead>
            <tr>
              <th>Vendor</th>
              <th>Tech</th>
              <th>MO</th>
              <th>Parameter</th>
              <th>Type</th>
              <th>Valid range</th>
              <th>Default</th>
              <th>Sample values</th>
              <th>Description</th>
              <th>Source</th>
              <th className="w-[72px]">
                <span className="sr-only">Actions</span>
              </th>
            </tr>
          </thead>
          <tbody>
            {page?.entries.map((e) => {
              const auto = e.source === AUTO_SOURCE;
              return (
                <tr key={e.id} className="group">
                  <td>{e.vendor ?? <span className="text-faint">—</span>}</td>
                  <td>{e.technology ?? <span className="text-faint">—</span>}</td>
                  <td className="selectable font-mono text-[12px]">{e.mo_name}</td>
                  <td className="selectable font-mono text-[12px] font-medium">{e.param_name}</td>
                  <td className="text-muted">{e.data_type ?? "—"}</td>
                  <td className="selectable font-mono text-[11.5px]">{e.valid_range ?? "—"}</td>
                  <td className="selectable font-mono text-[11.5px]">{e.default_value ?? "—"}</td>
                  <td className="selectable max-w-[200px] truncate font-mono text-[11.5px] text-muted" title={e.sample_values ?? ""}>
                    {e.sample_values ?? "—"}
                  </td>
                  <td className="selectable max-w-[320px] text-muted">
                    <span className="line-clamp-2">{e.description ?? "—"}</span>
                  </td>
                  <td>
                    <span className="inline-flex items-center gap-1.5 text-[11.5px] whitespace-nowrap text-muted">
                      <span aria-hidden className={cn("size-1.5 shrink-0 rounded-full", auto ? "bg-live" : "bg-accent")} />
                      {auto ? "Auto-generated" : (e.source ?? "manual") === "manual" ? "Manual" : e.source}
                    </span>
                  </td>
                  <td>
                    <RowActions className="justify-end">
                      <IconButton size="xs" label={`Edit ${e.param_name}`} onClick={() => setEditing({ ...e })}>
                        <Pencil className="size-3.5" />
                      </IconButton>
                      <ConfirmButton size="icon-xs" onConfirm={() => void remove(e.id)} title={`Delete ${e.param_name}`} confirmLabel="Delete?">
                        <Trash2 className="size-3.5" />
                      </ConfirmButton>
                    </RowActions>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </DataTable>
      )}

      <div className="flex min-h-9 items-center gap-4 border-t border-line-subtle bg-surface px-6 py-1 text-[12px] text-muted">
        {total > 0 ? (
          <Stat
            label="Showing"
            value={
              <>
                {formatNumber(offset + 1)}–{formatNumber(Math.min(offset + PAGE, total))}
                <span className="font-normal text-faint"> of </span>
                {formatNumber(total)}
              </>
            }
          />
        ) : (
          <Stat label="Parameters" value="0" />
        )}
        <div className="ml-auto flex items-center gap-1">
          <IconButton disabled={offset === 0} onClick={() => setOffset(0)} label="First page">
            <ChevronsLeft className="size-3.5" />
          </IconButton>
          <IconButton disabled={offset === 0} onClick={() => setOffset((o) => Math.max(0, o - PAGE))} label="Previous page">
            <ChevronLeft className="size-3.5" />
          </IconButton>
          <span className="w-24 text-center tabular-nums">
            Page {Math.floor(offset / PAGE) + 1} / {Math.max(1, Math.ceil(total / PAGE))}
          </span>
          <IconButton disabled={offset >= lastOffset} onClick={() => setOffset((o) => o + PAGE)} label="Next page">
            <ChevronRight className="size-3.5" />
          </IconButton>
          <IconButton disabled={offset >= lastOffset} onClick={() => setOffset(lastOffset)} label="Last page">
            <ChevronsRight className="size-3.5" />
          </IconButton>
        </div>
      </div>

      {confirmClear && (
        <Modal open onClose={() => setConfirmClear(false)} className="max-w-[420px]" labelledBy="tl-clear-title">
          <div className="flex flex-col gap-2 px-5 py-4">
            <h2 id="tl-clear-title" className="flex items-center gap-2 text-[14px] font-semibold">
              <Eraser className="size-4 text-danger" /> Clear auto-generated entries?
            </h2>
            <p className="text-[12.5px] text-muted">
              Removes every parameter with source <Badge tone="live">auto-generated</Badge>. Manually curated entries are kept. You can
              re-run Auto-generate at any time.
            </p>
          </div>
          <div className="flex justify-end gap-2 border-t border-line bg-subtle/50 px-5 py-3">
            <Button variant="ghost" onClick={() => setConfirmClear(false)}>
              Cancel
            </Button>
            <Button
              variant="danger"
              data-autofocus
              onClick={() => {
                setConfirmClear(false);
                void clear(AUTO_SOURCE);
              }}
            >
              <Eraser className="size-3.5" /> Remove auto-generated
            </Button>
          </div>
        </Modal>
      )}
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
