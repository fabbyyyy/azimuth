import { Check, CircleDot, FlaskConical, LoaderCircle, Monitor, Moon, Plus, Sun, Trash2, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useState, type ReactNode } from "react";
import { Button, IconButton } from "@/components/ui/Button";
import {
  Badge,
  Banner,
  ConfirmButton,
  Field,
  Input,
  PathInput,
  RowActions,
  SectionLabel,
  Segmented,
  SegmentedTabs,
  Select,
} from "@/components/ui/controls";
import { Modal } from "@/components/ui/Modal";
import { usePersistentState } from "@/hooks/usePersistentState";
import type { ThemePreference } from "@/hooks/useTheme";
import { api, inTauri, pickFolder } from "@/lib/tauri";
import type { AppInfo, OutputConfig, SavedOutputPreset, UserPreferences, VendorFormat } from "@/lib/types";
import { cn, formatRelative } from "@/lib/utils";
import { FormatsTable } from "@/modules/FormatsTable";

interface Props {
  open: boolean;
  onClose: () => void;
  appInfo: AppInfo | null;
  theme: ThemePreference;
  onThemeChange: (t: ThemePreference) => void;
  onRunSelfTest: () => void;
}

type SettingsTab = "general" | "presets" | "about";

const TABS: { value: SettingsTab; label: string }[] = [
  { value: "general", label: "General" },
  { value: "presets", label: "Presets" },
  { value: "about", label: "Formats & About" },
];

const THEME_OPTIONS: { value: ThemePreference; label: string; icon: typeof Sun }[] = [
  { value: "system", label: "System", icon: Monitor },
  { value: "light", label: "Light", icon: Sun },
  { value: "dark", label: "Dark", icon: Moon },
];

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

export function SettingsModal({ open, onClose, ...rest }: Props) {
  return (
    <Modal open={open} onClose={onClose} size="xl" labelledBy="settings-title" className="flex flex-col">
      <SettingsBody onClose={onClose} {...rest} />
    </Modal>
  );
}

function Section({ title, aside, children }: { title: ReactNode; aside?: ReactNode; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-2.5">
      <SectionLabel aside={aside}>{title}</SectionLabel>
      {children}
    </section>
  );
}

function SettingsBody({ onClose, appInfo, theme, onThemeChange, onRunSelfTest }: Omit<Props, "open">) {
  const [tab, setTab] = usePersistentState<SettingsTab>("azimuth.settings.tab", "general");
  const active: SettingsTab = TABS.some((t) => t.value === tab) ? tab : "general";
  const idBase = "settings";

  return (
    <>
      <div className="flex shrink-0 items-center gap-3 border-b border-line-subtle px-5 py-3">
        <h2 id="settings-title" className="text-[14px] font-semibold tracking-[-0.011em]">
          Settings
        </h2>
        <SegmentedTabs
          value={active}
          onChange={setTab}
          tabs={TABS}
          size="sm"
          idBase={idBase}
          aria-label="Settings sections"
          className="ml-auto"
        />
        <IconButton label="Close settings" onClick={onClose} className="-mr-1.5">
          <X className="size-4" />
        </IconButton>
      </div>
      <div
        role="tabpanel"
        id={`${idBase}-panel-${active}`}
        aria-labelledby={`${idBase}-tab-${active}`}
        className="max-h-[78vh] min-h-[320px] overflow-y-auto"
      >
        {active === "general" && (
          <GeneralTab
            appInfo={appInfo}
            theme={theme}
            onThemeChange={onThemeChange}
            onRunSelfTest={() => {
              onRunSelfTest();
              onClose();
            }}
          />
        )}
        {active === "presets" && <PresetsTab />}
        {active === "about" && <AboutTab appInfo={appInfo} />}
      </div>
    </>
  );
}

// ---- General -----------------------------------------------------------------------

