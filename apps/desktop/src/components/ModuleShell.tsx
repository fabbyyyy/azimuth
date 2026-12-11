import { Database, FolderOpen, FolderPlus } from "lucide-react";
import type { ReactNode } from "react";
import { useApp } from "@/lib/appContext";
import type { ModuleDef } from "@/lib/modules";
import { inTauri } from "@/lib/tauri";
import { Button } from "./ui/Button";
import { Banner, EmptyState } from "./ui/controls";

/** Uniform 48px module title band; view-level mode switchers live in `actions`. */
export function ModuleHeader({ module, actions }: { module: ModuleDef; actions?: ReactNode }) {
  return (
    <div className="flex h-12 shrink-0 items-center justify-between gap-4 border-b border-line-subtle bg-surface px-6">
      <h1 className="min-w-0 flex-1 truncate text-[14px] font-semibold tracking-[-0.011em] text-fg">{module.label}</h1>
      {actions && <div className="flex min-w-0 shrink-0 items-center gap-2">{actions}</div>}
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
      Create or open a <code className="font-mono">.duckdb</code> project to use {what}.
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
}: {
  module: ModuleDef;
  actions?: ReactNode;
  tabs?: ReactNode;
  children: ReactNode;
  requireProject?: boolean;
  projectWhat?: string;
}) {
  const app = useApp();
  const blocked = requireProject && !app.project;
  return (
    <div className="flex h-full min-h-0 flex-col">
      <ModuleHeader module={module} actions={blocked ? undefined : actions} />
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
