import { ArrowRight, Database, FlaskConical } from "lucide-react";
import type { ReactNode } from "react";
import { Button } from "@/components/ui/Button";
import type { ModuleDef } from "@/lib/modules";
import type { ProjectInfo } from "@/lib/types";

interface Props {
  module: ModuleDef;
  project: ProjectInfo | null;
  onOpenProjects: () => void;
  onRunSelfTest: () => void;
  children?: ReactNode;
}

export function ModuleHeader({ module, actions }: { module: ModuleDef; actions?: ReactNode }) {
  return (
    <div className="flex items-start gap-3 border-b border-line px-8 pt-7 pb-5">
      <div className="flex size-9 shrink-0 items-center justify-center rounded-lg border border-line bg-panel text-accent">
        <module.icon className="size-[18px]" />
      </div>
      <div className="min-w-0 flex-1">
        <h1 className="text-[17px] font-semibold tracking-tight">{module.label}</h1>
        <p className="mt-0.5 max-w-[640px] text-[13px] text-muted">{module.description}</p>
      </div>
      {actions}
    </div>
  );
}

/** Shell shown for modules whose features land in later phases. */
export function ModulePlaceholder({ module, project, onOpenProjects, onRunSelfTest, children }: Props) {
  return (
    <div className="flex min-h-full flex-col">
      <ModuleHeader
        module={module}
        actions={<span className="rounded-full border border-line px-2 py-0.5 text-[11px] text-muted">Phase {module.phase}</span>}
      />
      <div className="grid max-w-[980px] grid-cols-[minmax(0,1fr)_280px] gap-6 px-8 py-6">
        <div className="flex flex-col gap-6">
          <div className="rounded-lg border border-line bg-panel">
            <div className="border-b border-line px-4 py-2.5 text-[12px] font-medium text-muted">Coming in this module</div>
            <ul className="divide-y divide-line">
              {module.roadmap.map((item) => (
                <li key={item} className="flex items-center gap-3 px-4 py-2.5 text-[13px]">
                  <ArrowRight className="size-3.5 shrink-0 text-faint" />
                  {item}
                </li>
              ))}
            </ul>
          </div>
          {children}
        </div>

        <aside className="flex flex-col gap-3">
          <div className="rounded-lg border border-line bg-panel p-4">
            <div className="flex items-center gap-2 text-[12.5px] font-medium">
              <Database className="size-4 text-accent" /> Project
            </div>
            {project ? (
              <p className="mt-1.5 text-[12.5px] text-muted">
                Working in <span className="font-medium text-fg">{project.name}</span>. Imported data and saved work for this
                module are stored in its DuckDB file.
              </p>
            ) : (
              <>
                <p className="mt-1.5 text-[12.5px] text-muted">Create or open a project to store imported data.</p>
                <Button size="sm" variant="primary" className="mt-3" onClick={onOpenProjects}>
                  Open workspace
                </Button>
              </>
            )}
          </div>
          <div className="rounded-lg border border-line bg-panel p-4">
            <div className="flex items-center gap-2 text-[12.5px] font-medium">
              <FlaskConical className="size-4 text-accent" /> Engine check
            </div>
            <p className="mt-1.5 text-[12.5px] text-muted">
              Run a DuckDB self-test to see live progress, throughput and cancellation in the Jobs drawer.
            </p>
            <Button size="sm" className="mt-3" onClick={onRunSelfTest}>
              Run self-test
            </Button>
          </div>
        </aside>
      </div>
    </div>
  );
}
