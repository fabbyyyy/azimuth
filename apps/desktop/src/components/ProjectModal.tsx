import { Database, FolderOpen, FolderPlus, LoaderCircle, TriangleAlert, X } from "lucide-react";
import { useEffect, useState } from "react";
import type { ProjectController } from "@/hooks/useProject";
import { errMsg } from "@/hooks/useAction";
import { useApp } from "@/lib/appContext";
import { inTauri, revealPath } from "@/lib/tauri";
import { cn, formatBytes, formatRelative, shortPath } from "@/lib/utils";
import { Button } from "./ui/Button";
import { Modal } from "./ui/Modal";

interface Props {
  open: boolean;
  onClose: () => void;
  project: ProjectController;
}

export function ProjectModal({ open, onClose, project }: Props) {
  const [name, setName] = useState("");
  const { active, recent, busy, error } = project;
  const app = useApp();

  const reveal = (path: string) => {
    revealPath(path).catch((e: unknown) =>
      app.notify(`Could not reveal ${path}: ${errMsg(e)}`, "error"),
    );
  };

  useEffect(() => {
    if (open) {
      setName("");
      project.clearError();
      void project.refresh();
    }
  }, [open]);

  const done = (ok: unknown) => {
    if (ok) onClose();
  };

  return (
    <Modal open={open} onClose={onClose} className="max-w-[600px]" labelledBy="project-modal-title">
      <div className="flex items-center justify-between border-b border-line px-5 py-3.5">
        <div>
          <h2 id="project-modal-title" className="text-[14px] font-semibold">
            Workspace
          </h2>
          <p className="text-[12px] text-muted">Each project is a single local DuckDB file.</p>
        </div>
        <Button variant="ghost" size="icon" onClick={onClose} aria-label="Close">
          <X className="size-4" />
        </Button>
      </div>

      {!inTauri() && (
        <div className="mx-5 mt-4 rounded-md border border-warn/30 bg-warn/10 px-3 py-2 text-[12px] text-warn">
          Running in a browser preview. Launch with <code className="font-mono">pnpm tauri dev</code> to manage projects.
        </div>
      )}

      {active && (
        <div className="mx-5 mt-4 flex items-center gap-3 rounded-lg border border-line bg-subtle px-3.5 py-3">
          <div className="flex size-8 items-center justify-center rounded-md bg-accent-soft text-accent">
            <Database className="size-4" />
          </div>
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-2">
              <span className="truncate font-medium">{active.name}</span>
              <span className="rounded bg-ok/15 px-1.5 py-px text-[10.5px] font-medium text-ok">Open</span>
            </div>
            <button
              type="button"
              onClick={() => reveal(active.path)}
              className="selectable block max-w-full truncate text-left font-mono text-[11.5px] text-muted hover:text-fg"
              title="Reveal in file manager"
            >
              {active.path}
            </button>
          </div>
          <span className="text-[12px] text-muted">{formatBytes(active.size_bytes)}</span>
          <Button size="sm" variant="ghost" onClick={() => void project.closeProject()}>
            Close
          </Button>
        </div>
      )}

      <div className="grid grid-cols-2 gap-3 px-5 pt-4">
        <form
          className="flex flex-col gap-2 rounded-lg border border-line p-3.5"
          onSubmit={(e) => {
            e.preventDefault();
            void project.createProject(name.trim()).then(done);
          }}
        >
          <div className="flex items-center gap-2 text-[12.5px] font-medium">
            <FolderPlus className="size-4 text-accent" /> New project
          </div>
          <input
            data-autofocus
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="e.g. LTE North — Dec 2026"
            className="h-8 rounded-md border border-line bg-panel px-2.5 text-[13px] outline-none placeholder:text-faint focus:border-accent"
          />
          <Button type="submit" variant="primary" size="sm" disabled={busy} className="self-start">
            {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
            Choose location…
          </Button>
        </form>
        <div className="flex flex-col gap-2 rounded-lg border border-line p-3.5">
          <div className="flex items-center gap-2 text-[12.5px] font-medium">
            <FolderOpen className="size-4 text-accent" /> Open existing
          </div>
          <p className="flex-1 text-[12px] text-muted">Open any Azimuth <code className="font-mono">.duckdb</code> project file.</p>
          <Button size="sm" disabled={busy} className="self-start" onClick={() => void project.openProjectDialog().then(done)}>
            Browse…
          </Button>
        </div>
      </div>

      {error && (
        <div className="mx-5 mt-3 flex items-start gap-2 rounded-md border border-danger/30 bg-danger/10 px-3 py-2 text-[12px] text-danger">
          <TriangleAlert className="mt-px size-3.5 shrink-0" />
          <span className="selectable">{error}</span>
        </div>
      )}

      <div className="px-5 pt-4 pb-2 text-[10.5px] font-semibold tracking-wider text-faint uppercase">Recent</div>
      <div className="max-h-[220px] overflow-y-auto px-3 pb-3">
        {recent.length === 0 && <div className="px-2 pb-3 text-[12.5px] text-faint">No recent projects yet.</div>}
        {recent.map((r) => {
          const isActive = active?.path === r.path;
          return (
            <div
              key={r.path}
              className={cn(
                "group flex h-10 items-center gap-3 rounded-md px-2",
                r.exists ? "hover:bg-hover" : "opacity-60",
              )}
            >
              <button
                type="button"
                disabled={!r.exists || busy}
                onClick={() => void project.openProject(r.path).then(done)}
                className="flex min-w-0 flex-1 items-center gap-3 text-left disabled:cursor-not-allowed"
                title={r.exists ? r.path : `Missing: ${r.path}`}
              >
                <Database className={cn("size-4 shrink-0", isActive ? "text-ok" : "text-faint")} />
                <span className="truncate font-medium">{r.name}</span>
                <span className="truncate font-mono text-[11.5px] text-faint">{shortPath(r.path)}</span>
                {!r.exists && <span className="text-[11px] text-danger">missing</span>}
              </button>
              <span className="shrink-0 text-[11.5px] text-faint">{formatRelative(r.last_opened_at)}</span>
              <button
                type="button"
                onClick={() => void project.removeRecent(r.path)}
                className="flex size-6 items-center justify-center rounded text-faint opacity-0 group-hover:opacity-100 hover:bg-line hover:text-fg"
                aria-label={`Remove ${r.name} from recent`}
                title="Remove from list (file is kept)"
              >
                <X className="size-3.5" />
              </button>
            </div>
          );
        })}
      </div>
    </Modal>
  );
}
