import { ChevronDown, ChevronRight, Database, Moon, Search, Sun } from "lucide-react";
import type { ModuleDef } from "@/lib/modules";
import type { ProjectInfo } from "@/lib/types";
import { cn, modKey } from "@/lib/utils";
import { Kbd } from "./ui/Kbd";

interface Props {
  project: ProjectInfo | null;
  module?: ModuleDef;
  runningJobs: number;
  isDark: boolean;
  onOpenProjects: () => void;
  onOpenPalette: () => void;
  onToggleTheme: () => void;
  onToggleJobs: () => void;
}

const iconSwap =
  "absolute inset-0 m-auto size-4 transition-[opacity,transform,filter] duration-200 ease-icon motion-reduce:transition-opacity";

export function TopBar({
  project,
  module,
  runningJobs,
  isDark,
  onOpenProjects,
  onOpenPalette,
  onToggleTheme,
  onToggleJobs,
}: Props) {
  const status = project ? (project.suspended ? "Suspended" : "Open") : "No project";
  return (
    <header className="flex h-11 shrink-0 items-center gap-2 border-b border-line-subtle bg-sidebar px-3">
      <div className="flex shrink-0 items-center gap-2 pr-1">
        <span className="relative size-[22px] shrink-0 overflow-hidden rounded-[6px] after:pointer-events-none after:absolute after:inset-0 after:rounded-[inherit] after:shadow-[inset_0_0_0_1px_rgb(0_0_0/0.1)] dark:after:shadow-[inset_0_0_0_1px_rgb(255_255_255/0.1)]">
          <img src="/azimuth.png" alt="" className="size-full" draggable={false} />
        </span>
        <span className="text-[13px] font-semibold tracking-tight">Azimuth</span>
      </div>

      <div aria-hidden className="mx-1 h-4 w-px bg-line" />

      <nav aria-label="Location" className="flex min-w-0 items-center gap-0.5">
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
            <ChevronRight aria-hidden className="size-3.5 shrink-0 text-disabled" />
            <span aria-current="page" className="flex min-w-0 items-center gap-1.5 px-1.5 text-[12.5px] text-muted">
              <module.icon aria-hidden className="size-3.5 shrink-0 text-faint" />
              <span className="truncate">{module.label}</span>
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

      <div className="flex shrink-0 items-center gap-1">
        {runningJobs > 0 && (
          <button
            type="button"
            onClick={onToggleJobs}
            className="flex h-7 items-center gap-2 rounded-full bg-live-soft px-2.5 text-[12px] font-medium text-live transition-colors duration-[120ms] hover:bg-live/15"
            title="Show running jobs"
          >
            <span aria-hidden className="animate-pulse-dot size-1.5 rounded-full bg-live" />
            <span className="tabular-nums">{runningJobs}</span> running
          </button>
        )}
        <button
          type="button"
          onClick={onToggleTheme}
          className="relative flex size-7 items-center justify-center rounded-[var(--radius-control)] text-muted transition-colors duration-[120ms] hover:bg-hover hover:text-fg"
          title={isDark ? "Switch to light mode" : "Switch to dark mode"}
          aria-label={isDark ? "Switch to light mode" : "Switch to dark mode"}
        >
          <Sun
            aria-hidden
            data-keep-transition
            className={cn(iconSwap, isDark ? "scale-100 opacity-100 blur-0" : "scale-50 opacity-0 blur-[2px]")}
          />
          <Moon
            aria-hidden
            data-keep-transition
            className={cn(iconSwap, isDark ? "scale-50 opacity-0 blur-[2px]" : "scale-100 opacity-100 blur-0")}
          />
        </button>
      </div>
    </header>
  );
}
