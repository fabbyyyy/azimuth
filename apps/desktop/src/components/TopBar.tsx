import { ChevronDown, ChevronRight, Copy, Database, Minus, PanelLeft, PanelLeftClose, Search, Square, X } from "lucide-react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useState } from "react";
import type { ModuleDef } from "@/lib/modules";
import type { ProjectInfo } from "@/lib/types";
import { cn, modKey } from "@/lib/utils";
import { IconButton } from "./ui/Button";
import { Kbd } from "./ui/Kbd";

interface Props {
  project: ProjectInfo | null;
  module?: ModuleDef;
  runningJobs: number;
  /** Native traffic lights overlay the top-left corner (macOS). */
  macInset: boolean;
  /** Draw custom minimize / maximize / close buttons (undecorated Windows & Linux windows). */
  windowControls: boolean;
  sidebarCollapsed: boolean;
  onToggleSidebar: () => void;
  onOpenProjects: () => void;
  onOpenPalette: () => void;
  onToggleJobs: () => void;
}

export function TopBar({
  project,
  module,
  runningJobs,
  macInset,
  windowControls,
  sidebarCollapsed,
  onToggleSidebar,
  onOpenProjects,
  onOpenPalette,
  onToggleJobs,
}: Props) {
  const status = project ? (project.suspended ? "Suspended" : "Open") : "No project";
  return (
    <header
      data-tauri-drag-region
      className={cn(
        "flex h-11 shrink-0 items-center gap-2 border-b border-line-subtle bg-sidebar select-none",
        macInset ? "pl-[78px]" : "pl-2",
        windowControls ? "pr-0" : "pr-3",
      )}
    >
      <IconButton
        label={`${sidebarCollapsed ? "Expand" : "Collapse"} sidebar (${modKey}B)`}
        aria-expanded={!sidebarCollapsed}
        aria-keyshortcuts={modKey === "⌘" ? "Meta+B" : "Control+B"}
        onClick={onToggleSidebar}
        static
        className="text-muted hover:text-fg"
      >
        {sidebarCollapsed ? <PanelLeft aria-hidden className="size-4" /> : <PanelLeftClose aria-hidden className="size-4" />}
      </IconButton>

      <div data-tauri-drag-region className="flex shrink-0 items-center gap-2 pr-1">
        <span
          data-tauri-drag-region
          className="relative size-[22px] shrink-0 overflow-hidden rounded-[6px] after:pointer-events-none after:absolute after:inset-0 after:rounded-[inherit] after:shadow-[inset_0_0_0_1px_rgb(0_0_0/0.1)] dark:after:shadow-[inset_0_0_0_1px_rgb(255_255_255/0.1)]"
        >
          <img data-tauri-drag-region src="/azimuth.png" alt="" className="size-full" draggable={false} />
        </span>
        <span data-tauri-drag-region className="text-[13px] font-semibold tracking-tight">
          Azimuth
        </span>
      </div>

      <div data-tauri-drag-region aria-hidden className="mx-1 h-4 w-px bg-line" />

      <nav data-tauri-drag-region aria-label="Location" className="flex min-w-0 items-center gap-0.5">
        <button
          type="button"
          onClick={onOpenProjects}
          className="flex h-7 max-w-[280px] min-w-0 items-center gap-2 rounded-[var(--radius-control)] px-2 text-[12.5px] transition-colors duration-[120ms] hover:bg-hover"
          title={project ? project.path : "Create or open a project"}
          aria-haspopup="dialog"
        >
          <span
            aria-label={status}
            role="img"
            className={cn(
              "size-1.5 shrink-0 rounded-full",
              project ? (project.suspended ? "bg-warn" : "bg-ok") : "bg-disabled",
            )}
          />
          <Database aria-hidden className="size-3.5 shrink-0 text-faint" />
          <span className={cn("truncate", project ? "font-medium text-fg" : "text-muted")}>
            {project ? project.name : "No project open"}
          </span>
          <ChevronDown aria-hidden className="size-3 shrink-0 text-faint" />
        </button>
        {module && (
          <>
            <ChevronRight data-tauri-drag-region aria-hidden className="size-3.5 shrink-0 text-disabled" />
            <span
              data-tauri-drag-region
              aria-current="page"
              className="flex min-w-0 items-center gap-1.5 px-1.5 text-[12.5px] text-muted"
            >
              <module.icon data-tauri-drag-region aria-hidden className="size-3.5 shrink-0 text-faint" />
              <span data-tauri-drag-region className="truncate">
                {module.label}
              </span>
            </span>
          </>
        )}
      </nav>

      <button
        type="button"
        onClick={onOpenPalette}
        aria-haspopup="dialog"
        aria-keyshortcuts={modKey === "⌘" ? "Meta+K" : "Control+K"}
        className="mx-auto flex h-7 w-full max-w-[400px] min-w-[180px] items-center gap-2 rounded-[var(--radius-control)] border border-line bg-surface px-2.5 text-[12.5px] text-faint shadow-control transition-[border-color,color] duration-[120ms] hover:border-line-strong hover:text-muted dark:bg-field"
      >
        <Search aria-hidden className="size-3.5 shrink-0" />
        <span className="truncate">Search modules and actions…</span>
        <span aria-hidden className="ml-auto flex shrink-0 gap-0.5">
          <Kbd>{modKey}</Kbd>
          <Kbd>K</Kbd>
        </span>
      </button>

      {runningJobs > 0 && (
        <button
          type="button"
          onClick={onToggleJobs}
          className="flex h-7 shrink-0 items-center gap-2 rounded-full bg-live-soft px-2.5 text-[12px] font-medium text-live transition-colors duration-[120ms] hover:bg-live/15"
          title="Show running jobs"
        >
          <span aria-hidden className="animate-pulse-dot size-1.5 rounded-full bg-live" />
          <span className="tabular-nums">{runningJobs}</span> running
        </button>
      )}

      {windowControls && <WindowControls />}
    </header>
  );
}

