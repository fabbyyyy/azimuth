import { Database, FolderOpen, FolderPlus } from "lucide-react";
import type { ReactNode } from "react";
import { useApp } from "@/lib/appContext";
import type { ModuleDef } from "@/lib/modules";
import { inTauri } from "@/lib/tauri";
import { cn } from "@/lib/utils";
import { Button } from "./ui/Button";
import { Banner, EmptyState } from "./ui/controls";

export function ModuleHeader({
  module,
  actions,
  compact,
}: {
  module: ModuleDef;
  actions?: ReactNode;
  compact?: boolean;
}) {
  return (
    <div
      className={cn(
        "flex shrink-0 items-center gap-3 border-b border-line-subtle px-6",
        compact ? "min-h-12 py-2" : "pt-5 pb-4",
      )}
    >
      <div
        className={cn(
          "flex shrink-0 items-center justify-center rounded-[var(--radius-panel)] border border-line bg-surface text-accent shadow-control",
          compact ? "size-7" : "size-8",
        )}
      >
        <module.icon aria-hidden className={compact ? "size-3.5" : "size-4"} />
      </div>
      <div className={cn("min-w-0 flex-1", compact && "flex items-baseline gap-2.5")}>
        <h1 className={cn("shrink-0 font-semibold tracking-tight", compact ? "text-[14px]" : "text-[15px]")}>
          {module.label}
        </h1>
        <p className="truncate text-[12px] text-muted">{module.description}</p>
      </div>
      {actions && <div className="flex shrink-0 items-center gap-2">{actions}</div>}
    </div>
  );
}

/** Inline call-to-action shown when a module needs an open project. */
export function NoProjectState({ what = "this module" }: { what?: string }) {
  const app = useApp();
  return (
    <EmptyState
      icon={Database}
      title="No project open"
      action={
        <>
          <Button variant="primary" onClick={app.createProjectQuick} disabled={!inTauri()}>
            <FolderPlus className="size-3.5" /> Create project
          </Button>
          <Button onClick={app.openProjectDialog} disabled={!inTauri()}>
            <FolderOpen className="size-3.5" /> Open project…
          </Button>
        </>
      }
    >
      Azimuth stores imported data, reports and rules for {what} in a single local DuckDB project file. Create one or
      open an existing <code className="font-mono">.duckdb</code> project to get started.
    </EmptyState>
  );
}

/** Banner shown when running outside the desktop runtime. */
export function BrowserPreviewBanner({ className }: { className?: string }) {
  if (inTauri()) return null;
  return (
    <Banner tone="warn" className={className}>
      Browser preview — backend commands are unavailable. Launch with <code className="font-mono">pnpm tauri dev</code>.
    </Banner>
  );
}

/** Standard full-height module layout: header + optional tabs + body. */
export function ModuleLayout({
  module,
  actions,
  tabs,
  children,
  requireProject,
  projectWhat,
  compact,
}: {
  module: ModuleDef;
  actions?: ReactNode;
  tabs?: ReactNode;
  children: ReactNode;
  requireProject?: boolean;
  projectWhat?: string;
  /** Single-row header for dense, tool-like modules. */
  compact?: boolean;
}) {
  const app = useApp();
  const blocked = requireProject && !app.project;
  return (
    <div className="flex h-full min-h-0 flex-col">
      <ModuleHeader module={module} actions={blocked ? undefined : actions} compact={compact} />
      {!inTauri() && <BrowserPreviewBanner className="mx-6 mt-3" />}
      {blocked ? (
        <div className="flex flex-1 items-center justify-center">
          <NoProjectState what={projectWhat} />
        </div>
      ) : (
        <>
          {tabs}
          <div className="min-h-0 flex-1">{children}</div>
        </>
      )}
    </div>
  );
}
