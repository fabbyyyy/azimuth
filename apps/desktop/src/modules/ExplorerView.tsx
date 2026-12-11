import {
  ChevronLeft,
  ChevronRight,
  ChevronsLeft,
  ChevronsRight,
  Columns3,
  FileDown,
  FileSpreadsheet,
  Filter,
  Plus,
  RefreshCw,
  Search,
  SquareTerminal,
  Table2,
  X,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { DataGrid } from "@/components/DataGrid";
import { ModuleLayout } from "@/components/ModuleShell";
import { Button } from "@/components/ui/Button";
import { Badge, Banner, EmptyState, Input, Select, Spinner } from "@/components/ui/controls";
import { useAction } from "@/hooks/useAction";
import { usePersistentState } from "@/hooks/usePersistentState";
import { useApp } from "@/lib/appContext";
import { MODULE_BY_ID } from "@/lib/modules";
import { api, FILTERS, pickSavePath } from "@/lib/tauri";
import type { ColumnFilter, ColumnInfo, FilterOp, SortSpec, TablePageResponse, TableSummary } from "@/lib/types";
import { cn, formatBytes, formatNumber, quoteIdent, withExtension } from "@/lib/utils";

const OPS: { value: FilterOp; label: string; needsValue: boolean }[] = [
  { value: "contains", label: "contains", needsValue: true },
  { value: "eq", label: "=", needsValue: true },
  { value: "neq", label: "≠", needsValue: true },
  { value: "starts_with", label: "starts with", needsValue: true },
  { value: "gt", label: ">", needsValue: true },
  { value: "gte", label: "≥", needsValue: true },
  { value: "lt", label: "<", needsValue: true },
  { value: "lte", label: "≤", needsValue: true },
  { value: "is_null", label: "is null", needsValue: false },
  { value: "not_null", label: "is not null", needsValue: false },
];
const opLabel = (op: FilterOp) => OPS.find((o) => o.value === op)?.label ?? op;
const PAGE_SIZES = [100, 250, 500, 1000];

export function ExplorerView() {
  return (
    <ModuleLayout module={MODULE_BY_ID.explorer} requireProject projectWhat="the Data Explorer">
      <Explorer />
    </ModuleLayout>
  );
}

function Explorer() {
  const app = useApp();
  const listAction = useAction();
  const [tables, setTables] = useState<TableSummary[] | null>(null);
  const [tableQuery, setTableQuery] = useState("");
  const [active, setActive] = usePersistentState<string | null>("azimuth.explorer.table", null);

  const loadTables = useCallback(async () => {
    const r = await listAction.run("tables", () => api.listTables());
    if (r) {
      setTables(r);
      // The persisted selection may belong to another project (or a dropped
      // table) — clear it when it is not in this project's table list.
      setActive((cur) => (cur && !r.some((t) => t.name === cur) ? null : cur));
    }
  }, [listAction.run, setActive]);

  useEffect(() => {
    const intent = app.takeIntent("explorer-table");
    if (intent) setActive(intent.table);
    void loadTables();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const filtered = (tables ?? []).filter((t) =>
    `${t.name} ${t.mo_name ?? ""} ${t.snapshot_tag ?? ""} ${t.vendor ?? ""}`.toLowerCase().includes(tableQuery.toLowerCase()),
  );

  return (
    <div className="flex h-full min-h-0">
      {/* Table list */}
      <aside className="flex w-[260px] shrink-0 flex-col border-r border-line bg-panel">
        <div className="flex items-center gap-1.5 border-b border-line p-2">
          <div className="relative flex-1">
            <Search className="absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" />
            <Input value={tableQuery} onChange={(e) => setTableQuery(e.target.value)} placeholder="Find table" className="w-full pl-8" />
          </div>
          <Button size="icon" variant="ghost" onClick={() => void loadTables()} title="Refresh tables" aria-label="Refresh tables">
            {listAction.isBusy() ? <Spinner /> : <RefreshCw className="size-3.5" />}
          </Button>
        </div>
        {listAction.error && <Banner className="m-2">{listAction.error}</Banner>}
        <div className="min-h-0 flex-1 overflow-y-auto p-1.5">
          {filtered.map((t) => (
            <button
              key={t.name}
              type="button"
              onClick={() => setActive(t.name)}
              className={cn(
                "flex w-full flex-col gap-0.5 rounded-md px-2.5 py-1.5 text-left",
                active === t.name ? "bg-hover" : "hover:bg-hover/60",
              )}
            >
              <span className="flex w-full items-center gap-2">
                <Table2 className={cn("size-3.5 shrink-0", active === t.name ? "text-accent" : "text-faint")} />
                <span className="truncate font-mono text-[12px] font-medium">{t.name}</span>
                <span className="ml-auto shrink-0 text-[11px] text-muted tabular-nums">{formatNumber(t.row_count)}</span>
              </span>
              {(t.snapshot_tag || t.vendor || t.table_type === "view") && (
                <span className="flex gap-1 pl-5">
                  {t.snapshot_tag && <Badge tone="accent">{t.snapshot_tag}</Badge>}
                  {t.vendor && <Badge>{t.vendor}</Badge>}
                  {t.table_type === "view" && <Badge tone="live">{t.table_type.toLowerCase()}</Badge>}
                </span>
              )}
            </button>
          ))}
          {tables && filtered.length === 0 && (
            <div className="px-3 py-6 text-center text-[12px] text-faint">
              {tables.length === 0 ? "No tables yet. Parse or import data first." : "No tables match."}
            </div>
          )}
        </div>
        <div className="border-t border-line px-3 py-2 text-[11px] text-faint">
          {tables ? `${tables.length} tables · ${formatNumber(tables.reduce((a, t) => a + t.row_count, 0))} rows` : "Loading…"}
        </div>
      </aside>

      {/* Grid */}
      <div className="flex min-w-0 flex-1 flex-col">
        {active ? (
          <TablePane key={active} table={active} summary={tables?.find((t) => t.name === active) ?? null} />
        ) : (
          <div className="flex flex-1 items-center justify-center">
            <EmptyState
              icon={Table2}
              title="Pick a table"
              action={
                <Button onClick={() => app.navigate("parse")}>
                  Go to Parse &amp; Import
                </Button>
              }
            >
              Choose a table on the left to browse it with sorting, filters and exports.
            </EmptyState>
          </div>
        )}
      </div>
    </div>
  );
}

function TablePane({ table, summary }: { table: string; summary: TableSummary | null }) {
  const app = useApp();
  const action = useAction();
  const exportAction = useAction();
  const [schema, setSchema] = useState<ColumnInfo[]>([]);
  const [showSchema, setShowSchema] = useState(false);
  const [page, setPage] = useState<TablePageResponse | null>(null);
  const [offset, setOffset] = useState(0);
  const [limit, setLimit] = usePersistentState("azimuth.explorer.pageSize", 250);
  const [sort, setSort] = useState<SortSpec | null>(null);
  const [filters, setFilters] = useState<ColumnFilter[]>([]);
  const [search, setSearch] = useState("");
  const [debouncedSearch, setDebouncedSearch] = useState("");
  const debouncedRef = useRef("");
  const [adding, setAdding] = useState(false);
  const schemaRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const t = window.setTimeout(() => {
      const next = search.trim();
      if (next !== debouncedRef.current) {
        debouncedRef.current = next;
        setDebouncedSearch(next);
        setOffset(0);
      }
    }, 300);
    return () => window.clearTimeout(t);
  }, [search]);

  useEffect(() => {
    void api.getTableSchema(table).then(setSchema).catch(() => setSchema([]));
  }, [table]);

  const request = useMemo(
    () => ({
      table_name: table,
      offset,
      limit,
      sort: sort ? [sort] : [],
      filters,
      global_search: debouncedSearch || null,
    }),
    [table, offset, limit, sort, filters, debouncedSearch],
  );

  useEffect(() => {
    let stale = false;
    void action.run("page", () => api.queryTablePage(request)).then((r) => {
      if (r && !stale) setPage(r);
    });
    return () => {
      stale = true;
    };
  }, [request, action.run]);

  useEffect(() => {
    if (!showSchema) return;
    const onDown = (e: MouseEvent) => {
      if (!schemaRef.current?.contains(e.target as Node)) setShowSchema(false);
    };
    window.addEventListener("mousedown", onDown);
    return () => window.removeEventListener("mousedown", onDown);
  }, [showSchema]);

  const updateFilters = (fn: (fs: ColumnFilter[]) => ColumnFilter[]) => {
    setFilters(fn);
    setOffset(0);
  };

  const toggleSort = (column: string) => {
    setOffset(0);
    setSort((s) => (s?.column !== column ? { column, direction: "asc" } : s.direction === "asc" ? { column, direction: "desc" } : null));
  };

  const exportAs = async (kind: "csv" | "xlsx") => {
    const path = await pickSavePath({
      title: `Export ${table} to ${kind.toUpperCase()}`,
      defaultPath: `${table}.${kind}`,
      filters: kind === "csv" ? FILTERS.csv : FILTERS.xlsx,
    });
    if (!path) return;
    const req = { table_name: table, sort: request.sort, filters, global_search: request.global_search };
    const r = await exportAction.run(kind, () =>
      kind === "csv" ? api.exportTableCsv(req, withExtension(path, "csv")) : api.exportTableXlsx(req, withExtension(path, "xlsx")),
    );
    if (r) app.notify(`Exported ${formatNumber(r.rows_written)} rows → ${r.path} (${formatBytes(r.bytes)})${r.truncated ? " · truncated" : ""}`);
  };

  const filtered = page?.filtered_rows ?? 0;
  const lastOffset = Math.max(0, Math.floor(Math.max(filtered - 1, 0) / limit) * limit);
  const columns = (page?.columns ?? schema).map((c) => ({ name: c.name, type: c.data_type }));

  return (
    <>
      {/* Toolbar */}
      <div className="flex flex-wrap items-center gap-2 border-b border-line px-4 py-2">
        <h2 className="selectable font-mono text-[13px] font-semibold">{table}</h2>
        {summary?.snapshot_tag && <Badge tone="accent">{summary.snapshot_tag}</Badge>}
        <div className="relative" ref={schemaRef}>
          <Button size="sm" variant="ghost" onClick={() => setShowSchema((s) => !s)}>
            <Columns3 className="size-3.5" /> {schema.length} columns
          </Button>
          {showSchema && (
            <div className="animate-pop-in absolute top-8 left-0 z-30 max-h-[380px] w-[340px] overflow-y-auto rounded-lg border border-line bg-elevated p-1 shadow-pop">
              {schema.map((c) => (
                <div key={c.name} className="flex items-center gap-2 rounded px-2 py-1 text-[12px] hover:bg-hover">
                  <span className="w-6 text-right text-[10.5px] text-faint tabular-nums">{c.ordinal}</span>
                  <span className="selectable truncate font-mono">{c.name}</span>
                  <span className="ml-auto shrink-0 font-mono text-[10.5px] text-muted">{c.data_type}</span>
                  {!c.nullable && <Badge>NOT NULL</Badge>}
                </div>
              ))}
            </div>
          )}
        </div>
        <div className="relative ml-auto w-64">
          <Search className="absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" />
          <Input value={search} onChange={(e) => setSearch(e.target.value)} placeholder="Search all columns" className="w-full pl-8" />
        </div>
        <Button
          size="sm"
          variant="ghost"
          onClick={() => app.navigate("sql", { kind: "sql", sql: `SELECT *\nFROM ${quoteIdent(table)}\nLIMIT 100;`, title: table })}
          title="Open in SQL Studio"
        >
          <SquareTerminal className="size-3.5" /> SQL
        </Button>
        <Button size="sm" onClick={() => void exportAs("csv")} disabled={exportAction.isBusy()}>
          {exportAction.isBusy("csv") ? <Spinner /> : <FileDown className="size-3.5" />} CSV
        </Button>
        <Button size="sm" onClick={() => void exportAs("xlsx")} disabled={exportAction.isBusy()}>
          {exportAction.isBusy("xlsx") ? <Spinner /> : <FileSpreadsheet className="size-3.5" />} Excel
        </Button>
      </div>

      {/* Filters */}
      <div className="flex flex-wrap items-center gap-1.5 border-b border-line px-4 py-1.5">
        <Filter className="size-3.5 text-faint" />
        {filters.map((f, i) => (
          <span key={i} className="inline-flex h-6 items-center gap-1 rounded-full border border-accent/30 bg-accent-soft pr-1 pl-2.5 text-[11.5px]">
            <span className="font-mono">{f.column}</span>
            <span className="text-muted">{opLabel(f.op)}</span>
            {f.value != null && <span className="font-mono font-medium">“{f.value}”</span>}
            <button
              type="button"
              onClick={() => updateFilters((fs) => fs.filter((_, j) => j !== i))}
              className="flex size-4 items-center justify-center rounded-full hover:bg-hover"
              aria-label="Remove filter"
            >
              <X className="size-3" />
            </button>
          </span>
        ))}
        {adding ? (
          <AddFilter columns={schema} onAdd={(f) => {
              updateFilters((fs) => [...fs, f]);
              setAdding(false);
            }} onCancel={() => setAdding(false)} />
        ) : (
          <Button size="sm" variant="ghost" onClick={() => setAdding(true)} disabled={schema.length === 0}>
            <Plus className="size-3.5" /> Add column filter
          </Button>
        )}
        {filters.length > 0 && !adding && (
          <Button size="sm" variant="ghost" onClick={() => updateFilters(() => [])}>
            Clear all
          </Button>
        )}
      </div>

      {action.error && <Banner className="mx-4 mt-2" onClose={() => action.setError(null)}>{action.error}</Banner>}
      {exportAction.error && <Banner className="mx-4 mt-2" onClose={() => exportAction.setError(null)}>{exportAction.error}</Banner>}

      <div className="relative min-h-0 flex-1">
        <DataGrid
          className="absolute inset-0"
          columns={columns}
          rows={page?.rows ?? []}
          rowOffset={page?.offset ?? 0}
          sort={sort}
          onSortChange={toggleSort}
          emptyMessage={action.isBusy("page") ? "Loading…" : "No rows match the current filters"}
        />
        {action.isBusy("page") && page && (
          <div className="absolute top-2 right-3 z-20 flex items-center gap-1.5 rounded-md border border-line bg-elevated px-2 py-1 text-[11px] text-muted shadow-pop">
            <Spinner className="size-3" /> Loading
          </div>
        )}
      </div>

      {/* Pagination */}
      <div className="flex items-center gap-3 border-t border-line bg-panel px-4 py-1.5 text-[12px] text-muted">
        <span>
          {page ? (
            <>
              <b className="text-fg">{formatNumber(filtered === 0 ? 0 : page.offset + 1)}</b>–
              <b className="text-fg">{formatNumber(Math.min(page.offset + page.rows.length, filtered))}</b> of{" "}
              <b className="text-fg">{formatNumber(filtered)}</b>
              {filtered !== page.total_rows && <> (filtered from {formatNumber(page.total_rows)})</>}
            </>
          ) : (
            "—"
          )}
        </span>
        {page && <span className="text-faint">{page.duration_ms} ms</span>}
        <div className="ml-auto flex items-center gap-1">
          <Select value={limit} onChange={(e) => {
              setLimit(Number(e.target.value));
              setOffset(0);
            }} className="h-7 w-[92px]" aria-label="Rows per page">
            {PAGE_SIZES.map((n) => (
              <option key={n} value={n}>
                {n} / page
              </option>
            ))}
          </Select>
          <Button size="icon" variant="ghost" disabled={offset === 0} onClick={() => setOffset(0)} aria-label="First page">
            <ChevronsLeft className="size-3.5" />
          </Button>
          <Button size="icon" variant="ghost" disabled={offset === 0} onClick={() => setOffset((o) => Math.max(0, o - limit))} aria-label="Previous page">
            <ChevronLeft className="size-3.5" />
          </Button>
          <span className="w-24 text-center tabular-nums">
            Page {Math.floor(offset / limit) + 1} / {Math.max(1, Math.ceil(filtered / limit))}
          </span>
          <Button size="icon" variant="ghost" disabled={offset >= lastOffset} onClick={() => setOffset((o) => o + limit)} aria-label="Next page">
            <ChevronRight className="size-3.5" />
          </Button>
          <Button size="icon" variant="ghost" disabled={offset >= lastOffset} onClick={() => setOffset(lastOffset)} aria-label="Last page">
            <ChevronsRight className="size-3.5" />
          </Button>
        </div>
      </div>
    </>
  );
}

function AddFilter({ columns, onAdd, onCancel }: { columns: ColumnInfo[]; onAdd: (f: ColumnFilter) => void; onCancel: () => void }) {
  const [column, setColumn] = useState(columns[0]?.name ?? "");
  const [op, setOp] = useState<FilterOp>("contains");
  const [value, setValue] = useState("");
  const needsValue = OPS.find((o) => o.value === op)?.needsValue ?? true;
  return (
    <form
      className="flex items-center gap-1"
      onSubmit={(e) => {
        e.preventDefault();
        if (!column || (needsValue && value === "")) return;
        onAdd({ column, op, value: needsValue ? value : null });
      }}
    >
      <Select value={column} onChange={(e) => setColumn(e.target.value)} className="h-7 max-w-[180px] font-mono text-[11.5px]" aria-label="Column">
        {columns.map((c) => (
          <option key={c.name} value={c.name}>
            {c.name}
          </option>
        ))}
      </Select>
      <Select value={op} onChange={(e) => setOp(e.target.value as FilterOp)} className="h-7" aria-label="Operator">
        {OPS.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </Select>
      {needsValue && <Input autoFocus value={value} onChange={(e) => setValue(e.target.value)} placeholder="value" className="h-7 w-36" />}
      <Button size="sm" type="submit" variant="primary">
        Add
      </Button>
      <Button size="sm" variant="ghost" onClick={onCancel}>
        Cancel
      </Button>
    </form>
  );
}
