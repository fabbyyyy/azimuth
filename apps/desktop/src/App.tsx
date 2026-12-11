import {
  Database,
  FileInput,
  FlaskConical,
  FolderOpen,
  FolderPlus,
  Moon,
  PanelBottom,
  PanelLeft,
  Settings,
  SquareTerminal,
  Sun,
  X,
} from "lucide-react";
import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { CommandPalette, type PaletteCommand } from "@/components/CommandPalette";
import { JobsDrawer } from "@/components/JobsDrawer";
import { ProjectModal } from "@/components/ProjectModal";
import { SettingsModal } from "@/components/SettingsModal";
import { Sidebar } from "@/components/Sidebar";
import { TopBar } from "@/components/TopBar";
import { useHotkey } from "@/hooks/useHotkey";
import { useJobs } from "@/hooks/useJobs";
import { usePersistentState } from "@/hooks/usePersistentState";
import { useProject } from "@/hooks/useProject";
import { useTheme } from "@/hooks/useTheme";
import { AppContext, ToastStack, useToasts, type AppContextValue, type NavIntent } from "@/lib/appContext";
import { MODULE_BY_ID, MODULES, type ModuleId } from "@/lib/modules";
import { api, inTauri } from "@/lib/tauri";
import type { AppInfo } from "@/lib/types";
import { isMac, modKey, shortPath } from "@/lib/utils";
import { Spinner } from "@/components/ui/controls";
import { ParseView } from "@/modules/ParseView";

// Heavy modules (CodeMirror, ECharts, MapLibre + deck.gl) load on demand.
const ExplorerView = lazy(() => import("@/modules/ExplorerView").then((m) => ({ default: m.ExplorerView })));
const SqlStudioView = lazy(() => import("@/modules/SqlStudioView").then((m) => ({ default: m.SqlStudioView })));
const ReportsView = lazy(() => import("@/modules/ReportsView").then((m) => ({ default: m.ReportsView })));
const ScriptStudioView = lazy(() => import("@/modules/ScriptStudioView").then((m) => ({ default: m.ScriptStudioView })));
const BaselineView = lazy(() => import("@/modules/BaselineView").then((m) => ({ default: m.BaselineView })));
const TelecomLibView = lazy(() => import("@/modules/TelecomLibView").then((m) => ({ default: m.TelecomLibView })));
const GisView = lazy(() => import("@/modules/GisView").then((m) => ({ default: m.GisView })));
const UtilitiesView = lazy(() => import("@/modules/UtilitiesView").then((m) => ({ default: m.UtilitiesView })));

