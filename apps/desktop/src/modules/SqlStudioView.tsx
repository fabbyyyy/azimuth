import {
  ChevronDown,
  ChevronRight,
  Columns3,
  Database,
  FileDown,
  History,
  PanelLeftClose,
  PanelLeftOpen,
  Play,
  Plus,
  RefreshCw,
  Search,
  SquareTerminal,
  Table2,
  Trash2,
  TriangleAlert,
  Workflow,
  X,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { CodeEditor, type CodeEditorHandle } from "@/components/CodeEditor";
import { DataGrid } from "@/components/DataGrid";
import { ModuleLayout } from "@/components/ModuleShell";
import { Button } from "@/components/ui/Button";
import { Badge, Banner, ConfirmButton, EmptyState, Field, Input, ListInput, Segmented, Select, Spinner, Toggle } from "@/components/ui/controls";
import { useAction } from "@/hooks/useAction";
import { useDismiss } from "@/hooks/useDismiss";
import { usePersistentState } from "@/hooks/usePersistentState";
import { useApp } from "@/lib/appContext";
import { MODULE_BY_ID } from "@/lib/modules";
import { api, pickSavePath } from "@/lib/tauri";
import type {
  AggregateFn,
  AutocompleteSchema,
  JoinType,
  QueryHistoryEntry,
  SqlExportFormat,
  SqlQueryResult,
  VisualFilterOp,
  VisualQuerySpec,
} from "@/lib/types";
import { cn, formatBytes, formatNumber, formatRelative, modKey, quoteIdent, toInt, withExtension } from "@/lib/utils";

interface QueryTab {
  id: string;
  title: string;
  sql: string;
}

const newId = () => Math.random().toString(36).slice(2, 10);
const MAX_ROWS = [1000, 10000, 50000, 200000];

export function SqlStudioView() {
  const [mode, setMode] = usePersistentState<"editor" | "visual">("azimuth.sql.mode", "editor");
  const [schema, setSchema] = useState<AutocompleteSchema | null>(null);
  const [tabs, setTabs] = usePersistentState<QueryTab[]>("azimuth.sql.tabs", [
    { id: "t1", title: "Query 1", sql: "-- ⌘/Ctrl + Enter to run\nSELECT 42 AS answer;" },
  ]);
  const [activeId, setActiveId] = usePersistentState("azimuth.sql.active", "t1");
  const app = useApp();

  const loadSchema = useCallback(async () => {
    if (!app.project) return;
    try {
      setSchema(await api.getAutocompleteSchema());
    } catch {
      setSchema(null);
    }
  }, [app.project]);
  useEffect(() => void loadSchema(), [loadSchema]);

  const openInEditor = useCallback(
    (sql: string, title?: string) => {
      const id = newId();
      setTabs((t) => [...t, { id, title: title ?? `Query ${t.length + 1}`, sql }]);
      setActiveId(id);
      setMode("editor");
    },
    [setTabs, setActiveId, setMode],
  );

  useEffect(() => {
    const intent = app.takeIntent("sql");
    if (intent) openInEditor(intent.sql, intent.title);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return (
    <ModuleLayout
      module={MODULE_BY_ID.sql}
      requireProject
      projectWhat="SQL Studio"
      actions={
        <Segmented
          value={mode}
          onChange={setMode}
          options={[
            { value: "editor", label: <span className="flex items-center gap-1.5"><SquareTerminal className="size-3.5" /> SQL Editor</span> },
            { value: "visual", label: <span className="flex items-center gap-1.5"><Workflow className="size-3.5" /> Visual Query Builder</span> },
          ]}
        />
      }
    >
      {mode === "editor" ? (
        <SqlEditor
          schema={schema}
          onRefreshSchema={() => void loadSchema()}
          tabs={tabs}
          setTabs={setTabs}
          activeId={tabs.some((t) => t.id === activeId) ? activeId : (tabs[0]?.id ?? "")}
          setActiveId={setActiveId}
        />
      ) : (
        <VisualBuilder schema={schema} onOpenInEditor={(sql) => openInEditor(sql, "Visual query")} />
      )}
    </ModuleLayout>
  );
}

// ============================================================================
// SQL editor
// ============================================================================

function SqlEditor({
  schema,
  onRefreshSchema,
  tabs,
  setTabs,
  activeId,
  setActiveId,
}: {
  schema: AutocompleteSchema | null;
  onRefreshSchema: () => void;
  tabs: QueryTab[];
  setTabs: (fn: (t: QueryTab[]) => QueryTab[]) => void;
  activeId: string;
  setActiveId: (id: string) => void;
}) {
  const app = useApp();
  const action = useAction();
  const exportAction = useAction();
  const editorRef = useRef<CodeEditorHandle>(null);
  const [results, setResults] = useState<Record<string, SqlQueryResult>>({});
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [showSchema, setShowSchema] = usePersistentState("azimuth.sql.schemaOpen", true);
  const [showHistory, setShowHistory] = useState(false);
  const [maxRows, setMaxRows] = usePersistentState("azimuth.sql.maxRows", 10000);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [editorHeight, setEditorHeight] = usePersistentState("azimuth.sql.editorHeight", 260);
  const [exportOpen, setExportOpen] = useState(false);
  const exportMenuRef = useDismiss<HTMLDivElement>(exportOpen, () => setExportOpen(false));

  const active = tabs.find((t) => t.id === activeId) ?? tabs[0];
  const result = active ? results[active.id] : undefined;
  const error = active ? errors[active.id] : undefined;

  const updateSql = (sql: string) => setTabs((ts) => ts.map((t) => (t.id === activeId ? { ...t, sql } : t)));

  const run = useCallback(async () => {
    if (!active) return;
    const sel = editorRef.current?.getSelection().trim();
    const sql = sel || active.sql;
    if (!sql.trim()) return;
    const id = active.id;
    setErrors((e) => ({ ...e, [id]: "" }));
    const r = await action.run("run", () => api.executeSql(sql, toInt(maxRows, 10000, 1)));
    if (r) {
      setResults((m) => ({ ...m, [id]: r }));
      if (/^\s*(create|drop|alter)/i.test(sql)) onRefreshSchema();
    }
  }, [active, action.run, maxRows, onRefreshSchema]);

  useEffect(() => {
    if (action.error && active) setErrors((e) => ({ ...e, [active.id]: action.error! }));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [action.error]);

  const addTab = () => {
    const id = newId();
    setTabs((t) => [...t, { id, title: `Query ${t.length + 1}`, sql: "" }]);
    setActiveId(id);
  };
  const closeTab = (id: string) => {
    setTabs((t) => {
      const next = t.filter((x) => x.id !== id);
      const fallback = next.length ? next : [{ id: newId(), title: "Query 1", sql: "" }];
      if (id === activeId) setActiveId(fallback[Math.max(0, t.findIndex((x) => x.id === id) - 1)]?.id ?? fallback[0]!.id);
      return fallback;
    });
  };

  const doExport = async (format: SqlExportFormat) => {
    setExportOpen(false);
    if (!result) return;
    const path = await pickSavePath({
      title: `Export result as ${format.toUpperCase()}`,
      defaultPath: `${(active?.title ?? "query").replace(/[^\w-]+/g, "_")}.${format}`,
      filters: [{ name: format.toUpperCase(), extensions: [format] }],
    });
    if (!path) return;
    const r = await exportAction.run("export", () => api.exportSqlResult(result.sql, withExtension(path, format), format));
    if (r) app.notify(`Exported ${formatNumber(r.rows_written)} rows → ${r.path} (${formatBytes(r.bytes)})`);
  };

  // Drag-resize between editor and results.
  const startResize = (e: React.MouseEvent) => {
    const startY = e.clientY;
    const startH = editorHeight;
    const onMove = (ev: MouseEvent) => setEditorHeight(Math.max(120, Math.min(window.innerHeight - 260, startH + ev.clientY - startY)));
    const onUp = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  return (
    <div className="flex h-full min-h-0">
      {showSchema && (
        <SchemaSidebar
          schema={schema}
          onRefresh={onRefreshSchema}
          onInsert={(t) => editorRef.current?.insert(t)}
          onClose={() => setShowSchema(false)}
        />
      )}
      <div className="flex min-w-0 flex-1 flex-col">
        {/* Tabs */}
        <div className="flex h-9 shrink-0 items-stretch border-b border-line bg-panel">
          {!showSchema && (
            <button type="button" onClick={() => setShowSchema(true)} className="flex w-9 items-center justify-center border-r border-line text-faint hover:text-fg" title="Show schema">
              <PanelLeftOpen className="size-4" />
            </button>
          )}
          <div className="flex min-w-0 flex-1 overflow-x-auto">
            {tabs.map((t) => (
              <div
                key={t.id}
                onClick={() => setActiveId(t.id)}
                onDoubleClick={() => setRenaming(t.id)}
                className={cn(
                  "group flex max-w-[200px] shrink-0 cursor-default items-center gap-1.5 border-r border-line px-3 text-[12px]",
                  t.id === activeId ? "bg-bg font-medium text-fg" : "text-muted hover:bg-hover/60",
                )}
                title="Double-click to rename"
              >
                <SquareTerminal className={cn("size-3.5 shrink-0", t.id === activeId ? "text-accent" : "text-faint")} />
                {renaming === t.id ? (
                  <input
                    autoFocus
                    defaultValue={t.title}
                    className="w-28 rounded border border-accent bg-panel px-1 text-[12px] outline-none"
                    onBlur={(e) => {
                      const v = e.target.value.trim();
                      if (v) setTabs((ts) => ts.map((x) => (x.id === t.id ? { ...x, title: v } : x)));
                      setRenaming(null);
                    }}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") (e.target as HTMLInputElement).blur();
                      if (e.key === "Escape") setRenaming(null);
                    }}
                  />
                ) : (
                  <span className="truncate">{t.title}</span>
                )}
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    closeTab(t.id);
                  }}
                  className="flex size-4 items-center justify-center rounded text-faint opacity-0 group-hover:opacity-100 hover:bg-hover hover:text-fg"
                  aria-label={`Close ${t.title}`}
                >
                  <X className="size-3" />
                </button>
              </div>
            ))}
            <button type="button" onClick={addTab} className="flex w-9 shrink-0 items-center justify-center text-faint hover:text-fg" title="New query tab" aria-label="New query tab">
              <Plus className="size-4" />
            </button>
          </div>
          <div className="flex shrink-0 items-center gap-1.5 border-l border-line px-2">
            <Select value={maxRows} onChange={(e) => setMaxRows(Number(e.target.value))} className="h-7 w-[118px]" aria-label="Max rows" title="Maximum rows returned">
              {MAX_ROWS.map((n) => (
                <option key={n} value={n}>
                  max {formatNumber(n)}
                </option>
              ))}
            </Select>
            <Button size="sm" variant={showHistory ? "secondary" : "ghost"} onClick={() => setShowHistory((s) => !s)}>
              <History className="size-3.5" /> History
            </Button>
            <Button size="sm" variant="primary" onClick={() => void run()} disabled={action.isBusy("run")} title={`Run (${modKey}+Enter)`}>
              {action.isBusy("run") ? <Spinner /> : <Play className="size-3.5" />} Run
              <span className="text-[10.5px] opacity-70">{modKey}↵</span>
            </Button>
          </div>
        </div>

        <div className="flex min-h-0 flex-1">
          <div className="flex min-w-0 flex-1 flex-col">
            <div style={{ height: editorHeight }} className="shrink-0">
              {active && (
                <CodeEditor
                  ref={editorRef}
                  key={active.id}
                  value={active.sql}
                  onChange={updateSql}
                  language="sql"
                  isDark={app.isDark}
                  schema={schema}
                  onRun={() => void run()}
                />
              )}
            </div>
            <div onMouseDown={startResize} className="h-1.5 shrink-0 cursor-row-resize border-y border-line bg-subtle hover:bg-accent/30" role="separator" aria-orientation="horizontal" />

            {/* Result header */}
            <div className="flex shrink-0 flex-wrap items-center gap-3 border-b border-line bg-panel px-3 py-1.5 text-[12px] text-muted">
              {result ? (
                <>
                  <Badge tone="accent">{result.statement_kind}</Badge>
                  <span>
                    <b className="text-fg">{formatNumber(result.row_count)}</b> rows · {result.columns.length} columns
                  </span>
                  {result.affected_rows != null && <span>{formatNumber(result.affected_rows)} affected</span>}
                  <span className="text-faint">{result.duration_ms} ms</span>
                  {result.truncated && (
                    <Badge tone="warn" title="Increase the max rows limit or export to get every row">
                      <TriangleAlert className="size-3" /> truncated at {formatNumber(maxRows)}
                    </Badge>
                  )}
                  <div className="relative ml-auto" ref={exportMenuRef}>
                    <Button size="sm" onClick={() => setExportOpen((o) => !o)} disabled={exportAction.isBusy()}>
                      {exportAction.isBusy() ? <Spinner /> : <FileDown className="size-3.5" />} Export <ChevronDown className="size-3" />
                    </Button>
                    {exportOpen && (
                      <div className="animate-pop-in absolute top-8 right-0 z-30 w-40 rounded-lg border border-line bg-elevated p-1 shadow-pop">
                        {(["csv", "xlsx", "parquet", "json"] as SqlExportFormat[]).map((f) => (
                          <button key={f} type="button" onClick={() => void doExport(f)} className="flex w-full items-center rounded px-2.5 py-1.5 text-left text-[12.5px] hover:bg-hover">
                            {f === "xlsx" ? "Excel (.xlsx)" : f.toUpperCase()}
                          </button>
                        ))}
                      </div>
                    )}
                  </div>
                </>
              ) : (
                <span>Run a query to see results.</span>
              )}
            </div>
            {error && <Banner className="mx-3 mt-2" onClose={() => active && setErrors((e) => ({ ...e, [active.id]: "" }))}>{error}</Banner>}
            {exportAction.error && <Banner className="mx-3 mt-2" onClose={() => exportAction.setError(null)}>{exportAction.error}</Banner>}
            <div className="relative min-h-0 flex-1">
              {result ? (
                <DataGrid
                  className="absolute inset-0"
                  columns={result.columns.map((c) => ({ name: c.name, type: c.data_type }))}
                  rows={result.rows}
                  emptyMessage={result.columns.length ? "Query returned no rows" : "Statement executed"}
                />
              ) : (
                <EmptyState icon={Database} title="No results yet">
                  Write SQL against your DuckDB project and press <b>{modKey} + Enter</b>. Select part of the text to run only the selection.
                </EmptyState>
              )}
            </div>
          </div>
          {showHistory && (
            <HistoryPanel
              onClose={() => setShowHistory(false)}
              onLoad={(sql) => {
                updateSql(sql);
              }}
            />
          )}
        </div>
      </div>
    </div>
  );
}

function SchemaSidebar({
  schema,
  onRefresh,
  onInsert,
  onClose,
}: {
  schema: AutocompleteSchema | null;
  onRefresh: () => void;
  onInsert: (text: string) => void;
  onClose: () => void;
}) {
  const [q, setQ] = useState("");
  const [open, setOpen] = useState<Set<string>>(new Set());
  const [showInternal, setShowInternal] = useState(false);
  const tables = (schema?.tables ?? []).filter(
    (t) => (showInternal || !t.internal) && (t.name.toLowerCase().includes(q.toLowerCase()) || t.columns.some((c) => c.name.toLowerCase().includes(q.toLowerCase()))),
  );
  return (
    <aside className="flex w-[240px] shrink-0 flex-col border-r border-line bg-panel">
      <div className="flex h-9 items-center gap-1 border-b border-line px-2">
        <span className="flex-1 pl-1 text-[12px] font-medium">Schema</span>
        <Button size="icon" variant="ghost" onClick={onRefresh} title="Refresh schema" aria-label="Refresh schema">
          <RefreshCw className="size-3.5" />
        </Button>
        <Button size="icon" variant="ghost" onClick={onClose} title="Hide schema" aria-label="Hide schema">
          <PanelLeftClose className="size-3.5" />
        </Button>
      </div>
      <div className="relative border-b border-line p-2">
        <Search className="absolute top-1/2 left-4.5 size-3.5 -translate-y-1/2 text-faint" />
        <Input value={q} onChange={(e) => setQ(e.target.value)} placeholder="Filter tables & columns" className="w-full pl-8" />
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto py-1">
        {tables.map((t) => {
          const isOpen = open.has(t.name) || q.length > 1;
          return (
            <div key={t.name}>
              <div className="group flex items-center gap-1 px-1.5">
                <button
                  type="button"
                  onClick={() =>
                    setOpen((s) => {
                      const n = new Set(s);
                      if (n.has(t.name)) n.delete(t.name);
                      else n.add(t.name);
                      return n;
                    })
                  }
                  className="flex size-5 items-center justify-center text-faint"
                  aria-label={isOpen ? "Collapse" : "Expand"}
                >
                  {isOpen ? <ChevronDown className="size-3.5" /> : <ChevronRight className="size-3.5" />}
                </button>
                <button
                  type="button"
                  onClick={() => onInsert(quoteIdent(t.name))}
                  className="flex min-w-0 flex-1 items-center gap-1.5 rounded px-1 py-1 text-left hover:bg-hover"
                  title={`Insert ${t.name}`}
                >
                  <Table2 className={cn("size-3.5 shrink-0", t.internal ? "text-faint" : "text-accent")} />
                  <span className="truncate font-mono text-[11.5px]">{t.name}</span>
                  <span className="ml-auto text-[10px] text-faint">{t.columns.length}</span>
                </button>
              </div>
              {isOpen &&
                t.columns
                  .filter((c) => q.length < 2 || t.name.toLowerCase().includes(q.toLowerCase()) || c.name.toLowerCase().includes(q.toLowerCase()))
                  .map((c) => (
                    <button
                      key={c.name}
                      type="button"
                      onClick={() => onInsert(quoteIdent(c.name))}
                      className="flex w-full items-center gap-1.5 py-0.5 pr-2 pl-9 text-left hover:bg-hover"
                      title={`Insert ${c.name}`}
                    >
                      <Columns3 className="size-3 shrink-0 text-faint" />
                      <span className="truncate font-mono text-[11px]">{c.name}</span>
                      <span className="ml-auto shrink-0 font-mono text-[9.5px] text-faint">{c.data_type.toLowerCase()}</span>
                    </button>
                  ))}
            </div>
          );
        })}
        {schema && tables.length === 0 && <div className="px-3 py-4 text-center text-[11.5px] text-faint">No tables.</div>}
        {!schema && <div className="px-3 py-4 text-center text-[11.5px] text-faint">Schema unavailable.</div>}
      </div>
      <div className="border-t border-line px-3 py-2">
        <Toggle checked={showInternal} onChange={setShowInternal} label={<span className="text-[11.5px]">Show internal tables</span>} />
      </div>
    </aside>
  );
}

function HistoryPanel({ onClose, onLoad }: { onClose: () => void; onLoad: (sql: string) => void }) {
  const action = useAction();
  const [items, setItems] = useState<QueryHistoryEntry[]>([]);
  const [q, setQ] = useState("");
  const load = useCallback(async () => {
    const r = await action.run("load", () => api.listQueryHistory(200));
    if (r) setItems(r);
  }, [action.run]);
  useEffect(() => void load(), [load]);
  const filtered = items.filter((h) => h.sql_text.toLowerCase().includes(q.toLowerCase()));
  return (
    <aside className="flex w-[300px] shrink-0 flex-col border-l border-line bg-panel">
      <div className="flex h-9 items-center gap-1 border-b border-line px-2">
        <History className="size-3.5 text-accent" />
        <span className="flex-1 text-[12px] font-medium">Query history</span>
        <Button size="icon" variant="ghost" onClick={() => void load()} aria-label="Refresh history">
          {action.isBusy("load") ? <Spinner /> : <RefreshCw className="size-3.5" />}
        </Button>
        <ConfirmButton
          size="icon"
          title="Clear history"
          onConfirm={() => void action.run("clear", () => api.clearQueryHistory()).then(() => setItems([]))}
        >
          <Trash2 className="size-3.5" />
        </ConfirmButton>
        <Button size="icon" variant="ghost" onClick={onClose} aria-label="Close history">
          <X className="size-3.5" />
        </Button>
      </div>
      <div className="border-b border-line p-2">
        <Input value={q} onChange={(e) => setQ(e.target.value)} placeholder="Search history" className="w-full" />
      </div>
      {action.error && <Banner className="m-2">{action.error}</Banner>}
      <div className="min-h-0 flex-1 overflow-y-auto">
        {filtered.map((h) => (
          <button key={h.id} type="button" onClick={() => onLoad(h.sql_text)} className="flex w-full flex-col gap-1 border-b border-line px-3 py-2 text-left hover:bg-hover/60" title="Load into editor">
            <code className="line-clamp-3 font-mono text-[11px] break-all whitespace-pre-wrap">{h.sql_text}</code>
            <span className="flex items-center gap-2 text-[10.5px] text-faint">
              <span className={h.status === "success" || h.status === "ok" ? "text-ok" : h.status === "error" ? "text-danger" : ""}>{h.status}</span>
              {h.row_count != null && <span>{formatNumber(h.row_count)} rows</span>}
              {h.duration_ms != null && <span>{h.duration_ms} ms</span>}
              <span className="ml-auto">{formatRelative(h.executed_at)}</span>
            </span>
            {h.error_msg && <span className="line-clamp-2 text-[10.5px] text-danger">{h.error_msg}</span>}
          </button>
        ))}
        {filtered.length === 0 && !action.isBusy() && <div className="px-3 py-6 text-center text-[12px] text-faint">No history yet.</div>}
      </div>
    </aside>
  );
}

// ============================================================================
// Visual query builder
// ============================================================================

const AGGS: (AggregateFn | "")[] = ["", "COUNT", "SUM", "AVG", "MIN", "MAX", "COUNT_DISTINCT"];
const JOINS: JoinType[] = ["INNER", "LEFT", "RIGHT", "FULL"];
const VOPS: VisualFilterOp[] = ["=", "!=", ">", ">=", "<", "<=", "LIKE", "IN", "IS NULL", "IS NOT NULL"];

const emptySpec = (base = ""): VisualQuerySpec => ({
  base_table: base,
  joins: [],
  select_columns: [],
  filters: [],
  group_by: [],
  order_by: [],
  limit: 1000,
});

/** "table.column" option values. */
const ref = (table: string | null, column: string) => `${table ?? ""}\u0001${column}`;
const unref = (v: string): { table: string | null; column: string } => {
  const [t, c] = v.split("\u0001");
  return { table: t || null, column: c ?? "" };
};

function VisualBuilder({ schema, onOpenInEditor }: { schema: AutocompleteSchema | null; onOpenInEditor: (sql: string) => void }) {
  const app = useApp();
  const action = useAction();
  const [spec, setSpec] = usePersistentState<VisualQuerySpec>("azimuth.sql.visual", emptySpec());
  const [sql, setSql] = useState("");
  const [buildError, setBuildError] = useState<string | null>(null);
  const [result, setResult] = useState<SqlQueryResult | null>(null);

  const tables = useMemo(() => (schema?.tables ?? []).filter((t) => !t.internal), [schema]);
  const colsOf = useCallback((name: string) => tables.find((t) => t.name === name)?.columns ?? [], [tables]);
  const involved = [spec.base_table, ...spec.joins.map((j) => j.table)].filter(Boolean);
  const allCols = involved.flatMap((t) => colsOf(t).map((c) => ({ table: t, column: c.name, type: c.data_type })));
  const multi = involved.length > 1;

  const set = (p: Partial<VisualQuerySpec>) => setSpec((s) => ({ ...s, ...p }));

  // The persisted spec may reference a table from another project (or one
  // that was dropped) — reset it once this project's schema is known.
  useEffect(() => {
    if (!schema) return;
    if (spec.base_table && !tables.some((t) => t.name === spec.base_table)) setSpec(emptySpec());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [schema, tables]);

  // Integer-only limit (Rust `usize`); older persisted specs may hold floats.
  const safeSpec = useMemo<VisualQuerySpec>(
    () => ({ ...spec, limit: spec.limit == null || !Number.isFinite(spec.limit) ? null : toInt(spec.limit, 1, 1) }),
    [spec],
  );

  // Live SQL preview.
  useEffect(() => {
    if (!spec.base_table) {
      setSql("");
      setBuildError(null);
      return;
    }
    let stale = false;
    const t = window.setTimeout(() => {
      api
        .buildVisualQuery(safeSpec)
        .then((s) => {
          if (!stale) {
            setSql(s);
            setBuildError(null);
          }
        })
        .catch((e: Error) => !stale && setBuildError(e.message));
    }, 200);
    return () => {
      stale = true;
      window.clearTimeout(t);
    };
  }, [safeSpec]);

  const run = async () => {
    const r = await action.run("run", () => api.runVisualQuery(safeSpec, 10000));
    if (r) {
      setResult(r.result);
      setSql(r.sql);
    }
  };

  if (tables.length === 0) {
    return (
      <EmptyState icon={Workflow} title="No tables to query" action={<Button onClick={() => app.navigate("parse")}>Import data</Button>}>
        The visual builder lists the tables of your project. Parse or import data first.
      </EmptyState>
    );
  }

  const colSelect = (value: string, onChange: (v: string) => void, label: string, allowEmpty = false) => (
    <Select value={value} onChange={(e) => onChange(e.target.value)} className="h-7 min-w-[160px] font-mono text-[11.5px]" aria-label={label}>
      {allowEmpty && <option value="">—</option>}
      {allCols.map((c) => (
        <option key={ref(c.table, c.column)} value={ref(c.table, c.column)}>
          {multi ? `${c.table}.` : ""}
          {c.column}
        </option>
      ))}
    </Select>
  );
  const tableRef = (t: string | null) => (multi ? t : null);

  return (
    <div className="flex h-full min-h-0">
      <div className="flex w-[480px] shrink-0 flex-col gap-4 overflow-y-auto border-r border-line bg-panel p-4">
        <Field label="Base table">
          <Select value={spec.base_table} onChange={(e) => setSpec(emptySpec(e.target.value))} className="font-mono">
            <option value="">Choose a table…</option>
            {tables.map((t) => (
              <option key={t.name} value={t.name}>
                {t.name}
              </option>
            ))}
          </Select>
        </Field>

        {spec.base_table && (
          <>
            <BuilderSection title="Joins" onAdd={() => set({ joins: [...spec.joins, { join_type: "LEFT", table: tables.find((t) => t.name !== spec.base_table)?.name ?? spec.base_table, left_table: spec.base_table, left_col: colsOf(spec.base_table)[0]?.name ?? "", right_col: "" }] })}>
              {spec.joins.map((j, i) => {
                const upd = (p: Partial<typeof j>) => set({ joins: spec.joins.map((x, k) => (k === i ? { ...x, ...p } : x)) });
                const leftTables = [spec.base_table, ...spec.joins.slice(0, i).map((x) => x.table)];
                return (
                  <div key={i} className="flex flex-col gap-1.5 rounded-md border border-line p-2">
                    <div className="flex items-center gap-1.5">
                      <Select value={j.join_type} onChange={(e) => upd({ join_type: e.target.value as JoinType })} className="h-7 w-[86px]" aria-label="Join type">
                        {JOINS.map((t) => (
                          <option key={t}>{t}</option>
                        ))}
                      </Select>
                      <span className="text-[11px] text-muted">JOIN</span>
                      <Select value={j.table} onChange={(e) => upd({ table: e.target.value, right_col: "" })} className="h-7 flex-1 font-mono text-[11.5px]" aria-label="Join table">
                        {tables.map((t) => (
                          <option key={t.name}>{t.name}</option>
                        ))}
                      </Select>
                      <RemoveBtn onClick={() => set({ joins: spec.joins.filter((_, k) => k !== i) })} />
                    </div>
                    <div className="flex items-center gap-1.5 text-[11px] text-muted">
                      ON
                      <Select
                        value={ref(j.left_table ?? spec.base_table, j.left_col)}
                        onChange={(e) => {
                          const r = unref(e.target.value);
                          upd({ left_table: r.table, left_col: r.column });
                        }}
                        className="h-7 min-w-0 flex-1 font-mono text-[11.5px]"
                        aria-label="Left column"
                      >
                        {leftTables.flatMap((t) =>
                          colsOf(t).map((c) => (
                            <option key={ref(t, c.name)} value={ref(t, c.name)}>
                              {t}.{c.name}
                            </option>
                          )),
                        )}
                      </Select>
                      =
                      <Select value={j.right_col} onChange={(e) => upd({ right_col: e.target.value })} className="h-7 min-w-0 flex-1 font-mono text-[11.5px]" aria-label="Right column">
                        <option value="">—</option>
                        {colsOf(j.table).map((c) => (
                          <option key={c.name} value={c.name}>
                            {j.table}.{c.name}
                          </option>
                        ))}
                      </Select>
                    </div>
                  </div>
                );
              })}
            </BuilderSection>

            <BuilderSection
              title="Columns"
              hint={spec.select_columns.length === 0 ? "All columns (SELECT *)" : undefined}
              onAdd={() => {
                const c = allCols[0];
                if (c) set({ select_columns: [...spec.select_columns, { table: tableRef(c.table), column: c.column, aggregate: null, alias: null }] });
              }}
            >
              {spec.select_columns.map((c, i) => {
                const upd = (p: Partial<typeof c>) => set({ select_columns: spec.select_columns.map((x, k) => (k === i ? { ...x, ...p } : x)) });
                return (
                  <div key={i} className="flex items-center gap-1.5">
                    <Select value={c.aggregate ?? ""} onChange={(e) => upd({ aggregate: (e.target.value || null) as AggregateFn | null })} className="h-7 w-[118px]" aria-label="Aggregate">
                      {AGGS.map((a) => (
                        <option key={a} value={a}>
                          {a ? a.replace("_", " ").toLowerCase() : "value"}
                        </option>
                      ))}
                    </Select>
                    {colSelect(ref(c.table ?? spec.base_table, c.column), (v) => {
                      const r = unref(v);
                      upd({ table: tableRef(r.table), column: r.column });
                    }, "Column")}
                    <Input value={c.alias ?? ""} onChange={(e) => upd({ alias: e.target.value || null })} placeholder="alias" className="h-7 w-24" />
                    <RemoveBtn onClick={() => set({ select_columns: spec.select_columns.filter((_, k) => k !== i) })} />
                  </div>
                );
              })}
            </BuilderSection>

            <BuilderSection
              title="Filters"
              onAdd={() => {
                const c = allCols[0];
                if (c) set({ filters: [...spec.filters, { table: tableRef(c.table), column: c.column, op: "=", value: "", values: [] }] });
              }}
            >
              {spec.filters.map((f, i) => {
                const upd = (p: Partial<typeof f>) => set({ filters: spec.filters.map((x, k) => (k === i ? { ...x, ...p } : x)) });
                const noValue = f.op === "IS NULL" || f.op === "IS NOT NULL";
                return (
                  <div key={i} className="flex items-center gap-1.5">
                    {colSelect(ref(f.table ?? spec.base_table, f.column), (v) => {
                      const r = unref(v);
                      upd({ table: tableRef(r.table), column: r.column });
                    }, "Filter column")}
                    <Select value={f.op} onChange={(e) => upd({ op: e.target.value as VisualFilterOp })} className="h-7 w-[104px]" aria-label="Operator">
                      {VOPS.map((o) => (
                        <option key={o}>{o}</option>
                      ))}
                    </Select>
                    {!noValue &&
                      (f.op === "IN" ? (
                        <ListInput value={f.values} onChange={(values) => upd({ values })} placeholder="a, b, c" mono={false} className="h-7 min-w-0 flex-1" aria-label="IN values" />
                      ) : (
                        <Input value={f.value ?? ""} onChange={(e) => upd({ value: e.target.value })} placeholder={f.op === "LIKE" ? "%text%" : "value"} className="h-7 min-w-0 flex-1" />
                      ))}
                    <RemoveBtn onClick={() => set({ filters: spec.filters.filter((_, k) => k !== i) })} />
                  </div>
                );
              })}
            </BuilderSection>

            <BuilderSection
              title="Group by"
              onAdd={() => {
                const c = allCols[0];
                if (c) set({ group_by: [...spec.group_by, { table: tableRef(c.table), column: c.column }] });
              }}
            >
              {spec.group_by.map((g, i) => (
                <div key={i} className="flex items-center gap-1.5">
                  {colSelect(ref(g.table ?? spec.base_table, g.column), (v) => {
                    const r = unref(v);
                    set({ group_by: spec.group_by.map((x, k) => (k === i ? { table: tableRef(r.table), column: r.column } : x)) });
                  }, "Group column")}
                  <RemoveBtn onClick={() => set({ group_by: spec.group_by.filter((_, k) => k !== i) })} />
                </div>
              ))}
            </BuilderSection>

            <BuilderSection
              title="Order by"
              onAdd={() => {
                const c = allCols[0];
                if (c) set({ order_by: [...spec.order_by, { table: tableRef(c.table), column: c.column, direction: "asc" }] });
              }}
            >
              {spec.order_by.map((o, i) => {
                const upd = (p: Partial<typeof o>) => set({ order_by: spec.order_by.map((x, k) => (k === i ? { ...x, ...p } : x)) });
                return (
                  <div key={i} className="flex items-center gap-1.5">
                    {colSelect(ref(o.table ?? spec.base_table, o.column), (v) => {
                      const r = unref(v);
                      upd({ table: tableRef(r.table), column: r.column });
                    }, "Order column")}
                    <Segmented size="sm" value={o.direction} onChange={(d) => upd({ direction: d })} options={[{ value: "asc", label: "ASC" }, { value: "desc", label: "DESC" }]} />
                    <RemoveBtn onClick={() => set({ order_by: spec.order_by.filter((_, k) => k !== i) })} />
                  </div>
                );
              })}
            </BuilderSection>

            <Field label="Limit">
              <Input type="number" min={1} value={spec.limit ?? ""} step={1} onChange={(e) => set({ limit: e.target.value && Number.isFinite(Number(e.target.value)) ? toInt(e.target.value, 1, 1) : null })} placeholder="no limit" className="w-32" />
            </Field>
          </>
        )}
      </div>

      <div className="flex min-w-0 flex-1 flex-col">
        <div className="flex items-center gap-2 border-b border-line bg-panel px-3 py-2">
          <span className="text-[12px] font-medium">Generated SQL</span>
          <div className="ml-auto flex gap-1.5">
            <Button size="sm" onClick={() => onOpenInEditor(sql)} disabled={!sql}>
              <SquareTerminal className="size-3.5" /> Open SQL in editor
            </Button>
            <Button size="sm" variant="primary" onClick={() => void run()} disabled={!spec.base_table || action.isBusy()}>
              {action.isBusy() ? <Spinner /> : <Play className="size-3.5" />} Run
            </Button>
          </div>
        </div>
        <pre className="selectable max-h-[200px] shrink-0 overflow-auto border-b border-line bg-subtle px-4 py-3 font-mono text-[12px] whitespace-pre-wrap">
          {sql || <span className="text-faint">Pick a base table to start.</span>}
        </pre>
        {buildError && <Banner className="mx-3 mt-2" tone="warn">{buildError}</Banner>}
        {action.error && <Banner className="mx-3 mt-2" onClose={() => action.setError(null)}>{action.error}</Banner>}
        {result && (
          <div className="flex items-center gap-3 border-b border-line px-3 py-1.5 text-[12px] text-muted">
            <span>
              <b className="text-fg">{formatNumber(result.row_count)}</b> rows
            </span>
            <span className="text-faint">{result.duration_ms} ms</span>
            {result.truncated && <Badge tone="warn">truncated</Badge>}
          </div>
        )}
        <div className="relative min-h-0 flex-1">
          {result ? (
            <DataGrid className="absolute inset-0" columns={result.columns.map((c) => ({ name: c.name, type: c.data_type }))} rows={result.rows} />
          ) : (
            <EmptyState icon={Play} title="Build, then run">
              The SQL preview updates as you edit. Run it here or open it in the SQL editor to refine it.
            </EmptyState>
          )}
        </div>
      </div>
    </div>
  );
}

function BuilderSection({ title, hint, onAdd, children }: { title: string; hint?: string; onAdd: () => void; children: React.ReactNode }) {
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-center gap-2">
        <span className="text-[11.5px] font-medium text-muted">{title}</span>
        {hint && <span className="text-[11px] text-faint">{hint}</span>}
        <Button size="sm" variant="ghost" className="ml-auto h-6" onClick={onAdd}>
          <Plus className="size-3.5" /> Add
        </Button>
      </div>
      {children}
    </div>
  );
}

function RemoveBtn({ onClick }: { onClick: () => void }) {
  return (
    <button type="button" onClick={onClick} className="flex size-6 shrink-0 items-center justify-center rounded text-faint hover:bg-danger/10 hover:text-danger" aria-label="Remove">
      <X className="size-3.5" />
    </button>
  );
}
