import { CircleCheck, CircleX, FileCode2, Play, RefreshCw, ShieldAlert, Square, TerminalSquare, Timer } from "lucide-react";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { CodeEditor } from "@/components/CodeEditor";
import { ModuleLayout } from "@/components/ModuleShell";
import { Button, IconButton } from "@/components/ui/Button";
import {
  Badge,
  Banner,
  Field,
  Input,
  PathInput,
  Segmented,
  SegmentedTabs,
  Select,
  Spinner,
  Splitter,
  Switch,
  useSplitterSize,
} from "@/components/ui/controls";
import { useAction } from "@/hooks/useAction";
import { fetchIfTerminal, useJobWatcher } from "@/hooks/useJobWatcher";
import { usePersistentState } from "@/hooks/usePersistentState";
import { useApp } from "@/lib/appContext";
import { MODULE_BY_ID } from "@/lib/modules";
import { api, FILTERS, pickFile } from "@/lib/tauri";
import type { JobInfo, ScriptLanguage, ScriptRunRequest, ScriptRunResult, ScriptRuntime } from "@/lib/types";
import { cn, formatBytes, formatDuration, formatNumber, modKey, toInt } from "@/lib/utils";

const STREAM_ID = "script-output";

const lineCount = (text: string | null | undefined) => {
  if (!text) return 0;
  const n = text.split(/\r?\n/).length;
  return text.endsWith("\n") ? n - 1 : n;
};
const byteLength = (text: string | null | undefined) => (text ? new TextEncoder().encode(text).length : 0);

const PY_CONNECT = `import os
import duckdb

# Azimuth exposes the project database to scripts through environment variables.
db_path = os.environ["AZIMUTH_DB_PATH"]
writable = os.environ.get("AZIMUTH_WRITE_ACCESS") == "1"
con = duckdb.connect(db_path, read_only=not writable)
`;

const TEMPLATES: { id: string; label: string; language: ScriptLanguage; code: string }[] = [
  {
    id: "py-tables",
    label: "Python · List project tables",
    language: "python",
    code: `${PY_CONNECT}
rows = con.execute("""
    SELECT table_name, estimated_size AS rows
    FROM duckdb_tables()
    WHERE NOT starts_with(table_name, '_azimuth')
    ORDER BY table_name
""").fetchall()

print(f"{len(rows)} tables in {os.environ.get('AZIMUTH_PROJECT_NAME', 'project')}")
for name, n in rows:
    print(f"  {name:<40} {n:>12,}")
`,
  },
  {
    id: "py-query",
    label: "Python · Query a table",
    language: "python",
    code: `${PY_CONNECT}
TABLE = "EUtranCellFDD"  # change me

df = con.execute(f'SELECT * FROM "{TABLE}" LIMIT 20').fetchdf()
print(df.to_string())
`,
  },
  {
    id: "py-derived",
    label: "Python · Create a derived table (needs write access)",
    language: "python",
    code: `${PY_CONNECT}
if not writable:
    raise SystemExit("Enable 'Write access' to create tables.")

con.execute("""
    CREATE OR REPLACE TABLE my_summary AS
    SELECT table_name, estimated_size AS rows
    FROM duckdb_tables()
    WHERE NOT starts_with(table_name, '_azimuth')
""")
print("my_summary created:", con.execute("SELECT count(*) FROM my_summary").fetchone()[0], "rows")
`,
  },
  {
    id: "py-stdlib",
    label: "Python · Environment check (no packages)",
    language: "python",
    code: `import os, platform, sys

print("Python", sys.version.split()[0], "on", platform.platform())
for key in ("AZIMUTH_DB_PATH", "AZIMUTH_PROJECT_NAME", "AZIMUTH_WRITE_ACCESS"):
    print(f"{key} = {os.environ.get(key)}")
`,
  },
  {
    id: "sh-env",
    label: "Shell · Inspect environment",
    language: "shell",
    code: `echo "Project: $AZIMUTH_PROJECT_NAME"
echo "Database: $AZIMUTH_DB_PATH"
echo "Write access: $AZIMUTH_WRITE_ACCESS"
ls -lh "$AZIMUTH_DB_PATH"
`,
  },
];

