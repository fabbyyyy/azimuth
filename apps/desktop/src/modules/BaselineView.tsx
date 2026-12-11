import {
  ArrowLeftRight,
  FileSpreadsheet,
  FileUp,
  GitCompareArrows,
  ListChecks,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  Search,
  ShieldCheck,
  Trash2,
  X,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { DataGrid } from "@/components/DataGrid";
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
  KpiCard,
  Panel,
  RowActions,
  SectionLabel,
  Segmented,
  SegmentedTabs,
  Select,
  Spinner,
  Textarea,
} from "@/components/ui/controls";
import { Modal } from "@/components/ui/Modal";
import { useAction } from "@/hooks/useAction";
import { usePersistentState } from "@/hooks/usePersistentState";
import { useApp } from "@/lib/appContext";
import { MODULE_BY_ID } from "@/lib/modules";
import { api, FILTERS, pickFile, pickSavePath } from "@/lib/tauri";
import type {
  BaselineAuditReport,
  BaselineRule,
  BaselineSet,
  Json,
  RuleOperator,
  Severity,
  SnapshotDiffReport,
  SnapshotInfo,
  TableSummary,
} from "@/lib/types";
import { cn, formatNumber, splitList, toInt, withExtension } from "@/lib/utils";

const OPERATORS: { value: RuleOperator; label: string; hint: string; needsValue: boolean }[] = [
  { value: "eq", label: "= equals", hint: "Exact value, e.g. 15", needsValue: true },
  { value: "neq", label: "≠ not equals", hint: "Value that must not appear", needsValue: true },
  { value: "gt", label: "> greater than", hint: "Number", needsValue: true },
  { value: "gte", label: "≥ greater or equal", hint: "Number", needsValue: true },
  { value: "lt", label: "< less than", hint: "Number", needsValue: true },
  { value: "lte", label: "≤ less or equal", hint: "Number", needsValue: true },
  { value: "in", label: "in list", hint: "Comma-separated: a, b, c", needsValue: true },
  { value: "not_in", label: "not in list", hint: "Comma-separated: a, b, c", needsValue: true },
  { value: "range", label: "range", hint: "min..max, e.g. -140..-44", needsValue: true },
  { value: "regex", label: "regex", hint: "Regular expression", needsValue: true },
  { value: "contains", label: "contains", hint: "Substring", needsValue: true },
  { value: "not_null", label: "not null", hint: "Value must be present", needsValue: false },
];
const opText = (op: string) => OPERATORS.find((o) => o.value === op)?.label ?? op;

const SEVERITIES: Severity[] = ["critical", "warning", "info"];
const sevTone = (s: string) => (s === "critical" ? "danger" : s === "warning" ? "warn" : "live") as "danger" | "warn" | "live";

/** Inset the first/last DataTable columns to line up with the module gutter. */
const EDGE_PAD = "[&_td:first-child]:pl-4 [&_th:first-child]:pl-4 [&_td:last-child]:pr-4 [&_th:last-child]:pr-4";

export function BaselineView() {
  const [tab, setTab] = usePersistentState<"audit" | "diff">("azimuth.baseline.tab", "audit");
  return (
    <ModuleLayout
      module={MODULE_BY_ID.baseline}
      requireProject
      projectWhat="baseline rules and audits"
      tabs={
        <div className="flex shrink-0 items-center border-b border-line-subtle px-6 py-2">
          <SegmentedTabs
            idBase="baseline"
            aria-label="Baseline mode"
            value={tab}
            onChange={setTab}
            tabs={[
              { value: "audit", label: "Baseline Audit", icon: ShieldCheck },
              { value: "diff", label: "Snapshot Diff (A vs B)", icon: GitCompareArrows },
            ]}
          />
        </div>
      }
    >
      <div id={`baseline-panel-${tab}`} role="tabpanel" aria-labelledby={`baseline-tab-${tab}`} className="h-full min-h-0">
        {tab === "audit" ? <BaselineAudit /> : <SnapshotDiff />}
      </div>
    </ModuleLayout>
  );
}

// ============================================================================
// Baseline audit
// ============================================================================

