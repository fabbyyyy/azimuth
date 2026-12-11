import {
  Bookmark,
  Check,
  CircleDot,
  FileCode2,
  FlaskConical,
  Info,
  LoaderCircle,
  Monitor,
  Moon,
  Palette,
  Plus,
  Search,
  SlidersHorizontal,
  Sun,
  Trash2,
  X,
  type LucideIcon,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Button, IconButton } from "@/components/ui/Button";
import {
  Badge,
  Banner,
  ConfirmButton,
  Input,
  PathInput,
  RowActions,
  SectionLabel,
  Segmented,
  Select,
} from "@/components/ui/controls";
import { Kbd } from "@/components/ui/Kbd";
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

type SettingsSection = "general" | "appearance" | "presets" | "formats" | "about";

interface SectionDef {
  value: SettingsSection;
  label: string;
  icon: LucideIcon;
  /** Extra search terms beyond the label. */
  keywords: string[];
}

const SECTIONS: SectionDef[] = [
  {
    value: "general",
    label: "General",
    icon: SlidersHorizontal,
    keywords: ["workspace", "defaults", "output folder", "directory", "vendor", "default preset", "self-test", "diagnostics"],
  },
  {
    value: "appearance",
    label: "Appearance",
    icon: Palette,
    keywords: ["theme", "light", "dark", "system", "mode"],
  },
  {
    value: "presets",
    label: "Output Presets",
    icon: Bookmark,
    keywords: ["saved", "new preset", "csv", "tsv", "delimiter", "casing", "column order"],
  },
  {
    value: "formats",
    label: "Formats",
    icon: FileCode2,
    keywords: ["supported", "parsers", "vendors", "domain"],
  },
  {
    value: "about",
    label: "About",
    icon: Info,
    keywords: ["version", "engine", "tauri", "platform", "os", "arch", "config directory", "license", "apache"],
  },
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
    <Modal
      open={open}
      onClose={onClose}
      frameless
      labelledBy="settings-title"
      className="h-[min(640px,82vh)] w-full max-w-[840px]"
    >
      <SettingsShell onClose={onClose} {...rest} />
    </Modal>
  );
}

// ---- Layout primitives -------------------------------------------------------------

/** Sentence-case heading above a group of settings. */
function Group({ title, aside, children }: { title: ReactNode; aside?: ReactNode; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-2.5">
      <SectionLabel aside={aside}>{title}</SectionLabel>
      <div className="divide-y divide-line-subtle rounded-xl border border-line bg-surface">{children}</div>
    </section>
  );
}

/** One setting: title + muted description on the left, control on the right. */
function Row({
  title,
  description,
  children,
  className,
}: {
  title: ReactNode;
  description?: ReactNode;
  children?: ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("flex items-center justify-between gap-6 px-4 py-3.5", className)}>
      <div className="min-w-0">
        <div className="text-[13px] leading-5 font-medium text-fg">{title}</div>
        {description && <div className="mt-0.5 text-[12px] leading-[18px] text-muted">{description}</div>}
      </div>
      {children != null && <div className="flex min-w-0 shrink-0 items-center gap-2">{children}</div>}
    </div>
  );
}

// ---- Shell ---------------------------------------------------------------------------

function matchesQuery(def: SectionDef, q: string, extra: string[]): string | null {
  if (!q) return null;
  if (def.label.toLowerCase().includes(q)) return def.label;
  return [...def.keywords, ...extra].find((k) => k.toLowerCase().includes(q)) ?? null;
}

function Highlight({ text, query }: { text: string; query: string }) {
  const i = query ? text.toLowerCase().indexOf(query) : -1;
  if (i < 0) return <>{text}</>;
  return (
    <>
      {text.slice(0, i)}
      <mark className="rounded-[3px] bg-accent-soft text-fg">{text.slice(i, i + query.length)}</mark>
      {text.slice(i + query.length)}
    </>
  );
}

function isTypingTarget(t: EventTarget | null): boolean {
  if (!(t instanceof HTMLElement)) return false;
  return t.isContentEditable || t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.tagName === "SELECT";
}