function GeneralTab({
  appInfo,
  theme,
  onThemeChange,
  onRunSelfTest,
}: {
  appInfo: AppInfo | null;
  theme: ThemePreference;
  onThemeChange: (t: ThemePreference) => void;
  onRunSelfTest: () => void;
}) {
  const [prefs, setPrefs] = useState<UserPreferences | null>(null);
  const [persisted, setPersisted] = useState<UserPreferences | null>(null);
  const [prefsSaved, setPrefsSaved] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (inTauri())
      void api
        .getPreferences()
        .then((p) => {
          setPrefs(p);
          setPersisted(p);
        })
        .catch((e) => setError((e as Error).message));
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

  return (
    <div className="flex flex-col gap-6 px-5 py-5">
      <Section title="Appearance">
        <div className="flex items-center justify-between gap-4">
          <span className="text-[12.5px] text-fg">Theme</span>
          <Segmented value={theme} onChange={onThemeChange} options={THEME_OPTIONS} aria-label="Theme" />
        </div>
      </Section>

      <Section
        title="Workspace defaults"
        aside={
          <>
            {prefsDirty && (
              <span className="flex items-center gap-1 text-[11.5px] font-normal text-warn">
                <CircleDot className="size-3" /> Unsaved changes
              </span>
            )}
            <span
              aria-live="polite"
              className={cn(
                "flex items-center gap-1 text-[11.5px] font-normal text-ok transition-opacity duration-300",
                prefsSaved && !prefsDirty ? "opacity-100" : "pointer-events-none opacity-0",
              )}
            >
              <Check className="size-3.5" /> Saved
            </span>
          </>
        }
      >
        {prefs ? (
          <div className="grid grid-cols-1 gap-4 md:grid-cols-[2fr_1fr]">
            <Field label="Output directory" hint="Pre-filled in Parse & Import when empty.">
              <PathInput
                kind="folder"
                value={prefs.default_output_dir ?? ""}
                onChange={(v) => setPrefs({ ...prefs, default_output_dir: v || null })}
                onBrowse={() =>
                  void pickFolder({ title: "Default output directory" }).then(
                    (p) => p && void savePrefs({ ...prefs, default_output_dir: p }),
                  )
                }
              />
            </Field>
            <Field label="Vendor format">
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
          <div className="text-[12.5px] text-faint">Preferences load from the desktop backend.</div>
        )}
        {error && <Banner onClose={() => setError(null)}>{error}</Banner>}
      </Section>

      <Section title="Diagnostics">
        <div className="flex items-center justify-between gap-4">
          <span className="text-[12.5px] text-fg">Engine self-test</span>
          <Button size="sm" onClick={onRunSelfTest} disabled={!inTauri()}>
            <FlaskConical className="size-3.5" /> Run self-test
          </Button>
        </div>
        {!inTauri() && <Banner tone="warn">Backend unavailable in browser preview.</Banner>}
      </Section>
    </div>
  );
}

// ---- Presets -----------------------------------------------------------------------

function PresetsTab() {
  const [presets, setPresets] = useState<SavedOutputPreset[]>([]);
  const [loaded, setLoaded] = useState(false);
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
    } finally {
      setLoaded(true);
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

  const userPresets = presets.filter((p) => !p.builtin).length;

  return (
    <div className="flex flex-col gap-6 px-5 py-5">
      <Section
        title="Output presets"
        aside={
          <span className="text-[11.5px] font-normal text-faint tabular-nums">
            {presets.length} presets{userPresets > 0 ? ` · ${userPresets} custom` : ""}
          </span>
        }
      >
        <div className="divide-y divide-line-subtle overflow-hidden rounded-[var(--radius-panel)] border border-line bg-surface">
          {presets.map((p) => (
            <div key={p.id} className="group flex min-h-12 items-center gap-3 px-3.5 py-2">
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
                  <ConfirmButton
                    size="icon-sm"
                    onConfirm={() => void remove(p.id)}
                    title={`Delete ${p.name}`}
                    confirmLabel="Delete?"
                  >
                    <Trash2 className="size-3.5" />
                  </ConfirmButton>
                </RowActions>
              )}
            </div>
          ))}
          {presets.length === 0 && (
            <div className="px-3.5 py-3 text-[12.5px] text-faint">
              {inTauri() && !loaded ? "Loading presets…" : "Presets load from the desktop backend."}
            </div>
          )}
        </div>
      </Section>

      <Section title="New preset">
        <form
          className="flex flex-wrap items-center gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            void save();
          }}
        >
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
        </form>
        {error && <Banner onClose={() => setError(null)}>{error}</Banner>}
      </Section>
    </div>
  );
}

// ---- Formats & About ---------------------------------------------------------------

function AboutTab({ appInfo }: { appInfo: AppInfo | null }) {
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
    <div className="flex flex-col gap-6 px-5 py-5">
      {appInfo && (
        <Section
          title="Supported formats"
          aside={
            <span className="text-[11.5px] font-normal text-faint tabular-nums">
              {appInfo.vendor_formats.length} parsers
            </span>
          }
        >
          <FormatsTable formats={appInfo.vendor_formats} className="rounded-[var(--radius-panel)]" />
        </Section>
      )}

      <Section title="About">
        <dl className="divide-y divide-line-subtle overflow-hidden rounded-[var(--radius-panel)] border border-line bg-surface">
          {info.map(([k, v]) => (
            <div key={k} className="flex gap-4 px-3.5 py-2 text-[12.5px]">
              <dt className="w-36 shrink-0 text-muted">{k}</dt>
              <dd className="selectable min-w-0 truncate font-mono text-[12px]" title={v}>
                {v}
              </dd>
            </div>
          ))}
        </dl>
      </Section>
    </div>
  );
}