function BaselineAudit() {
  const app = useApp();
  const action = useAction();
  const [sets, setSets] = useState<BaselineSet[]>([]);
  const [setId, setSetId] = usePersistentState<string | null>("azimuth.baseline.set", null);
  const [rules, setRules] = useState<BaselineRule[]>([]);
  const [creating, setCreating] = useState(false);
  const [editRule, setEditRule] = useState<BaselineRule | null>(null);
  const [snapshots, setSnapshots] = useState<SnapshotInfo[]>([]);
  const [snapshot, setSnapshot] = useState("");
  const [keyCols, setKeyCols] = useState("");
  const [maxDisc, setMaxDisc] = useState(50000);
  const [report, setReport] = useState<BaselineAuditReport | null>(null);
  const [view, setView] = useState<"results" | "rules">("rules");

  const loadSets = useCallback(async () => {
    const r = await action.run("sets", () => api.listBaselineSets());
    if (r) {
      setSets(r);
      setSetId((id) => (id && r.some((s) => s.id === id) ? id : (r[0]?.id ?? null)));
    }
  }, [action.run, setSetId]);

  const loadRules = useCallback(async () => {
    if (!setId) return setRules([]);
    const r = await action.run("rules", () => api.listBaselineRules(setId));
    if (r) setRules(r);
  }, [action.run, setId]);

  useEffect(() => void loadSets(), [loadSets]);
  useEffect(() => void loadRules(), [loadRules]);
  useEffect(() => {
    void api.listSnapshots().then(setSnapshots).catch(() => {});
  }, []);
  useEffect(() => {
    setReport(null);
    setView("rules");
  }, [setId]);

  const current = sets.find((s) => s.id === setId) ?? null;

  const deleteSet = async (id: string) => {
    const ok = await action.run("del-set", () => api.deleteBaselineSet(id));
    if (ok !== undefined) {
      if (id === setId) setSetId(null);
      void loadSets();
    }
  };

  const deleteRule = async (id: string) => {
    const ok = await action.run("del-rule", () => api.deleteBaselineRule(id));
    if (ok !== undefined) {
      void loadRules();
      void loadSets();
    }
  };

  const importRules = async () => {
    if (!setId) return;
    const path = await pickFile({ title: "Import baseline rules (CSV / Excel)", filters: FILTERS.tabular });
    if (!path) return;
    const r = await action.run("import", () => api.importBaselineRulesFile(setId, path));
    if (r) {
      app.notify(`Imported ${formatNumber(r.imported)} of ${formatNumber(r.total_rows)} rules${r.skipped ? ` (${r.skipped} skipped)` : ""}`, r.errors.length ? "info" : "success");
      if (r.errors.length) action.setError(`Some rows were skipped: ${r.errors.slice(0, 5).join(" · ")}`);
      void loadRules();
      void loadSets();
    }
  };

  const runAudit = async () => {
    if (!setId) return;
    const r = await action.run("audit", () =>
      api.runBaselineAudit({
        set_id: setId,
        snapshot_tag: snapshot || null,
        table_overrides: {},
        key_columns: splitList(keyCols),
        max_discrepancies: toInt(maxDisc) > 0 ? toInt(maxDisc) : null,
      }),
    );
    if (r) {
      setReport(r);
      setView("results");
      app.notify(`Audit finished: ${formatNumber(r.summary.total_discrepancies)} discrepancies`, r.summary.total_discrepancies ? "info" : "success");
    }
  };

  const exportAudit = async () => {
    if (!report) return;
    const path = await pickSavePath({ title: "Export audit workbook", defaultPath: `audit_${report.set_name.replace(/\W+/g, "_")}.xlsx`, filters: FILTERS.xlsx });
    if (!path) return;
    const out = await action.run("export", () => api.exportBaselineAuditXlsx(report, withExtension(path, "xlsx")));
    if (out) app.notify(`Audit workbook saved → ${out}`);
  };

  return (
    <div className="flex h-full min-h-0">
      {/* Sets */}
      <aside className="flex w-[250px] shrink-0 flex-col border-r border-line bg-panel">
        <div className="flex min-h-10 items-center gap-1 border-b border-line-subtle px-3 py-1.5">
          <SectionLabel className="flex-1">Baseline sets</SectionLabel>
          <Button size="sm" variant="primary" onClick={() => setCreating(true)}>
            <Plus className="size-3.5" /> New
          </Button>
        </div>
        <div className="flex min-h-0 flex-1 flex-col gap-px overflow-y-auto p-1.5">
          {sets.map((s) => (
            <div
              key={s.id}
              className={cn(
                "group flex items-center gap-1 rounded-md pr-1 transition-colors duration-[120ms]",
                setId === s.id ? "bg-active" : "hover:bg-hover",
              )}
            >
              <button
                type="button"
                onClick={() => setSetId(s.id)}
                aria-current={setId === s.id ? "true" : undefined}
                className="flex min-w-0 flex-1 flex-col rounded-md px-2.5 py-1.5 text-left"
              >
                <span className={cn("truncate text-[12.5px] font-medium", setId === s.id && "text-fg")}>{s.name}</span>
                <span className="truncate text-[11px] text-muted tabular-nums">
                  {s.rule_count} rules{s.vendor ? ` · ${s.vendor}` : ""}
                </span>
              </button>
              <RowActions>
                <ConfirmButton size="icon-xs" onConfirm={() => void deleteSet(s.id)} title={`Delete set ${s.name}`} confirmLabel="Delete?">
                  <Trash2 className="size-3.5" />
                </ConfirmButton>
              </RowActions>
            </div>
          ))}
          {sets.length === 0 && !action.isBusy("sets") && <div className="px-3 py-6 text-center text-[12px] text-faint">No baseline sets yet.</div>}
        </div>
      </aside>

      <div className="flex min-w-0 flex-1 flex-col">
        {!current ? (
          <div className="flex flex-1 items-center justify-center">
            <EmptyState icon={ShieldCheck} title="Create a baseline set" action={<Button variant="primary" onClick={() => setCreating(true)}><Plus className="size-3.5" /> New baseline set</Button>}>
              A baseline set is a list of rules such as <code className="font-mono">EUtranCellFDD.qRxLevMin range -140..-44</code>. Audits check
              every loaded row against them and list each discrepancy.
            </EmptyState>
          </div>
        ) : (
          <>
            {/* Runner bar */}
            <div className="flex flex-col gap-3 border-b border-line-subtle px-6 py-3">
              <div className="flex items-center gap-3">
                <div className="min-w-0 flex-1">
                  <h2 className="truncate text-[14px] font-semibold tracking-tight">{current.name}</h2>
                  <p className="truncate text-[12px] text-muted">{current.description || `${current.rule_count} rules${current.vendor ? ` · ${current.vendor}` : ""}`}</p>
                </div>
                <div className="flex shrink-0 items-center gap-1.5">
                  <Button onClick={() => void exportAudit()} disabled={!report || action.isBusy("export")}>
                    {action.isBusy("export") ? <Spinner /> : <FileSpreadsheet className="size-3.5" />} Export Excel
                  </Button>
                  <Button variant="primary" onClick={() => void runAudit()} disabled={action.isBusy("audit") || rules.length === 0}>
                    {action.isBusy("audit") ? <Spinner /> : <Play className="size-3.5" />} Run audit
                  </Button>
                </div>
              </div>
              <div className="flex flex-wrap items-end gap-3 rounded-[var(--radius-panel)] border border-line-subtle bg-subtle px-3 py-2.5" role="group" aria-label="Audit scope">
                <Field label="Snapshot" className="w-[220px]">
                  <Select value={snapshot} onChange={(e) => setSnapshot(e.target.value)}>
                    <option value="">Latest / untagged tables</option>
                    {snapshots
                      .filter((s) => s.snapshot_tag)
                      .map((s) => (
                        <option key={s.snapshot_tag!} value={s.snapshot_tag!}>
                          {s.snapshot_tag} ({s.dataset_count} MOs)
                        </option>
                      ))}
                  </Select>
                </Field>
                <Field label="Key columns" className="w-[200px]">
                  <Input mono value={keyCols} onChange={(e) => setKeyCols(e.target.value)} placeholder="auto-detect" />
                </Field>
                <Field label="Max discrepancies" className="w-[140px]">
                  <Input type="number" min={0} step={1} value={maxDisc} onChange={(e) => setMaxDisc(toInt(e.target.value))} className="tabular-nums" />
                </Field>
              </div>
            </div>
            {action.error && <Banner className="mx-6 mt-3" onClose={() => action.setError(null)}>{action.error}</Banner>}
            <div className="flex items-center gap-2 px-6 pt-3">
              <SegmentedTabs
                idBase="baseline-audit"
                aria-label="Audit view"
                value={view}
                onChange={setView}
                tabs={[
                  { value: "rules", label: "Rules", icon: ListChecks, count: formatNumber(rules.length) },
                  { value: "results", label: "Results", icon: ShieldCheck, count: report ? formatNumber(report.summary.total_discrepancies) : null },
                ]}
              />
              {view === "rules" && (
                <div className="ml-auto flex gap-1.5">
                  <Button size="sm" onClick={() => void importRules()} disabled={action.isBusy("import")}>
                    {action.isBusy("import") ? <Spinner /> : <FileUp className="size-3.5" />} Import CSV/Excel
                  </Button>
                  <Button size="sm" variant="primary" onClick={() => setEditRule({ id: "", set_id: current.id, mo_name: "", param_name: "", operator: "eq", expected_value: "", severity: "warning", filter_expr: null, description: null })}>
                    <Plus className="size-3.5" /> Add rule
                  </Button>
                </div>
              )}
            </div>

            <div
              id={`baseline-audit-panel-${view}`}
              role="tabpanel"
              aria-labelledby={`baseline-audit-tab-${view}`}
              className="flex min-h-0 flex-1 flex-col overflow-y-auto px-6 py-3"
            >
              {view === "rules" ? (
                <RulesTable rules={rules} onEdit={setEditRule} onDelete={(id) => void deleteRule(id)} onImport={() => void importRules()} />
              ) : report ? (
                <AuditResults report={report} />
              ) : (
                <EmptyState icon={ListChecks} title="No audit results yet" action={<Button variant="primary" onClick={() => void runAudit()} disabled={rules.length === 0}><Play className="size-3.5" /> Run audit</Button>}>
                  Run the audit to compare loaded parameters against this baseline.
                </EmptyState>
              )}
            </div>
          </>
        )}
      </div>

      {creating && (
        <CreateSet
          onClose={() => setCreating(false)}
          onCreated={(s) => {
            setCreating(false);
            setSetId(s.id);
            void loadSets();
          }}
        />
      )}
      {editRule && (
        <RuleEditor
          rule={editRule}
          onClose={() => setEditRule(null)}
          onSaved={() => {
            setEditRule(null);
            void loadRules();
            void loadSets();
          }}
        />
      )}
    </div>
  );
}