function SettingsShell({ onClose, appInfo, theme, onThemeChange, onRunSelfTest }: Omit<Props, "open">) {
  const [section, setSection] = usePersistentState<SettingsSection>("azimuth.settings.section", "general");
  const active: SettingsSection = SECTIONS.some((s) => s.value === section) ? section : "general";
  const activeDef = SECTIONS.find((s) => s.value === active)!;

  const [query, setQuery] = useState("");
  const [searchFocused, setSearchFocused] = useState(false);
  const searchRef = useRef<HTMLInputElement>(null);
  const q = query.trim().toLowerCase();

  const formatTerms = useMemo(
    () => appInfo?.vendor_formats.flatMap((f) => [f.label, f.vendor ?? ""]).filter(Boolean) ?? [],
    [appInfo],
  );

  const visible = useMemo(
    () =>
      SECTIONS.map((def) => ({ def, hit: matchesQuery(def, q, def.value === "formats" ? formatTerms : []) })).filter(
        (s) => !q || s.hit,
      ),
    [q, formatTerms],
  );

  // "/" focuses the search field from anywhere in the dialog.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "/" || e.metaKey || e.ctrlKey || e.altKey || isTypingTarget(e.target)) return;
      e.preventDefault();
      searchRef.current?.focus();
      searchRef.current?.select();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  return (
    <>
      <aside className="flex w-[214px] shrink-0 flex-col gap-3 border-r border-line-subtle bg-sidebar p-3">
        <div className="relative">
          <Search aria-hidden className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" />
          <input
            ref={searchRef}
            type="search"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onFocus={() => setSearchFocused(true)}
            onBlur={() => setSearchFocused(false)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && visible[0]) {
                e.preventDefault();
                setSection(visible[0].def.value);
              }
            }}
            placeholder="Search"
            aria-label="Search settings"
            aria-keyshortcuts="/"
            spellCheck={false}
            className="field h-8 w-full min-w-0 pr-7 pl-8 text-[12.5px] [&::-webkit-search-cancel-button]:hidden"
          />
          {!searchFocused && !query && (
            <Kbd className="pointer-events-none absolute top-1/2 right-2 -translate-y-1/2">/</Kbd>
          )}
        </div>

        <nav aria-label="Settings sections" className="flex flex-col gap-0.5">
          {visible.map(({ def, hit }) => {
            const selected = def.value === active;
            const Icon = def.icon;
            const viaKeyword = hit && hit !== def.label;
            return (
              <button
                key={def.value}
                type="button"
                aria-current={selected ? "page" : undefined}
                onClick={() => setSection(def.value)}
                className={cn(
                  "flex min-h-8 w-full items-center gap-2.5 rounded-[var(--radius-control)] px-2.5 py-1.5 text-left text-[13px] transition-[background-color,color,box-shadow] duration-[120ms]",
                  selected
                    ? "bg-surface font-medium text-fg shadow-control dark:bg-active dark:shadow-none"
                    : "text-muted hover:bg-hover hover:text-fg",
                )}
              >
                <Icon aria-hidden className={cn("size-4 shrink-0", selected ? "text-fg" : "text-faint")} />
                <span className="min-w-0 flex-1">
                  <span className="block truncate">
                    <Highlight text={def.label} query={q} />
                  </span>
                  {viaKeyword && (
                    <span className="block truncate text-[11px] font-normal text-faint">
                      <Highlight text={hit} query={q} />
                    </span>
                  )}
                </span>
              </button>
            );
          })}
          {visible.length === 0 && <div className="px-2.5 py-2 text-[12px] text-faint">No matching settings</div>}
        </nav>
      </aside>

      <div className="flex min-w-0 flex-1 flex-col bg-surface">
        <header className="flex h-12 shrink-0 items-center justify-between border-b border-line-subtle px-6">
          <h2 id="settings-title" className="flex min-w-0 items-center gap-1.5 text-[13px]">
            <span className="text-muted">Settings</span>
            <span aria-hidden className="text-disabled">
              /
            </span>
            <span className="truncate font-medium text-fg">{activeDef.label}</span>
          </h2>
          <IconButton label="Close settings" onClick={onClose} className="-mr-2">
            <X className="size-4" />
          </IconButton>
        </header>

        <div key={active} className="flex-1 space-y-6 overflow-y-auto px-8 py-6">
          {active === "general" && (
            <GeneralSection
              appInfo={appInfo}
              onRunSelfTest={() => {
                onRunSelfTest();
                onClose();
              }}
            />
          )}
          {active === "appearance" && <AppearanceSection theme={theme} onThemeChange={onThemeChange} />}
          {active === "presets" && <PresetsSection />}
          {active === "formats" && <FormatsSection appInfo={appInfo} />}
          {active === "about" && <AboutSection appInfo={appInfo} />}
        </div>
      </div>
    </>
  );
}

