import { useCallback, useEffect, useMemo, useState } from "react";
import { api, inTauri, onJobEvent } from "@/lib/tauri";
import { isTerminal, type JobEvent, type JobInfo } from "@/lib/types";

const MAX_LOG_LINES = 2000;

function fromEvent(e: JobEvent): JobInfo {
  return {
    id: e.job_id,
    job_type: e.job_type,
    title: e.title,
    status: e.status,
    progress: e.progress,
    message: e.message,
    current_file: e.current_file,
    processed_items: e.processed_items,
    total_items: e.total_items,
    processed_bytes: e.processed_bytes,
    total_bytes: e.total_bytes,
    speed_mb_s: e.speed_mb_s,
    elapsed_ms: e.elapsed_ms,
    created_at: e.timestamp,
    started_at: e.kind === "started" ? e.timestamp : null,
    finished_at: null,
    cancel_requested: e.kind === "cancel_requested",
    error: e.error,
    result: null,
    metadata: null,
    logs: [],
  };
}

function applyEvent(job: JobInfo, e: JobEvent): JobInfo {
  const terminal = isTerminal(e.status);
  const logs = e.log ? [...job.logs, e.log].slice(-MAX_LOG_LINES) : job.logs;
  return {
    ...job,
    status: e.status,
    progress: e.progress,
    message: e.message,
    current_file: e.current_file,
    processed_items: e.processed_items,
    total_items: e.total_items,
    processed_bytes: e.processed_bytes,
    total_bytes: e.total_bytes,
    speed_mb_s: e.speed_mb_s,
    elapsed_ms: e.elapsed_ms,
    error: e.error,
    started_at: job.started_at ?? (e.kind === "started" ? e.timestamp : null),
    finished_at: terminal ? (job.finished_at ?? e.timestamp) : job.finished_at,
    cancel_requested: job.cancel_requested || e.kind === "cancel_requested",
    logs,
  };
}

/** Live job list: initial snapshot from `list_jobs` + streamed `JobEvent`s. */
export function useJobs(projectKey: string | null) {
  const [jobs, setJobs] = useState<Record<string, JobInfo>>({});
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    if (!inTauri()) return;
    try {
      const list = await api.listJobs();
      setJobs((prev) => {
        const next: Record<string, JobInfo> = {};
        for (const j of list) {
          const live = prev[j.id];
          // Keep the richer live copy for jobs still streaming.
          next[j.id] = live && !isTerminal(live.status) ? live : j;
        }
        return next;
      });
      setError(null);
    } catch (e) {
      setError((e as Error).message);
    }
  }, []);

  // Reload when the active project changes (history is stored per project).
  useEffect(() => {
    void refresh();
  }, [refresh, projectKey]);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void onJobEvent((e) => {
      setJobs((prev) => {
        const current = prev[e.job_id] ?? fromEvent(e);
        return { ...prev, [e.job_id]: applyEvent(current, e) };
      });
      if (isTerminal(e.status)) {
        // Pull the final record (result, metadata) once the job settles.
        void api
          .listJobs()
          .then((list) => {
            const final = list.find((j) => j.id === e.job_id);
            if (final) setJobs((prev) => ({ ...prev, [final.id]: final }));
          })
          .catch(() => {});
      }
    }).then((fn) => {
      if (disposed) fn();
      else unlisten = fn;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const list = useMemo(
    () => Object.values(jobs).sort((a, b) => b.created_at.localeCompare(a.created_at)),
    [jobs],
  );
  const running = useMemo(() => list.filter((j) => !isTerminal(j.status)), [list]);

  const cancel = useCallback(async (id: string) => {
    try {
      await api.cancelJob(id);
    } catch (e) {
      setError((e as Error).message);
    }
  }, []);

  const clearFinished = useCallback(async () => {
    try {
      await api.clearFinishedJobs();
    } catch {
      /* not fatal */
    }
    setJobs((prev) => Object.fromEntries(Object.entries(prev).filter(([, j]) => !isTerminal(j.status))));
  }, []);

  const runSelfTest = useCallback(async () => {
    try {
      return await api.startSelfTestJob();
    } catch (e) {
      setError((e as Error).message);
      return null;
    }
  }, []);

  return { jobs: list, running, error, refresh, cancel, clearFinished, runSelfTest };
}

export type JobsController = ReturnType<typeof useJobs>;
