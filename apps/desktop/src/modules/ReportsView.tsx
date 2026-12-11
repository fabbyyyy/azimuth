import {
  ArrowDown,
  ArrowUp,
  BarChart3,
  ChevronDown,
  Columns3,
  Download,
  FileChartColumn,
  FileDown,
  FileJson,
  FileSpreadsheet,
  Folder,
  FolderPlus,
  Gauge,
  LayoutDashboard,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  Table2,
  Trash2,
  X,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { CodeEditor } from "@/components/CodeEditor";
import { DataGrid } from "@/components/DataGrid";
import { EChart } from "@/components/EChart";
import { ModuleLayout } from "@/components/ModuleShell";
import { Button, IconButton } from "@/components/ui/Button";
import {
  Badge,
  Banner,
  Checkbox,
  ConfirmButton,
  EmptyState,
  Field,
  Input,
  KpiCard,
  ListInput,
  Menu,
  RowActions,
  SectionLabel,
  Segmented,
  Select,
  Spinner,
  Splitter,
  Switch,
  Textarea,
  useSplitterSize,
} from "@/components/ui/controls";
import { Modal } from "@/components/ui/Modal";
import { useAction } from "@/hooks/useAction";
import { usePersistentState } from "@/hooks/usePersistentState";
import { useApp } from "@/lib/appContext";
import { MODULE_BY_ID } from "@/lib/modules";
import { api, pickSavePath } from "@/lib/tauri";
import type {
  ChartConfig,
  ChartType,
  DashboardWidget,
  Json,
  Report,
  ReportCategory,
  ReportInput,
  ReportRunResult,
  ReportType,
  SqlExportFormat,
  SqlQueryResult,
  TableReportConfig,
  WidgetKind,
  WidgetResult,
} from "@/lib/types";
import { cn, formatBytes, formatDateTime, formatNumber, toInt, withExtension } from "@/lib/utils";

const TYPE_META: Record<ReportType, { label: string; icon: typeof Table2 }> = {
  table: { label: "Table", icon: Table2 },
  chart: { label: "Chart", icon: BarChart3 },
  composite: { label: "Dashboard", icon: LayoutDashboard },
};

const DEFAULT_CHART: ChartConfig = { chart_type: "bar", x_column: "", y_columns: [], series_column: null, title: null, stacked: false };
const newWidgetId = () => `w_${Math.random().toString(36).slice(2, 8)}`;

export function ReportsView() {
  return (
    <ModuleLayout module={MODULE_BY_ID.reports} compact requireProject projectWhat="reports and dashboards">
      <Reports />
    </ModuleLayout>
  );
}

function Reports() {
  const app = useApp();
  const action = useAction();
  const [categories, setCategories] = useState<ReportCategory[]>([]);
  const [reports, setReports] = useState<Report[]>([]);
  // Total across every report, including uncategorized ones (`category_id: null`).
  const [totalReports, setTotalReports] = useState<number | null>(null);
  const [categoryId, setCategoryId] = usePersistentState<string | null>("azimuth.reports.category", null);
  const [selectedId, setSelectedId] = usePersistentState<string | null>("azimuth.reports.selected", null);
  const [newCat, setNewCat] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [editor, setEditor] = useState<{ report: Report | null } | null>(null);
  const [sidebarW, setSidebarW] = useSplitterSize("azimuth.reports.sidebarW", 270, 200, 420);
  const [catH, setCatH] = useSplitterSize("azimuth.reports.categoriesH", 200, 72, 480);

  const load = useCallback(async () => {
    const r = await action.run("load", () =>
      Promise.all([api.listReportCategories(), api.listReports(categoryId), categoryId ? api.listReports(null) : Promise.resolve(null)]),
    );
    if (r) {
      const [cats, list, all] = r;
      setCategories(cats);
      // The persisted category may belong to another project (or was deleted):
      // fall back to "All reports", which reloads through the effect below.
      if (categoryId && !cats.some((c) => c.id === categoryId)) {
        setCategoryId(null);
        return;
      }
      setReports(list);
      setTotalReports((all ?? list).length);
    }
  }, [action.run, categoryId, setCategoryId]);
  useEffect(() => void load(), [load]);

  const selected = reports.find((r) => r.id === selectedId) ?? null;

  const createCategory = async (name: string) => {
    const c = await action.run("cat", () => api.createReportCategory(name, null));
    if (c) {
      setNewCat(null);
      setCategoryId(c.id);
    }
  };

  const renameCategory = async (id: string, name: string) => {
    await action.run("cat", () => api.renameReportCategory(id, name));
    setRenaming(null);
    void load();
  };

  const deleteCategory = async (id: string) => {
    const ok = await action.run("cat", () => api.deleteReportCategory(id));
    if (ok !== undefined) {
      if (categoryId === id) setCategoryId(null);
      else void load();
    }
  };

  const deleteReport = async (id: string) => {
    const ok = await action.run("del", () => api.deleteReport(id));
    if (ok !== undefined) {
      app.notify("Report deleted");
      setSelectedId(null);
      void load();
    }
  };

  const total = totalReports ?? categories.reduce((a, c) => a + c.report_count, 0);

  return (
    <div className="flex h-full min-h-0">
      <aside style={{ width: sidebarW }} className="flex shrink-0 flex-col bg-panel">
        <div className="flex h-9 shrink-0 items-center gap-0.5 border-b border-line-subtle pr-1.5 pl-3">
          <SectionLabel className="flex-1">Categories</SectionLabel>
          <IconButton label="New category" onClick={() => setNewCat("")}>
            <FolderPlus className="size-3.5" />
          </IconButton>
          <IconButton label="Refresh" onClick={() => void load()}>
            {action.isBusy("load") ? <Spinner /> : <RefreshCw className="size-3.5" />}
          </IconButton>
        </div>
        <nav aria-label="Report categories" style={{ height: catH }} className="flex shrink-0 flex-col gap-0.5 overflow-y-auto p-1.5">
          <CategoryRow label="All reports" count={total} active={categoryId === null} onClick={() => setCategoryId(null)} />
          {categories.map((c) =>
            renaming === c.id ? (
              <InlineInput key={c.id} initial={c.name} onSubmit={(v) => void renameCategory(c.id, v)} onCancel={() => setRenaming(null)} />
            ) : (
              <CategoryRow
                key={c.id}
                label={c.name}
                count={c.report_count}
                active={categoryId === c.id}
                onClick={() => setCategoryId(c.id)}
                onRename={() => setRenaming(c.id)}
                onDelete={() => void deleteCategory(c.id)}
              />
            ),
          )}
          {newCat !== null && <InlineInput initial="" placeholder="Category name" onSubmit={(v) => void createCategory(v)} onCancel={() => setNewCat(null)} />}
        </nav>
        <Splitter orientation="horizontal" value={catH} onChange={setCatH} min={72} max={480} aria-label="Resize categories list" />
        <div className="flex h-9 shrink-0 items-center gap-1 border-b border-line-subtle pr-1.5 pl-3">
          <SectionLabel className="flex-1">Reports</SectionLabel>
          <Button size="xs" variant="primary" onClick={() => setEditor({ report: null })}>
            <Plus className="size-3.5" /> New
          </Button>
        </div>
        <nav aria-label="Reports" className="min-h-0 flex-1 overflow-y-auto p-1.5">
          {reports.map((r) => {
            const Icon = TYPE_META[r.report_type].icon;
            const isActive = selectedId === r.id;
            return (
              <button
                key={r.id}
                type="button"
                aria-current={isActive ? "true" : undefined}
                onClick={() => setSelectedId(r.id)}
                className={cn(
                  "flex h-8 w-full items-center gap-2 rounded-md px-2.5 text-left transition-colors duration-[120ms]",
                  isActive ? "bg-active font-medium text-fg" : "hover:bg-hover",
                )}
              >
                <Icon aria-hidden className={cn("size-3.5 shrink-0", isActive ? "text-accent" : "text-faint")} />
                <span className="min-w-0 flex-1 truncate text-[12.5px]">{r.name}</span>
                <span className="shrink-0 text-[10.5px] font-normal text-faint">{TYPE_META[r.report_type].label}</span>
              </button>
            );
          })}
          {reports.length === 0 && !action.isBusy("load") && (
            <div className="px-3 py-6 text-center text-[12px] text-faint">No reports {categoryId ? "in this category" : "yet"}.</div>
          )}
        </nav>
      </aside>

      <Splitter orientation="vertical" value={sidebarW} onChange={setSidebarW} min={200} max={420} aria-label="Resize reports sidebar" />

      <div className="flex min-w-0 flex-1 flex-col">
        {action.error && <Banner className="mx-4 mt-3" onClose={() => action.setError(null)}>{action.error}</Banner>}
        {selected ? (
          <ReportPane
            key={selected.id + selected.updated_at}
            report={selected}
            category={categories.find((c) => c.id === selected.category_id) ?? null}
            onEdit={() => setEditor({ report: selected })}
            onDelete={() => void deleteReport(selected.id)}
          />
        ) : (
          <div className="flex flex-1 items-center justify-center">
            <EmptyState icon={FileChartColumn} title="No report selected" action={<Button variant="primary" onClick={() => setEditor({ report: null })}><Plus className="size-3.5" /> New report</Button>}>
              Reports are saved SQL queries rendered as tables, ECharts visualizations or multi-widget dashboards.
            </EmptyState>
          </div>
        )}
      </div>

      {editor && (
        <ReportEditor
          report={editor.report}
          categories={categories}
          defaultCategory={categoryId}
          onClose={() => setEditor(null)}
          onSaved={(r) => {
            setEditor(null);
            setSelectedId(r.id);
            app.notify(`Report "${r.name}" saved`);
            void load();
          }}
        />
      )}
    </div>
  );
}

function CategoryRow({
  label,
  count,
  active,
  onClick,
  onRename,
  onDelete,
}: {
  label: string;
  count: number;
  active: boolean;
  onClick: () => void;
  onRename?: () => void;
  onDelete?: () => void;
}) {
  return (
    <div
      className={cn(
        "group flex h-7 shrink-0 items-center gap-1 rounded-md pr-1.5 pl-2 transition-colors duration-[120ms]",
        active ? "bg-active" : "hover:bg-hover",
      )}
    >
      <button
        type="button"
        aria-current={active ? "true" : undefined}
        onClick={onClick}
        className="flex h-full min-w-0 flex-1 items-center gap-2 text-left"
      >
        <Folder aria-hidden className={cn("size-3.5 shrink-0", active ? "text-accent" : "text-faint")} />
        <span className={cn("truncate text-[12.5px]", active && "font-medium")}>{label}</span>
      </button>
      {(onRename || onDelete) && (
        <RowActions>
          {onRename && (
            <IconButton size="xs" label={`Rename ${label}`} onClick={onRename}>
              <Pencil className="size-3" />
            </IconButton>
          )}
          {onDelete && (
            <ConfirmButton size="icon-xs" onConfirm={onDelete} confirmLabel="Delete?" title={`Delete ${label}`}>
              <Trash2 className="size-3" />
            </ConfirmButton>
          )}
        </RowActions>
      )}
      <span className="min-w-5 text-right text-[11px] text-faint tabular-nums">{count}</span>
    </div>
  );
}

function InlineInput({ initial, placeholder, onSubmit, onCancel }: { initial: string; placeholder?: string; onSubmit: (v: string) => void; onCancel: () => void }) {
  const [v, setV] = useState(initial);
  return (
    <form
      className="px-1"
      onSubmit={(e) => {
        e.preventDefault();
        if (v.trim()) onSubmit(v.trim());
      }}
    >
      <Input autoFocus value={v} onChange={(e) => setV(e.target.value)} onBlur={onCancel} onKeyDown={(e) => e.key === "Escape" && onCancel()} placeholder={placeholder} className="h-7 w-full" />
    </form>
  );
}

// ============================================================================
// Report pane (run + render)
// ============================================================================

function ReportPane({ report, category, onEdit, onDelete }: { report: Report; category: ReportCategory | null; onEdit: () => void; onDelete: () => void }) {
  const app = useApp();
  const action = useAction();
  const exportAction = useAction();
  const [run, setRun] = useState<ReportRunResult | null>(null);
  const [showData, setShowData] = useState(false);
  // Dashboards combine several result sets, which cannot go into one Parquet file.
  const exportFormats: SqlExportFormat[] = (["xlsx", "csv", "parquet", "json"] as SqlExportFormat[]).filter(
    (f) => !(f === "parquet" && report.report_type === "composite"),
  );

  const execute = useCallback(async () => {
    const r = await action.run("run", () => api.runReport(report.id));
    if (r) setRun(r);
  }, [action.run, report.id]);
  useEffect(() => void execute(), [execute]);

  const doExport = async (format: SqlExportFormat) => {
    const path = await pickSavePath({
      title: `Export ${report.name}`,
      defaultPath: `${report.name.replace(/[^\w-]+/g, "_")}.${format}`,
      filters: [{ name: format.toUpperCase(), extensions: [format] }],
    });
    if (!path) return;
    const r = await exportAction.run("export", () => api.exportReport(report.id, withExtension(path, format), format));
    if (r) app.notify(`Exported ${formatNumber(r.rows_written)} rows → ${r.path} (${formatBytes(r.bytes)})`);
  };

  const Icon = TYPE_META[report.report_type].icon;

  return (
    <>
      <div role="toolbar" aria-label="Report actions" className="flex min-h-12 shrink-0 flex-wrap items-center gap-x-3 gap-y-1.5 border-b border-line-subtle bg-surface px-5 py-2">
        <div className="flex size-7 shrink-0 items-center justify-center rounded-[var(--radius-control)] bg-accent-soft text-accent">
          <Icon aria-hidden className="size-3.5" />
        </div>
        <div className="flex min-w-0 flex-1 items-baseline gap-2">
          <h2 className="shrink-0 truncate text-[13.5px] font-semibold" title={report.name}>
            {report.name}
          </h2>
          <span className="flex shrink-0 items-center gap-1 self-center">
            <Badge>{TYPE_META[report.report_type].label}</Badge>
            {category && <Badge tone="accent">{category.name}</Badge>}
          </span>
          <p className="min-w-0 truncate text-[12px] text-muted" title={report.description ?? undefined}>
            {report.description || `Updated ${formatDateTime(report.updated_at)}`}
          </p>
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          {run && <span className="text-[11px] text-faint tabular-nums">{run.duration_ms} ms</span>}
          <Button size="sm" variant="primary" onClick={() => void execute()} disabled={action.isBusy()}>
            {action.isBusy() ? <Spinner /> : <Play className="size-3.5" />} Run
          </Button>
          <Menu
            align="end"
            trigger={(p) => (
              <Button size="sm" {...p} disabled={exportAction.isBusy()}>
                {exportAction.isBusy() ? <Spinner /> : <Download className="size-3.5" />} Export
                <ChevronDown aria-hidden className="size-3 text-faint" />
              </Button>
            )}
            items={exportFormats.map((f) => ({
              label: EXPORT_LABEL[f] ?? f.toUpperCase(),
              icon: EXPORT_ICON[f] ?? FileDown,
              onSelect: () => void doExport(f),
            }))}
          />
          <span aria-hidden className="mx-0.5 h-4 w-px bg-line" />
          <IconButton label="Edit report" onClick={onEdit}>
            <Pencil className="size-3.5" />
          </IconButton>
          <ConfirmButton size="icon" onConfirm={onDelete} confirmLabel="Delete?" title="Delete report">
            <Trash2 className="size-3.5" />
          </ConfirmButton>
        </div>
      </div>
      {action.error && <Banner className="mx-5 mt-3" onClose={() => action.setError(null)}>{action.error}</Banner>}
      {exportAction.error && <Banner className="mx-5 mt-3" onClose={() => exportAction.setError(null)}>{exportAction.error}</Banner>}

      <div className="min-h-0 flex-1 overflow-y-auto">
        {!run && action.isBusy() && (
          <div className="flex items-center justify-center gap-2 p-10 text-muted">
            <Spinner /> Running report…
          </div>
        )}
        {run?.report_type === "table" && run.result && (
          <div className="flex h-full flex-col p-4">
            <ResultMeta result={run.result} />
            <ReportTable result={run.result} config={run.table_config} className="min-h-[300px] flex-1" />
          </div>
        )}
        {run?.report_type === "chart" && run.result && run.chart && (
          <div className="flex flex-col gap-3 p-4">
            <div className="h-[420px] rounded-lg border border-line bg-panel p-2">
              <EChart result={run.result} chart={run.chart} isDark={app.isDark} />
            </div>
            <div className="flex items-center gap-2">
              <ResultMeta result={run.result} />
              <Switch checked={showData} onChange={setShowData} label="Show data" className="ml-auto" />
            </div>
            {showData && <ReportTable result={run.result} config={null} className="h-[320px]" />}
          </div>
        )}
        {run?.report_type === "composite" && (
          <div className="p-4">
            {run.widgets.length === 0 ? (
              <EmptyState icon={LayoutDashboard} title="Empty dashboard" action={<Button onClick={onEdit}>Add widgets</Button>} />
            ) : (
              <div className="grid grid-cols-12 gap-3">
                {run.widgets.map((w) => (
                  <WidgetView key={w.id} widget={w} isDark={app.isDark} />
                ))}
              </div>
            )}
          </div>
        )}
      </div>
    </>
  );
}

function ResultMeta({ result }: { result: SqlQueryResult }) {
  return (
    <div className="mb-2 flex items-center gap-3 text-[12px] text-muted">
      <span className="tabular-nums">
        <span className="font-medium text-fg">{formatNumber(result.row_count)}</span> rows ·{" "}
        <span className="font-medium text-fg">{result.columns.length}</span> columns
      </span>
      {result.truncated && <Badge tone="warn">truncated — export for all rows</Badge>}
    </div>
  );
}

function ReportTable({ result, config, className }: { result: SqlQueryResult; config: TableReportConfig | null; className?: string }) {
  const { columns, rows } = useMemo(() => {
    const visible = config?.columns?.length ? config.columns.filter((c) => result.columns.some((x) => x.name === c)) : result.columns.map((c) => c.name);
    const idx = visible.map((c) => result.columns.findIndex((x) => x.name === c));
    return {
      columns: visible.map((c, i) => ({ name: config?.column_labels?.[c] ?? c, type: result.columns[idx[i]!]?.data_type })),
      rows: result.rows.map((r) => idx.map((i) => r[i] ?? null)),
    };
  }, [result, config]);
  return (
    <div className={cn("relative overflow-hidden rounded-lg border border-line", className)}>
      <DataGrid className="absolute inset-0" columns={columns} rows={rows} />
    </div>
  );
}

const ROW_H: Record<number, string> = { 2: "h-[120px]", 3: "h-[200px]", 4: "h-[280px]", 5: "h-[340px]", 6: "h-[400px]", 8: "h-[520px]" };
const SPAN: Record<number, string> = {
  1: "col-span-12 md:col-span-1",
  2: "col-span-12 md:col-span-2",
  3: "col-span-12 sm:col-span-6 md:col-span-3",
  4: "col-span-12 sm:col-span-6 md:col-span-4",
  5: "col-span-12 md:col-span-5",
  6: "col-span-12 md:col-span-6",
  7: "col-span-12 md:col-span-7",
  8: "col-span-12 md:col-span-8",
  9: "col-span-12 md:col-span-9",
  10: "col-span-12 md:col-span-10",
  11: "col-span-12 md:col-span-11",
  12: "col-span-12",
};

function kpiText(v: Json | null): string {
  if (v === null || v === undefined) return "—";
  if (typeof v === "number") return Number.isInteger(v) ? formatNumber(v) : v.toLocaleString(undefined, { maximumFractionDigits: 2 });
  if (typeof v === "string" && v.trim() !== "" && Number.isFinite(Number(v))) return Number(v).toLocaleString(undefined, { maximumFractionDigits: 2 });
  return typeof v === "object" ? JSON.stringify(v) : String(v);
}

function WidgetView({ widget, isDark }: { widget: WidgetResult; isDark: boolean }) {
  const span = SPAN[Math.min(12, Math.max(1, widget.grid.w))] ?? "col-span-12 md:col-span-6";
  if (widget.kind === "kpi") {
    const text = kpiText(widget.kpi_value);
    return (
      <KpiCard
        size="lg"
        icon={Gauge}
        label={widget.title}
        className={cn(span, "justify-center")}
        tone={widget.error ? "danger" : undefined}
        title={widget.error ?? (widget.unit ? `${text} ${widget.unit}` : text)}
        value={
          widget.error ? (
            <span className="text-[12px] font-normal tracking-normal whitespace-normal text-danger">{widget.error}</span>
          ) : (
            <>
              {text}
              {widget.unit && <span className="ml-1 text-[14px] font-medium text-muted">{widget.unit}</span>}
            </>
          )
        }
      />
    );
  }
  const height = ROW_H[widget.grid.h] ?? (widget.grid.h > 6 ? "h-[520px]" : "h-[280px]");
  return (
    <div className={cn(span, "flex flex-col overflow-hidden rounded-[var(--radius-panel)] border border-line bg-surface shadow-panel")}>
      <div className="flex h-9 items-center gap-2 border-b border-line-subtle px-3">
        {widget.kind === "chart" ? <BarChart3 className="size-3.5 text-accent" /> : <Table2 className="size-3.5 text-accent" />}
        <span className="truncate text-[12.5px] font-medium">{widget.title}</span>
        {widget.result && <span className="ml-auto text-[11px] text-faint">{formatNumber(widget.result.row_count)} rows</span>}
      </div>
      <div className={cn("relative", height)}>
        {widget.error ? (
          <Banner className="m-3">{widget.error}</Banner>
        ) : widget.result && widget.kind === "chart" && widget.chart ? (
          <EChart result={widget.result} chart={widget.chart} isDark={isDark} className="min-h-0" />
        ) : widget.result ? (
          <DataGrid className="absolute inset-0" columns={widget.result.columns.map((c) => ({ name: c.name, type: c.data_type }))} rows={widget.result.rows} />
        ) : null}
      </div>
    </div>
  );
}

// ============================================================================
// Editor
// ============================================================================

function parseConfig(report: Report | null): { table: TableReportConfig; chart: ChartConfig; widgets: DashboardWidget[] } {
  const cfg = (report?.config ?? null) as Record<string, unknown> | null;
  const table: TableReportConfig = { page_size: 100, columns: [], column_labels: {} };
  let chart: ChartConfig = { ...DEFAULT_CHART };
  let widgets: DashboardWidget[] = [];
  if (report?.report_type === "table" && cfg && typeof cfg === "object") Object.assign(table, cfg);
  if (report?.report_type === "chart" && cfg && typeof cfg === "object") chart = { ...DEFAULT_CHART, ...(cfg as Partial<ChartConfig>) };
  if (report?.report_type === "composite") {
    const arr = Array.isArray(cfg) ? cfg : ((cfg?.widgets as DashboardWidget[] | undefined) ?? []);
    widgets = (arr as DashboardWidget[]).map((w) => ({ ...w, grid: w.grid ?? { x: 0, y: 0, w: 6, h: 4 }, chart: w.chart ?? null, unit: w.unit ?? null }));
  }
  return { table, chart, widgets };
}

function ReportEditor({
  report,
  categories,
  defaultCategory,
  onClose,
  onSaved,
}: {
  report: Report | null;
  categories: ReportCategory[];
  defaultCategory: string | null;
  onClose: () => void;
  onSaved: (r: Report) => void;
}) {
  const app = useApp();
  const action = useAction();
  const initial = useMemo(() => parseConfig(report), [report]);
  const [name, setName] = useState(report?.name ?? "");
  const [type, setType] = useState<ReportType>(report?.report_type ?? "table");
  const [categoryId, setCategoryId] = useState<string | null>(report?.category_id ?? defaultCategory);
  const [description, setDescription] = useState(report?.description ?? "");
  const [sql, setSql] = useState(report?.sql_query ?? "SELECT *\nFROM ");
  const [tableCfg, setTableCfg] = useState<TableReportConfig>(initial.table);
  const [chart, setChart] = useState<ChartConfig>(initial.chart);
  const [widgets, setWidgets] = useState<DashboardWidget[]>(initial.widgets);
  const [preview, setPreview] = useState<SqlQueryResult | null>(null);

  const runPreview = async (query = sql) => {
    const r = await action.run("preview", () => api.executeSql(query, 500));
    if (r) {
      setPreview(r);
      if (type === "chart" && !chart.x_column && r.columns.length) {
        const numeric = r.columns.find((c, i) => i > 0 && /INT|DOUBLE|FLOAT|DECIMAL|NUMERIC|REAL/i.test(c.data_type));
        setChart((c) => ({ ...c, x_column: r.columns[0]!.name, y_columns: numeric ? [numeric.name] : [] }));
      }
    }
  };

  const save = async () => {
    const config: Json =
      type === "table"
        ? ({ ...tableCfg, page_size: toInt(tableCfg.page_size, 100, 10) } as unknown as Json)
        : type === "chart"
          ? (chart as unknown as Json)
          : ({ widgets: widgets.map((w, i) => ({ ...w, grid: { ...w.grid, x: 0, y: i } })) } as unknown as Json);
    const input: ReportInput = {
      category_id: categoryId,
      name: name.trim(),
      report_type: type,
      description: description.trim() || null,
      sql_query: type === "composite" ? "" : sql,
      config,
    };
    const r = await action.run("save", () => (report ? api.updateReport(report.id, input) : api.createReport(input)));
    if (r) onSaved(r);
  };

  const columns = preview?.columns.map((c) => c.name) ?? [];

  return (
    <Modal open onClose={onClose} className="flex max-h-[92vh] max-w-[1040px] flex-col" labelledBy="report-editor-title">
      <div className="flex items-center gap-3 border-b border-line px-5 py-3">
        <h2 id="report-editor-title" className="text-[14px] font-semibold">
          {report ? "Edit report" : "New report"}
        </h2>
        <Segmented
          value={type}
          onChange={(t) => {
            setType(t);
            setPreview(null);
          }}
          options={(Object.keys(TYPE_META) as ReportType[]).map((t) => {
            const I = TYPE_META[t].icon;
            return { value: t, label: <span className="flex items-center gap-1.5"><I className="size-3.5" />{TYPE_META[t].label}</span> };
          })}
        />
        <Button variant="ghost" size="icon" className="ml-auto" onClick={onClose} aria-label="Close">
          <X className="size-4" />
        </Button>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4">
        <div className="grid grid-cols-1 gap-3 md:grid-cols-[2fr_1fr]">
          <Field label="Name">
            <Input data-autofocus value={name} onChange={(e) => setName(e.target.value)} placeholder="e.g. Cells per band" />
          </Field>
          <Field label="Category">
            <Select value={categoryId ?? ""} onChange={(e) => setCategoryId(e.target.value || null)}>
              <option value="">Uncategorized</option>
              {categories.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.name}
                </option>
              ))}
            </Select>
          </Field>
          <Field label="Description" className="md:col-span-2">
            <Textarea value={description} onChange={(e) => setDescription(e.target.value)} className="min-h-[48px]" placeholder="What does this report show?" />
          </Field>
        </div>

        {type !== "composite" && (
          <div className="mt-4 flex flex-col gap-2">
            <div className="flex items-center gap-2">
              <span className="text-[11.5px] font-medium text-muted">SQL query</span>
              <Button size="sm" className="ml-auto" onClick={() => void runPreview()} disabled={action.isBusy("preview")}>
                {action.isBusy("preview") ? <Spinner /> : <Play className="size-3.5" />} Preview
              </Button>
            </div>
            <div className="h-[170px] overflow-hidden rounded-md border border-line">
              <CodeEditor value={sql} onChange={setSql} language="sql" isDark={app.isDark} onRun={() => void runPreview()} />
            </div>
          </div>
        )}

        {type === "table" && (
          <div className="mt-4 grid grid-cols-1 gap-3 md:grid-cols-[160px_1fr]">
            <Field label="Page size">
              <Input type="number" min={10} value={tableCfg.page_size} step={1} onChange={(e) => setTableCfg((c) => ({ ...c, page_size: toInt(e.target.value || 100, 100, 10) }))} />
            </Field>
            <Field label="Visible columns" hint="Comma-separated, in order. Empty shows every column.">
              <ListInput value={tableCfg.columns} onChange={(columns) => setTableCfg((c) => ({ ...c, columns }))} placeholder="all columns" aria-label="Visible columns" />
            </Field>
          </div>
        )}

        {type === "chart" && <ChartFields chart={chart} onChange={setChart} columns={columns} />}

        {type !== "composite" && preview && (
          <div className="mt-4 flex flex-col gap-2">
            <span className="text-[11.5px] font-medium text-muted">
              Preview · {formatNumber(preview.row_count)} rows{preview.truncated ? " (first 500)" : ""}
            </span>
            {type === "chart" && chart.x_column && chart.y_columns.length > 0 ? (
              <div className="h-[300px] rounded-md border border-line p-2">
                <EChart result={preview} chart={chart} isDark={app.isDark} />
              </div>
            ) : (
              <div className="relative h-[220px] overflow-hidden rounded-md border border-line">
                <DataGrid className="absolute inset-0" columns={preview.columns.map((c) => ({ name: c.name, type: c.data_type }))} rows={preview.rows} />
              </div>
            )}
          </div>
        )}

        {type === "composite" && <WidgetsEditor widgets={widgets} onChange={setWidgets} />}
      </div>

      <div className="flex items-center gap-2 border-t border-line bg-subtle/50 px-5 py-3">
        {action.error && <Banner className="mr-2 flex-1 py-1.5" onClose={() => action.setError(null)}>{action.error}</Banner>}
        <Button className="ml-auto" variant="ghost" onClick={onClose}>
          Cancel
        </Button>
        <Button variant="primary" onClick={() => void save()} disabled={!name.trim() || action.isBusy("save")}>
          {action.isBusy("save") ? <Spinner /> : null} {report ? "Save changes" : "Create report"}
        </Button>
      </div>
    </Modal>
  );
}

