import { ChevronDown, Database, LoaderCircle, Moon, Search, Sun } from "lucide-react";
import type { ProjectInfo } from "@/lib/types";
import { cn, modKey } from "@/lib/utils";
import { Kbd } from "./ui/Kbd";

interface Props {
  project: ProjectInfo | null;
  runningJobs: number;
  isDark: boolean;
  onOpenProjects: () => void;
  onOpenPalette: () => void;
  onToggleTheme: () => void;
  onToggleJobs: () => void;
}

export function TopBar({ project, runningJobs, isDark, onOpenProjects, onOpenPalette, onToggleTheme, onToggleJobs }: Props) {
  return (
    <header className="flex h-11 shrink-0 items-center gap-3 border-b border-line bg-panel px-3">
      <div className="flex items-center gap-2 pr-1">
        <img src="/azimuth.png" alt="" className="size-[22px] rounded-[5px]" draggable={false} />
        <span className="text-[13px] font-semibold tracking-tight">Azimuth</span>
      </div>

      <div className="h-4 w-px bg-line" />

      <button
        type="button"
        onClick={onOpenProjects}
        className="flex h-7 max-w-[320px] items-center gap-2 rounded-md px-2 text-[12.5px] hover:bg-hover"
        title={project ? project.path : "Create or open a project"}
      >
        <span
          className={cn(
            "size-1.5 shrink-0 rounded-full",
            project ? (project.suspended ? "bg-warn" : "bg-ok") : "bg-faint",
          )}
        />
        <Database className="size-3.5 shrink-0 text-faint" />
        <span className={cn("truncate", project ? "font-medium text-fg" : "text-muted")}>
          {project ? project.name : "No project open"}
        </span>
        <ChevronDown className="size-3.5 shrink-0 text-faint" />
      </button>

      <button
        type="button"
        onClick={onOpenPalette}
        className="mx-auto flex h-7 w-full max-w-[420px] items-center gap-2 rounded-md border border-line bg-subtle px-2.5 text-[12.5px] text-faint transition-colors hover:border-line-strong hover:text-muted"
      >
        <Search className="size-3.5" />
        <span>Search modules and actions…</span>
        <span className="ml-auto flex gap-0.5">
          <Kbd>{modKey}</Kbd>
          <Kbd>K</Kbd>
        </span>
      </button>

      <div className="flex items-center gap-1">
        {runningJobs > 0 && (
          <button
            type="button"
            onClick={onToggleJobs}
            className="flex h-7 items-center gap-1.5 rounded-md px-2 text-[12px] font-medium text-live hover:bg-hover"
            title="Show running jobs"
          >
            <LoaderCircle className="size-3.5 animate-spin" />
            {runningJobs} running
          </button>
        )}
        <button
          type="button"
          onClick={onToggleTheme}
          className="flex size-7 items-center justify-center rounded-md text-muted hover:bg-hover hover:text-fg"
          title={isDark ? "Switch to light mode" : "Switch to dark mode"}
          aria-label="Toggle theme"
        >
          {isDark ? <Sun className="size-4" /> : <Moon className="size-4" />}
        </button>
      </div>
    </header>
  );
}
