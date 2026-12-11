import { Check, CircleDot, FlaskConical, LoaderCircle, Monitor, Moon, Plus, Sun, Trash2 } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { Button } from "@/components/ui/Button";
import {
  Badge,
  Banner,
  ConfirmButton,
  Field,
  Input,
  Panel,
  PathInput,
  RowActions,
  SectionLabel,
  Segmented,
  Select,
} from "@/components/ui/controls";
import type { ThemePreference } from "@/hooks/useTheme";
import { MODULE_BY_ID } from "@/lib/modules";
import { api, inTauri, pickFolder } from "@/lib/tauri";
import type { AppInfo, OutputConfig, SavedOutputPreset, UserPreferences, VendorFormat } from "@/lib/types";
import { cn, formatRelative } from "@/lib/utils";
import { ModuleHeader } from "@/components/ModuleShell";
import { FormatsTable } from "./FormatsTable";

interface Props {
  appInfo: AppInfo | null;
  theme: ThemePreference;
  onThemeChange: (t: ThemePreference) => void;
  onRunSelfTest: () => void;
}

const delimiterLabel = (d: string) => (d === "\t" ? "Tab" : d === " " ? "Space" : d);

function describe(c: OutputConfig): string {
  const parts: string[] = [c.format.replace(/_/g, " ").toUpperCase()];
  if (c.format === "csv" || c.format === "tsv" || c.format === "csv_and_duck_db") {
    parts.push(`delimiter ${delimiterLabel(c.delimiter)}`);
    if (c.utf8_bom) parts.push("UTF-8 BOM");
    if (c.line_ending === "crlf") parts.push("CRLF");
  }
  if (c.column_order !== "discovered") parts.push(c.column_order.replace(/_/g, " "));
  if (c.column_casing !== "original") parts.push(c.column_casing.replace(/_/g, " "));
  return parts.join(" · ");
}

const THEME_OPTIONS: { value: ThemePreference; label: string; icon: typeof Sun }[] = [
  { value: "system", label: "System", icon: Monitor },
  { value: "light", label: "Light", icon: Sun },
  { value: "dark", label: "Dark", icon: Moon },
];