function RulesTable({ rules, onEdit, onDelete, onImport }: { rules: BaselineRule[]; onEdit: (r: BaselineRule) => void; onDelete: (id: string) => void; onImport: () => void }) {
  const [q, setQ] = useState("");
  const filtered = rules.filter((r) => `${r.mo_name} ${r.param_name} ${r.expected_value ?? ""} ${r.description ?? ""}`.toLowerCase().includes(q.toLowerCase()));
  if (rules.length === 0) {
    return (
      <EmptyState icon={ListChecks} title="No rules in this set" action={<Button onClick={onImport}><FileUp className="size-3.5" /> Import CSV/Excel</Button>}>
        Add rules one by one or import a sheet with columns <code className="font-mono">mo_name, param_name, operator, expected_value, severity</code>.
      </EmptyState>
    );
  }
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2">
      <div className="flex items-center gap-3">
        <div className="relative w-72">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" />
          <Input value={q} onChange={(e) => setQ(e.target.value)} placeholder="Filter rules" aria-label="Filter rules" className="w-full pl-8" />
        </div>
        {q && (
          <span className="text-[11.5px] text-muted tabular-nums">
            {formatNumber(filtered.length)} of {formatNumber(rules.length)}
          </span>
        )}
      </div>
      <DataTable className="min-h-[240px] flex-1" tableClassName={EDGE_PAD}>
        <thead>
          <tr>
            <th>MO</th>
            <th>Parameter</th>
            <th>Operator</th>
            <th>Expected</th>
            <th>Severity</th>
            <th>Filter</th>
            <th>Description</th>
            <th className="w-[72px]">
              <span className="sr-only">Actions</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {filtered.map((r) => (
            <tr key={r.id} className="group">
              <td className="selectable font-mono text-[12px]">{r.mo_name}</td>
              <td className="selectable font-mono text-[12px] font-medium">{r.param_name}</td>
              <td className="text-muted">{opText(r.operator)}</td>
              <td className="selectable font-mono text-[12px]">{r.expected_value ?? <span className="text-faint">—</span>}</td>
              <td>
                <Badge tone={sevTone(r.severity)}>{r.severity}</Badge>
              </td>
              <td className="selectable max-w-[200px] truncate font-mono text-[11px] text-muted" title={r.filter_expr ?? ""}>
                {r.filter_expr ?? <span className="text-faint">—</span>}
              </td>
              <td className="max-w-[260px] truncate text-muted" title={r.description ?? ""}>
                {r.description ?? <span className="text-faint">—</span>}
              </td>
              <td>
                <RowActions className="justify-end">
                  <IconButton size="xs" label={`Edit rule ${r.mo_name}.${r.param_name}`} onClick={() => onEdit(r)}>
                    <Pencil className="size-3.5" />
                  </IconButton>
                  <ConfirmButton size="icon-xs" onConfirm={() => onDelete(r.id)} title={`Delete rule ${r.mo_name}.${r.param_name}`} confirmLabel="Delete?">
                    <Trash2 className="size-3.5" />
                  </ConfirmButton>
                </RowActions>
              </td>
            </tr>
          ))}
          {filtered.length === 0 && (
            <tr>
              <td colSpan={8} className="text-center text-faint">
                No rules match “{q}”.
              </td>
            </tr>
          )}
        </tbody>
      </DataTable>
    </div>
  );
}

