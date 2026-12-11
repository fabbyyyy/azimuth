import { CornerDownLeft, Search, type LucideIcon } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type ReactNode } from "react";
import { cn } from "@/lib/utils";
import { Kbd } from "./ui/Kbd";
import { Modal } from "./ui/Modal";

export interface PaletteCommand {
  id: string;
  label: string;
  group: string;
  icon: LucideIcon;
  hint?: string;
  /** Secondary line, e.g. what a module does. */
  description?: string;
  shortcut?: string;
  keywords?: string;
  run: () => void;
}

interface Props {
  open: boolean;
  onClose: () => void;
  commands: PaletteCommand[];
}

const RECENT_KEY = "azimuth.palette.recent";
const RECENT_MAX = 5;

function readRecent(): string[] {
  try {
    const raw = JSON.parse(localStorage.getItem(RECENT_KEY) ?? "[]");
    return Array.isArray(raw) ? raw.filter((x): x is string => typeof x === "string").slice(0, RECENT_MAX) : [];
  } catch {
    return [];
  }
}

function pushRecent(id: string) {
  try {
    const next = [id, ...readRecent().filter((x) => x !== id)].slice(0, RECENT_MAX);
    localStorage.setItem(RECENT_KEY, JSON.stringify(next));
  } catch {
    /* ignore */
  }
}

/** Every query token must appear in label/group/keywords; label prefix matches rank first. */
function score(cmd: PaletteCommand, tokens: string[]): number {
  if (tokens.length === 0) return 1;
  const label = cmd.label.toLowerCase();
  const hay = `${label} ${cmd.group.toLowerCase()} ${cmd.keywords?.toLowerCase() ?? ""} ${cmd.description?.toLowerCase() ?? ""}`;
  let s = 0;
  for (const t of tokens) {
    const i = hay.indexOf(t);
    if (i < 0) return 0;
    s += label.startsWith(t) ? 4 : label.includes(` ${t}`) ? 3 : i < label.length ? 2 : 1;
  }
  return s;
}

/** Label with every query-token occurrence emphasized. */
function Highlight({ text, tokens }: { text: string; tokens: string[] }): ReactNode {
  if (tokens.length === 0) return text;
  const lower = text.toLowerCase();
  const ranges: [number, number][] = [];
  for (const t of tokens) {
    let from = 0;
    for (;;) {
      const i = lower.indexOf(t, from);
      if (i < 0) break;
      ranges.push([i, i + t.length]);
      from = i + t.length;
    }
  }
  if (ranges.length === 0) return text;
  ranges.sort((a, b) => a[0] - b[0]);
  const merged: [number, number][] = [];
  for (const r of ranges) {
    const last = merged[merged.length - 1];
    if (last && r[0] <= last[1]) last[1] = Math.max(last[1], r[1]);
    else merged.push([r[0], r[1]]);
  }
  const out: ReactNode[] = [];
  let at = 0;
  merged.forEach(([a, b], i) => {
    if (a > at) out.push(text.slice(at, a));
    out.push(
      <mark key={i} className="bg-transparent font-semibold text-fg">
        {text.slice(a, b)}
      </mark>,
    );
    at = b;
  });
  if (at < text.length) out.push(text.slice(at));
  return out;
}

interface Section {
  group: string;
  items: PaletteCommand[];
}

