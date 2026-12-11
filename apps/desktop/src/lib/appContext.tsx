import { CircleCheck, CircleX, Info, X } from "lucide-react";
import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import type { ModuleId } from "./modules";
import type { AppInfo, ProjectInfo } from "./types";

/** Cross-module hand-offs (e.g. "Open in Explorer", "Open SQL in editor"). */
export type NavIntent =
  | { kind: "explorer-table"; table: string }
  | { kind: "sql"; sql: string; title?: string };

export interface AppContextValue {
  project: ProjectInfo | null;
  appInfo: AppInfo | null;
  isDark: boolean;
  openProjects: () => void;
  createProjectQuick: () => void;
  openProjectDialog: () => void;
  navigate: (module: ModuleId, intent?: NavIntent) => void;
  /** Returns (and clears) the pending intent of a given kind. */
  takeIntent: <K extends NavIntent["kind"]>(kind: K) => Extract<NavIntent, { kind: K }> | null;
  openJobs: () => void;
  notify: (message: string, tone?: ToastTone) => void;
}

export const AppContext = createContext<AppContextValue | null>(null);

export function useApp(): AppContextValue {
  const ctx = useContext(AppContext);
  if (!ctx) throw new Error("useApp must be used inside <AppContext.Provider>");
  return ctx;
}

// ---- Toasts ---------------------------------------------------------------------

export type ToastTone = "success" | "error" | "info";

export interface Toast {
  id: number;
  message: string;
  tone: ToastTone;
  /** Set while the exit transition plays, just before removal. */
  leaving?: boolean;
}

const MAX_TOASTS = 4;
const EXIT_MS = 140;
let nextToastId = 1;

export function useToasts() {
  const [toasts, setToasts] = useState<Toast[]>([]);
  const timers = useRef(new Map<number, number>());

  const dismiss = useCallback((id: number) => {
    if (timers.current.has(id)) return;
    setToasts((t) => t.map((x) => (x.id === id ? { ...x, leaving: true } : x)));
    timers.current.set(
      id,
      window.setTimeout(() => {
        timers.current.delete(id);
        setToasts((t) => t.filter((x) => x.id !== id));
      }, EXIT_MS),
    );
  }, []);

  const notify = useCallback(
    (message: string, tone: ToastTone = "success") => {
      const id = nextToastId++;
      setToasts((t) => {
        const next = [...t, { id, message, tone }];
        const live = next.filter((x) => !x.leaving);
        // Over capacity: retire the oldest visible toast.
        if (live.length > MAX_TOASTS) queueMicrotask(() => dismiss(live[0]!.id));
        return next;
      });
    },
    [dismiss],
  );

  useEffect(() => {
    const pending = timers.current;
    return () => pending.forEach((t) => window.clearTimeout(t));
  }, []);

  return { toasts, notify, dismiss };
}

const toastIcon = {
  success: { Icon: CircleCheck, cls: "text-ok" },
  error: { Icon: CircleX, cls: "text-danger" },
  info: { Icon: Info, cls: "text-accent" },
};

function ToastItem({ toast, paused, onDismiss }: { toast: Toast; paused: boolean; onDismiss: (id: number) => void }) {
  const [entered, setEntered] = useState(false);
  const remaining = useRef(toast.tone === "error" ? 7000 : 3800);
  const { Icon, cls } = toastIcon[toast.tone];

  useLayoutEffect(() => {
    let raf2 = 0;
    const raf1 = requestAnimationFrame(() => {
      raf2 = requestAnimationFrame(() => setEntered(true));
    });
    return () => {
      cancelAnimationFrame(raf1);
      cancelAnimationFrame(raf2);
    };
  }, []);

  // Auto-dismiss timer that pauses on hover and while the window is hidden.
  useEffect(() => {
    if (paused || toast.leaving) return;
    const started = Date.now();
    const t = window.setTimeout(() => onDismiss(toast.id), Math.max(0, remaining.current));
    return () => {
      window.clearTimeout(t);
      remaining.current -= Date.now() - started;
    };
  }, [paused, toast.leaving, toast.id, onDismiss]);

  return (
    <div className="toast" data-state={toast.leaving ? "exiting" : entered ? "open" : "entering"} data-tone={toast.tone}>
      <Icon aria-hidden className={`mt-px size-4 shrink-0 ${cls}`} />
      <span className="selectable min-w-0 flex-1 leading-[1.45] break-words">{toast.message}</span>
      <button
        type="button"
        onClick={() => onDismiss(toast.id)}
        className="toast-dismiss -my-0.5 -mr-1 flex size-5 shrink-0 items-center justify-center rounded-[var(--radius-chip)] text-faint hover:bg-hover hover:text-fg"
        aria-label="Dismiss notification"
      >
        <X className="size-3.5" />
      </button>
    </div>
  );
}

export function ToastStack({ toasts, onDismiss }: { toasts: Toast[]; onDismiss: (id: number) => void }): ReactNode {
  const [hovered, setHovered] = useState(false);
  const [hidden, setHidden] = useState(() => typeof document !== "undefined" && document.hidden);

  useEffect(() => {
    const onVis = () => setHidden(document.hidden);
    document.addEventListener("visibilitychange", onVis);
    return () => document.removeEventListener("visibilitychange", onVis);
  }, []);

  useEffect(() => {
    if (toasts.length === 0) setHovered(false);
  }, [toasts.length]);

  return (
    <div
      className="toast-stack"
      role="status"
      aria-live="polite"
      aria-relevant="additions"
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
    >
      {toasts.map((t) => (
        <ToastItem key={t.id} toast={t} paused={hovered || hidden} onDismiss={onDismiss} />
      ))}
    </div>
  );
}