function AuditResults({ report }: { report: BaselineAuditReport }) {
  const s = report.summary;
  const [sev, setSev] = useState("");
  const [mo, setMo] = useState("");
  const [q, setQ] = useState("");
  const rows = useMemo(
    () =>
      report.discrepancies
        .filter((d) => (!sev || d.severity === sev) && (!mo || d.mo_name === mo) && (!q || `${d.key_id} ${d.param_name} ${d.actual_value ?? ""}`.toLowerCase().includes(q.toLowerCase())))
        .map<Json[]>((d) => [d.severity, d.mo_name, d.key_id, d.param_name, opText(d.operator), d.expected_value, d.actual_value, d.table_name]),
    [report, sev, mo, q],
  );
  const passRate = s.evaluated_rules > 0 ? (s.passed_rules / s.evaluated_rules) * 100 : 0;
  const passTone = passRate >= 95 ? "bg-ok" : passRate >= 80 ? "bg-warn" : "bg-danger";
  return (
    <div className="flex flex-1 flex-col gap-4">
      <div className="grid grid-cols-2 gap-3 md:grid-cols-5">
        <KpiCard size="sm" label="Rules evaluated" value={formatNumber(s.evaluated_rules)} sub={`${formatNumber(s.total_rules)} total · ${s.skipped_rules} skipped`} />
        <KpiCard
          size="sm"
          label="Passed"
          value={formatNumber(s.passed_rules)}
          tone="ok"
          title={`${passRate.toFixed(1)}% of evaluated rules passed · ${formatNumber(s.total_checked_rows)} rows checked`}
          sub={
            <span className="mt-1 flex items-center gap-2">
              <span
                role="meter"
                aria-label="Pass rate"
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={Math.round(passRate)}
                className="relative h-1 min-w-0 flex-1 overflow-hidden rounded-full bg-active"
              >
                <span className={cn("absolute inset-y-0 left-0 rounded-full", passTone)} style={{ width: `${passRate}%` }} />
              </span>
              <span className="shrink-0 text-muted tabular-nums">{passRate.toFixed(passRate >= 99.95 || passRate === 0 ? 0 : 1)}%</span>
            </span>
          }
        />
        <KpiCard size="sm" label="Critical" value={formatNumber(s.discrepancies_by_severity.critical)} tone="danger" sub={`${s.failed_rules_by_severity.critical} failed rules`} />
        <KpiCard size="sm" label="Warning" value={formatNumber(s.discrepancies_by_severity.warning)} tone="warn" sub={`${s.failed_rules_by_severity.warning} failed rules`} />
        <KpiCard size="sm" label="Info" value={formatNumber(s.discrepancies_by_severity.info)} tone="live" sub={`${s.failed_rules_by_severity.info} failed rules`} />
      </div>
      {report.truncated && <Banner tone="warn">Discrepancy list truncated at the “Max discrepancies” limit — the table and Excel export only contain the first rows. Raise “Max discrepancies” and re-run the audit for the full picture.</Banner>}
      {s.missing_mo_rules > 0 && <Banner tone="info">{s.missing_mo_rules} rules reference MOs that are not loaded in this snapshot and were skipped.</Banner>}

      <Panel
        title="Per-MO summary"
        icon={ListChecks}
        aside={
          mo ? (
            <Button size="xs" variant="ghost" onClick={() => setMo("")}>
              <X className="size-3" /> Clear MO filter
            </Button>
          ) : (
            <span className="text-[11.5px] text-faint">Select an MO to filter discrepancies</span>
          )
        }
      >
        <DataTable className="max-h-[280px] rounded-t-none border-0" tableClassName={EDGE_PAD}>
          <thead>
            <tr>
              <th>MO</th>
              <th>Table</th>
              <th className="text-right">Rules</th>
              <th className="text-right">Passed</th>
              <th className="text-right">Failed</th>
              <th className="text-right">Skipped</th>
              <th className="text-right">Discrepancies</th>
            </tr>
          </thead>
          <tbody>
            {s.per_mo.map((m) => {
              const active = mo === m.mo_name;
              return (
                <tr key={m.mo_name} className={cn(active && "bg-accent-soft")}>
                  <td>
                    <button
                      type="button"
                      aria-pressed={active}
                      onClick={() => setMo(active ? "" : m.mo_name)}
                      title={active ? "Show all MOs" : `Filter discrepancies to ${m.mo_name}`}
                      className={cn(
                        "-mx-1.5 rounded-[var(--radius-chip)] px-1.5 py-0.5 font-mono text-[12px] transition-colors duration-[120ms] hover:bg-hover hover:text-fg",
                        active ? "font-semibold text-accent" : "text-fg",
                      )}
                    >
                      {m.mo_name}
                    </button>
                  </td>
                  <td className="font-mono text-[11.5px] text-muted">{m.table_name ?? <Badge tone="warn">not loaded</Badge>}</td>
                  <td className="text-right tabular-nums">{m.rules}</td>
                  <td className="text-right text-ok tabular-nums">{m.passed}</td>
                  <td className={cn("text-right tabular-nums", m.failed > 0 ? "text-danger" : "text-muted")}>{m.failed}</td>
                  <td className="text-right text-muted tabular-nums">{m.skipped}</td>
                  <td className="text-right font-medium tabular-nums">{formatNumber(m.discrepancies)}</td>
                </tr>
              );
            })}
          </tbody>
        </DataTable>
      </Panel>

      <Panel
        title="Discrepancies"
        icon={ShieldCheck}
        className="min-h-[360px] flex-1"
        bodyClassName="relative min-h-0 flex-1"
        aside={
          <>
            <div className="relative w-56">
              <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" />
              <Input value={q} onChange={(e) => setQ(e.target.value)} placeholder="Key, parameter or value" aria-label="Filter discrepancies" className="h-7 w-full pl-8" />
            </div>
            <Select value={mo} onChange={(e) => setMo(e.target.value)} className="h-7 w-40" aria-label="MO">
              <option value="">All MOs</option>
              {s.per_mo.map((m) => (
                <option key={m.mo_name}>{m.mo_name}</option>
              ))}
            </Select>
            <Select value={sev} onChange={(e) => setSev(e.target.value)} className="h-7 w-32" aria-label="Severity">
              <option value="">All severities</option>
              {SEVERITIES.map((x) => (
                <option key={x}>{x}</option>
              ))}
            </Select>
            <span className="min-w-[3ch] text-right text-[11.5px] text-muted tabular-nums">{formatNumber(rows.length)}</span>
          </>
        }
      >
        <DataGrid
          className="absolute inset-0 rounded-b-[var(--radius-panel)]"
          columns={[{ name: "severity" }, { name: "mo_name" }, { name: "key" }, { name: "param_name" }, { name: "rule" }, { name: "expected" }, { name: "actual" }, { name: "table" }]}
          rows={rows}
          emptyMessage="No discrepancies — everything matches the baseline 🎉"
          renderCell={(v, col) =>
            col.name === "severity" ? (
              <Badge tone={sevTone(String(v))}>{String(v)}</Badge>
            ) : col.name === "actual" ? (
              <span className="truncate text-danger">{v === null ? "NULL" : String(v)}</span>
            ) : col.name === "expected" ? (
              <span className="truncate text-ok">{v === null ? "—" : String(v)}</span>
            ) : undefined
          }
        />
      </Panel>
    </div>
  );
}

