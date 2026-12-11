import { Check, ChevronDown } from "lucide-react";
import {
  Children,
  Fragment,
  forwardRef,
  isValidElement,
  useCallback,
  useEffect,
  useId,
  useImperativeHandle,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ButtonHTMLAttributes,
  type ChangeEvent,
  type KeyboardEvent as ReactKeyboardEvent,
  type OptionHTMLAttributes,
  type ReactElement,
  type ReactNode,
  type SelectHTMLAttributes,
} from "react";
import { createPortal } from "react-dom";
import { cn } from "@/lib/utils";

// ---- Option model ----------------------------------------------------------------

export interface SelectOption {
  value: string | number;
  label: ReactNode;
  disabled?: boolean;
}

interface Item {
  kind: "option";
  value: string;
  label: ReactNode;
  text: string;
  disabled: boolean;
}

interface GroupHeader {
  kind: "group";
  label: string;
}

type Entry = Item | GroupHeader;

/** Plain-text content of a React node (used for option values without `value` and type-ahead). */
function textOf(node: ReactNode): string {
  if (node == null || typeof node === "boolean") return "";
  if (typeof node === "string" || typeof node === "number") return String(node);
  if (Array.isArray(node)) return node.map(textOf).join("");
  if (isValidElement(node)) return textOf((node.props as { children?: ReactNode }).children);
  return "";
}

function collect(children: ReactNode, out: Entry[], groupDisabled = false) {
  Children.forEach(children, (child) => {
    if (!isValidElement(child)) return;
    const el = child as ReactElement<Record<string, unknown>>;
    if (el.type === Fragment) {
      collect(el.props.children as ReactNode, out, groupDisabled);
    } else if (el.type === "option") {
      const p = el.props as OptionHTMLAttributes<HTMLOptionElement> & { children?: ReactNode };
      const text = textOf(p.children);
      out.push({
        kind: "option",
        value: p.value != null ? String(p.value) : text,
        label: p.children ?? text,
        text,
        disabled: groupDisabled || !!p.disabled,
      });
    } else if (el.type === "optgroup") {
      const p = el.props as { label?: string; disabled?: boolean; children?: ReactNode };
      out.push({ kind: "group", label: String(p.label ?? "") });
      collect(p.children, out, groupDisabled || !!p.disabled);
    }
  });
}

// ---- Positioning -------------------------------------------------------------------

const GAP = 4;
const EDGE = 8;
const MAX_LIST_H = 256;

interface Placement {
  side: "bottom" | "top";
  left: number;
  top?: number;
  bottom?: number;
  minWidth: number;
  maxWidth: number;
  maxHeight: number;
}

function place(trigger: HTMLElement, estimate: number): Placement {
  const r = trigger.getBoundingClientRect();
  const vw = window.innerWidth;
  const vh = window.innerHeight;
  const minWidth = Math.min(Math.max(r.width, 160), vw - EDGE * 2);
  const want = Math.min(estimate, MAX_LIST_H);
  const below = vh - r.bottom - GAP - EDGE;
  const above = r.top - GAP - EDGE;
  const side = below < want && above > below ? "top" : "bottom";
  const left = Math.max(EDGE, Math.min(r.left, vw - EDGE - minWidth));
  const maxWidth = Math.max(minWidth, Math.min(480, vw - left - EDGE));
  const maxHeight = Math.max(96, Math.min(MAX_LIST_H, side === "bottom" ? below : above));
  return side === "bottom"
    ? { side, left, top: r.bottom + GAP, minWidth, maxWidth, maxHeight }
    : { side, left, bottom: vh - r.top + GAP, minWidth, maxWidth, maxHeight };
}

// ---- Component ---------------------------------------------------------------------

type Phase = "closed" | "opening" | "open" | "closing";
const EXIT_MS = 120;

export type SelectProps = Omit<
  SelectHTMLAttributes<HTMLSelectElement>,
  "size" | "onChange" | "multiple" | "children"
