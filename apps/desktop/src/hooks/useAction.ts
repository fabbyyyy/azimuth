import { useCallback, useRef, useState } from "react";

/**
 * Wraps async actions with busy/error state. `run` resolves to the action
 * result, or `undefined` when it threw (the message lands in `error`).
 */
export function useAction() {
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const counter = useRef(0);

  const run = useCallback(async <T,>(label: string, fn: () => Promise<T>): Promise<T | undefined> => {
    const ticket = ++counter.current;
    setBusy(label);
    setError(null);
    try {
      return await fn();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      return undefined;
    } finally {
      if (ticket === counter.current) setBusy(null);
    }
  }, []);

  return { busy, error, setError, run, isBusy: (label?: string) => (label ? busy === label : busy != null) };
}

/** Error message of an unknown thrown value. */
export const errMsg = (e: unknown) => (e instanceof Error ? e.message : String(e));
