import {
  ArrowDownToLine,
  Check,
  ChevronDown,
  ChevronUp,
  Copy,
  Eraser,
  FlaskConical,
  Gauge,
  Hourglass,
  ScrollText,
  Square,
  Timer,
} from "lucide-react";
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import type { JobsController } from "@/hooks/useJobs";
import { inTauri } from "@/lib/tauri";
import { isTerminal, type JobInfo, type JobStatus, type LogLine } from "@/lib/types";
import { cn, formatBytes, formatDuration, formatNumber, formatTime, modKey } from "@/lib/utils";
import { Button } from "./ui/Button";
import { SegmentedTabs, Splitter, useSplitterSize } from "./ui/controls";
import { ProgressBar } from "./ui/ProgressBar";
import { StatusBadge, StatusIcon } from "./ui/StatusBadge";

interface Props {
  open: boolean;
  onToggle: () => void;
  controller: JobsController;
}

const BAR_H = 32;
const MIN_H = 200;
const DEFAULT_H = 280;

const levelTone: Record<LogLine["level"], string> = {
  debug: "text-faint",
  info: "text-muted",
  warn: "text-warn",
  error: "text-danger",
};

type LogFilter = "all" | "warn" | "error";

const passes: Record<LogFilter, (l: LogLine) => boolean> = {
  all: () => true,
  warn: (l) => l.level === "warn" || l.level === "error",
  error: (l) => l.level === "error",
};

const terminalVerb: Partial<Record<JobStatus, string>> = {
  completed: "completed",
  failed: "failed",
  cancelled: "was cancelled",
};

function progressTone(job: JobInfo) {
  if (job.status === "failed") return "danger" as const;
  if (job.status === "completed") return "ok" as const;
  if (job.status === "cancelled") return "muted" as const;
  return "live" as const;
}

/** Remaining time from byte progress and current throughput, when both are known. */
function etaMs(job: JobInfo): number | null {
  if (isTerminal(job.status) || job.total_bytes == null || job.speed_mb_s <= 0) return null;
  const left = job.total_bytes - job.processed_bytes;
  if (left <= 0) return null;
  return (left / (job.speed_mb_s * 1024 * 1024)) * 1000;
}

async function writeClipboard(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

function useViewportHeight() {
  const [h, setH] = useState(() => window.innerHeight);
  useEffect(() => {
    const on = () => setH(window.innerHeight);
    window.addEventListener("resize", on);
    return () => window.removeEventListener("resize", on);
  }, []);
  return h;
}

function JobRow({
  job,
  selected,
  onSelect,
  onCancel,
}: {
  job: JobInfo;
  selected: boolean;
  onSelect: () => void;
  onCancel: () => void;
}) {
  const live = !isTerminal(job.status);
  const eta = etaMs(job);
  return (
    <div
      role="option"
      aria-selected={selected}
      tabIndex={selected ? 0 : -1}
      data-job-id={job.id}
      onClick={onSelect}
      onKeyDown={(e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          onSelect();
        }
      }}
      className={cn(
        "group flex flex-col gap-1.5 border-b border-line-subtle px-3 py-2.5 outline-offset-[-2px] last:border-b-0",
        selected ? "bg-active" : "hover:bg-hover",
      )}
    >
      <div className="flex items-center gap-2">
        <StatusIcon status={job.status} />
        <span className="truncate text-[12.5px] font-medium">{job.title}</span>
        <span className="ml-auto shrink-0 text-[11px] text-faint tabular-nums">{formatTime(job.created_at)}</span>
      </div>
      <ProgressBar value={job.progress} indeterminate={job.status === "pending"} tone={progressTone(job)} />
      <div className="flex items-center gap-3 text-[11px] text-muted tabular-nums">
        <span className="w-9 text-fg">{Math.round(job.progress)}%</span>
        <span className="flex items-center gap-1" title="Elapsed">
          <Timer aria-hidden className="size-3 text-faint" />
          {formatDuration(job.elapsed_ms)}
        </span>
        {job.speed_mb_s > 0 && (
          <span className="flex items-center gap-1" title="Throughput">
            <Gauge aria-hidden className="size-3 text-faint" />
            {job.speed_mb_s.toFixed(1)} MB/s
          </span>
        )}
        {eta != null && (
          <span className="flex items-center gap-1" title="Estimated time remaining">
            <Hourglass aria-hidden className="size-3 text-faint" />
            {formatDuration(eta)}
          </span>
        )}
        {live && (
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onCancel();
            }}
            disabled={job.cancel_requested}
            className="ml-auto flex h-5 items-center gap-1 rounded-[var(--radius-chip)] px-1.5 text-[11px] font-medium text-danger transition-colors duration-[120ms] hover:bg-danger-soft disabled:opacity-50"
          >
            <Square aria-hidden className="size-2.5 fill-current" />
            {job.cancel_requested ? "Cancelling…" : "Cancel"}
          </button>
        )}
      </div>
    </div>
  );
}

