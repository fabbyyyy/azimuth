// Typed wrapper around the Tauri IPC bridge. Every backend command lives here
// so the rest of the UI never calls `invoke` with raw strings.

import { invoke as tauriInvoke, isTauri } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppInfo,
  JobEvent,
  JobInfo,
  OutputConfig,
  ProjectInfo,
  RecentProject,
  SavedOutputPreset,
} from "./types";

export const JOB_EVENT = "azimuth://job-event";

/** True when running inside the Tauri webview (false in a plain browser). */
export const inTauri = (): boolean => isTauri();

export class BackendUnavailableError extends Error {
  constructor(command: string) {
    super(`"${command}" needs the Azimuth desktop runtime (run \`pnpm tauri dev\`).`);
    this.name = "BackendUnavailableError";
  }
}

/** Maps command names to their argument and return types. */
interface Commands {
  get_app_info: { args: void; ret: AppInfo };
  list_projects: { args: void; ret: RecentProject[] };
  get_active_project: { args: void; ret: ProjectInfo | null };
  create_project: { args: { path: string; name?: string | null }; ret: ProjectInfo };
  open_project: { args: { path: string }; ret: ProjectInfo };
  close_project: { args: void; ret: null };
  remove_recent_project: { args: { path: string }; ret: RecentProject[] };
  list_jobs: { args: void; ret: JobInfo[] };
  cancel_job: { args: { id: string }; ret: boolean };
  clear_finished_jobs: { args: void; ret: number };
  start_self_test_job: { args: { rows?: number | null }; ret: string };
  list_output_presets: { args: void; ret: SavedOutputPreset[] };
  save_output_preset: {
    args: { name: string; description?: string | null; config: OutputConfig };
    ret: SavedOutputPreset;
  };
  delete_output_preset: { args: { id: string }; ret: null };
}

type CommandName = keyof Commands;
type ArgsOf<C extends CommandName> = Commands[C]["args"];
type RetOf<C extends CommandName> = Commands[C]["ret"];

/** Normalizes backend errors (serialized as strings) into `Error`s. */
function toError(err: unknown): Error {
  if (err instanceof Error) return err;
  if (typeof err === "string") return new Error(err);
  try {
    return new Error(JSON.stringify(err));
  } catch {
    return new Error(String(err));
  }
}

export async function call<C extends CommandName>(
  command: C,
  ...args: ArgsOf<C> extends void ? [] : [ArgsOf<C>]
): Promise<RetOf<C>> {
  if (!inTauri()) throw new BackendUnavailableError(command);
  try {
    return await tauriInvoke<RetOf<C>>(command, (args[0] ?? {}) as Record<string, unknown>);
  } catch (err) {
    throw toError(err);
  }
}

export const api = {
  getAppInfo: () => call("get_app_info"),
  listProjects: () => call("list_projects"),
  getActiveProject: () => call("get_active_project"),
  createProject: (path: string, name?: string) => call("create_project", { path, name: name ?? null }),
  openProject: (path: string) => call("open_project", { path }),
  closeProject: () => call("close_project"),
  removeRecentProject: (path: string) => call("remove_recent_project", { path }),
  listJobs: () => call("list_jobs"),
  cancelJob: (id: string) => call("cancel_job", { id }),
  clearFinishedJobs: () => call("clear_finished_jobs"),
  startSelfTestJob: (rows?: number) => call("start_self_test_job", { rows: rows ?? null }),
  listOutputPresets: () => call("list_output_presets"),
  saveOutputPreset: (name: string, config: OutputConfig, description?: string) =>
    call("save_output_preset", { name, config, description: description ?? null }),
  deleteOutputPreset: (id: string) => call("delete_output_preset", { id }),
};

/** Subscribe to live job events. Resolves to a no-op unlisten outside Tauri. */
export async function onJobEvent(handler: (event: JobEvent) => void): Promise<UnlistenFn> {
  if (!inTauri()) return () => {};
  return listen<JobEvent>(JOB_EVENT, (e) => handler(e.payload));
}

// ---- Native dialogs ---------------------------------------------------------

const PROJECT_FILTERS = [{ name: "Azimuth project (DuckDB)", extensions: ["duckdb"] }];

export async function pickNewProjectPath(defaultName: string): Promise<string | null> {
  if (!inTauri()) throw new BackendUnavailableError("dialog.save");
  const { save } = await import("@tauri-apps/plugin-dialog");
  const safe = defaultName.trim().replace(/[^\w\- ]+/g, "_") || "azimuth-project";
  return save({ title: "Create Azimuth project", defaultPath: `${safe}.duckdb`, filters: PROJECT_FILTERS });
}

export async function pickExistingProject(): Promise<string | null> {
  if (!inTauri()) throw new BackendUnavailableError("dialog.open");
  const { open } = await import("@tauri-apps/plugin-dialog");
  const picked = await open({
    title: "Open Azimuth project",
    multiple: false,
    directory: false,
    filters: PROJECT_FILTERS,
  });
  return typeof picked === "string" ? picked : null;
}

export async function revealPath(path: string): Promise<void> {
  if (!inTauri()) return;
  const { open } = await import("@tauri-apps/plugin-shell");
  const sep = path.includes("\\") ? "\\" : "/";
  await open(path.slice(0, Math.max(path.lastIndexOf(sep), 1)));
}