const CHART_TYPES: { value: ChartType; label: string }[] = [
  { value: "bar", label: "Bar" },
  { value: "line", label: "Line" },
  { value: "area", label: "Area" },
  { value: "pie", label: "Pie" },
  { value: "scatter", label: "Scatter" },
];

function ChartFields({ chart, onChange, columns }: { chart: ChartConfig; onChange: (c: ChartConfig) => void; columns: string[] }) {
  const set = (p: Partial<ChartConfig>) => onChange({ ...chart, ...p });
  const colInput = (value: string, onSet: (v: string) => void, label: string, allowEmpty = false) =>
    columns.length ? (
      <Select value={value} onChange={(e) => onSet(e.target.value)} className="font-mono text-[12px]" aria-label={label}>
        {(allowEmpty || !value) && <option value="">{allowEmpty ? "none" : "choose…"}</option>}
        {value && !columns.includes(value) && <option value={value}>{value}</option>}
        {columns.map((c) => (
          <option key={c} value={c}>
            {c}
          </option>
        ))}
      </Select>
    ) : (
      <Input mono value={value} onChange={(e) => onSet(e.target.value)} placeholder={allowEmpty ? "optional" : "column name"} aria-label={label} />
    );
  return (
    <div className="mt-4 flex flex-col gap-3">
      <div className="flex flex-wrap items-end gap-3">
        <Field label="Chart type">
          <Segmented value={chart.chart_type} onChange={(v) => set({ chart_type: v })} options={CHART_TYPES} />
        </Field>
        <Field label="Title" className="min-w-[220px] flex-1">
          <Input value={chart.title ?? ""} onChange={(e) => set({ title: e.target.value || null })} placeholder="optional" />
        </Field>
        <Switch checked={chart.stacked} onChange={(v) => set({ stacked: v })} label="Stacked" className="mb-1.5" />
      </div>
      <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
        <Field label={chart.chart_type === "pie" ? "Label column" : "X column"}>{colInput(chart.x_column, (v) => set({ x_column: v }), "X column")}</Field>
        {columns.length ? (
          <div className="flex min-w-0 flex-col gap-1.5">
            <span className="text-[11.5px] leading-none font-medium text-muted">
              {chart.chart_type === "pie" ? "Value column" : "Y column(s)"}
              {chart.y_columns.length > 0 && <span className="ml-1.5 text-faint tabular-nums">{chart.y_columns.length} selected</span>}
            </span>
            <div role="group" aria-label="Y columns" className="flex max-h-[96px] flex-wrap gap-1.5 overflow-y-auto">
              {columns.map((c) => {
                const on = chart.y_columns.includes(c);
                return (
                  <span
                    key={c}
                    className={cn(
                      "inline-flex h-7 max-w-full items-center rounded-full border pr-2.5 pl-2 transition-colors duration-[120ms]",
                      on ? "border-accent/50 bg-accent-soft" : "border-line hover:bg-hover",
                    )}
                  >
                    <Checkbox
                      checked={on}
                      onChange={(v) => set({ y_columns: columns.filter((x) => (x === c ? v : chart.y_columns.includes(x))) })}
                      label={<span className="truncate font-mono text-[11.5px]">{c}</span>}
                      className="min-w-0 items-center [&_.checkbox]:mt-0"
                    />
                  </span>
                );
              })}
            </div>
          </div>
        ) : (
          <Field label={chart.chart_type === "pie" ? "Value column" : "Y column(s)"} hint="Comma-separated">
            <ListInput value={chart.y_columns} onChange={(y_columns) => set({ y_columns })} placeholder="value" aria-label="Y columns" />
          </Field>
        )}
        <Field label="Series column" hint="Splits the first Y column into one series per value">
          {colInput(chart.series_column ?? "", (v) => set({ series_column: v || null }), "Series column", true)}
        </Field>
      </div>
      {!columns.length && <span className="text-[11.5px] text-faint">Tip: click Preview to pick columns from the query result.</span>}
    </div>
  );
}

