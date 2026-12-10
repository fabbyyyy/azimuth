import { CornerDownLeft, Search, type LucideIcon } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { cn } from "@/lib/utils";
import { Kbd } from "./ui/Kbd";
import { Modal } from "./ui/Modal";

export interface PaletteCommand {
  id: string;
  label: string;
  group: string;
  icon: LucideIcon;
  hint?: string;
  shortcut?: string;
  keywords?: string;
  run: () => void;
}

interface Props {
  open: boolean;
  onClose: () => void;
  commands: PaletteCommand[];
}

/** Every query token must appear in label/group/keywords; label prefix matches rank first. */
function score(cmd: PaletteCommand, tokens: string[]): number {
  if (tokens.length === 0) return 1;
  const label = cmd.label.toLowerCase();
  const hay = `${label} ${cmd.group.toLowerCase()} ${cmd.keywords?.toLowerCase() ?? ""}`;
  let s = 0;
  for (const t of tokens) {
    const i = hay.indexOf(t);
    if (i < 0) return 0;
    s += label.startsWith(t) ? 4 : label.includes(` ${t}`) ? 3 : i < label.length ? 2 : 1;
  }
  return s;
}

export function CommandPalette({ open, onClose, commands }: Props) {
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const listRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (open) {
      setQuery("");
      setIndex(0);
    }
  }, [open]);

  const results = useMemo(() => {
    const tokens = query.toLowerCase().split(/\s+/).filter(Boolean);
    return commands
      .map((c, order) => ({ c, s: score(c, tokens), order }))
      .filter((r) => r.s > 0)
      .sort((a, b) => (tokens.length ? b.s - a.s : 0) || a.order - b.order)
      .map((r) => r.c);
  }, [commands, query]);

  useEffect(() => setIndex(0), [query]);

  useEffect(() => {
    listRef.current?.querySelector<HTMLElement>(`[data-index="${index}"]`)?.scrollIntoView({ block: "nearest" });
  }, [index]);

  const execute = (cmd: PaletteCommand | undefined) => {
    if (!cmd) return;
    onClose();
    // Let the palette unmount before running (dialogs may open).
    setTimeout(cmd.run, 0);
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setIndex((i) => Math.min(i + 1, results.length - 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setIndex((i) => Math.max(i - 1, 0));
    } else if (e.key === "Enter") {
      e.preventDefault();
      execute(results[index]);
    }
  };

  let lastGroup = "";
  return (
    <Modal open={open} onClose={onClose} placement="top" className="max-w-[560px]" labelledBy="palette-input">
      <div className="flex items-center gap-2.5 border-b border-line px-3.5">
        <Search className="size-4 shrink-0 text-faint" />
        <input
          id="palette-input"
          data-autofocus
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={onKeyDown}
          placeholder="Type a command or search…"
          className="h-12 flex-1 bg-transparent text-[14px] outline-none placeholder:text-faint"
          autoComplete="off"
          spellCheck={false}
          role="combobox"
          aria-expanded="true"
          aria-controls="palette-results"
          aria-activedescendant={results[index] ? `palette-${results[index].id}` : undefined}
        />
        <Kbd>Esc</Kbd>
      </div>
      <div ref={listRef} id="palette-results" role="listbox" className="max-h-[360px] overflow-y-auto p-1.5">
        {results.length === 0 && <div className="px-3 py-8 text-center text-[12.5px] text-faint">No matching commands</div>}
        {results.map((cmd, i) => {
          const header = cmd.group !== lastGroup ? cmd.group : null;
          lastGroup = cmd.group;
          return (
            <div key={cmd.id}>
              {header && (
                <div className="px-2.5 pt-2 pb-1 text-[10.5px] font-semibold tracking-wider text-faint uppercase">{header}</div>
              )}
              <div
                id={`palette-${cmd.id}`}
                role="option"
                aria-selected={i === index}
                data-index={i}
                onMouseMove={() => setIndex(i)}
                onClick={() => execute(cmd)}
                className={cn(
                  "flex h-9 cursor-default items-center gap-2.5 rounded-md px-2.5 text-[13px]",
                  i === index ? "bg-hover text-fg" : "text-muted",
                )}
              >
                <cmd.icon className={cn("size-4 shrink-0", i === index ? "text-accent" : "text-faint")} />
                <span className="truncate">{cmd.label}</span>
                {cmd.hint && <span className="truncate text-[12px] text-faint">{cmd.hint}</span>}
                <span className="ml-auto flex items-center gap-1.5">
                  {cmd.shortcut && <span className="text-[11px] text-faint">{cmd.shortcut}</span>}
                  {i === index && <CornerDownLeft className="size-3.5 text-faint" />}
                </span>
              </div>
            </div>
          );
        })}
      </div>
    </Modal>
  );
}