export function SettingsView({ appInfo, theme, onThemeChange, onRunSelfTest }: Props) {
  const [prefs, setPrefs] = useState<UserPreferences | null>(null);
  const [persisted, setPersisted] = useState<UserPreferences | null>(null);
  const [prefsSaved, setPrefsSaved] = useState(false);

  useEffect(() => {
    if (inTauri())
      void api
        .getPreferences()
        .then((p) => {
          setPrefs(p);
          setPersisted(p);
        })
        .catch(() => {});
  }, []);

  // Auto-fade the "Saved" confirmation.
  useEffect(() => {
    if (!prefsSaved) return;
    const t = window.setTimeout(() => setPrefsSaved(false), 1800);
    return () => window.clearTimeout(t);
  }, [prefsSaved]);

  const prefsDirty = useMemo(
    () => !!prefs && !!persisted && JSON.stringify(prefs) !== JSON.stringify(persisted),
    [prefs, persisted],
  );

  const savePrefs = async (next: UserPreferences) => {
    setPrefs(next);
    try {
      const saved = await api.updatePreferences(next);
      setPrefs(saved);
      setPersisted(saved);
      setPrefsSaved(true);
    } catch (e) {
      setError((e as Error).message);
    }
  };

  const [presets, setPresets] = useState<SavedOutputPreset[]>([]);
  const [newName, setNewName] = useState("");
  const [baseId, setBaseId] = useState<string>("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    if (!inTauri()) return;
    try {
      const list = await api.listOutputPresets();
      setPresets(list);
      setBaseId((id) => id || list[0]?.id || "");
    } catch (e) {
      setError((e as Error).message);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const save = async () => {
    const base = presets.find((p) => p.id === baseId);
    if (!base || !newName.trim()) return;
    setBusy(true);
    setError(null);
    try {
      await api.saveOutputPreset(newName.trim(), base.config, `Based on ${base.name}`);
      setNewName("");
      await load();
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };

  const remove = async (id: string) => {
    setError(null);
    try {
      await api.deleteOutputPreset(id);
      await load();
    } catch (e) {
      setError((e as Error).message);
    }
  };

  const info: [string, string][] = appInfo
    ? [
        ["Version", appInfo.version],
        ["Engine", appInfo.engine_version],
        ["Parsers", appInfo.parsers_version],
        ["Tauri", appInfo.tauri_version],
        ["Platform", `${appInfo.os} / ${appInfo.arch}`],
        ["Config directory", appInfo.config_dir],
      ]
    : [["Runtime", "Browser preview (backend unavailable)"]];

  const userPresets = presets.filter((p) => !p.builtin).length;

  return (
    <div className="flex min-h-full flex-col">
      <ModuleHeader module={MODULE_BY_ID.settings} />
      <div className="flex max-w-[880px] flex-col gap-5 px-6 py-5">
        <Panel title="Appearance">
          <div className="flex flex-wrap items-center gap-4 px-4 py-3.5">
            <div className="flex min-w-0 flex-1 flex-col gap-0.5">
              <span className="text-[12.5px] text-fg">Theme</span>
              <span className="text-[11px] text-faint">System follows your operating system setting.</span>
            </div>
            <Segmented value={theme} onChange={onThemeChange} options={THEME_OPTIONS} aria-label="Theme" />
          </div>
        </Panel>

        <Panel
          title="Workspace defaults"
          aside={
            <>
              {prefsDirty && (
                <span className="flex items-center gap-1 text-[11.5px] text-warn">
                  <CircleDot className="size-3" /> Unsaved changes
                </span>
              )}
              <span
                aria-live="polite"
                className={cn(
                  "flex items-center gap-1 text-[11.5px] text-ok transition-opacity duration-300",
                  prefsSaved && !prefsDirty ? "opacity-100" : "pointer-events-none opacity-0",
                )}
              >
                <Check className="size-3.5" /> Saved
              </span>
            </>
          }
        >
          {prefs ? (
            <div className="grid grid-cols-1 gap-4 p-4 md:grid-cols-[2fr_1fr]">
              <Field label="Default output directory" hint="Pre-filled in Parse & Import when no directory is set.">
                <PathInput
                  kind="folder"
                  value={prefs.default_output_dir ?? ""}
                  onChange={(v) => setPrefs({ ...prefs, default_output_dir: v || null })}
                  onBrowse={() => void pickFolder({ title: "Default output directory" }).then((p) => p && void savePrefs({ ...prefs, default_output_dir: p }))}
                />
              </Field>
              <Field label="Default vendor format">
                <Select
                  value={prefs.default_vendor}
                  onChange={(e) => void savePrefs({ ...prefs, default_vendor: e.target.value as VendorFormat })}
                >
                  <option value="auto">Auto-detect</option>
                  {appInfo?.vendor_formats.map((f) => (
                    <option key={f.id} value={f.id}>
                      {f.label}
                    </option>
                  ))}
                </Select>
              </Field>
              <div className="flex items-center gap-2 md:col-span-2">
                <Button size="sm" variant={prefsDirty ? "primary" : "secondary"} onClick={() => void savePrefs(prefs)}>
                  Save defaults
                </Button>
                {prefsDirty && persisted && (
                  <Button size="sm" variant="ghost" onClick={() => setPrefs(persisted)}>
                    Discard
                  </Button>
                )}
              </div>
            </div>
          ) : (
            <div className="px-4 py-3 text-[12.5px] text-faint">Preferences load from the desktop backend.</div>
          )}
        </Panel>

        <Panel
          title="Output presets"
          aside={
            <span className="text-[11.5px] text-faint tabular-nums">
              {presets.length} presets{userPresets > 0 ? ` · ${userPresets} custom` : ""}
            </span>
          }
        >
          <div className="divide-y divide-line-subtle">
            {presets.map((p) => (
              <div key={p.id} className="group flex min-h-12 items-center gap-3 px-4 py-2">
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <span className="truncate text-[12.5px] font-medium">{p.name}</span>
                    {p.builtin ? (
                      <Badge>Built-in</Badge>
                    ) : (
                      <span className="text-[11px] text-faint">saved {formatRelative(p.updated_at)}</span>
                    )}
                  </div>
                  <div className="truncate text-[11.5px] text-muted">{describe(p.config)}</div>
                </div>
                {!p.builtin && (
                  <RowActions>
                    <ConfirmButton size="icon-sm" onConfirm={() => void remove(p.id)} title={`Delete ${p.name}`} confirmLabel="Delete?">
                      <Trash2 className="size-3.5" />
                    </ConfirmButton>
                  </RowActions>
                )}
              </div>
            ))}
            {presets.length === 0 && <div className="px-4 py-3 text-[12.5px] text-faint">Presets load from the desktop backend.</div>}
          </div>
          <form
            className="flex flex-col gap-2 border-t border-line-subtle bg-subtle px-4 py-3"
            onSubmit={(e) => {
              e.preventDefault();
              void save();
            }}
          >
            <SectionLabel>New preset</SectionLabel>
            <div className="flex flex-wrap items-center gap-2">
              <Input
                value={newName}
                onChange={(e) => setNewName(e.target.value)}
                placeholder="Preset name"
                aria-label="New preset name"
                className="min-w-[180px] flex-1"
              />
              <Select value={baseId} onChange={(e) => setBaseId(e.target.value)} aria-label="Base preset" className="w-[220px]">
                {presets.map((p) => (
                  <option key={p.id} value={p.id}>
                    from {p.name}
                  </option>
                ))}
              </Select>
              <Button type="submit" variant="primary" size="md" disabled={busy || !newName.trim() || !baseId}>
                {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : <Plus className="size-3.5" />}
                Save preset
              </Button>
            </div>
          </form>
          {error && (
            <Banner className="m-3 mt-0" onClose={() => setError(null)}>
              {error}
            </Banner>
          )}
        </Panel>

        {appInfo && (
          <Panel
            title="Supported formats"
            aside={<span className="text-[11.5px] text-faint tabular-nums">{appInfo.vendor_formats.length} parsers</span>}
            bodyClassName="overflow-hidden rounded-b-[var(--radius-panel)]"
          >
            <FormatsTable formats={appInfo.vendor_formats} />
          </Panel>
        )}

        <Panel title="Diagnostics">
          <div className="flex items-center gap-3 p-4">
            <p className="flex-1 text-[12.5px] text-muted">
              Run a DuckDB self-test job to verify progress events, throughput reporting and cancellation in the Jobs drawer.
            </p>
            <Button size="sm" onClick={onRunSelfTest} disabled={!inTauri()}>
              <FlaskConical className="size-3.5" /> Run self-test
            </Button>
          </div>
          {!inTauri() && <Banner tone="warn" className="mx-4 mb-4">Backend unavailable in browser preview.</Banner>}
        </Panel>

        <Panel title="About">
          <dl className="divide-y divide-line-subtle">
            {info.map(([k, v]) => (
              <div key={k} className="flex gap-4 px-4 py-2 text-[12.5px]">
                <dt className="w-36 shrink-0 text-muted">{k}</dt>
                <dd className="selectable min-w-0 truncate font-mono text-[12px]" title={v}>
                  {v}
                </dd>
              </div>
            ))}
          </dl>
        </Panel>
      </div>
    </div>
  );
}