export function CommandPalette({ open, onClose, commands }: Props) {
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const [recent, setRecent] = useState<string[]>([]);
  const listRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (open) {
      setQuery("");
      setIndex(0);
      setRecent(readRecent());
    }
  }, [open]);

  const tokens = useMemo(() => query.toLowerCase().split(/\s+/).filter(Boolean), [query]);

  const sections = useMemo<Section[]>(() => {
    const ranked = commands
      .map((c, order) => ({ c, s: score(c, tokens), order }))
      .filter((r) => r.s > 0)
      .sort((a, b) => (tokens.length ? b.s - a.s : 0) || a.order - b.order)
      .map((r) => r.c);

    const out: Section[] = [];
    let pool = ranked;
    if (tokens.length === 0 && recent.length) {
      const byId = new Map(commands.map((c) => [c.id, c]));
      const items = recent.map((id) => byId.get(id)).filter((c): c is PaletteCommand => !!c);
      if (items.length) {
        out.push({ group: "Recent", items });
        const taken = new Set(items.map((c) => c.id));
        pool = ranked.filter((c) => !taken.has(c.id));
      }
    }
    if (tokens.length) {
      // Ranked results keep their order; group only consecutive runs.
      for (const c of pool) {
        const last = out[out.length - 1];
        if (last && last.group === c.group) last.items.push(c);
        else out.push({ group: c.group, items: [c] });
      }
    } else {
      const groups = new Map<string, PaletteCommand[]>();
      for (const c of pool) {
        const g = groups.get(c.group);
        if (g) g.push(c);
        else groups.set(c.group, [c]);
      }
      for (const [group, items] of groups) out.push({ group, items });
    }
    return out;
  }, [commands, tokens, recent]);

  const flat = useMemo(() => sections.flatMap((s) => s.items), [sections]);

  useEffect(() => setIndex(0), [query]);

  useEffect(() => {
    listRef.current?.querySelector<HTMLElement>(`[data-index="${index}"]`)?.scrollIntoView({ block: "nearest" });
  }, [index]);

  const execute = (cmd: PaletteCommand | undefined) => {
    if (!cmd) return;
    pushRecent(cmd.id);
    onClose();
    // Let the palette unmount before running (dialogs may open).
    setTimeout(cmd.run, 0);
  };

  const onKeyDown = (e: ReactKeyboardEvent) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setIndex((i) => (flat.length ? (i + 1) % flat.length : 0));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setIndex((i) => (flat.length ? (i - 1 + flat.length) % flat.length : 0));
    } else if (e.key === "Home" && e.altKey) {
      e.preventDefault();
      setIndex(0);
    } else if (e.key === "End" && e.altKey) {
      e.preventDefault();
      setIndex(Math.max(0, flat.length - 1));
    } else if (e.key === "Enter") {
      e.preventDefault();
      execute(flat[index]);
    }
  };

  const active = flat[index];
  let n = -1;

  return (
    <Modal
      open={open}
      onClose={onClose}
      placement="top"
      animated={false}
      className="max-w-[580px]"
      labelledBy="palette-input"
    >
      <div className="flex items-center gap-2.5 border-b border-line-subtle px-3.5">
        <Search aria-hidden className="size-4 shrink-0 text-faint" />
        <input
          id="palette-input"
          data-autofocus
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={onKeyDown}
          placeholder="Type a command or search…"
          aria-label="Search commands"
          className="h-12 flex-1 bg-transparent text-[14px] outline-none placeholder:text-faint"
          autoComplete="off"
          spellCheck={false}
          role="combobox"
          aria-expanded="true"
          aria-controls="palette-results"
          aria-autocomplete="list"
          aria-activedescendant={active ? `palette-${active.id}` : undefined}
        />
        <Kbd>Esc</Kbd>
      </div>
      <div ref={listRef} id="palette-results" role="listbox" aria-label="Commands" className="max-h-[380px] overflow-y-auto p-1.5">
        {flat.length === 0 && (
          <div className="px-3 py-10 text-center text-[12.5px] text-faint">
            No commands match “<span className="text-muted">{query}</span>”
          </div>
        )}
        {sections.map((section) => {
          const headerId = `palette-group-${section.group.replace(/\W+/g, "-").toLowerCase()}`;
          return (
            <div key={section.group} role="group" aria-labelledby={headerId}>
              <div
                id={headerId}
                className="px-2.5 pt-2.5 pb-1 text-[10.5px] font-semibold tracking-[0.06em] text-faint uppercase"
              >
                {section.group}
              </div>
              {section.items.map((cmd) => {
                n += 1;
                const i = n;
                const isActive = i === index;
                return (
                  <div
                      key={cmd.id}
                      id={`palette-${cmd.id}`}
                      role="option"
                      aria-selected={isActive}
                      data-index={i}
                      onMouseMove={() => i !== index && setIndex(i)}
                      onClick={() => execute(cmd)}
                      className={cn(
                        "flex min-h-9 items-center gap-2.5 rounded-[var(--radius-control)] px-2.5 py-1.5 text-[13px]",
                        isActive ? "bg-active text-fg" : "text-muted",
                      )}
                    >
                      <cmd.icon aria-hidden className={cn("size-4 shrink-0", isActive ? "text-accent" : "text-faint")} />
                      <span className="flex min-w-0 flex-1 flex-col">
                        <span className="flex min-w-0 items-baseline gap-2">
                          <span className="truncate">
                            <Highlight text={cmd.label} tokens={tokens} />
                          </span>
                          {cmd.hint && <span className="truncate text-[12px] text-faint">{cmd.hint}</span>}
                        </span>
                        {cmd.description && (
                          <span className="truncate text-[11.5px] leading-snug text-faint">{cmd.description}</span>
                        )}
                      </span>
                      <span className="ml-auto flex shrink-0 items-center gap-1.5">
                        {cmd.shortcut && <span className="text-[11px] text-faint">{cmd.shortcut}</span>}
                        {isActive && <CornerDownLeft aria-hidden className="size-3.5 text-faint" />}
                      </span>
                    </div>
                );
              })}
            </div>
          );
        })}
      </div>
      <div className="flex h-9 items-center gap-4 border-t border-line-subtle bg-subtle px-3.5 text-[11px] text-faint">
        <span className="flex items-center gap-1.5">
          <Kbd>↑</Kbd>
          <Kbd>↓</Kbd>
          Navigate
        </span>
        <span className="flex items-center gap-1.5">
          <Kbd>↵</Kbd>
          Run
        </span>
        <span className="flex items-center gap-1.5">
          <Kbd>Esc</Kbd>
          Close
        </span>
        <span className="ml-auto tabular-nums">
          {flat.length} {flat.length === 1 ? "result" : "results"}
        </span>
      </div>
    </Modal>
  );
}
