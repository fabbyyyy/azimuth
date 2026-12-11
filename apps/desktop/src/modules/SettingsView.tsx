import { Check, FlaskConical, LoaderCircle, Monitor, Moon, Plus, Sun, Trash2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { Button } from "@/components/ui/Button";
import { Banner, Field, PathInput, Select } from "@/components/ui/controls";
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

function Section({ title, children, aside }: { title: string; children: React.ReactNode; aside?: React.ReactNode }) {
  return (
    <section className="rounded-lg border border-line bg-panel">
      <div className="flex items-center border-b border-line px-4 py-2.5">
        <h2 className="text-[12.5px] font-medium">{title}</h2>
        <div className="ml-auto">{aside}</div>
      </div>
      {children}
    </section>
  );
}

export function SettingsView({ appInfo, theme, onThemeChange, onRunSelfTest }: Props) {
  const [prefs, setPrefs] = useState<UserPreferences | null>(null);
  const [prefsSaved, setPrefsSaved] = useState(false);

  useEffect(() => {
    if (inTauri()) void api.getPreferences().then(setPrefs).catch(() => {});
  }, []);

  const savePrefs = async (next: UserPreferences) => {
    setPrefs(next);
    try {
      setPrefs(await api.updatePreferences(next));
      setPrefsSaved(true);
      window.setTimeout(() => setPrefsSaved(false), 1500);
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

  const themes: { id: ThemePreference; label: string; Icon: typeof Sun }[] = [
    { id: "light", label: "Light", Icon: Sun },
    { id: "dark", label: "Dark", Icon: Moon },
    { id: "system", label: "System", Icon: Monitor },
  ];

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

  return (
    <div className="flex min-h-full flex-col">
      <ModuleHeader module={MODULE_BY_ID.settings} />
      <div className="flex max-w-[860px] flex-col gap-5 px-8 py-6">
        <Section title="Appearance">
          <div className="flex gap-2 p-4">
            {themes.map(({ id, label, Icon }) => (
              <button
                key={id}
                type="button"
                onClick={() => onThemeChange(id)}
                aria-pressed={theme === id}
                className={cn(
                  "flex h-9 items-center gap-2 rounded-md border px-3 text-[12.5px]",
                  theme === id ? "border-accent bg-accent-soft font-medium text-fg" : "border-line text-muted hover:bg-hover",
                )}
              >
                <Icon className="size-4" />
                {label}
                {theme === id && <Check className="size-3.5 text-accent" />}
              </button>
            ))}
          </div>
        </Section>

        <Section title="Defaults" aside={prefsSaved ? <span className="text-[11.5px] text-ok">Saved</span> : null}>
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
              <div className="md:col-span-2">
                <Button size="sm" onClick={() => void savePrefs(prefs)}>
                  Save defaults
                </Button>
              </div>
            </div>
          ) : (
            <div className="px-4 py-3 text-[12.5px] text-faint">Preferences load from the desktop backend.</div>
          )}
        </Section>

        <Section
          title="Output presets"
          aside={<span className="text-[11.5px] text-faint">{presets.length} presets</span>}
        >
          <div className="divide-y divide-line">
            {presets.map((p) => (
              <div key={p.id} className="group flex items-center gap-3 px-4 py-2.5">
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <span className="truncate text-[13px] font-medium">{p.name}</span>
                    {p.builtin ? (
                      <span className="rounded bg-subtle px-1.5 py-px text-[10.5px] text-muted">Built-in</span>
                    ) : (
                      <span className="text-[11px] text-faint">saved {formatRelative(p.updated_at)}</span>
                    )}
                  </div>
                  <div className="truncate text-[11.5px] text-muted">{describe(p.config)}</div>
                </div>
                {!p.builtin && (
                  <Button variant="danger" size="icon" onClick={() => void remove(p.id)} aria-label={`Delete ${p.name}`}>
                    <Trash2 className="size-3.5" />
                  </Button>
                )}
              </div>
            ))}
            {presets.length === 0 && <div className="px-4 py-3 text-[12.5px] text-faint">Presets load from the desktop backend.</div>}
          </div>
          <form
            className="flex items-center gap-2 border-t border-line bg-subtle/60 px-4 py-3"
            onSubmit={(e) => {
              e.preventDefault();
              void save();
            }}
          >
            <input
              value={newName}
              onChange={(e) => setNewName(e.target.value)}
              placeholder="New preset name"
              className="h-8 min-w-0 flex-1 rounded-md border border-line bg-panel px-2.5 text-[13px] outline-none placeholder:text-faint focus:border-accent"
            />
            <select
              value={baseId}
              onChange={(e) => setBaseId(e.target.value)}
              className="h-8 rounded-md border border-line bg-panel px-2 text-[12.5px] outline-none focus:border-accent"
              aria-label="Base preset"
            >
              {presets.map((p) => (
                <option key={p.id} value={p.id}>
                  from {p.name}
                </option>
              ))}
            </select>
            <Button type="submit" size="md" disabled={busy || !newName.trim() || !baseId}>
              {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : <Plus className="size-3.5" />}
              Save preset
            </Button>
          </form>
          {error && <div className="selectable border-t border-line px-4 py-2 text-[12px] text-danger">{error}</div>}
        </Section>

        {appInfo && (
          <Section title="Supported formats" aside={<span className="text-[11.5px] text-faint">{appInfo.vendor_formats.length} parsers</span>}>
            <FormatsTable formats={appInfo.vendor_formats} />
          </Section>
        )}

        <Section title="Diagnostics">
          <div className="flex items-center gap-3 p-4">
            <p className="flex-1 text-[12.5px] text-muted">
              Run a DuckDB self-test job to verify progress events, throughput reporting and cancellation in the Jobs drawer.
            </p>
            <Button size="sm" onClick={onRunSelfTest} disabled={!inTauri()}>
              <FlaskConical className="size-3.5" /> Run self-test
            </Button>
          </div>
          {!inTauri() && <Banner tone="warn" className="mx-4 mb-4">Backend unavailable in browser preview.</Banner>}
        </Section>

        <Section title="About">
          <dl className="divide-y divide-line">
            {info.map(([k, v]) => (
              <div key={k} className="flex gap-4 px-4 py-2 text-[12.5px]">
                <dt className="w-36 shrink-0 text-muted">{k}</dt>
                <dd className="selectable min-w-0 truncate font-mono text-[12px]">{v}</dd>
              </div>
            ))}
          </dl>
        </Section>
      </div>
    </div>
  );
}