> & {
  /** `sm` renders a 28px trigger; `md` (default) a 32px one. */
  size?: "sm" | "md";
  onChange?: (e: ChangeEvent<HTMLSelectElement>) => void;
  /** Alternative to `<option>` children. */
  options?: SelectOption[];
  /** Shown when the value matches no option. */
  placeholder?: string;
  children?: ReactNode;
};

/**
 * Drop-in replacement for a native `<select>`: reads `<option>` / `<optgroup>`
 * children and renders a custom listbox popover. `onChange` receives an event
 * whose `target.value` is the chosen option value.
 */
export const Select = forwardRef<HTMLButtonElement, SelectProps>(function Select(
  {
    value: valueProp,
    defaultValue,
    onChange,
    options,
    placeholder,
    children,
    size = "md",
    className,
    disabled,
    id,
    onKeyDown: onKeyDownProp,
    onBlur,
    onFocus,
    title,
    style,
    autoFocus,
    "aria-label": ariaLabel,
    "aria-labelledby": ariaLabelledBy,
    "aria-describedby": ariaDescribedBy,
    "aria-invalid": ariaInvalid,
    // Native-only attributes that have no meaning on the trigger.
    required: _required,
    autoComplete: _autoComplete,
    form: _form,
    name: _name,
    ...rest
  },
  forwardedRef,
) {
  const entries = useMemo(() => {
    const out: Entry[] = [];
    if (options)
      for (const o of options)
        out.push({
          kind: "option",
          value: String(o.value),
          label: o.label,
          text: textOf(o.label),
          disabled: !!o.disabled,
        });
    collect(children, out);
    return out;
  }, [options, children]);
  const items = useMemo(() => entries.filter((e): e is Item => e.kind === "option"), [entries]);

  const [inner, setInner] = useState(() => (defaultValue != null ? String(defaultValue) : (items[0]?.value ?? "")));
  const current = valueProp != null ? String(valueProp) : inner;
  const selectedIndex = items.findIndex((i) => i.value === current);
  // Like a native select, an unmatched value shows the first option.
  const shown = selectedIndex >= 0 ? items[selectedIndex] : placeholder ? undefined : items[0];

  const triggerRef = useRef<HTMLButtonElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  useImperativeHandle(forwardedRef, () => triggerRef.current!, []);

  const baseId = useId();
  const listId = `${baseId}-list`;
  const optionId = (i: number) => `${baseId}-opt-${i}`;

  const [phase, setPhase] = useState<Phase>("closed");
  const open = phase === "opening" || phase === "open";
  const [placement, setPlacement] = useState<Placement | null>(null);
  const [active, setActive] = useState(-1);
  const typed = useRef({ buffer: "", at: 0 });

  const estimate = items.length * 32 + (entries.length - items.length) * 28 + 10;

  const reposition = useCallback(() => {
    if (triggerRef.current) setPlacement(place(triggerRef.current, estimate));
  }, [estimate]);

  const firstEnabled = (from: number, dir: 1 | -1) => {
    for (let i = from; i >= 0 && i < items.length; i += dir) if (!items[i]!.disabled) return i;
    return -1;
  };

  const openList = (highlight?: "first" | "last") => {
    if (disabled || items.length === 0) return;
    reposition();
    const start =
      highlight === "first"
        ? firstEnabled(0, 1)
        : highlight === "last"
          ? firstEnabled(items.length - 1, -1)
          : selectedIndex >= 0 && !items[selectedIndex]!.disabled
            ? selectedIndex
            : firstEnabled(0, 1);
    setActive(start);
    setPhase("opening");
  };

  const closeList = useCallback((returnFocus = true) => {
    setPhase((p) => (p === "closed" ? p : "closing"));
    if (returnFocus) triggerRef.current?.focus({ preventScroll: true });
  }, []);

  const commit = (i: number) => {
    const item = items[i];
    if (!item || item.disabled) return;
    closeList();
    if (item.value === current) return;
    if (valueProp == null) setInner(item.value);
    const target = { value: item.value, name: _name ?? "" };
    onChange?.({
      target,
      currentTarget: target,
      type: "change",
      preventDefault() {},
      stopPropagation() {},
      persist() {},
    } as unknown as ChangeEvent<HTMLSelectElement>);
  };

  // Enter/exit state machine.
  useLayoutEffect(() => {
    if (phase === "opening") {
      let raf2 = 0;
      const raf1 = requestAnimationFrame(() => {
        raf2 = requestAnimationFrame(() => setPhase((p) => (p === "opening" ? "open" : p)));
      });
      return () => {
        cancelAnimationFrame(raf1);
        cancelAnimationFrame(raf2);
      };
    }
    if (phase === "closing") {
      const t = window.setTimeout(() => setPhase((p) => (p === "closing" ? "closed" : p)), EXIT_MS);
      return () => window.clearTimeout(t);
    }
  }, [phase]);

  // Outside dismiss + follow the trigger on scroll / resize.
  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: PointerEvent) => {
      const t = e.target as Node | null;
      if (!t || triggerRef.current?.contains(t) || listRef.current?.contains(t)) return;
      closeList(false);
    };
    let raf = 0;
    const onMove = (e: Event) => {
      if (e.target instanceof Node && listRef.current?.contains(e.target)) return;
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(reposition);
    };
    const onBlurWindow = () => closeList(false);
    document.addEventListener("pointerdown", onPointerDown, true);
    window.addEventListener("scroll", onMove, true);
    window.addEventListener("resize", onMove);
    window.addEventListener("blur", onBlurWindow);
    return () => {
      cancelAnimationFrame(raf);
      document.removeEventListener("pointerdown", onPointerDown, true);
      window.removeEventListener("scroll", onMove, true);
      window.removeEventListener("resize", onMove);
      window.removeEventListener("blur", onBlurWindow);
    };
  }, [open, closeList, reposition]);

  // Keep the highlighted row in view.
  useEffect(() => {
    if (!open || active < 0) return;
    listRef.current?.querySelector<HTMLElement>(`[data-index="${active}"]`)?.scrollIntoView({ block: "nearest" });
  }, [open, active]);

  // Close if the control becomes disabled while open.
  useEffect(() => {
    if (disabled && open) closeList(false);
  }, [disabled, open, closeList]);

  const typeahead = (key: string): number => {
    const now = Date.now();
    const t = typed.current;
    t.buffer = now - t.at > 600 ? key : t.buffer + key;
    t.at = now;
    const q = t.buffer.toLowerCase();
    const from = open ? active : selectedIndex;
    // Repeating one character cycles through matches; a longer prefix refines.
    const cycling = q.length > 1 && q.split("").every((c) => c === q[0]);
    const needle = cycling ? q[0]! : q;
    const start = cycling || q.length === 1 ? from + 1 : Math.max(from, 0);
    for (let n = 0; n < items.length; n++) {
      const i = (start + n) % items.length;
      const it = items[i]!;
      if (!it.disabled && it.text.trim().toLowerCase().startsWith(needle)) return i;
    }
    return -1;
  };

  const step = (dir: 1 | -1) => {
    if (items.length === 0) return;
    let i = active;
    for (let n = 0; n < items.length; n++) {
      i = i + dir;
      if (i < 0 || i >= items.length) return; // stop at the ends
      if (!items[i]!.disabled) {
        setActive(i);
        return;
      }
    }
  };

  const onKeyDown = (e: ReactKeyboardEvent<HTMLButtonElement>) => {
    onKeyDownProp?.(e as unknown as ReactKeyboardEvent<HTMLSelectElement>);
    if (e.defaultPrevented || disabled) return;
    const { key } = e;
    if (!open) {
      if (key === "ArrowDown" || key === "ArrowUp" || key === "Enter" || key === " ") {
        e.preventDefault();
        openList();
        return;
      }
      if (key.length === 1 && !e.metaKey && !e.ctrlKey && !e.altKey) {
        const i = typeahead(key);
        if (i >= 0) commit(i);
      }
      return;
    }
    switch (key) {
      case "ArrowDown":
        e.preventDefault();
        if (e.altKey) commit(active);
        else step(1);
        break;
      case "ArrowUp":
        e.preventDefault();
        if (e.altKey) commit(active);
        else step(-1);
        break;
      case "Home":
      case "PageUp":
        e.preventDefault();
        setActive(firstEnabled(0, 1));
        break;
      case "End":
      case "PageDown":
        e.preventDefault();
        setActive(firstEnabled(items.length - 1, -1));
        break;
      case "Enter":
        e.preventDefault();
        commit(active);
        break;
      case " ":
        e.preventDefault();
        if (typed.current.buffer && Date.now() - typed.current.at < 600) {
          const i = typeahead(" ");
          if (i >= 0) setActive(i);
        } else commit(active);
        break;
      case "Escape":
        e.preventDefault();
        e.stopPropagation();
        closeList();
        break;
      case "Tab":
        closeList(false);
        break;
      default:
        if (key.length === 1 && !e.metaKey && !e.ctrlKey && !e.altKey) {
          const i = typeahead(key);
          if (i >= 0) setActive(i);
        }
    }
  };

  const mono = /(^|\s)font-mono(\s|$)/.test(className ?? "");
  const label = shown ? shown.label : placeholder;

  return (
    <>
      <button
        {...(rest as ButtonHTMLAttributes<HTMLButtonElement>)}
        ref={triggerRef}
        id={id}
        type="button"
        role="combobox"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={open ? listId : undefined}
        aria-activedescendant={open && active >= 0 ? optionId(active) : undefined}
        aria-label={ariaLabel}
        aria-labelledby={ariaLabelledBy}
        aria-describedby={ariaDescribedBy}
        aria-invalid={ariaInvalid}
        title={title}
        style={style}
        autoFocus={autoFocus}
        disabled={disabled}
        onFocus={onFocus as ButtonHTMLAttributes<HTMLButtonElement>["onFocus"]}
        onBlur={onBlur as ButtonHTMLAttributes<HTMLButtonElement>["onBlur"]}
        onKeyDown={onKeyDown}
        onClick={(e) => {
          // Keyboard activation is handled in onKeyDown; label-forwarded clicks only focus.
          if (e.detail === 0) return;
          if (open) closeList();
          else openList();
        }}
        data-state={open ? "open" : "closed"}
        className={cn(
          "field select-trigger min-w-0 pr-2 pl-2.5",
          size === "sm" ? "h-7 text-[12px]" : "h-8",
          className,
        )}
      >
        <span className={cn("min-w-0 flex-1 truncate text-left", !shown && "text-faint")}>{label ?? " "}</span>
        <ChevronDown aria-hidden className="select-chevron" />
      </button>
      {phase !== "closed" &&
        placement &&
        createPortal(
          <div
            ref={listRef}
            id={listId}
            role="listbox"
            aria-label={ariaLabel}
            aria-labelledby={ariaLabel ? undefined : ariaLabelledBy}
            tabIndex={-1}
            data-select-popover=""
            data-state={phase}
            data-side={placement.side}
            onMouseDown={(e) => e.preventDefault()}
            className={cn("select-popover", mono && "font-mono")}
            style={{
              left: placement.left,
              top: placement.top,
              bottom: placement.bottom,
              minWidth: placement.minWidth,
              maxWidth: placement.maxWidth,
              maxHeight: placement.maxHeight,
            }}
          >
            {entries.map((entry, n) => {
              if (entry.kind === "group")
                return (
                  <div key={`g-${n}`} role="presentation" className="select-group">
                    {entry.label}
                  </div>
                );
              const i = items.indexOf(entry);
              const selected = i === selectedIndex;
              return (
                <div
                  key={`o-${i}`}
                  id={optionId(i)}
                  role="option"
                  data-index={i}
                  aria-selected={selected}
                  aria-disabled={entry.disabled || undefined}
                  data-active={i === active ? "" : undefined}
                  className="select-option"
                  onPointerMove={() => !entry.disabled && i !== active && setActive(i)}
                  onClick={(e) => {
                    e.stopPropagation();
                    commit(i);
                  }}
                >
                  <span className="min-w-0 flex-1 truncate">{entry.label}</span>
                  {selected && <Check aria-hidden className="select-check" />}
                </div>
              );
            })}
          </div>,
          document.body,
        )}
    </>
  );
});
