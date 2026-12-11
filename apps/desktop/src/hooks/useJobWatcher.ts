import { useEffect, useRef } from "react";
import { onJobEvent } from "@/lib/tauri";
import { isTerminal, type JobEvent } from "@/lib/types";

/**
 * Calls `onSettled` when a job matching `filter` reaches a terminal state
 * (completed / failed / cancelled).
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