export function ScriptStudioView() {
  const app = useApp();
  const action = useAction();
  const [runtimes, setRuntimes] = useState<ScriptRuntime[] | null>(null);
  const [runtimeKey, setRuntimeKey] = usePersistentState<string>("azimuth.scripts.runtime", "");
  const [codeByLang, setCodeByLang] = usePersistentState<Record<ScriptLanguage, string>>("azimuth.scripts.code", {
    python: TEMPLATES[0]!.code,
    shell: TEMPLATES[4]!.code,
  });
  const [source, setSource] = usePersistentState<"editor" | "file">("azimuth.scripts.source", "editor");
  const [filePath, setFilePath] = usePersistentState("azimuth.scripts.file", "");
  const [args, setArgs] = useState("");
  const [writeAccess, setWriteAccess] = useState(false);
  const [timeout, setTimeoutSecs] = usePersistentState("azimuth.scripts.timeout", 120);
  const [asJob, setAsJob] = usePersistentState("azimuth.scripts.asJob", true);
  const [jobId, setJobId] = useState<string | null>(null);
  const [result, setResult] = useState<ScriptRunResult | null>(null);
  const [stream, setStream] = useState<"stdout" | "stderr">("stdout");
  const splitRef = useRef<HTMLDivElement>(null);
  const [splitW, setSplitW] = useState(0);
  const maxEditorW = Math.max(360, splitW - 300);
  const [editorW, setEditorW] = useSplitterSize("azimuth.scripts.editorW", 620, 320, maxEditorW);

  // Track the split container so the editor pane can't squeeze the output away.
  useLayoutEffect(() => {
    const el = splitRef.current;
    if (!el) return;
    setSplitW(el.getBoundingClientRect().width);
    const ro = new ResizeObserver(([e]) => e && setSplitW(e.contentRect.width));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const detect = useCallback(async () => {
    const r = await action.run("detect", () => api.detectScriptRuntimes());
    if (r) {
      setRuntimes(r);
      setRuntimeKey((k) => (r.some((x) => (x.path ?? x.name) === k && x.available) ? k : (r.find((x) => x.available)?.path ?? r.find((x) => x.available)?.name ?? "")));
    }
  }, [action.run, setRuntimeKey]);
  useEffect(() => void detect(), [detect]);

  const runtime = useMemo(() => runtimes?.find((r) => (r.path ?? r.name) === runtimeKey) ?? null, [runtimes, runtimeKey]);
  const language: ScriptLanguage = runtime?.language ?? "python";
  const code = codeByLang[language] ?? "";

  // The active job id lives in a ref too, so the event filter and the
  // post-start terminal check see it synchronously. `settledRef` makes sure a
  // job is handled once even when both its terminal event and the immediate
  // `getJob` check observe completion.
  const jobIdRef = useRef<string | null>(null);
  const settledRef = useRef<Set<string>>(new Set());

  const settleJob = useCallback(
    (job: JobInfo) => {
      if (settledRef.current.has(job.id)) return;
      settledRef.current.add(job.id);
      const r = job.result as ScriptRunResult | null;
      if (r) {
        setResult(r);
        setStream(r.stdout || !r.stderr ? "stdout" : "stderr");
      } else if (job.status !== "completed") {
        action.setError(job.error ?? `Script ${job.status}`);
      }
      if (jobIdRef.current === job.id) {
        jobIdRef.current = null;
        setJobId(null);
      }
    },
    [action.setError],
  );

  useJobWatcher(
    (e) => e.job_id === jobIdRef.current,
    (e) => {
      if (settledRef.current.has(e.job_id)) return;
      void api
        .getJob(e.job_id)
        .then(settleJob)
        .catch((err: Error) => {
          if (settledRef.current.has(e.job_id)) return;
          settledRef.current.add(e.job_id);
          action.setError(err.message);
          if (jobIdRef.current === e.job_id) {
            jobIdRef.current = null;
            setJobId(null);
          }
        });
    },
  );

  const run = async () => {
    const request: Partial<ScriptRunRequest> = {
      language,
      code: source === "editor" ? code : null,
      file_path: source === "file" ? filePath.trim() : null,
      args: args.trim() ? args.trim().split(/\s+/) : [],
      interpreter: runtime?.path ?? null,
      write_access: writeAccess,
      timeout_secs: toInt(timeout) > 0 ? toInt(timeout) : null,
    };
    setResult(null);
    if (asJob) {
      const id = await action.run("run", () => api.startScriptJob(request));
      if (id) {
        jobIdRef.current = id;
        setJobId(id);
        app.notify("Script started as a background job", "info");
        // Fast scripts may already be done before the terminal event could be
        // matched against this id — settle them right away.
        const done = await fetchIfTerminal(id);
        if (done) settleJob(done);
      }
    } else {
      const r = await action.run("run", () => api.runLocalScript(request));
      if (r) {
        setResult(r);
        setStream(r.stdout || !r.stderr ? "stdout" : "stderr");
      }
    }
  };

  const stop = async () => {
    if (jobId) await action.run("stop", () => api.cancelJob(jobId));
  };

  const running = !!jobId || action.isBusy("run");
  const canRun = !running && (source === "editor" ? code.trim().length > 0 : filePath.trim().length > 0) && (!runtimes || runtimes.some((r) => r.available));
  const noInterpreter = !!runtimes && !runtimes.some((r) => r.available);
  const failed = !!result && !result.success;
  const streamText = (k: "stdout" | "stderr") => (k === "stdout" ? result?.stdout : result?.stderr);
  const streamTitle = (k: "stdout" | "stderr") => {
    const t = streamText(k);
    const truncated = k === "stdout" ? result?.stdout_truncated : result?.stderr_truncated;
    return result ? `${formatNumber(lineCount(t))} lines · ${formatBytes(byteLength(t))}${truncated ? " · truncated" : ""}` : undefined;
  };

  return (
    <ModuleLayout module={MODULE_BY_ID.scripts} compact>
      <div className="flex h-full min-h-0 flex-col">
        {/* Toolbar · row 1: runtime, template, run */}
        <div role="toolbar" aria-label="Script runtime" className="flex flex-wrap items-center gap-2 border-b border-line-subtle bg-surface px-5 py-2">
          <div className="flex items-center gap-1">
            <Select
              value={runtimeKey}
              onChange={(e) => setRuntimeKey(e.target.value)}
              className="w-[240px]"
              aria-label="Runtime"
              title="Interpreter used to run the script"
            >
              {!runtimes && <option value="">Detecting…</option>}
              {runtimes?.map((r) => (
                <option key={r.path ?? r.name} value={r.path ?? r.name} disabled={!r.available}>
                  {r.name} {r.version ?? ""} {r.available ? "" : "(not found)"}
                </option>
              ))}
            </Select>
            <IconButton label="Re-detect runtimes" onClick={() => void detect()}>
              {action.isBusy("detect") ? <Spinner /> : <RefreshCw className="size-3.5" />}
            </IconButton>
          </div>
          <div className="flex items-center gap-1.5">
            {runtime && <Badge>{runtime.language}</Badge>}
            {runtime?.language === "python" &&
              (runtime.duckdb_installed ? (
                <Badge tone="ok">duckdb {runtime.duckdb_version}</Badge>
              ) : (
                <Badge tone="warn" title="pip install duckdb">
                  duckdb package missing
                </Badge>
              ))}
          </div>
          <span aria-hidden className="mx-1 h-4 w-px bg-line" />
          <Select
            value=""
            aria-label="Starter template"
            className="w-[250px]"
            onChange={(e) => {
              const t = TEMPLATES.find((x) => x.id === e.target.value);
              if (!t) return;
              const target = runtimes?.find((r) => r.available && r.language === t.language);
              if (target) setRuntimeKey(target.path ?? target.name);
              setCodeByLang((c) => ({ ...c, [t.language]: t.code }));
              setSource("editor");
            }}
          >
            <option value="">Insert a template…</option>
            {TEMPLATES.map((t) => (
              <option key={t.id} value={t.id}>
                {t.label}
              </option>
            ))}
          </Select>
          <div className="ml-auto flex items-center gap-1.5">
            {jobId && (
              <Button variant="danger" onClick={() => void stop()}>
                {action.isBusy("stop") ? <Spinner /> : <Square className="size-3.5" />} Stop
              </Button>
            )}
            <Button variant="primary" onClick={() => void run()} disabled={!canRun} title={`Run (${modKey}+Enter)`}>
              {running ? <Spinner /> : <Play className="size-3.5" />} Run
              <span className="text-[10.5px] opacity-70">{modKey}↵</span>
            </Button>
          </div>
        </div>

        {/* Toolbar · row 2: run options */}
        <div role="group" aria-label="Run options" className="flex min-h-9 flex-wrap items-center gap-x-5 gap-y-1.5 border-b border-line-subtle bg-panel px-5 py-1.5">
          <span title="Pauses the app's database lock so the script can write to the project">
            <Switch checked={writeAccess} onChange={setWriteAccess} label={<span className="text-[12px]">Write access</span>} />
          </span>
          {writeAccess && (
            <Badge tone="warn" title="The app's DuckDB lock is paused while the script runs">
              <ShieldAlert className="size-3" /> Script can modify the project
            </Badge>
          )}
          <span title="Cancellable, with logs in the Jobs drawer">
            <Switch checked={asJob} onChange={setAsJob} label={<span className="text-[12px]">Run as job</span>} />
          </span>
          <label className="flex items-center gap-1.5 text-[12px] text-muted" title="0 disables the timeout">
            Timeout
            <Input
              type="number"
              min={0}
              value={timeout}
              step={1}
              onChange={(e) => setTimeoutSecs(toInt(e.target.value))}
              className="h-7 w-[72px] text-right tabular-nums"
            />
            <span className="text-faint">s</span>
          </label>
        </div>

        {noInterpreter && (
          <Banner tone="warn" className="mx-5 mt-3">
            No Python or shell interpreter was found on this machine. Install Python 3 and click{" "}
            <span className="font-medium">Re-detect</span>.
          </Banner>
        )}
        {!app.project && (
          <Banner tone="info" className="mx-5 mt-3">
            No project is open — scripts still run, but <code className="font-mono">AZIMUTH_DB_PATH</code> won't be set.
          </Banner>
        )}
        {action.error && <Banner className="mx-5 mt-3" onClose={() => action.setError(null)}>{action.error}</Banner>}

        <div ref={splitRef} className={cn("flex min-h-0 flex-1", (noInterpreter || !app.project || action.error) && "mt-3 border-t border-line-subtle")}>
          {/* Source */}
          <div style={{ width: editorW }} className="flex min-h-0 min-w-0 shrink-0 flex-col">
            <div className="flex h-9 shrink-0 items-center gap-2 border-b border-line-subtle px-3">
              <Segmented
                size="sm"
                aria-label="Script source"
                value={source}
                onChange={setSource}
                options={[
                  { value: "editor", label: "Editor" },
                  { value: "file", label: "Script file" },
                ]}
              />
              <Input
                value={args}
                onChange={(e) => setArgs(e.target.value)}
                placeholder="arguments (optional)"
                aria-label="Script arguments"
                className="ml-auto h-7 w-56 min-w-0 font-mono text-[11.5px]"
              />
            </div>
            {source === "editor" ? (
              <div className="min-h-0 flex-1">
                <CodeEditor
                  value={code}
                  onChange={(v) => setCodeByLang((c) => ({ ...c, [language]: v }))}
                  language={language === "python" ? "python" : "shell"}
                  isDark={app.isDark}
                  onRun={() => canRun && void run()}
                />
              </div>
            ) : (
              <div className="flex flex-col gap-3 p-4">
                <Field label="Script path" hint={`Runs with ${runtime?.name ?? "the selected runtime"}.`}>
                  <PathInput
                    value={filePath}
                    onChange={setFilePath}
                    onBrowse={() => void pickFile({ title: "Choose a script", filters: FILTERS.scripts }).then((p) => p && setFilePath(p))}
                    placeholder="/path/to/script.py"
                  />
                </Field>
              </div>
            )}
          </div>

          <Splitter orientation="vertical" value={editorW} onChange={setEditorW} min={320} max={maxEditorW} aria-label="Resize editor and output" />

          {/* Output */}
          <div className="flex min-h-0 min-w-0 flex-1 flex-col bg-panel">
            <div className="flex min-h-9 shrink-0 flex-wrap items-center gap-2 border-b border-line-subtle px-3 py-1">
              <TerminalSquare aria-hidden className="size-3.5 text-accent" />
              <span className="text-[12px] font-medium">Output</span>
              {result && (
                <>
                  {result.success ? (
                    <Badge tone="ok">
                      <CircleCheck className="size-3" /> exit {result.exit_code ?? 0}
                    </Badge>
                  ) : (
                    <Badge tone="danger">
                      <CircleX className="size-3" /> exit {result.exit_code ?? "—"}
                    </Badge>
                  )}
                  <Badge>
                    <Timer className="size-3" /> {formatDuration(result.duration_ms)}
                  </Badge>
                  {result.timed_out && <Badge tone="warn">timed out</Badge>}
                  {result.cancelled && <Badge tone="warn">cancelled</Badge>}
                  {result.db_released && <Badge tone="live">DB lock released</Badge>}
                </>
              )}
              {running && (
                <Badge tone="live">
                  <Spinner className="size-3" /> running
                </Badge>
              )}
              <SegmentedTabs
                size="sm"
                idBase={STREAM_ID}
                aria-label="Output stream"
                className="ml-auto"
                value={stream}
                onChange={setStream}
                tabs={[
                  {
                    value: "stdout",
                    label: `stdout${result?.stdout_truncated ? " (truncated)" : ""}`,
                    count: result ? formatNumber(lineCount(result.stdout)) : null,
                    title: streamTitle("stdout"),
                  },
                  {
                    value: "stderr",
                    label: (
                      <span className={cn(failed && result?.stderr && "text-danger")}>
                        stderr{result?.stderr_truncated ? " (truncated)" : ""}
                      </span>
                    ),
                    count: result ? formatNumber(lineCount(result.stderr)) : null,
                    title: streamTitle("stderr"),
                  },
                ]}
              />
            </div>
            <div
              role="tabpanel"
              id={`${STREAM_ID}-panel-${stream}`}
              aria-labelledby={`${STREAM_ID}-tab-${stream}`}
              className="min-h-0 flex-1 overflow-auto"
            >
              {result ? (
                <pre
                  className={cn(
                    "selectable p-4 font-mono text-[12px] leading-relaxed whitespace-pre-wrap",
                    stream === "stderr" && failed && "text-danger",
                  )}
                >
                  {streamText(stream) || <span className="text-faint italic">(empty)</span>}
                </pre>
              ) : (
                <div className="flex h-full flex-col items-center justify-center gap-2 p-8 text-center text-[12.5px] text-muted">
                  <FileCode2 aria-hidden className="size-6 text-faint" />
                  {running ? "Waiting for the script to finish…" : `Run a script to see its output. ${modKey}+Enter works inside the editor.`}
                </div>
              )}
              {result?.interpreter && (
                <div className="border-t border-line-subtle px-4 py-1.5 font-mono text-[10.5px] text-faint">{result.interpreter}</div>
              )}
            </div>
          </div>
        </div>
      </div>
    </ModuleLayout>
  );
}