const controlClass =
  "flex h-11 w-11 items-center justify-center text-muted outline-offset-[-2px] transition-colors duration-[120ms]";

function WindowControls() {
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    const win = getCurrentWindow();
    const sync = () =>
      void win
        .isMaximized()
        .then((m) => {
          if (!disposed) setMaximized(m);
        })
        .catch(() => {});
    sync();
    void win
      .onResized(sync)
      .then((off) => {
        if (disposed) off();
        else unlisten = off;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const call = (fn: "minimize" | "toggleMaximize" | "close") => void getCurrentWindow()[fn]().catch(() => {});

  return (
    <div className="ml-1 flex shrink-0 items-stretch self-stretch">
      <button
        type="button"
        aria-label="Minimize"
        title="Minimize"
        onClick={() => call("minimize")}
        className={cn(controlClass, "hover:bg-hover hover:text-fg")}
      >
        <Minus aria-hidden className="size-4" strokeWidth={1.5} />
      </button>
      <button
        type="button"
        aria-label={maximized ? "Restore" : "Maximize"}
        title={maximized ? "Restore" : "Maximize"}
        onClick={() => call("toggleMaximize")}
        className={cn(controlClass, "hover:bg-hover hover:text-fg")}
      >
        {maximized ? (
          <Copy aria-hidden className="size-3.5 -scale-x-100" strokeWidth={1.5} />
        ) : (
          <Square aria-hidden className="size-3.5" strokeWidth={1.5} />
        )}
      </button>
      <button
        type="button"
        aria-label="Close"
        title="Close"
        onClick={() => call("close")}
        className={cn(controlClass, "hover:bg-danger-solid hover:text-white")}
      >
        <X aria-hidden className="size-4" strokeWidth={1.5} />
      </button>
    </div>
  );
}