export default function App() {
  const theme = useTheme();
  const project = useProject();
  const jobs = useJobs(project.active?.path ?? null);
  const toasts = useToasts();

  const [storedModule, setModuleId] = usePersistentState<ModuleId>("azimuth.module", "parse");
  const [sidebarCollapsed, setSidebarCollapsed] = usePersistentState("azimuth.sidebarCollapsed", false);
  const [jobsOpen, setJobsOpen] = usePersistentState("azimuth.jobsOpen", false);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [projectsOpen, setProjectsOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [appInfo, setAppInfo] = useState<AppInfo | null>(null);
  const [navSeq, setNavSeq] = useState(0);
  const intentRef = useRef<NavIntent | null>(null);

  useEffect(() => {
    if (inTauri()) void api.getAppInfo().then(setAppInfo).catch(() => {});
  }, []);

  const module = MODULE_BY_ID[storedModule] ?? MODULE_BY_ID.parse;

  // Resolve the platform synchronously so the titlebar layout is stable on first paint;
  // the backend-reported OS takes over once it arrives.
  const desktop = inTauri();
  const isMacOs = appInfo ? appInfo.os === "macos" : isMac;

  const navigate = useCallback(
    (id: ModuleId, intent?: NavIntent) => {
      intentRef.current = intent ?? null;
      setModuleId(id);
      // Remount the target view so it picks up the intent even if already active.
      if (intent) setNavSeq((n) => n + 1);
    },
    [setModuleId],
  );

  const takeIntent = useCallback(<K extends NavIntent["kind"]>(kind: K) => {
    const cur = intentRef.current;
    if (cur && cur.kind === kind) {
      intentRef.current = null;
      return cur as Extract<NavIntent, { kind: K }>;
    }
    return null;
  }, []);

  const openJobs = useCallback(() => setJobsOpen(true), [setJobsOpen]);

  const runSelfTest = useCallback(() => {
    setJobsOpen(true);
    void jobs.runSelfTest();
  }, [jobs, setJobsOpen]);

  const ctx = useMemo<AppContextValue>(
    () => ({
      project: project.active,
      appInfo,
      isDark: theme.isDark,
      openProjects: () => setProjectsOpen(true),
      createProjectQuick: () => setProjectsOpen(true),
      openProjectDialog: () => void project.openProjectDialog(),
      navigate,
      takeIntent,
      openJobs,
      notify: toasts.notify,
    }),
    [project, appInfo, theme.isDark, navigate, takeIntent, openJobs, toasts.notify],
  );

  // Surface project errors (e.g. failed open) as toasts.
  useEffect(() => {
    if (project.error && !projectsOpen) toasts.notify(project.error, "error");
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [project.error]);

  // Global shortcuts.
  useHotkey("mod+k", () => setPaletteOpen((o) => !o));
  useHotkey("mod+j", () => setJobsOpen((o) => !o));
  useHotkey("mod+b", () => setSidebarCollapsed((c) => !c));
  useHotkey("mod+o", () => setProjectsOpen(true));
  useHotkey("mod+,", () => setSettingsOpen((o) => !o));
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
      description: m.description,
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
        id: "action-parse",
        label: "Parse network dumps…",
        group: "Actions",
        icon: FileInput,
        keywords: "import ericsson huawei nokia zte xml",
        run: () => setModuleId("parse"),
      },
      {
        id: "action-new-query",
        label: "New SQL query",
        group: "Actions",
        icon: SquareTerminal,
        keywords: "sql duckdb editor tab",
        run: () => navigate("sql", { kind: "sql", sql: "SELECT *\nFROM " }),
      },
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
        id: "settings",
        label: "Settings",
        group: "View",
        icon: Settings,
        shortcut: `${modKey},`,
        keywords: "preferences theme presets formats about appearance",
        run: () => setSettingsOpen(true),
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
  }, [project, theme, jobsOpen, sidebarCollapsed, runSelfTest, navigate, setModuleId, setJobsOpen, setSidebarCollapsed]);

  const viewKey = `${module.id}:${project.active?.path ?? "none"}:${navSeq}`;

  return (
    <AppContext.Provider value={ctx}>
      <div className="flex h-full flex-col">
        <TopBar
          project={project.active}
          module={module}
          runningJobs={jobs.running.length}
          macInset={desktop && isMacOs}
          windowControls={desktop && !isMacOs}
          sidebarCollapsed={sidebarCollapsed}
          onToggleSidebar={() => setSidebarCollapsed((c) => !c)}
          onOpenProjects={() => setProjectsOpen(true)}
          onOpenPalette={() => setPaletteOpen(true)}
          onToggleJobs={() => setJobsOpen((o) => !o)}
        />
        <div className="flex min-h-0 flex-1">
          <Sidebar
            active={module.id}
            collapsed={sidebarCollapsed}
            onSelect={setModuleId}
            onOpenSettings={() => setSettingsOpen(true)}
            settingsOpen={settingsOpen}
          />
          <main className="flex min-w-0 flex-1 flex-col bg-app">
            <div className="min-h-0 flex-1 overflow-hidden" key={viewKey}>
              <Suspense
                fallback={
                  <div role="status" className="animate-fade-in flex h-full items-center justify-center gap-2 text-[12.5px] text-muted">
                    <Spinner /> Loading {module.label}…
                  </div>
                }
              >
                <ModuleView id={module.id} />
              </Suspense>
            </div>
            <JobsDrawer open={jobsOpen} onToggle={() => setJobsOpen((o) => !o)} controller={jobs} />
          </main>
        </div>

        <CommandPalette open={paletteOpen} onClose={() => setPaletteOpen(false)} commands={commands} />
        <ProjectModal open={projectsOpen} onClose={() => setProjectsOpen(false)} project={project} />
        <SettingsModal
          open={settingsOpen}
          onClose={() => setSettingsOpen(false)}
          appInfo={appInfo}
          theme={theme.preference}
          onThemeChange={theme.setPreference}
          onRunSelfTest={runSelfTest}
        />
        <ToastStack toasts={toasts.toasts} onDismiss={toasts.dismiss} />
      </div>
    </AppContext.Provider>
  );
}

function ModuleView({ id }: { id: ModuleId }) {
  switch (id) {
    case "parse":
      return <ParseView />;
    case "explorer":
      return <ExplorerView />;
    case "sql":
      return <SqlStudioView />;
    case "reports":
      return <ReportsView />;
    case "scripts":
      return <ScriptStudioView />;
    case "baseline":
      return <BaselineView />;
    case "telecomlib":
      return <TelecomLibView />;
    case "gis":
      return <GisView />;
    case "utilities":
      return <UtilitiesView />;
  }
}