// ---- General -----------------------------------------------------------------------

function GeneralSection({ appInfo, onRunSelfTest }: { appInfo: AppInfo | null; onRunSelfTest: () => void }) {
  const [prefs, setPrefs] = useState<UserPreferences | null>(null);
  const [persisted, setPersisted] = useState<UserPreferences | null>(null);
  const [presets, setPresets] = useState<SavedOutputPreset[]>([]);
  const [prefsSaved, setPrefsSaved] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!inTauri()) return;
    void api
      .getPreferences()
      .then((p) => {
        setPrefs(p);
        setPersisted(p);
      })
      .catch((e) => setError((e as Error).message));
    void api
      .listOutputPresets()
      .then(setPresets)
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

  return (
    <>
      <Group
        title="Workspace defaults"
        aside={
          <>
            {prefsDirty && (
              <Badge tone="warn">
                <CircleDot className="size-3" /> Unsaved
              </Badge>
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
          <>
            <Row title="Default output folder" description="Pre-filled in Parse & Import when empty.">
              <PathInput
                kind="folder"
                className="w-[300px]"
                value={prefs.default_output_dir ?? ""}
                onChange={(v) => setPrefs({ ...prefs, default_output_dir: v || null })}
                onBrowse={() =>
                  void pickFolder({ title: "Default output directory" }).then(
                    (p) => p && void savePrefs({ ...prefs, default_output_dir: p }),
                  )
                }
              />
            </Row>
            <Row title="Default vendor" description="Format assumed for new parse jobs.">
              <Select
                aria-label="Default vendor"
                className="w-[200px]"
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
            </Row>
            <Row title="Default preset" description="Output preset applied to new parse jobs.">
              <Select
                aria-label="Default preset"
                className="w-[200px]"
                value={prefs.default_preset_id ?? ""}
                onChange={(e) => void savePrefs({ ...prefs, default_preset_id: e.target.value || null })}
              >
                <option value="">None</option>
                {presets.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name}
                  </option>
                ))}
              </Select>
            </Row>
            <div className="flex items-center justify-end gap-2 px-4 py-3">
              {prefsDirty && persisted && (
                <Button size="sm" variant="ghost" onClick={() => setPrefs(persisted)}>
                  Discard
                </Button>
              )}
              <Button size="sm" variant={prefsDirty ? "primary" : "secondary"} onClick={() => void savePrefs(prefs)}>
                Save defaults
              </Button>
            </div>
          </>
        ) : (
          <Row
            title="Unavailable"
            description={inTauri() ? "Loading preferences…" : "Preferences load from the desktop backend."}
          />
        )}
      </Group>
      {error && <Banner onClose={() => setError(null)}>{error}</Banner>}

      <Group title="Diagnostics">
        <Row title="Engine self-test" description="Verify the query engine and parsers end to end.">
          <Button size="sm" onClick={onRunSelfTest} disabled={!inTauri()}>
            <FlaskConical className="size-3.5" /> Run self-test
          </Button>
        </Row>
      </Group>
      {!inTauri() && <Banner tone="warn">Backend unavailable in browser preview.</Banner>}
    </>
  );
}

// ---- Appearance ----------------------------------------------------------------------

