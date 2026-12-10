import { Database, FlaskConical, FolderOpen, FolderPlus, Moon, PanelBottom, PanelLeft, Sun, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { CommandPalette, type PaletteCommand } from "@/components/CommandPalette";
import { JobsDrawer } from "@/components/JobsDrawer";
import { ProjectModal } from "@/components/ProjectModal";
import { Sidebar } from "@/components/Sidebar";
import { TopBar } from "@/components/TopBar";
import { useHotkey } from "@/hooks/useHotkey";
import { useJobs } from "@/hooks/useJobs";
import { usePersistentState } from "@/hooks/usePersistentState";
import { useProject } from "@/hooks/useProject";
import { useTheme } from "@/hooks/useTheme";
import { MODULE_BY_ID, MODULES, type ModuleId } from "@/lib/modules";
import { api, inTauri } from "@/lib/tauri";
import type { AppInfo } from "@/lib/types";
import { modKey, shortPath } from "@/lib/utils";
import { FormatsTable } from "@/modules/FormatsTable";
import { ModulePlaceholder } from "@/modules/ModulePlaceholder";
import { SettingsView } from "@/modules/SettingsView";

export default function App() {
  const theme = useTheme();
  const project = useProject();
  const jobs = useJobs(project.active?.path ?? null);

  const [moduleId, setModuleId] = usePersistentState<ModuleId>("azimuth.module", "parse");
  const [sidebarCollapsed, setSidebarCollapsed] = usePersistentState("azimuth.sidebarCollapsed", false);
  const [jobsOpen, setJobsOpen] = usePersistentState("azimuth.jobsOpen", false);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [projectsOpen, setProjectsOpen] = useState(false);
  const [appInfo, setAppInfo] = useState<AppInfo | null>(null);

  useEffect(() => {
    if (inTauri()) void api.getAppInfo().then(setAppInfo).catch(() => {});
  }, []);

  const module = MODULE_BY_ID[moduleId] ?? MODULE_BY_ID.parse;

  const runSelfTest = useCallback(() => {
    setJobsOpen(true);
    void jobs.runSelfTest();
  }, [jobs, setJobsOpen]);

  // Global shortcuts.
  useHotkey("mod+k", () => setPaletteOpen((o) => !o));
  useHotkey("mod+j", () => setJobsOpen((o) => !o));
  useHotkey("mod+b", () => setSidebarCollapsed((c) => !c));
  useHotkey("mod+o", () => setProjectsOpen(true));
  useEffect(() => {
    // mod+1..9 jumps to the nth module.
    const onKey = (e: KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey) || e.shiftKey || e.altKey) return;
      const n = Number.parseInt(e.key, 10);
      const target = MODULES[n - 1];
      if (n >= 1 && n <= 9 && target) {
        e.preventDefault();
        setModuleId(target.id);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [setModuleId]);

  const commands = useMemo<PaletteCommand[]>(() => {
    const nav: PaletteCommand[] = MODULES.map((m, i) => ({
      id: `nav-${m.id}`,
      label: m.label,
      group: "Go to",
      icon: m.icon,
      shortcut: i < 9 ? `${modKey}${i + 1}` : undefined,
      keywords: m.description,
      run: () => setModuleId(m.id),
    }));
    const actions: PaletteCommand[] = [
      {
        id: "project-new",
        label: "Create project…",
        group: "Workspace",
        icon: FolderPlus,
        keywords: "new duckdb workspace",
        run: () => setProjectsOpen(true),
      },
      {
        id: "project-open",
        label: "Open project…",
        group: "Workspace",
        icon: FolderOpen,
        shortcut: `${modKey}O`,
        keywords: "duckdb file browse",
        run: () => void project.openProjectDialog(),
      },
      ...project.recent
        .filter((r) => r.exists && r.path !== project.active?.path)
        .slice(0, 5)
        .map<PaletteCommand>((r) => ({
          id: `recent-${r.path}`,
          label: `Open ${r.name}`,
          hint: shortPath(r.path),
          group: "Workspace",
          icon: Database,
          keywords: "recent project",
          run: () => void project.openProject(r.path),
        })),
      ...(project.active
        ? [
            {
              id: "project-close",
              label: "Close project",
              hint: project.active.name,
              group: "Workspace",
              icon: X,
              run: () => void project.closeProject(),
            } satisfies PaletteCommand,
          ]
        : []),
      {
        id: "theme",
        label: theme.isDark ? "Switch to light mode" : "Switch to dark mode",
        group: "View",
        icon: theme.isDark ? Sun : Moon,
        keywords: "theme appearance dark light",
        run: theme.toggle,
      },
      {
        id: "toggle-jobs",
        label: jobsOpen ? "Hide jobs & logs" : "Show jobs & logs",
        group: "View",
        icon: PanelBottom,
        shortcut: `${modKey}J`,
        keywords: "drawer progress log",
        run: () => setJobsOpen((o) => !o),
      },
      {
        id: "toggle-sidebar",
        label: sidebarCollapsed ? "Expand sidebar" : "Collapse sidebar",
        group: "View",
        icon: PanelLeft,
        shortcut: `${modKey}B`,
        run: () => setSidebarCollapsed((c) => !c),
      },
      {
        id: "self-test",
        label: "Run engine self-test",
        group: "Diagnostics",
        icon: FlaskConical,
        keywords: "duckdb benchmark job",
        run: runSelfTest,
      },
    ];
    return [...nav, ...actions];
  }, [project, theme, jobsOpen, sidebarCollapsed, runSelfTest, setModuleId, setJobsOpen, setSidebarCollapsed]);

  return (
    <div className="flex h-full flex-col">
      <TopBar
        project={project.active}
        runningJobs={jobs.running.length}
        isDark={theme.isDark}
        onOpenProjects={() => setProjectsOpen(true)}
        onOpenPalette={() => setPaletteOpen(true)}
        onToggleTheme={theme.toggle}
        onToggleJobs={() => setJobsOpen(true)}
      />
      <div className="flex min-h-0 flex-1">
        <Sidebar
          active={module.id}
          collapsed={sidebarCollapsed}
          onSelect={setModuleId}
          onToggleCollapsed={() => setSidebarCollapsed((c) => !c)}
        />
        <main className="flex min-w-0 flex-1 flex-col">
          <div className="min-h-0 flex-1 overflow-y-auto">
            {module.id === "settings" ? (
              <SettingsView appInfo={appInfo} theme={theme.preference} onThemeChange={theme.setPreference} />
            ) : (
              <ModulePlaceholder
                key={module.id}
                module={module}
                project={project.active}
                onOpenProjects={() => setProjectsOpen(true)}
                onRunSelfTest={runSelfTest}
              >
                {module.id === "parse" && appInfo && <FormatsTable formats={appInfo.vendor_formats} />}
              </ModulePlaceholder>
            )}
          </div>
          <JobsDrawer open={jobsOpen} onToggle={() => setJobsOpen((o) => !o)} controller={jobs} />
        </main>
      </div>

      <CommandPalette open={paletteOpen} onClose={() => setPaletteOpen(false)} commands={commands} />
      <ProjectModal open={projectsOpen} onClose={() => setProjectsOpen(false)} project={project} />
    </div>
  );
}
