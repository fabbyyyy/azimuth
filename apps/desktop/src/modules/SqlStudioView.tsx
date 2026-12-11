import {
  Check,
  ChevronDown,
  ChevronRight,
  Columns3,
  Database,
  Download,
  FileDown,
  FileJson,
  FileSpreadsheet,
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
import { useCallback, useEffect, useId, useMemo, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import { CodeEditor, type CodeEditorHandle } from "@/components/CodeEditor";
import { DataGrid } from "@/components/DataGrid";
import { ModuleLayout } from "@/components/ModuleShell";
import { Button, IconButton } from "@/components/ui/Button";
import {
  Badge,
  Banner,
  ConfirmButton,
  EmptyState,
  Field,
  Input,
  ListInput,
  Menu,
  RowActions,
  SectionLabel,
  Segmented,
  SegmentedTabs,
  Select,
  Spinner,
  Splitter,
  Switch,
  useSplitterSize,
} from "@/components/ui/controls";
import { useAction } from "@/hooks/useAction";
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

type Mode = "editor" | "visual";

const newId = () => Math.random().toString(36).slice(2, 10);
const MAX_ROWS = [1000, 10000, 50000, 200000];
const MODE_ID = "sql-mode";

export function SqlStudioView() {
  const [mode, setMode] = usePersistentState<Mode>("azimuth.sql.mode", "editor");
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
      compact
      requireProject
      projectWhat="SQL Studio"
      actions={
        <SegmentedTabs<Mode>
          size="sm"
          idBase={MODE_ID}
          aria-label="Query mode"
          value={mode}
          onChange={setMode}
          tabs={[
            { value: "editor", label: "SQL Editor", icon: SquareTerminal },
            { value: "visual", label: "Visual Query Builder", icon: Workflow },
          ]}
        />
      }
    >
      <div role="tabpanel" id={`${MODE_ID}-panel-${mode}`} aria-labelledby={`${MODE_ID}-tab-${mode}`} className="h-full min-h-0">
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
      </div>
    </ModuleLayout>
  );
}

// ============================================================================
// SQL editor
// ============================================================================

const EXPORT_FORMATS: { format: SqlExportFormat; label: string; icon: typeof FileDown }[] = [
  { format: "csv", label: "CSV", icon: FileDown },
  { format: "xlsx", label: "Excel (.xlsx)", icon: FileSpreadsheet },
  { format: "parquet", label: "Parquet", icon: Columns3 },
  { format: "json", label: "JSON", icon: FileJson },
];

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
  const tabListRef = useRef<HTMLDivElement>(null);
  const [results, setResults] = useState<Record<string, SqlQueryResult>>({});
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [showSchema, setShowSchema] = usePersistentState("azimuth.sql.schemaOpen", true);
  const [showHistory, setShowHistory] = useState(false);
  const [maxRows, setMaxRows] = usePersistentState("azimuth.sql.maxRows", 10000);
  const [renaming, setRenaming] = useState<string | null>(null);
  const maxEditor = Math.max(160, (typeof window === "undefined" ? 900 : window.innerHeight) - 260);
  const [editorHeight, setEditorHeight] = useSplitterSize("azimuth.sql.editorHeight", 260, 120, maxEditor);
  const [schemaW, setSchemaW] = useSplitterSize("azimuth.sql.schemaW", 240, 180, 420);
  const [historyW, setHistoryW] = useSplitterSize("azimuth.sql.historyW", 300, 220, 520);
  const tabsId = useId();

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

  const focusTab = (id: string) =>
    requestAnimationFrame(() => tabListRef.current?.querySelector<HTMLElement>(`[data-tab-id="${CSS.escape(id)}"]`)?.focus());

  const onTabKeyDown = (e: ReactKeyboardEvent<HTMLDivElement>, t: QueryTab) => {
    if (renaming === t.id) return;
    const i = tabs.findIndex((x) => x.id === t.id);
    let target: QueryTab | undefined;
    if (e.key === "ArrowRight") target = tabs[(i + 1) % tabs.length];
    else if (e.key === "ArrowLeft") target = tabs[(i - 1 + tabs.length) % tabs.length];
    else if (e.key === "Home") target = tabs[0];
    else if (e.key === "End") target = tabs[tabs.length - 1];
    else if (e.key === "F2") {
      e.preventDefault();
      setRenaming(t.id);
      return;
    } else if (e.key === "Delete") {
      e.preventDefault();
      closeTab(t.id);
      return;
    }
    if (!target) return;
    e.preventDefault();
    setActiveId(target.id);
    focusTab(target.id);
  };

  const doExport = async (format: SqlExportFormat) => {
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

  return (
    <div className="flex h-full min-h-0">
      {showSchema && (
        <>
          <SchemaSidebar
            width={schemaW}
            schema={schema}
            onRefresh={onRefreshSchema}
            onInsert={(t) => editorRef.current?.insert(t)}
            onClose={() => setShowSchema(false)}
          />
          <Splitter orientation="vertical" value={schemaW} onChange={setSchemaW} min={180} max={420} aria-label="Resize schema panel" />
        </>
      )}
      <div className="flex min-w-0 flex-1 flex-col">
        {/* Query tabs */}
        <div className="flex h-9 shrink-0 items-stretch border-b border-line-subtle bg-panel">
          {!showSchema && (
            <button
              type="button"
              onClick={() => setShowSchema(true)}
              className="flex w-9 shrink-0 items-center justify-center border-r border-line-subtle text-faint transition-colors duration-[120ms] hover:text-fg"
              title="Show schema"
              aria-label="Show schema"
            >
              <PanelLeftOpen className="size-4" />
            </button>
          )}
          <div className="flex min-w-0 flex-1 overflow-x-auto">
            <div ref={tabListRef} role="tablist" aria-label="Query tabs" className="flex min-w-0">
              {tabs.map((t) => {
                const selected = t.id === activeId;
                return (
                  <div
                    key={t.id}
                    role="tab"
                    id={`${tabsId}-tab-${t.id}`}
                    data-tab-id={t.id}
                    aria-selected={selected}
                    aria-controls={`${tabsId}-panel`}
                    tabIndex={selected ? 0 : -1}
                    onClick={() => setActiveId(t.id)}
                    onDoubleClick={() => setRenaming(t.id)}
                    onKeyDown={(e) => onTabKeyDown(e, t)}
                    className={cn(
                      "group relative flex max-w-[220px] shrink-0 cursor-default items-center gap-1.5 border-r border-line-subtle pr-1.5 pl-3 text-[12px] outline-none transition-colors duration-[120ms] focus-visible:ring-2 focus-visible:ring-accent/40 focus-visible:ring-inset",
                      selected
                        ? "bg-bg font-medium text-fg after:absolute after:inset-x-0 after:top-0 after:h-[2px] after:bg-accent"
                        : "text-muted hover:bg-hover",
                    )}
                    title="Double-click or F2 to rename"
                  >
                    <SquareTerminal aria-hidden className={cn("size-3.5 shrink-0", selected ? "text-accent" : "text-faint")} />
                    {renaming === t.id ? (
                      <input
                        autoFocus
                        defaultValue={t.title}
                        aria-label="Tab name"
                        className="w-28 rounded border border-accent bg-panel px-1 text-[12px] outline-none"
                        onClick={(e) => e.stopPropagation()}
                        onBlur={(e) => {
                          const v = e.target.value.trim();
                          if (v) setTabs((ts) => ts.map((x) => (x.id === t.id ? { ...x, title: v } : x)));
                          setRenaming(null);
                          focusTab(t.id);
                        }}
                        onKeyDown={(e) => {
                          e.stopPropagation();
                          if (e.key === "Enter") (e.target as HTMLInputElement).blur();
                          if (e.key === "Escape") {
                            setRenaming(null);
                            focusTab(t.id);
                          }
                        }}
                      />
                    ) : (
                      <span className="truncate">{t.title}</span>
                    )}
                    <RowActions className={cn(selected && "opacity-100")}>
                      <button
                        type="button"
                        tabIndex={selected ? 0 : -1}
                        onClick={(e) => {
                          e.stopPropagation();
                          closeTab(t.id);
                        }}
                        className="flex size-5 items-center justify-center rounded-[var(--radius-chip)] text-faint transition-colors duration-[120ms] hover:bg-hover hover:text-fg"
                        aria-label={`Close ${t.title}`}
                        title="Close tab (Delete)"
                      >
                        <X className="size-3" />
                      </button>
                    </RowActions>
                  </div>
                );
              })}
            </div>
            <button
              type="button"
              onClick={addTab}
              className="flex w-9 shrink-0 items-center justify-center text-faint transition-colors duration-[120ms] hover:text-fg"
              title="New query tab"
              aria-label="New query tab"
            >
              <Plus className="size-4" />
            </button>
          </div>
          <div className="flex shrink-0 items-center gap-1.5 border-l border-line-subtle px-2">
            <Select
              value={maxRows}
              onChange={(e) => setMaxRows(Number(e.target.value))}
              className="h-7 w-[118px]"
              aria-label="Max rows"
              title="Maximum rows returned"
            >
              {MAX_ROWS.map((n) => (
                <option key={n} value={n}>
                  max {formatNumber(n)}
                </option>
              ))}
            </Select>
            <Button size="sm" variant={showHistory ? "secondary" : "ghost"} aria-pressed={showHistory} onClick={() => setShowHistory((s) => !s)}>
              <History className="size-3.5" /> History
            </Button>
            <Button size="sm" variant="primary" onClick={() => void run()} disabled={action.isBusy("run")} title={`Run (${modKey}+Enter)`}>
              {action.isBusy("run") ? <Spinner /> : <Play className="size-3.5" />} Run
              <span className="text-[10.5px] opacity-70">{modKey}↵</span>
            </Button>
          </div>
        </div>

        <div className="flex min-h-0 flex-1">
          <div
            role="tabpanel"
            id={`${tabsId}-panel`}
            aria-labelledby={active ? `${tabsId}-tab-${active.id}` : undefined}
            className="flex min-w-0 flex-1 flex-col"
          >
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
            <Splitter
              orientation="horizontal"
              value={editorHeight}
              onChange={setEditorHeight}
              min={120}
              max={maxEditor}
              aria-label="Resize editor"
            />

            {/* Result header */}
            <div className="flex min-h-9 shrink-0 flex-wrap items-center gap-3 border-b border-line-subtle bg-panel px-3 py-1 text-[12px] text-muted">
              {result ? (
                <>
                  <Badge tone="accent">{result.statement_kind}</Badge>
                  <span className="tabular-nums">
                    <span className="font-medium text-fg">{formatNumber(result.row_count)}</span> rows ·{" "}
                    <span className="font-medium text-fg">{result.columns.length}</span> columns
                  </span>
                  {result.affected_rows != null && (
                    <span className="tabular-nums">
                      <span className="font-medium text-fg">{formatNumber(result.affected_rows)}</span> affected
                    </span>
                  )}
                  <span className="text-faint tabular-nums">{result.duration_ms} ms</span>
                  {result.truncated && (
                    <Badge tone="warn" title="Increase the max rows limit or export to get every row">
                      <TriangleAlert className="size-3" /> truncated at {formatNumber(maxRows)}
                    </Badge>
                  )}
                  <Menu
                    align="end"
                    className="ml-auto"
                    trigger={(p) => (
                      <Button size="sm" {...p} disabled={exportAction.isBusy()}>
                        {exportAction.isBusy() ? <Spinner /> : <Download className="size-3.5" />} Export
                        <ChevronDown aria-hidden className="size-3 text-faint" />
                      </Button>
                    )}
                    items={EXPORT_FORMATS.map((f) => ({ label: f.label, icon: f.icon, onSelect: () => void doExport(f.format) }))}
                  />
                </>
              ) : (
                <span>Run a query to see results.</span>
              )}
            </div>
            {error && (
              <Banner className="mx-3 mt-2" onClose={() => active && setErrors((e) => ({ ...e, [active.id]: "" }))}>
                {error}
              </Banner>
            )}
            {exportAction.error && (
              <Banner className="mx-3 mt-2" onClose={() => exportAction.setError(null)}>
                {exportAction.error}
              </Banner>
            )}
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
            <>
              <Splitter
                orientation="vertical"
                reverse
                value={historyW}
                onChange={setHistoryW}
                min={220}
                max={520}
                aria-label="Resize history panel"
              />
              <HistoryPanel
                width={historyW}
                onClose={() => setShowHistory(false)}
                onLoad={(sql) => {
                  updateSql(sql);
                }}
              />
            </>
          )}
        </div>
      </div>
    </div>
  );
}