const WIDTH_LABEL: Record<number, string> = { 3: "¼", 4: "⅓", 6: "½", 8: "⅔", 9: "¾", 12: "Full" };
const BASE_WIDTHS = [3, 6, 9, 12];

/** Width choices; a non-standard stored width stays selectable. */
const widthOptions = (current: number) =>
  [...new Set([...BASE_WIDTHS, current])]
    .filter((w) => w >= 1 && w <= 12)
    .sort((a, b) => a - b)
    .map((w) => ({
      value: String(w),
      title: w === 12 ? "Full width" : `${Math.round((w / 12) * 100)}% width`,
      label: (
        <span className="flex items-center gap-1">
          <span aria-hidden className="relative h-1.5 w-3 overflow-hidden rounded-[2px] bg-current/20">
            <span className="absolute inset-y-0 left-0 bg-current" style={{ width: `${(w / 12) * 100}%` }} />
          </span>
          {WIDTH_LABEL[w] ?? `${w}/12`}
        </span>
      ),
    }));

const EXPORT_LABEL: Partial<Record<SqlExportFormat, string>> = {
  xlsx: "Excel (.xlsx)",
  csv: "CSV",
  parquet: "Parquet",
  json: "JSON",
};
const EXPORT_ICON: Partial<Record<SqlExportFormat, typeof FileDown>> = {
  xlsx: FileSpreadsheet,
  csv: FileDown,
  parquet: Columns3,
  json: FileJson,
};

