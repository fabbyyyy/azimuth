import { ChevronDown, ChevronUp, Eraser, FlaskConical, Gauge, ScrollText, Square, Timer } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { JobsController } from "@/hooks/useJobs";
import { inTauri } from "@/lib/tauri";
import { isTerminal, type JobInfo, type LogLine } from "@/lib/types";
import { cn, formatBytes, formatDuration, formatNumber, formatTime, modKey } from "@/lib/utils";
import { Button } from "./ui/Button";
import { ProgressBar } from "./ui/ProgressBar";
import { StatusBadge, StatusIcon } from "./ui/StatusBadge";

interface Props {
  open: boolean;
  onToggle: () => void;
  controller: JobsController;
}

const levelTone: Record<LogLine["level"], string> = {
  debug: "text-faint",
  info: "text-muted",
  warn: "text-warn",
  error: "text-danger",
};

function progressTone(job: JobInfo) {
  if (job.status === "failed") return "danger" as const;
  if (job.status === "completed") return "ok" as const;
  if (job.status === "cancelled") return "muted" as const;
  return "live" as const;
}

function JobRow({ job, selected, onSelect, onCancel }: { job: JobInfo; selected: boolean; onSelect: () => void; onCancel: () => void }) {
  const live = !isTerminal(job.status);
  return (
    <div
      role="button"
      tabIndex={0}
      onClick={onSelect}
      onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && onSelect()}
      className={cn(
        "group flex cursor-default flex-col gap-1.5 border-b border-line px-3 py-2.5 last:border-b-0",
        selected ? "bg-hover" : "hover:bg-hover/60",
      )}
    >
      <div className="flex items-center gap-2">
        <StatusIcon status={job.status} />
        <span className="truncate text-[12.5px] font-medium">{job.title}</span>
        <span className="ml-auto shrink-0 text-[11px] text-faint">{formatTime(job.created_at)}</span>
      </div>
      <ProgressBar value={job.progress} indeterminate={job.status === "pending"} tone={progressTone(job)} />
      <div className="flex items-center gap-3 text-[11px] text-muted">
        <span className="w-9 text-fg">{Math.round(job.progress)}%</span>
        <span className="flex items-center gap-1" title="Elapsed">
          <Timer className="size-3 text-faint" />
          {formatDuration(job.elapsed_ms)}
        </span>
        {job.speed_mb_s > 0 && (
          <span className="flex items-center gap-1" title="Throughput">
            <Gauge className="size-3 text-faint" />
            {job.speed_mb_s.toFixed(1)} MB/s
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
            className="ml-auto flex h-5 items-center gap-1 rounded px-1.5 text-[11px] font-medium text-danger hover:bg-danger/10 disabled:opacity-50"
          >
            <Square className="size-2.5 fill-current" />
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

  useEffect(() => {
    const el = logRef.current;
    if (el && follow) el.scrollTop = el.scrollHeight;
  }, [job?.logs.length, follow, job?.id]);

  if (!job) {
    return (
      <div className="flex flex-1 flex-col items-center justify-center gap-1 text-[12.5px] text-faint">
        <ScrollText className="size-5" />
        Select a job to see its log
      </div>
    );
  }

  const stats: [string, string][] = [
    ["Status", ""],
    ["Current", job.current_file ?? "—"],
    ["Items", job.total_items != null ? `${formatNumber(job.processed_items)} / ${formatNumber(job.total_items)}` : formatNumber(job.processed_items)],
    ["Data", job.total_bytes != null ? `${formatBytes(job.processed_bytes)} / ${formatBytes(job.total_bytes)}` : formatBytes(job.processed_bytes)],
    ["Speed", job.speed_mb_s > 0 ? `${job.speed_mb_s.toFixed(1)} MB/s` : "—"],
    ["Elapsed", formatDuration(job.elapsed_ms)],
  ];

  return (
    <div className="flex min-w-0 flex-1 flex-col">
      <div className="flex flex-wrap items-center gap-x-5 gap-y-1 border-b border-line px-4 py-2 text-[11.5px]">
        {stats.map(([k, v]) => (
          <div key={k} className="flex min-w-0 items-center gap-1.5">
            <span className="text-faint">{k}</span>
            {k === "Status" ? <StatusBadge status={job.status} /> : <span className="max-w-[260px] truncate font-medium">{v}</span>}
          </div>
        ))}
        {job.message && <span className="ml-auto truncate text-muted">{job.message}</span>}
      </div>
      {job.error && (
        <div className="selectable border-b border-line bg-danger/10 px-4 py-1.5 font-mono text-[11.5px] text-danger">{job.error}</div>
      )}
      <div
        ref={logRef}
        onScroll={(e) => {
          const el = e.currentTarget;
          setFollow(el.scrollHeight - el.scrollTop - el.clientHeight < 24);
        }}
        className="selectable flex-1 overflow-y-auto bg-subtle/60 px-4 py-2 font-mono text-[11.5px] leading-[1.65]"
      >
        {job.logs.length === 0 && <div className="text-faint">No log output yet.</div>}
        {job.logs.map((l, i) => (
          <div key={i} className="flex gap-3 whitespace-pre-wrap">
            <span className="shrink-0 text-faint">{formatTime(l.ts)}</span>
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

  // Follow the newest job unless the user picked one explicitly.
  const newest = jobs[0];
  useEffect(() => {
    if (newest && (!selectedId || !jobs.some((j) => j.id === selectedId))) setSelectedId(newest.id);
  }, [newest, jobs, selectedId]);

  const selected = jobs.find((j) => j.id === selectedId);
  const headline = running[0] ?? newest;

  return (
    <section
      aria-label="Jobs and logs"
      className={cn(
        "flex shrink-0 flex-col border-t border-line bg-panel transition-[height] duration-150 ease-out",
        open ? "h-[280px]" : "h-8",
      )}
    >
      <div className="flex h-8 shrink-0 items-center gap-3 px-3">
        <button type="button" onClick={onToggle} className="flex items-center gap-2 text-[12px] font-medium text-muted hover:text-fg">
          {open ? <ChevronDown className="size-3.5" /> : <ChevronUp className="size-3.5" />}
          Jobs &amp; Logs
          {running.length > 0 && (
            <span className="rounded-full bg-live/15 px-1.5 text-[10.5px] font-semibold text-live">{running.length}</span>
          )}
        </button>
        {!open && headline && (
          <button type="button" onClick={onToggle} className="flex min-w-0 flex-1 items-center gap-2.5 text-[11.5px] text-muted">
            <StatusIcon status={headline.status} />
            <span className="truncate">{headline.title}</span>
            {!isTerminal(headline.status) && (
              <>
                <ProgressBar value={headline.progress} className="w-32" />
                <span>{Math.round(headline.progress)}%</span>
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
              <Button size="sm" variant="ghost" onClick={() => void controller.clearFinished()} disabled={jobs.length === running.length}>
                <Eraser className="size-3.5" /> Clear finished
              </Button>
            </>
          )}
          <span className="pl-1 text-[10.5px] text-faint">{modKey}J</span>
        </div>
      </div>

      {open && (
        <div className="flex min-h-0 flex-1 border-t border-line">
          <div className="w-[340px] shrink-0 overflow-y-auto border-r border-line">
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
          <JobDetail job={selected} />
        </div>
      )}
      {open && controller.error && (
        <div className="border-t border-line bg-danger/10 px-3 py-1 text-[11.5px] text-danger">{controller.error}</div>
      )}
    </section>
  );
}