function CreateSet({ onClose, onCreated }: { onClose: () => void; onCreated: (s: BaselineSet) => void }) {
  const action = useAction();
  const [name, setName] = useState("");
  const [vendor, setVendor] = useState("");
  const [description, setDescription] = useState("");
  return (
    <Modal open onClose={onClose} className="max-w-[460px]" labelledBy="bs-new">
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void action.run("create", () => api.createBaselineSet(name.trim(), vendor.trim() || null, description.trim() || null)).then((s) => s && onCreated(s));
        }}
      >
        <div className="border-b border-line px-5 py-3">
          <h2 id="bs-new" className="text-[14px] font-semibold">
            New baseline set
          </h2>
        </div>
        <div className="flex flex-col gap-3 px-5 py-4">
          <Field label="Name">
            <Input data-autofocus value={name} onChange={(e) => setName(e.target.value)} placeholder="e.g. LTE golden parameters" required />
          </Field>
          <Field label="Vendor">
            <Input value={vendor} onChange={(e) => setVendor(e.target.value)} placeholder="optional" />
          </Field>
          <Field label="Description">
            <Textarea value={description} onChange={(e) => setDescription(e.target.value)} placeholder="optional" />
          </Field>
          {action.error && <Banner>{action.error}</Banner>}
        </div>
        <div className="flex justify-end gap-2 border-t border-line bg-subtle/50 px-5 py-3">
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button type="submit" variant="primary" disabled={!name.trim() || action.isBusy()}>
            {action.isBusy() && <Spinner />} Create
          </Button>
        </div>
      </form>
    </Modal>
  );
}