function AppearanceSection({
  theme,
  onThemeChange,
}: {
  theme: ThemePreference;
  onThemeChange: (t: ThemePreference) => void;
}) {
  return (
    <Group title="Theme">
      <Row title="Color theme" description="Follow the system setting or pin light or dark.">
        <Segmented value={theme} onChange={onThemeChange} options={THEME_OPTIONS} aria-label="Theme" />
      </Row>
    </Group>
  );
}

// ---- Output presets ------------------------------------------------------------------

function PresetsSection() {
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
    <>
      <Group
        title="Saved presets"
        aside={
          <span className="text-[11.5px] text-faint tabular-nums">
            {presets.length} presets{userPresets > 0 ? ` · ${userPresets} custom` : ""}
          </span>
        }
      >
        {presets.map((p) => (
          <div key={p.id} className="group flex min-h-14 items-center gap-6 px-4 py-3">
            <div className="min-w-0 flex-1">
              <div className="flex items-center gap-2">
                <span className="truncate text-[13px] font-medium text-fg">{p.name}</span>
                {p.builtin ? (
                  <Badge>Built-in</Badge>
                ) : (
                  <span className="text-[11px] text-faint">saved {formatRelative(p.updated_at)}</span>
                )}
              </div>
              <div className="mt-0.5 truncate text-[12px] text-muted">{describe(p.config)}</div>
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
          <Row
            title="No presets"
            description={inTauri() && !loaded ? "Loading presets…" : "Presets load from the desktop backend."}
          />
        )}
      </Group>

      <form
        onSubmit={(e) => {
          e.preventDefault();
          void save();
        }}
      >
        <Group title="New preset">
          <Row title="Name" description="Shown in the preset picker of Parse & Import.">
            <Input
              value={newName}
              onChange={(e) => setNewName(e.target.value)}
              placeholder="Preset name"
              aria-label="New preset name"
              className="w-[240px]"
            />
          </Row>
          <Row title="Based on" description="Copies the output settings of an existing preset.">
            <Select value={baseId} onChange={(e) => setBaseId(e.target.value)} aria-label="Base preset" className="w-[240px]">
              {presets.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                </option>
              ))}
            </Select>
          </Row>
          <div className="flex items-center justify-end px-4 py-3">
            <Button type="submit" variant="primary" size="sm" disabled={busy || !newName.trim() || !baseId}>
              {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : <Plus className="size-3.5" />}
              Save preset
            </Button>
          </div>
        </Group>
      </form>
      {error && <Banner onClose={() => setError(null)}>{error}</Banner>}
    </>
  );
}

// ---- Formats ---------------------------------------------------------------------------

function FormatsSection({ appInfo }: { appInfo: AppInfo | null }) {
  return (
    <section className="flex flex-col gap-2.5">
      <SectionLabel
        aside={
          appInfo && (
            <span className="text-[11.5px] text-faint tabular-nums">{appInfo.vendor_formats.length} parsers</span>
          )
        }
      >
        Supported formats
      </SectionLabel>
      {appInfo ? (
        <FormatsTable formats={appInfo.vendor_formats} className="rounded-xl" />
      ) : (
        <div className="rounded-xl border border-line bg-surface">
          <Row title="Unavailable" description="Formats load from the desktop backend." />
        </div>
      )}
    </section>
  );
}

// ---- About ---------------------------------------------------------------------------

function AboutSection({ appInfo }: { appInfo: AppInfo | null }) {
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
    <>
      <Group title={appInfo?.name ?? "Azimuth"}>
        {info.map(([k, v]) => (
          <div key={k} className="flex items-center justify-between gap-6 px-4 py-3">
            <span className="shrink-0 text-[13px] text-muted">{k}</span>
            <span className="selectable min-w-0 truncate font-mono text-[12px] text-fg" title={v}>
              {v}
            </span>
          </div>
        ))}
      </Group>
      <Group title="License">
        <Row title="Apache License 2.0" description="Open source; free to use, modify and distribute." />
      </Group>
    </>
  );
}