function JobDetail({ job }: { job: JobInfo | undefined }) {
  const logRef = useRef<HTMLDivElement>(null);
  const [follow, setFollow] = useState(true);
  const [filter, setFilter] = useState<LogFilter>("all");
  const [copied, setCopied] = useState(false);

  const logs = useMemo(() => (job ? job.logs.filter(passes[filter]) : []), [job, filter]);
  const counts = useMemo(() => {
    let warn = 0;
    let error = 0;
    for (const l of job?.logs ?? []) {
      if (l.level === "error") error++;
      else if (l.level === "warn") warn++;
    }
    return { warn: warn + error, error };
  }, [job?.logs]);

  useLayoutEffect(() => {
    const el = logRef.current;
    if (el && follow) el.scrollTop = el.scrollHeight;
  }, [logs.length, follow, job?.id, filter]);

  useEffect(() => {
    if (!copied) return;
    const t = window.setTimeout(() => setCopied(false), 1200);
    return () => window.clearTimeout(t);
  }, [copied]);

  if (!job) {
    return (
      <div className="flex flex-1 flex-col items-center justify-center gap-1.5 text-[12.5px] text-faint">
        <ScrollText aria-hidden className="size-5" />
        Select a job to see its log
      </div>
    );
  }

  const eta = etaMs(job);
  const stats: [string, string][] = [
    ["Current", job.current_file ?? "—"],
    [
      "Items",
      job.total_items != null
        ? `${formatNumber(job.processed_items)} / ${formatNumber(job.total_items)}`
        : formatNumber(job.processed_items),
    ],
    [
      "Data",
      job.total_bytes != null
        ? `${formatBytes(job.processed_bytes)} / ${formatBytes(job.total_bytes)}`
        : formatBytes(job.processed_bytes),
    ],
    ["Speed", job.speed_mb_s > 0 ? `${job.speed_mb_s.toFixed(1)} MB/s` : "—"],
    ["Elapsed", formatDuration(job.elapsed_ms)],
    ...(eta != null ? ([["Remaining", formatDuration(eta)]] as [string, string][]) : []),
  ];

  const copyLog = async () => {
    const text = logs.map((l) => `${formatTime(l.ts)}  ${l.level.toUpperCase().padEnd(5)}  ${l.message}`).join("\n");
    if (await writeClipboard(text)) setCopied(true);
  };

  const jumpToLatest = () => {
    setFollow(true);
    const el = logRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  };

  return (
    <div className="flex min-w-0 flex-1 flex-col">
      <div className="flex flex-wrap items-center gap-x-5 gap-y-1 border-b border-line-subtle px-4 py-2 text-[11.5px]">
        <StatusBadge status={job.status} />
        {stats.map(([k, v]) => (
          <div key={k} className="flex min-w-0 items-center gap-1.5">
            <span className="text-faint">{k}</span>
            <span className="max-w-[260px] truncate font-medium tabular-nums" title={v}>
              {v}
            </span>
          </div>
        ))}
        {job.message && <span className="ml-auto truncate text-muted">{job.message}</span>}
      </div>
      {job.error && (
        <div className="selectable border-b border-danger/20 bg-danger-soft px-4 py-1.5 font-mono text-[11.5px] text-danger">
          {job.error}
        </div>
      )}
      <div className="flex h-9 shrink-0 items-center gap-2 border-b border-line-subtle px-3">
        <SegmentedTabs
          size="sm"
          idBase="jobs-log"
          aria-label="Log level"
          value={filter}
          onChange={setFilter}
          tabs={[
            { value: "all", label: "All", count: job.logs.length || null },
            { value: "warn", label: "Warn+", count: counts.warn || null },
            { value: "error", label: "Errors", count: counts.error || null },
          ]}
        />
        <div className="ml-auto flex items-center gap-1">
          {follow ? (
            <span className="flex items-center gap-1.5 px-1.5 text-[11px] text-faint">
              <span aria-hidden className="size-1.5 rounded-full bg-live" />
              Following
            </span>
          ) : (
            <Button size="xs" variant="ghost" onClick={jumpToLatest}>
              <ArrowDownToLine className="size-3" /> Jump to latest
            </Button>
          )}
          <Button size="xs" variant="ghost" onClick={() => void copyLog()} disabled={logs.length === 0}>
            {copied ? <Check className="size-3 text-ok" /> : <Copy className="size-3" />}
            {copied ? "Copied" : "Copy log"}
          </Button>
        </div>
      </div>
      <div
        ref={logRef}
        id={`jobs-log-panel-${filter}`}
        role="tabpanel"
        aria-labelledby={`jobs-log-tab-${filter}`}
        tabIndex={0}
        onScroll={(e) => {
          const el = e.currentTarget;
          setFollow(el.scrollHeight - el.scrollTop - el.clientHeight < 24);
        }}
        className="selectable flex-1 overflow-y-auto bg-subtle px-4 py-2 font-mono text-[11.5px] leading-[1.65] outline-offset-[-2px]"
      >
        {logs.length === 0 && (
          <div className="text-faint">
            {job.logs.length === 0 ? "No log output yet." : "No lines at this level."}
          </div>
        )}
        {logs.map((l, i) => (
          <div key={i} className="flex gap-3 whitespace-pre-wrap">
            <span className="shrink-0 text-faint tabular-nums">{formatTime(l.ts)}</span>
            <span className={cn("w-10 shrink-0 uppercase", levelTone[l.level])}>{l.level}</span>
            <span className={cn("min-w-0 break-words", l.level === "error" ? "text-danger" : "text-fg")}>{l.message}</span>
          </div>
        ))}
      </div>
    </div>
  );
}