function SchemaSidebar({
  width,
  schema,
  onRefresh,
  onInsert,
  onClose,
}: {
  width: number;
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
  const toggle = (name: string) =>
    setOpen((s) => {
      const n = new Set(s);
      if (n.has(name)) n.delete(name);
      else n.add(name);
      return n;
    });
  return (
    <aside style={{ width }} className="flex shrink-0 flex-col bg-panel">
      <div className="flex h-9 items-center gap-0.5 border-b border-line-subtle px-2">
        <span className="flex-1 pl-1 text-[12px] font-medium">Schema</span>
        <IconButton label="Refresh schema" onClick={onRefresh}>
          <RefreshCw className="size-3.5" />
        </IconButton>
        <IconButton label="Hide schema" onClick={onClose}>
          <PanelLeftClose className="size-3.5" />
        </IconButton>
      </div>
      <div className="relative border-b border-line-subtle p-2">
        <Search aria-hidden className="absolute top-1/2 left-4.5 size-3.5 -translate-y-1/2 text-faint" />
        <Input value={q} onChange={(e) => setQ(e.target.value)} placeholder="Filter tables & columns" aria-label="Filter tables and columns" className="w-full pl-8" />
      </div>
      <div role="tree" aria-label="Database schema" className="min-h-0 flex-1 overflow-y-auto py-1">
        {tables.map((t) => {
          const isOpen = open.has(t.name) || q.length > 1;
          return (
            <div key={t.name} role="treeitem" aria-expanded={isOpen} aria-level={1} aria-label={t.name}>
              <div className="flex items-center gap-0.5 px-1.5">
                <button
                  type="button"
                  tabIndex={-1}
                  onClick={() => toggle(t.name)}
                  className="flex size-5 shrink-0 items-center justify-center rounded-[var(--radius-chip)] text-faint hover:text-fg"
                  aria-label={isOpen ? `Collapse ${t.name}` : `Expand ${t.name}`}
                >
                  <ChevronRight className={cn("size-3.5 transition-transform duration-[160ms]", isOpen && "rotate-90")} />
                </button>
                <button
                  type="button"
                  onClick={() => onInsert(quoteIdent(t.name))}
                  onKeyDown={(e) => {
                    if (e.key === "ArrowRight" && !isOpen) {
                      e.preventDefault();
                      toggle(t.name);
                    } else if (e.key === "ArrowLeft" && isOpen) {
                      e.preventDefault();
                      toggle(t.name);
                    }
                  }}
                  className="flex h-6 min-w-0 flex-1 items-center gap-1.5 rounded-[var(--radius-chip)] px-1 text-left transition-colors duration-[120ms] hover:bg-hover"
                  title={`Insert ${t.name}`}
                >
                  <Table2 aria-hidden className={cn("size-3.5 shrink-0", t.internal ? "text-faint" : "text-accent")} />
                  <span className="truncate font-mono text-[11.5px]">{t.name}</span>
                  <span className="ml-auto shrink-0 pl-1 text-right text-[10.5px] text-muted tabular-nums">{t.columns.length}</span>
                </button>
              </div>
              {isOpen && (
                <div role="group">
                  {t.columns
                    .filter((c) => q.length < 2 || t.name.toLowerCase().includes(q.toLowerCase()) || c.name.toLowerCase().includes(q.toLowerCase()))
                    .map((c) => (
                      <button
                        key={c.name}
                        type="button"
                        role="treeitem"
                        aria-level={2}
                        onClick={() => onInsert(quoteIdent(c.name))}
                        className="flex h-6 w-full items-center gap-1.5 pr-2 pl-9 text-left transition-colors duration-[120ms] hover:bg-hover"
                        title={`Insert ${c.name}`}
                      >
                        <Columns3 aria-hidden className="size-3 shrink-0 text-faint" />
                        <span className="truncate font-mono text-[11px]">{c.name}</span>
                        <span className="ml-auto shrink-0 pl-1 font-mono text-[10.5px] text-muted">{c.data_type.toLowerCase()}</span>
                      </button>
                    ))}
                </div>
              )}
            </div>
          );
        })}
        {schema && tables.length === 0 && <div className="px-3 py-4 text-center text-[11.5px] text-faint">No tables.</div>}
        {!schema && <div className="px-3 py-4 text-center text-[11.5px] text-faint">Schema unavailable.</div>}
      </div>
      <div className="border-t border-line-subtle px-3 py-2">
        <Switch checked={showInternal} onChange={setShowInternal} label={<span className="text-[11.5px]">Show internal tables</span>} />
      </div>
    </aside>
  );
}

function HistoryPanel({ width, onClose, onLoad }: { width: number; onClose: () => void; onLoad: (sql: string) => void }) {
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
    <aside style={{ width }} className="flex shrink-0 flex-col bg-panel">
      <div className="flex h-9 items-center gap-0.5 border-b border-line-subtle px-2">
        <History aria-hidden className="size-3.5 text-accent" />
        <span className="flex-1 pl-1 text-[12px] font-medium">Query history</span>
        <IconButton label="Refresh history" onClick={() => void load()}>
          {action.isBusy("load") ? <Spinner /> : <RefreshCw className="size-3.5" />}
        </IconButton>
        <ConfirmButton
          size="icon"
          title="Clear history"
          onConfirm={() => void action.run("clear", () => api.clearQueryHistory()).then(() => setItems([]))}
        >
          <Trash2 className="size-3.5" />
        </ConfirmButton>
        <IconButton label="Close history" onClick={onClose}>
          <X className="size-3.5" />
        </IconButton>
      </div>
      <div className="border-b border-line-subtle p-2">
        <Input value={q} onChange={(e) => setQ(e.target.value)} placeholder="Search history" aria-label="Search history" className="w-full" />
      </div>
      {action.error && <Banner className="m-2">{action.error}</Banner>}
      <div className="min-h-0 flex-1 overflow-y-auto">
        {filtered.map((h) => {
          const ok = h.status === "success" || h.status === "ok";
          const failed = h.status === "error";
          return (
            <button
              key={h.id}
              type="button"
              onClick={() => onLoad(h.sql_text)}
              className="flex w-full flex-col gap-1 border-b border-line-subtle px-3 py-2 text-left transition-colors duration-[120ms] hover:bg-hover"
              title="Load into editor"
            >
              <code className="line-clamp-3 font-mono text-[11px] break-all whitespace-pre-wrap">{h.sql_text}</code>
              <span className="flex items-center gap-2 text-[10.5px] text-faint tabular-nums">
                <span className={cn("inline-flex items-center gap-0.5 font-medium", ok ? "text-ok" : failed ? "text-danger" : "text-muted")}>
                  {ok ? <Check aria-hidden className="size-3" /> : failed ? <X aria-hidden className="size-3" /> : null}
                  {h.status}
                </span>
                {h.row_count != null && <span>{formatNumber(h.row_count)} rows</span>}
                {h.duration_ms != null && <span>{h.duration_ms} ms</span>}
                <span className="ml-auto">{formatRelative(h.executed_at)}</span>
              </span>
              {h.error_msg && <span className="line-clamp-2 text-[10.5px] text-danger">{h.error_msg}</span>}
            </button>
          );
        })}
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
  const [panelW, setPanelW] = useSplitterSize("azimuth.sql.visualW", 480, 360, 720);
  const [showSql, setShowSql] = usePersistentState("azimuth.sql.visualSqlOpen", true);
  const sqlId = useId();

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
      <div style={{ width: panelW }} className="flex shrink-0 flex-col gap-3 overflow-y-auto bg-panel p-4">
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
                  <div key={i} className="flex flex-col gap-1.5 rounded-md bg-surface p-2 shadow-control">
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

            <section className="flex items-center gap-3 rounded-md bg-subtle px-3 py-2.5">
              <SectionLabel className="flex-1">Limit</SectionLabel>
              <Input
                type="number"
                min={1}
                value={spec.limit ?? ""}
                step={1}
                onChange={(e) => set({ limit: e.target.value && Number.isFinite(Number(e.target.value)) ? toInt(e.target.value, 1, 1) : null })}
                placeholder="no limit"
                aria-label="Row limit"
                className="h-7 w-32"
              />
            </section>
          </>
        )}
      </div>

      <Splitter orientation="vertical" value={panelW} onChange={setPanelW} min={360} max={720} aria-label="Resize query builder" />

      <div className="flex min-w-0 flex-1 flex-col">
        <div className="flex h-10 shrink-0 items-center gap-2 border-b border-line-subtle bg-panel px-2">
          <button
            type="button"
            aria-expanded={showSql}
            aria-controls={sqlId}
            onClick={() => setShowSql((s) => !s)}
            className="flex h-7 items-center gap-1.5 rounded-[var(--radius-control)] px-1.5 text-[12px] font-medium transition-colors duration-[120ms] hover:bg-hover"
          >
            <ChevronRight aria-hidden className={cn("size-3.5 text-faint transition-transform duration-[160ms]", showSql && "rotate-90")} />
            Generated SQL
          </button>
          {!showSql && sql && <code className="min-w-0 truncate font-mono text-[11px] text-faint">{sql.replace(/\s+/g, " ")}</code>}
          <div className="ml-auto flex shrink-0 gap-1.5">
            <Button size="sm" onClick={() => onOpenInEditor(sql)} disabled={!sql}>
              <SquareTerminal className="size-3.5" /> Open SQL in editor
            </Button>
            <Button size="sm" variant="primary" onClick={() => void run()} disabled={!spec.base_table || action.isBusy()}>
              {action.isBusy() ? <Spinner /> : <Play className="size-3.5" />} Run
            </Button>
          </div>
        </div>
        {showSql && (
          <pre
            id={sqlId}
            className="selectable max-h-[200px] shrink-0 overflow-auto border-b border-line-subtle bg-subtle px-4 py-3 font-mono text-[12px] whitespace-pre-wrap"
          >
            {sql || <span className="text-faint">Pick a base table to start.</span>}
          </pre>
        )}
        {buildError && <Banner className="mx-3 mt-2" tone="warn">{buildError}</Banner>}
        {action.error && <Banner className="mx-3 mt-2" onClose={() => action.setError(null)}>{action.error}</Banner>}
        {result && (
          <div className="flex h-9 shrink-0 items-center gap-3 border-b border-line-subtle px-3 text-[12px] text-muted">
            <span className="tabular-nums">
              <span className="font-medium text-fg">{formatNumber(result.row_count)}</span> rows
            </span>
            <span className="text-faint tabular-nums">{result.duration_ms} ms</span>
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
  const empty = Array.isArray(children) ? children.length === 0 : !children;
  return (
    <section aria-label={title} className="flex flex-col gap-2 rounded-md bg-subtle px-3 py-2.5">
      <div className="flex items-center gap-2">
        <SectionLabel>{title}</SectionLabel>
        {hint && <span className="text-[11px] text-faint">{hint}</span>}
        <Button size="xs" variant="ghost" className="ml-auto" onClick={onAdd} aria-label={`Add ${title.toLowerCase()}`}>
          <Plus className="size-3.5" /> Add
        </Button>
      </div>
      {!empty && children}
    </section>
  );
}

function RemoveBtn({ onClick }: { onClick: () => void }) {
  return (
    <IconButton size="xs" label="Remove" className="hover:text-danger" onClick={onClick}>
      <X className="size-3.5" />
    </IconButton>
  );
}
