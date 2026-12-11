import { createContext, useCallback, useContext, useState, type ReactNode } from "react";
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
}

let nextToastId = 1;

export function useToasts() {
  const [toasts, setToasts] = useState<Toast[]>([]);
  const dismiss = useCallback((id: number) => setToasts((t) => t.filter((x) => x.id !== id)), []);
  const notify = useCallback(
    (message: string, tone: ToastTone = "success") => {
      const id = nextToastId++;
      setToasts((t) => [...t.slice(-3), { id, message, tone }]);
      window.setTimeout(() => dismiss(id), tone === "error" ? 7000 : 3800);
    },
    [dismiss],
  );
  return { toasts, notify, dismiss };
}

export function ToastStack({ toasts, onDismiss }: { toasts: Toast[]; onDismiss: (id: number) => void }): ReactNode {
  if (toasts.length === 0) return null;
  const tone = {
    success: "border-ok/30 text-ok",
    error: "border-danger/30 text-danger",
    info: "border-line text-fg",
  };
  return (
    <div className="pointer-events-none fixed right-4 bottom-4 z-[60] flex w-[360px] flex-col gap-2">
      {toasts.map((t) => (
        <button
          key={t.id}
          type="button"
          onClick={() => onDismiss(t.id)}
          className={`animate-pop-in pointer-events-auto rounded-lg border bg-elevated px-3.5 py-2.5 text-left text-[12.5px] shadow-pop ${tone[t.tone]}`}
        >
          <span className="selectable break-words">{t.message}</span>
        </button>
      ))}
    </div>
  );
}