export function JobsDrawer({ open, onToggle, controller }: Props) {
  const { jobs, running } = controller;
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const viewportH = useViewportHeight();
  const maxH = Math.max(MIN_H, Math.round(viewportH * 0.6));
  const [height, setHeight] = useSplitterSize("azimuth.jobsHeight", DEFAULT_H, MIN_H, maxH);
  const [announcement, setAnnouncement] = useState("");
  const statuses = useRef(new Map<string, JobStatus>());
  const listRef = useRef<HTMLDivElement>(null);

  // Follow the newest job unless the user picked one explicitly.
  const newest = jobs[0];
  useEffect(() => {
    if (newest && (!selectedId || !jobs.some((j) => j.id === selectedId))) setSelectedId(newest.id);
  }, [newest, jobs, selectedId]);

  // Announce jobs reaching a terminal state.
  useEffect(() => {
    const seen = statuses.current;
    const done: string[] = [];
    for (const j of jobs) {
      const prev = seen.get(j.id);
      if (prev && !isTerminal(prev) && isTerminal(j.status)) done.push(`${j.title} ${terminalVerb[j.status] ?? j.status}`);
      seen.set(j.id, j.status);
    }
    if (done.length) setAnnouncement(done.join(". "));
  }, [jobs]);

  // Publish the drawer height so floating UI (toasts) can sit above it.
  const effectiveH = open ? height : BAR_H;
  useLayoutEffect(() => {
    document.documentElement.style.setProperty("--drawer-h", `${effectiveH}px`);
  }, [effectiveH]);
  useEffect(
    () => () => {
      document.documentElement.style.removeProperty("--drawer-h");
    },
    [],
  );

  const selected = jobs.find((j) => j.id === selectedId);
  const headline = running[0] ?? newest;
  const headlineEta = headline ? etaMs(headline) : null;

  const onListKeyDown = (e: ReactKeyboardEvent<HTMLDivElement>) => {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const i = jobs.findIndex((j) => j.id === selectedId);
    const next = jobs[Math.min(jobs.length - 1, Math.max(0, i + (e.key === "ArrowDown" ? 1 : -1)))];
    if (!next) return;
    setSelectedId(next.id);
    requestAnimationFrame(() =>
      listRef.current?.querySelector<HTMLElement>(`[data-job-id="${CSS.escape(next.id)}"]`)?.focus(),
    );
  };

  return (
    <section
      aria-label="Jobs and logs"
      className={cn("relative flex shrink-0 flex-col bg-surface", !open && "border-t border-line")}
      style={{ height: effectiveH }}
    >
      {open && (
        <Splitter
          orientation="horizontal"
          reverse
          value={height}
          min={MIN_H}
          max={maxH}
          onChange={setHeight}
          aria-label="Resize jobs drawer"
        />
      )}
      <div className="flex h-8 shrink-0 items-center gap-3 px-3">
        <button
          type="button"
          onClick={onToggle}
          aria-expanded={open}
          aria-keyshortcuts={modKey === "⌘" ? "Meta+J" : "Control+J"}
          className="flex h-6 items-center gap-2 rounded-[var(--radius-chip)] pr-1.5 pl-1 text-[12px] font-medium text-muted transition-colors duration-[120ms] hover:text-fg"
        >
          {open ? <ChevronDown aria-hidden className="size-3.5" /> : <ChevronUp aria-hidden className="size-3.5" />}
          Jobs &amp; Logs
          {running.length > 0 && (
            <span className="rounded-full bg-live-soft px-1.5 text-[10.5px] font-semibold text-live tabular-nums">
              {running.length}
            </span>
          )}
        </button>
        {!open && headline && (
          <button
            type="button"
            onClick={onToggle}
            className="flex min-w-0 flex-1 items-center gap-2.5 text-[11.5px] text-muted tabular-nums"
          >
            <StatusIcon status={headline.status} />
            <span className="truncate">{headline.title}</span>
            {!isTerminal(headline.status) && (
              <>
                <ProgressBar value={headline.progress} className="w-32 shrink-0" />
                <span className="shrink-0">{Math.round(headline.progress)}%</span>
                {headlineEta != null && (
                  <span className="shrink-0 text-faint" title="Estimated time remaining">
                    {formatDuration(headlineEta)} left
                  </span>
                )}
              </>
            )}
          </button>
        )}
        <div className="ml-auto flex items-center gap-1">
          {open && (
            <>
              <Button
                size="sm"
                variant="ghost"
                onClick={() => void controller.runSelfTest()}
                disabled={!inTauri()}
                title="Run a DuckDB diagnostic job"
              >
                <FlaskConical className="size-3.5" /> Self-test
              </Button>
              <Button
                size="sm"
                variant="ghost"
                onClick={() => void controller.clearFinished()}
                disabled={jobs.length === running.length}
              >
                <Eraser className="size-3.5" /> Clear finished
              </Button>
            </>
          )}
          <span aria-hidden className="pl-1 text-[10.5px] text-faint">
            {modKey}J
          </span>
        </div>
      </div>

      {open && (
        <div className="drawer-body flex min-h-0 flex-1 border-t border-line-subtle">
          <div
            ref={listRef}
            role="listbox"
            aria-label="Jobs"
            onKeyDown={onListKeyDown}
            className="w-[340px] shrink-0 overflow-y-auto border-r border-line-subtle"
          >
            {jobs.length === 0 ? (
              <div className="flex h-full flex-col items-center justify-center gap-1 px-6 text-center text-[12.5px] text-faint">
                No jobs yet.
                <span className="text-[11.5px]">Parsing, imports and scripts will appear here with live progress.</span>
              </div>
            ) : (
              jobs.map((j) => (
                <JobRow
                  key={j.id}
                  job={j}
                  selected={j.id === selectedId}
                  onSelect={() => setSelectedId(j.id)}
                  onCancel={() => void controller.cancel(j.id)}
                />
              ))
            )}
          </div>
          <JobDetail key={selected?.id} job={selected} />
        </div>
      )}
      {open && controller.error && (
        <div className="border-t border-danger/20 bg-danger-soft px-3 py-1 text-[11.5px] text-danger">{controller.error}</div>
      )}
      <div className="sr-only" role="status" aria-live="polite">
        {announcement}
      </div>
    </section>
  );
}
