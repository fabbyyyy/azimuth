import { useEffect, useRef } from "react";
import { api, onJobEvent } from "@/lib/tauri";
import { isTerminal, type JobEvent, type JobInfo } from "@/lib/types";

/**
 * Calls `onSettled` when a job matching `filter` reaches a terminal state
 * (completed / failed / cancelled).
 *
 * Note: a job can finish before the caller has recorded its id (fast jobs emit
 * their terminal event while `start_*_job` is still resolving). Callers should
 * pair this with {@link fetchIfTerminal} right after starting a job and guard
 * against handling the same job twice.
 */
export function useJobWatcher(filter: (e: JobEvent) => boolean, onSettled: (e: JobEvent) => void) {
  const filterRef = useRef(filter);
  const cbRef = useRef(onSettled);
  filterRef.current = filter;
  cbRef.current = onSettled;

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void onJobEvent((e) => {
      if (isTerminal(e.status) && (e.kind === "completed" || e.kind === "failed" || e.kind === "cancelled") && filterRef.current(e)) {
        cbRef.current(e);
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
}

/**
 * Fetches a job and returns it only when it has already reached a terminal
 * state (`null` while still pending/running or when the lookup fails). Used to
 * close the race where a fast job's terminal event fires before its id is known.
 */
export async function fetchIfTerminal(id: string): Promise<JobInfo | null> {
  try {
    const job = await api.getJob(id);
    return isTerminal(job.status) ? job : null;
  } catch {
    return null;
  }
}
