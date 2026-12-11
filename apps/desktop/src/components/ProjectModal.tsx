import { Database, FolderOpen, FolderPlus, LoaderCircle, X } from "lucide-react";
import { useEffect, useState } from "react";
import type { ProjectController } from "@/hooks/useProject";
import { errMsg } from "@/hooks/useAction";
import { useApp } from "@/lib/appContext";
import { inTauri, revealPath } from "@/lib/tauri";
import { cn, formatBytes, formatRelative, shortPath } from "@/lib/utils";
import { Button, IconButton } from "./ui/Button";
import { Badge, Banner, Input, RowActions, SectionLabel } from "./ui/controls";
import { Modal } from "./ui/Modal";

interface Props {
  open: boolean;
  onClose: () => void;
  project: ProjectController;
}

const card = "flex flex-col gap-2.5 rounded-[var(--radius-panel)] border border-line bg-surface p-3.5 shadow-panel";

export function ProjectModal({ open, onClose, project }: Props) {
  const [name, setName] = useState("");
  const { active, recent, busy, error } = project;
  const app = useApp();

  const reveal = (path: string) => {
    revealPath(path).catch((e: unknown) => app.notify(`Could not reveal ${path}: ${errMsg(e)}`, "error"));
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
    <Modal
      open={open}
      onClose={onClose}
      className="max-w-[600px]"
      labelledBy="project-modal-title"
      describedBy="project-modal-desc"
    >
      <div className="flex items-center justify-between border-b border-line-subtle px-5 py-3.5">
        <div>
          <h2 id="project-modal-title" className="text-[14px] font-semibold tracking-tight">
            Workspace
          </h2>
          <p id="project-modal-desc" className="text-[12px] text-muted">
            Each project is a single local DuckDB file.
          </p>
        </div>
        <IconButton label="Close" onClick={onClose}>
          <X className="size-4" />
        </IconButton>
      </div>

      {!inTauri() && (
        <Banner tone="warn" className="mx-5 mt-4">
          Running in a browser preview. Launch with <code className="font-mono">pnpm tauri dev</code> to manage projects.
        </Banner>
      )}

      {active && (
        <div className="mx-5 mt-4 flex items-center gap-3 rounded-[var(--radius-panel)] border border-line bg-subtle px-3.5 py-3">
          <div className="flex size-8 shrink-0 items-center justify-center rounded-[var(--radius-control)] bg-accent-soft text-accent">
            <Database aria-hidden className="size-4" />
          </div>
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-2">
              <span className="truncate font-medium">{active.name}</span>
              <Badge tone="ok">Open</Badge>
            </div>
            <button
              type="button"
              onClick={() => reveal(active.path)}
              className="selectable block max-w-full truncate text-left font-mono text-[11.5px] text-muted transition-colors duration-[120ms] hover:text-fg"
              title="Reveal in file manager"
            >
              {active.path}
            </button>
          </div>
          <span className="shrink-0 text-[12px] text-muted tabular-nums">{formatBytes(active.size_bytes)}</span>
          <Button size="sm" variant="ghost" onClick={() => void project.closeProject()}>
            Close
          </Button>
        </div>
      )}

      <div className="grid grid-cols-2 gap-3 px-5 pt-4">
        <form
          className={card}
          onSubmit={(e) => {
            e.preventDefault();
            void project.createProject(name.trim()).then(done);
          }}
        >
          <div className="flex items-center gap-2 text-[12.5px] font-medium">
            <FolderPlus aria-hidden className="size-4 text-accent" /> New project
          </div>
          <Input
            data-autofocus
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="e.g. LTE North — Dec 2026"
            aria-label="New project name"
            className="text-[13px]"
          />
          <Button type="submit" variant="primary" size="sm" disabled={busy} className="self-start">
            {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
            Choose location…
          </Button>
        </form>
        <div className={card}>
          <div className="flex items-center gap-2 text-[12.5px] font-medium">
            <FolderOpen aria-hidden className="size-4 text-accent" /> Open existing
          </div>
          <p className="flex-1 text-[12px] leading-relaxed text-muted">
            Open any Azimuth <code className="font-mono">.duckdb</code> project file.
          </p>
          <Button size="sm" disabled={busy} className="self-start" onClick={() => void project.openProjectDialog().then(done)}>
            Browse…
          </Button>
        </div>
      </div>

      {error && (
        <Banner tone="error" className="mx-5 mt-3">
          {error}
        </Banner>
      )}

      <SectionLabel className="px-5 pt-5 pb-2">Recent</SectionLabel>
      <div className="max-h-[220px] overflow-y-auto px-3 pb-3">
        {recent.length === 0 && <div className="px-2 pb-3 text-[12.5px] text-faint">No recent projects yet.</div>}
        {recent.map((r) => {
          const isActive = active?.path === r.path;
          return (
            <div
              key={r.path}
              className={cn(
                "group flex h-10 items-center gap-3 rounded-[var(--radius-control)] px-2",
                r.exists ? "hover:bg-hover" : "opacity-60",
              )}
            >
              <button
                type="button"
                disabled={!r.exists || busy}
                onClick={() => void project.openProject(r.path).then(done)}
                className="flex min-w-0 flex-1 items-center gap-3 rounded-[var(--radius-chip)] text-left disabled:cursor-not-allowed"
                title={r.exists ? r.path : `Missing: ${r.path}`}
              >
                <Database aria-hidden className={cn("size-4 shrink-0", isActive ? "text-ok" : "text-faint")} />
                <span className="truncate font-medium">{r.name}</span>
                <span className="truncate font-mono text-[11.5px] text-faint">{shortPath(r.path)}</span>
                {!r.exists && <Badge tone="danger">missing</Badge>}
              </button>
              <span className="shrink-0 text-[11.5px] text-faint">{formatRelative(r.last_opened_at)}</span>
              <RowActions>
                <IconButton
                  size="xs"
                  label={`Remove ${r.name} from recent`}
                  title="Remove from list (file is kept)"
                  onClick={() => void project.removeRecent(r.path)}
                >
                  <X className="size-3.5" />
                </IconButton>
              </RowActions>
            </div>
          );
        })}
      </div>
    </Modal>
  );
}