function RuleEditor({ rule, onClose, onSaved }: { rule: BaselineRule; onClose: () => void; onSaved: () => void }) {
  const action = useAction();
  const [r, setR] = useState<BaselineRule>(rule);
  const set = (p: Partial<BaselineRule>) => setR((x) => ({ ...x, ...p }));
  const op = OPERATORS.find((o) => o.value === r.operator) ?? OPERATORS[0]!;
  const save = async () => {
    const ok = await action.run("save", () =>
      api.upsertBaselineRule({
        ...r,
        mo_name: r.mo_name.trim(),
        param_name: r.param_name.trim(),
        expected_value: op.needsValue ? (r.expected_value ?? "").trim() || null : null,
        filter_expr: r.filter_expr?.trim() || null,
        description: r.description?.trim() || null,
      }),
    );
    if (ok) onSaved();
  };
  return (
    <Modal open onClose={onClose} className="max-w-[600px]" labelledBy="rule-editor">
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void save();
        }}
      >
        <div className="flex items-center border-b border-line px-5 py-3">
          <h2 id="rule-editor" className="text-[14px] font-semibold">
            {rule.id ? "Edit rule" : "Add rule"}
          </h2>
          <Button variant="ghost" size="icon" className="ml-auto" onClick={onClose} aria-label="Close">
            <X className="size-4" />
          </Button>
        </div>
        <div className="grid grid-cols-2 gap-3 px-5 py-4">
          <Field label="MO name">
            <Input data-autofocus mono value={r.mo_name} onChange={(e) => set({ mo_name: e.target.value })} placeholder="EUtranCellFDD" required />
          </Field>
          <Field label="Parameter">
            <Input mono value={r.param_name} onChange={(e) => set({ param_name: e.target.value })} placeholder="qRxLevMin" required />
          </Field>
          <Field label="Operator">
            <Select value={r.operator} onChange={(e) => set({ operator: e.target.value })}>
              {OPERATORS.map((o) => (
                <option key={o.value} value={o.value}>
                  {o.label}
                </option>
              ))}
            </Select>
          </Field>
          <Field label="Expected value" hint={op.hint}>
            <Input mono value={r.expected_value ?? ""} onChange={(e) => set({ expected_value: e.target.value })} disabled={!op.needsValue} required={op.needsValue} />
          </Field>
          <Field label="Severity">
            <Segmented
              value={(SEVERITIES.includes(r.severity as Severity) ? r.severity : "warning") as Severity}
              onChange={(v) => set({ severity: v })}
              options={SEVERITIES.map((s) => ({ value: s, label: s[0]!.toUpperCase() + s.slice(1) }))}
            />
          </Field>
          <Field label="Row filter (optional)" hint="SQL predicate limiting checked rows, e.g. administrativeState = 'UNLOCKED'">
            <Input mono value={r.filter_expr ?? ""} onChange={(e) => set({ filter_expr: e.target.value || null })} />
          </Field>
          <Field label="Description" className="col-span-2">
            <Textarea value={r.description ?? ""} onChange={(e) => set({ description: e.target.value || null })} className="min-h-[52px]" />
          </Field>
        </div>
        {action.error && <Banner className="mx-5 mb-3">{action.error}</Banner>}
        <div className="flex justify-end gap-2 border-t border-line bg-subtle/50 px-5 py-3">
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button type="submit" variant="primary" disabled={!r.mo_name.trim() || !r.param_name.trim() || action.isBusy()}>
            {action.isBusy() && <Spinner />} Save rule
          </Button>
        </div>
      </form>
    </Modal>
  );
}

// ============================================================================
// Snapshot diff
// ============================================================================

