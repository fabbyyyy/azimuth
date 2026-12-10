import { useCallback, useEffect, useState } from "react";
import { api, inTauri, pickExistingProject, pickNewProjectPath } from "@/lib/tauri";
import type { ProjectInfo, RecentProject } from "@/lib/types";

/** Active project + recent list, with create/open/close actions. */
export function useProject() {
  const [active, setActive] = useState<ProjectInfo | null>(null);
  const [recent, setRecent] = useState<RecentProject[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    if (!inTauri()) return;
    try {
      const [a, r] = await Promise.all([api.getActiveProject(), api.listProjects()]);
      setActive(a);
      setRecent(r);
    } catch (e) {
      setError((e as Error).message);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const run = useCallback(
    async (fn: () => Promise<ProjectInfo | null>): Promise<ProjectInfo | null> => {
      setBusy(true);
      setError(null);
      try {
        const info = await fn();
        if (info) setActive(info);
        setRecent(await api.listProjects());
        return info;
      } catch (e) {
        setError((e as Error).message);
        return null;
      } finally {
        setBusy(false);
      }
    },
    [],
  );

  const createProject = useCallback(
    (name: string) =>
      run(async () => {
        const path = await pickNewProjectPath(name || "azimuth-project");
        return path ? api.createProject(path, name || undefined) : null;
      }),
    [run],
  );

  const openProjectDialog = useCallback(
    () =>
      run(async () => {
        const path = await pickExistingProject();
        return path ? api.openProject(path) : null;
      }),
    [run],
  );

  const openProject = useCallback((path: string) => run(() => api.openProject(path)), [run]);

  const closeProject = useCallback(async () => {
    setError(null);
    try {
      await api.closeProject();
      setActive(null);
    } catch (e) {
      setError((e as Error).message);
    }
  }, []);

  const removeRecent = useCallback(async (path: string) => {
    try {
      setRecent(await api.removeRecentProject(path));
    } catch (e) {
      setError((e as Error).message);
    }
  }, []);

  return {
    active,
    recent,
    busy,
    error,
    clearError: () => setError(null),
    refresh,
    createProject,
    openProject,
    openProjectDialog,
    closeProject,
    removeRecent,
  };
}

export type ProjectController = ReturnType<typeof useProject>;