function WidgetsEditor({ widgets, onChange }: { widgets: DashboardWidget[]; onChange: (w: DashboardWidget[]) => void }) {
  const app = useApp();
  const [previews, setPreviews] = useState<Record<string, SqlQueryResult | string>>({});
  const add = (kind: WidgetKind) =>
    onChange([
      ...widgets,
      {
        id: newWidgetId(),
        title: kind === "kpi" ? "New KPI" : kind === "chart" ? "New chart" : "New table",
        kind,
        sql_query: kind === "kpi" ? "SELECT count(*) FROM " : "SELECT *\nFROM ",
        grid: { x: 0, y: widgets.length, w: kind === "kpi" ? 3 : 6, h: kind === "kpi" ? 2 : 4 },
        chart: kind === "chart" ? { ...DEFAULT_CHART } : null,
        unit: null,
      },
    ]);
  const upd = (i: number, p: Partial<DashboardWidget>) => onChange(widgets.map((w, k) => (k === i ? { ...w, ...p } : w)));
  const move = (i: number, d: -1 | 1) => {
    const j = i + d;
    if (j < 0 || j >= widgets.length) return;
    const next = [...widgets];
    [next[i], next[j]] = [next[j]!, next[i]!];
    onChange(next);
  };
  const preview = async (w: DashboardWidget) => {
    try {
      const r = await api.executeSql(w.sql_query, 200);
      setPreviews((p) => ({ ...p, [w.id]: r }));
      if (w.kind === "chart" && w.chart && !w.chart.x_column && r.columns.length) {
        const i = widgets.findIndex((x) => x.id === w.id);
        upd(i, { chart: { ...w.chart, x_column: r.columns[0]!.name, y_columns: r.columns[1] ? [r.columns[1].name] : [] } });
      }
    } catch (e) {
      setPreviews((p) => ({ ...p, [w.id]: e instanceof Error ? e.message : String(e) }));
    }
  };

  return (
    <div className="mt-4 flex flex-col gap-3">
      <div className="flex items-center gap-2">
        <span className="text-[11.5px] font-medium text-muted">Widgets ({widgets.length})</span>
        <div className="ml-auto flex gap-1.5">
          <Button size="sm" onClick={() => add("kpi")}>
            <Gauge className="size-3.5" /> KPI
          </Button>
          <Button size="sm" onClick={() => add("chart")}>
            <BarChart3 className="size-3.5" /> Chart
          </Button>
          <Button size="sm" onClick={() => add("table")}>
            <Table2 className="size-3.5" /> Table
          </Button>
        </div>
      </div>
      {widgets.length === 0 && (
        <EmptyState icon={LayoutDashboard} title="Add your first widget" className="rounded-lg border border-dashed border-line py-8">
          KPI cards show the first cell of their query; charts and tables render the full result.
        </EmptyState>
      )}
      {widgets.map((w, i) => {
        const pv = previews[w.id];
        return (
          <div key={w.id} className="flex flex-col gap-2 rounded-[var(--radius-panel)] border border-line bg-surface p-3">
            <div className="flex flex-wrap items-center gap-2">
              <Badge tone="accent">{w.kind.toUpperCase()}</Badge>
              <Input value={w.title} onChange={(e) => upd(i, { title: e.target.value })} className="h-7 min-w-[180px] flex-1" aria-label="Widget title" />
              {w.kind === "kpi" && <Input value={w.unit ?? ""} onChange={(e) => upd(i, { unit: e.target.value || null })} placeholder="unit" className="h-7 w-20" aria-label="Unit" />}
              <Segmented
                size="sm"
                aria-label="Widget width"
                value={String(w.grid.w)}
                onChange={(v) => upd(i, { grid: { ...w.grid, w: Number(v) } })}
                options={widthOptions(w.grid.w)}
              />
              {w.kind !== "kpi" && (
                <Select value={w.grid.h} onChange={(e) => upd(i, { grid: { ...w.grid, h: Number(e.target.value) } })} className="h-7 w-[92px]" aria-label="Height">
                  <option value={3}>Short</option>
                  <option value={4}>Medium</option>
                  <option value={6}>Tall</option>
                  <option value={8}>X-tall</option>
                </Select>
              )}
              <div className="flex items-center gap-0.5">
                <IconButton label={`Move ${w.title || "widget"} up`} onClick={() => move(i, -1)} disabled={i === 0}>
                  <ArrowUp className="size-3.5" />
                </IconButton>
                <IconButton label={`Move ${w.title || "widget"} down`} onClick={() => move(i, 1)} disabled={i === widgets.length - 1}>
                  <ArrowDown className="size-3.5" />
                </IconButton>
                <IconButton
                  label={`Remove ${w.title || "widget"}`}
                  className="hover:text-danger"
                  onClick={() => onChange(widgets.filter((_, k) => k !== i))}
                >
                  <Trash2 className="size-3.5" />
                </IconButton>
              </div>
            </div>
            <div className="h-[96px] overflow-hidden rounded-md border border-line">
              <CodeEditor value={w.sql_query} onChange={(v) => upd(i, { sql_query: v })} language="sql" isDark={app.isDark} onRun={() => void preview(w)} />
            </div>
            <div className="flex items-center gap-2">
              <Button size="sm" variant="ghost" onClick={() => void preview(w)}>
                <Play className="size-3.5" /> Test query
              </Button>
              {typeof pv === "string" && <span className="truncate text-[11.5px] text-danger">{pv}</span>}
              {pv && typeof pv !== "string" && (
                <span className="text-[11.5px] text-muted">
                  {formatNumber(pv.row_count)} rows · {pv.columns.map((c) => c.name).join(", ")}
                </span>
              )}
            </div>
            {w.kind === "chart" && w.chart && (
              <ChartFields chart={w.chart} onChange={(c) => upd(i, { chart: c })} columns={pv && typeof pv !== "string" ? pv.columns.map((c) => c.name) : []} />
            )}
          </div>
        );
      })}
    </div>
  );
}