function SnapshotDiff() {
  const app = useApp();
  const action = useAction();
  const [tables, setTables] = useState<TableSummary[]>([]);
  const [left, setLeft] = usePersistentState("azimuth.diff.left", "");
  const [right, setRight] = usePersistentState("azimuth.diff.right", "");
  const [keys, setKeys] = useState("");
  const [compare, setCompare] = useState("");
  const [ignore, setIgnore] = useState("");
  const [maxRows, setMaxRows] = useState(10000);
  const [report, setReport] = useState<SnapshotDiffReport | null>(null);
  const [view, setView] = useState<"changed" | "added" | "removed" | "columns">("changed");
  const [q, setQ] = useState("");

  const loadTables = useCallback(async () => {
    const r = await action.run("tables", () => api.listTables());
    if (r) {
      setTables(r);
      // Persisted picks may come from another project or a dropped table.
      const known = (name: string) => r.some((t) => t.name === name);
      setLeft((cur) => (cur && !known(cur) ? "" : cur));
      setRight((cur) => (cur && !known(cur) ? "" : cur));
    }
  }, [action.run, setLeft, setRight]);
  useEffect(() => void loadTables(), [loadTables]);

  const run = async () => {
    const r = await action.run("diff", () =>
      api.runSnapshotDiff({
        left_table: left,
        right_table: right,
        key_columns: splitList(keys),
        compare_columns: splitList(compare),
        ignore_columns: splitList(ignore),
        max_rows: toInt(maxRows) > 0 ? toInt(maxRows) : null,
      }),
    );
    if (r) {
      setReport(r);
      setView(r.changed_count ? "changed" : r.added_count ? "added" : r.removed_count ? "removed" : "changed");
    }
  };

  const exportDiff = async () => {
    if (!report) return;
    const path = await pickSavePath({ title: "Export diff workbook", defaultPath: `diff_${report.left_table}_vs_${report.right_table}.xlsx`, filters: FILTERS.xlsx });
    if (!path) return;
    const out = await action.run("export", () => api.exportSnapshotDiffXlsx(report, withExtension(path, "xlsx")));
    if (out) app.notify(`Diff workbook saved → ${out}`);
  };

  const tableOptions = (
    <>
      <option value="">Choose a table…</option>
      {tables.map((t) => (
        <option key={t.name} value={t.name}>
          {t.name}
          {t.snapshot_tag ? `  [${t.snapshot_tag}]` : ""} · {formatNumber(t.row_count)} rows
        </option>
      ))}
    </>
  );

  const changes = useMemo(() => {
    if (!report) return [];
    const ql = q.toLowerCase();
    return report.cell_changes.filter((c) => !ql || `${c.key} ${c.column} ${c.left_value ?? ""} ${c.right_value ?? ""}`.toLowerCase().includes(ql));
  }, [report, q]);

  return (
    <div className="flex h-full min-h-0 flex-col overflow-y-auto">
      <div className="flex flex-col gap-3 border-b border-line-subtle px-6 py-4">
        <div className="flex flex-wrap items-end gap-3">
          <Field
            label={
              <span className="flex items-center gap-1.5">
                <Badge tone="danger" className="font-mono">A</Badge> Left (older)
              </span>
            }
            className="min-w-[240px] flex-1"
          >
            <Select value={left} onChange={(e) => setLeft(e.target.value)} className="font-mono text-[12px]" aria-label="A · Left (older) table">
              {tableOptions}
            </Select>
          </Field>
          <IconButton
            size="md"
            label="Swap A and B"
            onClick={() => {
              setLeft(right);
              setRight(left);
            }}
          >
            <ArrowLeftRight className="size-4" />
          </IconButton>
          <Field
            label={
              <span className="flex items-center gap-1.5">
                <Badge tone="ok" className="font-mono">B</Badge> Right (newer)
              </span>
            }
            className="min-w-[240px] flex-1"
          >
            <Select value={right} onChange={(e) => setRight(e.target.value)} className="font-mono text-[12px]" aria-label="B · Right (newer) table">
              {tableOptions}
            </Select>
          </Field>
          <IconButton size="md" label="Refresh tables" onClick={() => void loadTables()}>
            {action.isBusy("tables") ? <Spinner /> : <RefreshCw className="size-3.5" />}
          </IconButton>
        </div>
        <div className="flex flex-wrap items-end gap-3">
          <Field label="Key columns" hint="Empty = auto-detect" className="w-[220px]">
            <Input mono value={keys} onChange={(e) => setKeys(e.target.value)} placeholder="auto" />
          </Field>
          <Field label="Compare only" hint="Empty = all shared columns" className="w-[220px]">
            <Input mono value={compare} onChange={(e) => setCompare(e.target.value)} placeholder="all" />
          </Field>
          <Field label="Ignore columns" hint="e.g. FILENAME, DATETIME" className="w-[220px]">
            <Input mono value={ignore} onChange={(e) => setIgnore(e.target.value)} placeholder="none" />
          </Field>
          <Field label="Max rows / list" className="w-[120px]">
            <Input type="number" min={0} step={1} value={maxRows} onChange={(e) => setMaxRows(toInt(e.target.value))} className="tabular-nums" />
          </Field>
          <div className="ml-auto flex gap-1.5">
            <Button onClick={() => void exportDiff()} disabled={!report || action.isBusy("export")}>
              {action.isBusy("export") ? <Spinner /> : <FileSpreadsheet className="size-3.5" />} Export Excel
            </Button>
            <Button variant="primary" onClick={() => void run()} disabled={!left || !right || left === right || action.isBusy("diff")}>
              {action.isBusy("diff") ? <Spinner /> : <GitCompareArrows className="size-3.5" />} Run diff
            </Button>
          </div>
        </div>
        {action.error && <Banner onClose={() => action.setError(null)}>{action.error}</Banner>}
      </div>

      {!report ? (
        <EmptyState icon={GitCompareArrows} title="Compare two snapshots" className="flex-1">
          Load the same MO twice with different snapshot tags (e.g. <code className="font-mono">EUtranCellFDD__w48</code> vs{" "}
          <code className="font-mono">EUtranCellFDD__w49</code>), then pick them as A and B to see changed parameters, added and removed rows.
        </EmptyState>
      ) : (
        <div className="flex flex-1 flex-col gap-4 px-6 py-4">
          <div className="grid grid-cols-2 gap-3 md:grid-cols-4">
            <KpiCard size="sm" label="Changed rows" value={formatNumber(report.changed_count)} tone="warn" sub={`${formatNumber(report.cell_change_count)} cells`} />
            <KpiCard size="sm" label="Added rows" value={formatNumber(report.added_count)} tone="ok" sub={`B has ${formatNumber(report.right_row_count)} rows`} />
            <KpiCard size="sm" label="Removed rows" value={formatNumber(report.removed_count)} tone="danger" sub={`A has ${formatNumber(report.left_row_count)} rows`} />
            <KpiCard size="sm" label="Unchanged rows" value={formatNumber(report.unchanged_count)} sub={`${report.duration_ms} ms`} />
          </div>
          <div className="flex flex-wrap items-center gap-2 text-[12px] text-muted">
            <span>Keys:</span>
            {report.key_columns.map((k) => (
              <Badge key={k} tone="accent">
                {k}
              </Badge>
            ))}
            <span className="ml-2">{report.compared_columns.length} compared columns</span>
            {report.left_only_columns.length > 0 && <Badge tone="danger" title={report.left_only_columns.join(", ")}>{report.left_only_columns.length} only in A</Badge>}
            {report.right_only_columns.length > 0 && <Badge tone="ok" title={report.right_only_columns.join(", ")}>{report.right_only_columns.length} only in B</Badge>}
            {report.truncated && <Badge tone="warn">lists truncated</Badge>}
          </div>

          <div className="flex items-center gap-2">
            <SegmentedTabs
              idBase="baseline-diff"
              aria-label="Diff view"
              value={view}
              onChange={setView}
              tabs={[
                { value: "changed", label: "Changed", count: formatNumber(report.cell_changes.length), title: "Changed parameters" },
                { value: "added", label: "Added", count: formatNumber(report.added_rows.length) },
                { value: "removed", label: "Removed", count: formatNumber(report.removed_rows.length) },
                { value: "columns", label: "By column", count: formatNumber(report.column_changes.length) },
              ]}
            />
            {view === "changed" && (
              <div className="relative ml-auto w-64">
                <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" />
                <Input value={q} onChange={(e) => setQ(e.target.value)} placeholder="Filter key, column, value" aria-label="Filter changed parameters" className="w-full pl-8" />
              </div>
            )}
          </div>

          <div
            id={`baseline-diff-panel-${view}`}
            role="tabpanel"
            aria-labelledby={`baseline-diff-tab-${view}`}
            className="relative min-h-[360px] flex-1 overflow-hidden rounded-[var(--radius-panel)] border border-line bg-surface"
          >
            {view === "changed" && (
              <DataGrid
                className="absolute inset-0"
                columns={[{ name: "key" }, { name: "column" }, { name: `A · ${report.left_table}` }, { name: `B · ${report.right_table}` }]}
                rows={changes.map((c) => [c.key, c.column, c.left_value, c.right_value])}
                emptyMessage="No changed parameters"
                renderCell={(v, col) =>
                  col.name.startsWith("A · ") ? (
                    <span className="-mx-2.5 flex h-full w-[calc(100%+20px)] items-center truncate bg-danger/8 px-2.5 text-danger line-through decoration-danger/40">
                      {v === null ? "NULL" : String(v)}
                    </span>
                  ) : col.name.startsWith("B · ") ? (
                    <span className="-mx-2.5 flex h-full w-[calc(100%+20px)] items-center truncate bg-ok/8 px-2.5 font-medium text-ok">
                      {v === null ? "NULL" : String(v)}
                    </span>
                  ) : undefined
                }
              />
            )}
            {view === "added" && (
              <DataGrid
                className="absolute inset-0"
                columns={[{ name: "key" }, ...report.right_columns.map((c) => ({ name: c }))]}
                rows={report.added_rows.map((r) => [r.key, ...r.values])}
                emptyMessage="No added rows"
              />
            )}
            {view === "removed" && (
              <DataGrid
                className="absolute inset-0"
                columns={[{ name: "key" }, ...report.left_columns.map((c) => ({ name: c }))]}
                rows={report.removed_rows.map((r) => [r.key, ...r.values])}
                emptyMessage="No removed rows"
              />
            )}
            {view === "columns" && (
              <DataTable className="absolute inset-0 rounded-none border-0" tableClassName={EDGE_PAD}>
                <thead>
                  <tr>
                    <th>Column</th>
                    <th className="text-right">Changed rows</th>
                    <th className="w-1/2">
                      <span className="sr-only">Share</span>
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {[...report.column_changes]
                    .sort((a, b) => b.changed - a.changed)
                    .map((c) => {
                      const max = Math.max(1, ...report.column_changes.map((x) => x.changed));
                      return (
                        <tr key={c.column}>
                          <td>
                            <button
                              type="button"
                              onClick={() => {
                                setQ(c.column);
                                setView("changed");
                              }}
                              title={`Show changes in ${c.column}`}
                              className="-mx-1.5 rounded-[var(--radius-chip)] px-1.5 py-0.5 font-mono text-[12px] transition-colors duration-[120ms] hover:bg-hover hover:text-accent"
                            >
                              {c.column}
                            </button>
                          </td>
                          <td className="text-right tabular-nums">{formatNumber(c.changed)}</td>
                          <td>
                            <div className="h-1.5 rounded-full bg-warn/70" style={{ width: `${(c.changed / max) * 100}%` }} />
                          </td>
                        </tr>
                      );
                    })}
                </tbody>
              </DataTable>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
