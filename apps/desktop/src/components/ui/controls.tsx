import {
  ChevronsUpDown,
  CircleCheck,
  FileUp,
  FolderOpen,
  Info,
  LoaderCircle,
  TriangleAlert,
  X,
  type LucideIcon,
} from "lucide-react";
import {
  forwardRef,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type InputHTMLAttributes,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
  type RefObject,
  type SelectHTMLAttributes,
  type TextareaHTMLAttributes,
} from "react";
import { usePersistentState } from "@/hooks/usePersistentState";
import { cn, splitList } from "@/lib/utils";
import { Button, type ButtonSize } from "./Button";

export { Menu, Popover, type MenuEntry, type MenuTriggerProps } from "./Popover";

// ---- Text inputs -------------------------------------------------------------

type InputProps = InputHTMLAttributes<HTMLInputElement> & { mono?: boolean; invalid?: boolean };

export const Input = forwardRef<HTMLInputElement, InputProps>(function Input(
  { className, mono, invalid, ...props },
  ref,
) {
  return (
    <input
      ref={ref}
      aria-invalid={invalid || undefined}
      className={cn("field h-8 min-w-0 px-2.5", mono && "font-mono text-[12px]", className)}
      {...props}
    />
  );
});

type TextareaProps = TextareaHTMLAttributes<HTMLTextAreaElement> & { mono?: boolean; invalid?: boolean };

export const Textarea = forwardRef<HTMLTextAreaElement, TextareaProps>(function Textarea(
  { className, mono, invalid, ...props },
  ref,
) {
  return (
    <textarea
      ref={ref}
      aria-invalid={invalid || undefined}
      className={cn("field min-h-[72px] px-2.5 py-2 leading-[1.5]", mono && "font-mono text-[12px]", className)}
      {...props}
    />
  );
});

/** Utilities that size/position the control in its parent go on the wrapper. */
const LAYOUT_CLASS = /^!?-?(?:m[trblxyse]?-|w-|min-w-|max-w-|flex-|basis-|grow|shrink|self-|justify-self-|place-self-|col-|row-|order-)/;

function splitLayoutClasses(className?: string): [outer: string, inner: string] {
  if (!className) return ["", ""];
  const outer: string[] = [];
  const inner: string[] = [];
  for (const c of className.split(/\s+/).filter(Boolean)) {
    const base = c.slice(c.lastIndexOf(":") + 1);
    (LAYOUT_CLASS.test(base) ? outer : inner).push(c);
  }
  return [outer.join(" "), inner.join(" ")];
}

export const Select = forwardRef<HTMLSelectElement, SelectHTMLAttributes<HTMLSelectElement>>(function Select(
  { className, children, ...props },
  ref,
) {
  if (props.multiple) {
    return (
      <select ref={ref} className={cn("field min-w-0 px-1 py-1", className)} {...props}>
        {children}
      </select>
    );
  }
  const [outer, inner] = splitLayoutClasses(className);
  return (
    <span className={cn("select-wrap", outer)}>
      <select ref={ref} className={cn("field h-8 min-w-0 pl-2.5", inner)} {...props}>
        {children}
      </select>
      <ChevronsUpDown aria-hidden />
    </span>
  );
});

/** Label + control + optional hint, stacked. */
export function Field({
  label,
  hint,
  children,
  className,
  error,
}: {
  label: ReactNode;
  hint?: ReactNode;
  children: ReactNode;
  className?: string;
  error?: ReactNode;
}) {
  return (
    <label className={cn("flex min-w-0 flex-col gap-1.5", className)}>
      <span className="text-[11.5px] leading-none font-medium text-muted">{label}</span>
      {children}
      {error ? (
        <span className="text-[11px] text-danger">{error}</span>
      ) : (
        hint && <span className="text-[11px] leading-snug text-faint">{hint}</span>
      )}
    </label>
  );
}

/**
 * Comma-separated list editor. Keeps a local text draft and only commits the
 * parsed items on blur / Enter, so typing a `,` (or trailing spaces) is never
 * eaten by a parent re-render that re-joins the array.
 */
export function ListInput({
  value,
  onChange,
  placeholder,
  className,
  mono = true,
  disabled,
  "aria-label": ariaLabel,
  title,
}: {
  value: string[];
  onChange: (v: string[]) => void;
  placeholder?: string;
  className?: string;
  mono?: boolean;
  disabled?: boolean;
  "aria-label"?: string;
  title?: string;
}) {
  const joined = value.join(", ");
  const [draft, setDraft] = useState(joined);
  // Re-sync only when the committed value actually changes (not on every
  // render with a fresh-but-equal array).
  useEffect(() => setDraft(joined), [joined]);
  const commit = () => {
    const next = splitList(draft);
    setDraft(next.join(", "));
    if (next.join(", ") !== joined) onChange(next);
  };
  return (
    <Input
      mono={mono}
      value={draft}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          commit();
        }
      }}
      placeholder={placeholder}
      className={className}
      disabled={disabled}
      aria-label={ariaLabel}
      title={title}
      spellCheck={false}
    />
  );
}

// ---- Switch --------------------------------------------------------------------

export function Switch({
  checked,
  onChange,
  label,
  hint,
  disabled,
  className,
  layout = "inline",
  "aria-label": ariaLabel,
  id,
}: {
  checked: boolean;
  onChange: (v: boolean) => void;
  label?: ReactNode;
  hint?: ReactNode;
  disabled?: boolean;
  className?: string;
  /** `inline`: switch then text. `row`: text on the left, switch pinned right. */
  layout?: "inline" | "row";
  "aria-label"?: string;
  id?: string;
}) {
  const autoId = useId();
  const baseId = id ?? autoId;
  const labelId = label ? `${baseId}-label` : undefined;
  const hintId = hint ? `${baseId}-hint` : undefined;

  const control = (
    <button
      id={baseId}
      type="button"
      role="switch"
      aria-checked={checked}
      aria-labelledby={labelId}
      aria-describedby={hintId}
      aria-label={labelId ? undefined : ariaLabel}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className="switch"
    >
      <span className="switch-thumb" />
    </button>
  );

  if (!label && !hint) return <span className={cn("inline-flex", className)}>{control}</span>;

  const text = (
    <span className="flex min-w-0 flex-col gap-0.5">
      {label && (
        <span id={labelId} className="text-[12.5px] leading-[18px] text-fg">
          {label}
        </span>
      )}
      {hint && (
        <span id={hintId} className="text-[11px] leading-snug text-faint">
          {hint}
        </span>
      )}
    </span>
  );

  return (
    <label
      className={cn(
        "flex items-start gap-2.5",
        layout === "row" && "justify-between gap-4",
        disabled && "opacity-60",
        className,
      )}
    >
      {layout === "row" ? (
        <>
          {text}
          {control}
        </>
      ) : (
        <>
          {control}
          {text}
        </>
      )}
    </label>
  );
}

export { Switch as Toggle };

// ---- Sliding indicator ---------------------------------------------------------

/**
 * Measures the active item and positions an indicator under it. Mount, resize
 * and font-load updates snap silently; only real value changes glide.
 */
export function useSlidingIndicator(value: string, inset = 0) {
  const containerRef = useRef<HTMLDivElement>(null);
  const items = useRef(new Map<string, HTMLElement>());
  const [rect, setRect] = useState<{ x: number; w: number } | null>(null);
  const [animate, setAnimate] = useState(false);
  const ready = useRef(false);
  const prev = useRef(value);
  const valueRef = useRef(value);
  valueRef.current = value;

  const measure = useCallback(() => {
    const el = items.current.get(valueRef.current);
    if (!el || el.offsetWidth === 0) {
      setRect((r) => (r === null ? r : null));
      return;
    }
    const x = el.offsetLeft + inset;
    const w = Math.max(0, el.offsetWidth - inset * 2);
    setRect((r) => (r && r.x === x && r.w === w ? r : { x, w }));
  }, [inset]);

  const register = useCallback(
    (key: string) => (el: HTMLElement | null) => {
      if (el) items.current.set(key, el);
      else items.current.delete(key);
    },
    [],
  );

  // Value change: glide (once the first frames have settled).
  useLayoutEffect(() => {
    if (prev.current !== value) {
      prev.current = value;
      setAnimate(ready.current);
    }
    measure();
  }, [value, measure]);

  // Resize & web-font load: snap.
  useEffect(() => {
    const container = containerRef.current;
    if (!container) return;
    const snap = () => {
      setAnimate(false);
      measure();
    };
    const ro = new ResizeObserver(snap);
    ro.observe(container);
    items.current.forEach((el) => ro.observe(el));
    let alive = true;
    void document.fonts?.ready.then(() => alive && snap());
    let raf2 = 0;
    const raf1 = requestAnimationFrame(() => {
      raf2 = requestAnimationFrame(() => {
        ready.current = true;
      });
    });
    return () => {
      alive = false;
      ro.disconnect();
      cancelAnimationFrame(raf1);
      cancelAnimationFrame(raf2);
    };
  }, [measure]);

  const style = rect
    ? { width: rect.w, transform: `translateX(${rect.x}px)` }
    : { width: 0, opacity: 0 };

  return { containerRef, register, style, animate };
}

/** Roving-tabindex arrow-key navigation for radiogroups and tablists. */
function useRovingKeys<T extends string>(
  values: { value: T; disabled?: boolean }[],
  current: T,
  onChange: (v: T) => void,
  containerRef: RefObject<HTMLDivElement | null>,
  selector: string,
) {
  return (e: ReactKeyboardEvent<HTMLDivElement>) => {
    const enabled = values.filter((v) => !v.disabled);
    if (enabled.length === 0) return;
    const i = enabled.findIndex((v) => v.value === current);
    let next: number | null = null;
    if (e.key === "ArrowRight" || e.key === "ArrowDown") next = (i + 1) % enabled.length;
    else if (e.key === "ArrowLeft" || e.key === "ArrowUp") next = (i - 1 + enabled.length) % enabled.length;
    else if (e.key === "Home") next = 0;
    else if (e.key === "End") next = enabled.length - 1;
    if (next === null) return;
    e.preventDefault();
    const target = enabled[next]!.value;
    onChange(target);
    requestAnimationFrame(() =>
      containerRef.current?.querySelector<HTMLElement>(`${selector}[data-value="${CSS.escape(target)}"]`)?.focus(),
    );
  };
}

// ---- Segmented -----------------------------------------------------------------

export interface SegmentOption<T extends string> {
  value: T;
  label: ReactNode;
  title?: string;
  icon?: LucideIcon;
  disabled?: boolean;
}

/** Single-choice pill group (radiogroup) for picking a value. */
export function Segmented<T extends string>({
  value,
  onChange,
  options,
  size = "md",
  className,
  "aria-label": ariaLabel,
}: {
  value: T;
  onChange: (v: T) => void;
  options: SegmentOption<T>[];
  size?: "sm" | "md";
  className?: string;
  "aria-label"?: string;
}) {
  const { containerRef, register, style, animate } = useSlidingIndicator(value);
  const onKeyDown = useRovingKeys(options, value, onChange, containerRef, '[role="radio"]');
  const hasSelection = options.some((o) => o.value === value);
  return (
    <div
      ref={containerRef}
      role="radiogroup"
      aria-label={ariaLabel}
      onKeyDown={onKeyDown}
      className={cn("seg", size === "sm" ? "seg-sm" : "seg-md", className)}
    >
      <span aria-hidden className="seg-indicator" data-animate={animate ? "" : undefined} style={style} />
      {options.map((o, i) => {
        const selected = value === o.value;
        return (
          <button
            key={o.value}
            ref={register(o.value)}
            type="button"
            role="radio"
            data-value={o.value}
            aria-checked={selected}
            tabIndex={selected || (!hasSelection && i === 0) ? 0 : -1}
            title={o.title}
            disabled={o.disabled}
            onClick={() => onChange(o.value)}
            className="seg-item"
          >
            {o.icon && <o.icon className="size-3.5" />}
            {o.label}
          </button>
        );
      })}
    </div>
  );
}

export interface SegmentedTab<T extends string> {
  value: T;
  label: ReactNode;
  icon?: LucideIcon;
  count?: number | string | null;
  title?: string;
  disabled?: boolean;
}

/** Pill-style tab strip (tablist) for switching between panels. */
export function SegmentedTabs<T extends string>({
  value,
  onChange,
  tabs,
  size = "md",
  className,
  idBase,
  "aria-label": ariaLabel,
}: {
  value: T;
  onChange: (v: T) => void;
  tabs: SegmentedTab<T>[];
  size?: "sm" | "md";
  className?: string;
  /** Prefix for tab/panel ids: tabs get `${idBase}-tab-${v}`, panels `${idBase}-panel-${v}`. */
  idBase?: string;
  "aria-label"?: string;
}) {
  const autoId = useId();
  const base = idBase ?? autoId;
  const { containerRef, register, style, animate } = useSlidingIndicator(value);
  const onKeyDown = useRovingKeys(tabs, value, onChange, containerRef, '[role="tab"]');
  return (
    <div
      ref={containerRef}
      role="tablist"
      aria-label={ariaLabel}
      onKeyDown={onKeyDown}
      className={cn("seg", size === "sm" ? "seg-sm" : "seg-md", className)}
    >
      <span aria-hidden className="seg-indicator" data-animate={animate ? "" : undefined} style={style} />
      {tabs.map((t) => {
        const selected = value === t.value;
        return (
          <button
            key={t.value}
            ref={register(t.value)}
            id={`${base}-tab-${t.value}`}
            type="button"
            role="tab"
            data-value={t.value}
            aria-selected={selected}
            aria-controls={`${base}-panel-${t.value}`}
            tabIndex={selected ? 0 : -1}
            title={t.title}
            disabled={t.disabled}
            onClick={() => onChange(t.value)}
            className="seg-item"
          >
            {t.icon && <t.icon className="size-3.5" />}
            {t.label}
            {t.count != null && t.count !== "" && <span className="seg-count tabular-nums">{t.count}</span>}
          </button>
        );
      })}
    </div>
  );
}

/** Underlined sub-tabs used at the top of a module. */
export function Tabs<T extends string>({
  value,
  onChange,
  tabs,
  className,
  idBase,
  "aria-label": ariaLabel,
}: {
  value: T;
  onChange: (v: T) => void;
  tabs: { value: T; label: ReactNode; icon?: LucideIcon; badge?: ReactNode; disabled?: boolean }[];
  className?: string;
  idBase?: string;
  "aria-label"?: string;
}) {
  const autoId = useId();
  const base = idBase ?? autoId;
  const { containerRef, register, style, animate } = useSlidingIndicator(value, 8);
  const onKeyDown = useRovingKeys(tabs, value, onChange, containerRef, '[role="tab"]');
  return (
    <div
      ref={containerRef}
      role="tablist"
      aria-label={ariaLabel}
      onKeyDown={onKeyDown}
      className={cn("tabs px-6", className)}
    >
      {tabs.map((t) => {
        const selected = value === t.value;
        return (
          <button
            key={t.value}
            ref={register(t.value)}
            id={`${base}-tab-${t.value}`}
            type="button"
            role="tab"
            data-value={t.value}
            aria-selected={selected}
            aria-controls={idBase ? `${base}-panel-${t.value}` : undefined}
            tabIndex={selected ? 0 : -1}
            disabled={t.disabled}
            onClick={() => onChange(t.value)}
            className="tab"
          >
            {t.icon && <t.icon className={cn("size-3.5", selected ? "text-accent" : "text-faint")} />}
            {t.label}
            {t.badge != null && (
              <span className="rounded-full bg-active px-1.5 text-[10.5px] leading-[16px] text-muted tabular-nums">
                {t.badge}
              </span>
            )}
          </button>
        );
      })}
      <span aria-hidden className="tab-indicator" data-animate={animate ? "" : undefined} style={style} />
    </div>
  );
}

// ---- Checkbox & radio cards ----------------------------------------------------

export function Checkbox({
  checked,
  onChange,
  indeterminate,
  label,
  hint,
  disabled,
  className,
  "aria-label": ariaLabel,
  id,
}: {
  checked: boolean;
  onChange: (v: boolean) => void;
  indeterminate?: boolean;
  label?: ReactNode;
  hint?: ReactNode;
  disabled?: boolean;
  className?: string;
  "aria-label"?: string;
  id?: string;
}) {
  const ref = useRef<HTMLInputElement>(null);
  const autoId = useId();
  const hintId = hint ? `${id ?? autoId}-hint` : undefined;
  useEffect(() => {
    if (ref.current) ref.current.indeterminate = !!indeterminate;
  }, [indeterminate]);

  const box = (
    <span className={cn("checkbox", (label || hint) && "mt-[2px]")}>
      <input
        ref={ref}
        id={id}
        type="checkbox"
        className="checkbox-input"
        checked={checked}
        disabled={disabled}
        aria-label={label ? undefined : ariaLabel}
        aria-describedby={hintId}
        onChange={(e) => onChange(e.target.checked)}
      />
      <svg className="checkbox-mark" viewBox="0 0 14 14" aria-hidden>
        <path className="checkbox-check" d="M3.5 7.25 6 9.5l4.5-5" />
        <path className="checkbox-dash" d="M4 7h6" />
      </svg>
    </span>
  );

  if (!label && !hint) return <span className={cn("inline-flex", className)}>{box}</span>;
  return (
    <label className={cn("flex items-start gap-2", disabled && "opacity-60", className)}>
      {box}
      <span className="flex min-w-0 flex-col gap-0.5">
        {label && <span className="text-[12.5px] leading-[18px] text-fg">{label}</span>}
        {hint && (
          <span id={hintId} className="text-[11px] leading-snug text-faint">
            {hint}
          </span>
        )}
      </span>
    </label>
  );
}

export interface RadioCardOption<T extends string> {
  value: T;
  label: ReactNode;
  description?: ReactNode;
  icon?: LucideIcon;
  disabled?: boolean;
}

/** Card-style radiogroup for choosing a format or mode. */
export function RadioCards<T extends string>({
  value,
  onChange,
  options,
  className,
  columns,
  "aria-label": ariaLabel,
}: {
  value: T;
  onChange: (v: T) => void;
  options: RadioCardOption<T>[];
  className?: string;
  /** Fixed column count; defaults to an auto-fill grid. */
  columns?: number;
  "aria-label"?: string;
}) {
  const containerRef = useRef<HTMLDivElement>(null);
  const onKeyDown = useRovingKeys(options, value, onChange, containerRef, '[role="radio"]');
  const hasSelection = options.some((o) => o.value === value);
  return (
    <div
      ref={containerRef}
      role="radiogroup"
      aria-label={ariaLabel}
      onKeyDown={onKeyDown}
      className={cn("grid gap-2", !columns && "grid-cols-[repeat(auto-fill,minmax(180px,1fr))]", className)}
      style={columns ? { gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))` } : undefined}
    >
      {options.map((o, i) => {
        const selected = o.value === value;
        return (
          <button
            key={o.value}
            type="button"
            role="radio"
            data-value={o.value}
            aria-checked={selected}
            tabIndex={selected || (!hasSelection && i === 0) ? 0 : -1}
            disabled={o.disabled}
            onClick={() => onChange(o.value)}
            className="radio-card"
          >
            {o.icon && (
              <o.icon
                className={cn(
                  "mt-px size-4 shrink-0 transition-colors duration-[120ms]",
                  selected ? "text-accent" : "text-faint",
                )}
              />
            )}
            <span className="flex min-w-0 flex-col gap-0.5">
              <span className="truncate text-[12.5px] font-medium text-fg">{o.label}</span>
              {o.description && <span className="text-[11.5px] leading-snug text-muted">{o.description}</span>}
            </span>
          </button>
        );
      })}
    </div>
  );
}

// ---- Row actions & splitter ----------------------------------------------------

/** Hover-revealed row actions that stay reachable (and visible) via keyboard focus. */
export function RowActions({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <div
      className={cn(
        "flex shrink-0 items-center gap-0.5 opacity-0 transition-opacity duration-[120ms] group-focus-within:opacity-100 group-hover:opacity-100 focus-within:opacity-100 [@media(hover:none)]:opacity-100",
        className,
      )}
    >
      {children}
    </div>
  );
}

/**
 * Resizable divider: 1px line with an 8px hit area. `value` is the size of the
 * pane it controls; set `reverse` when that pane sits after the splitter
 * (below / to the right), so dragging toward it shrinks it.
 */
export function Splitter({
  orientation = "horizontal",
  value,
  onChange,
  min,
  max,
  step = 16,
  reverse,
  className,
  "aria-label": ariaLabel = "Resize",
  onDragStateChange,
}: {
  orientation?: "horizontal" | "vertical";
  value: number;
  onChange: (v: number) => void;
  min: number;
  max: number;
  step?: number;
  reverse?: boolean;
  className?: string;
  "aria-label"?: string;
  onDragStateChange?: (dragging: boolean) => void;
}) {
  const [dragging, setDragging] = useState(false);
  const start = useRef<{ pos: number; value: number } | null>(null);
  const clamp = (v: number) => Math.round(Math.min(max, Math.max(min, v)));
  const sign = reverse ? -1 : 1;
  const axis = (e: ReactPointerEvent) => (orientation === "horizontal" ? e.clientY : e.clientX);

  const setDrag = (d: boolean) => {
    setDragging(d);
    onDragStateChange?.(d);
  };

  return (
    <div
      role="separator"
      tabIndex={0}
      aria-orientation={orientation}
      aria-label={ariaLabel}
      aria-valuenow={Math.round(value)}
      aria-valuemin={min}
      aria-valuemax={Math.round(max)}
      data-dragging={dragging ? "" : undefined}
      className={cn("splitter", className)}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.preventDefault();
        e.currentTarget.setPointerCapture(e.pointerId);
        start.current = { pos: axis(e), value };
        setDrag(true);
      }}
      onPointerMove={(e) => {
        if (!start.current) return;
        onChange(clamp(start.current.value + (axis(e) - start.current.pos) * sign));
      }}
      onPointerUp={(e) => {
        if (!start.current) return;
        start.current = null;
        e.currentTarget.releasePointerCapture(e.pointerId);
        setDrag(false);
      }}
      onPointerCancel={() => {
        start.current = null;
        setDrag(false);
      }}
      onKeyDown={(e) => {
        const fwd = orientation === "horizontal" ? "ArrowDown" : "ArrowRight";
        const back = orientation === "horizontal" ? "ArrowUp" : "ArrowLeft";
        const big = e.shiftKey ? step * 4 : step;
        let next: number | null = null;
        if (e.key === fwd) next = value + big * sign;
        else if (e.key === back) next = value - big * sign;
        else if (e.key === "Home") next = min;
        else if (e.key === "End") next = max;
        if (next === null) return;
        e.preventDefault();
        onChange(clamp(next));
      }}
    />
  );
}

/** Persisted, clamped pane size for use with `Splitter`. */
export function useSplitterSize(key: string, initial: number, min: number, max: number) {
  const [stored, setStored] = usePersistentState<number>(key, initial);
  const value = Math.min(max, Math.max(min, Number.isFinite(stored) ? stored : initial));
  return [value, setStored] as const;
}

// ---- Feedback ------------------------------------------------------------------

export function Spinner({ className }: { className?: string }) {
  return <LoaderCircle aria-hidden className={cn("size-3.5 animate-spin", className)} />;
}

const bannerTones = {
  error: { cls: "border-danger/20 bg-danger-soft text-danger", icon: "", Icon: TriangleAlert },
  warn: { cls: "border-warn/20 bg-warn-soft text-warn", icon: "", Icon: TriangleAlert },
  success: { cls: "border-ok/20 bg-ok-soft text-ok", icon: "", Icon: CircleCheck },
  info: { cls: "border-accent/20 bg-accent-soft text-fg", icon: "text-accent", Icon: Info },
};

export function Banner({
  tone = "error",
  children,
  onClose,
  className,
  action,
}: {
  tone?: keyof typeof bannerTones;
  children: ReactNode;
  onClose?: () => void;
  className?: string;
  action?: ReactNode;
}) {
  const { cls, icon, Icon } = bannerTones[tone];
  return (
    <div
      className={cn(
        "flex items-start gap-2 rounded-[var(--radius-control)] border px-3 py-2 text-[12px] leading-[1.45]",
        cls,
        className,
      )}
      role={tone === "error" ? "alert" : "status"}
    >
      <Icon className={cn("mt-px size-3.5 shrink-0", icon)} />
      <div className="selectable min-w-0 flex-1 break-words">{children}</div>
      {action}
      {onClose && (
        <button
          type="button"
          onClick={onClose}
          className="-my-0.5 -mr-1 flex size-5 shrink-0 items-center justify-center rounded-[var(--radius-chip)] opacity-70 transition-opacity duration-[120ms] hover:opacity-100 hover:bg-hover"
          aria-label="Dismiss"
        >
          <X className="size-3.5" />
        </button>
      )}
    </div>
  );
}

const badgeTones = {
  muted: "bg-active text-muted border-transparent",
  accent: "bg-accent-soft text-accent border-accent/15",
  ok: "bg-ok-soft text-ok border-ok/15",
  warn: "bg-warn-soft text-warn border-warn/15",
  danger: "bg-danger-soft text-danger border-danger/15",
  live: "bg-live-soft text-live border-live/15",
};

export function Badge({
  children,
  tone = "muted",
  className,
  title,
}: {
  children: ReactNode;
  tone?: keyof typeof badgeTones;
  className?: string;
  title?: string;
}) {
  return (
    <span
      title={title}
      className={cn(
        "inline-flex h-[18px] shrink-0 items-center gap-1 rounded-[var(--radius-chip)] border px-1.5 text-[10.5px] font-medium whitespace-nowrap",
        badgeTones[tone],
        className,
      )}
    >
      {children}
    </span>
  );
}

export function EmptyState({
  icon: Icon,
  title,
  children,
  action,
  className,
}: {
  icon: LucideIcon;
  title: ReactNode;
  children?: ReactNode;
  action?: ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("flex flex-col items-center justify-center gap-2 px-6 py-12 text-center", className)}>
      <div className="flex size-10 items-center justify-center rounded-[10px] border border-line bg-surface text-faint shadow-control">
        <Icon className="size-5" />
      </div>
      <div className="mt-1 text-[13.5px] font-medium text-balance">{title}</div>
      {children && <div className="max-w-[420px] text-[12.5px] leading-relaxed text-pretty text-muted">{children}</div>}
      {action && <div className="mt-2 flex items-center gap-2">{action}</div>}
    </div>
  );
}

// ---- Layout --------------------------------------------------------------------

export function Panel({
  title,
  aside,
  children,
  className,
  bodyClassName,
  icon: Icon,
}: {
  title?: ReactNode;
  aside?: ReactNode;
  children: ReactNode;
  className?: string;
  bodyClassName?: string;
  icon?: LucideIcon;
}) {
  return (
    <section
      className={cn(
        "flex min-w-0 flex-col rounded-[var(--radius-panel)] border border-line bg-surface shadow-panel",
        className,
      )}
    >
      {(title || aside) && (
        <div className="flex min-h-10 items-center gap-2 border-b border-line-subtle px-4 py-2">
          {Icon && <Icon className="size-3.5 shrink-0 text-accent" />}
          {title && <h2 className="truncate text-[12.5px] font-medium">{title}</h2>}
          <div className="ml-auto flex items-center gap-2">{aside}</div>
        </div>
      )}
      <div className={cn("min-w-0", bodyClassName)}>{children}</div>
    </section>
  );
}

/** Horizontal control strip above a content area. */
export function Toolbar({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <div
      role="toolbar"
      className={cn("flex min-h-10 shrink-0 items-center gap-2 border-b border-line-subtle bg-surface px-4 py-1.5", className)}
    >
      {children}
    </div>
  );
}

/** Small uppercase caption separating groups of content. */
export function SectionLabel({ children, className, aside }: { children: ReactNode; className?: string; aside?: ReactNode }) {
  return (
    <div className={cn("flex items-center gap-2 text-[10.5px] font-semibold tracking-[0.06em] text-faint uppercase", className)}>
      <span className="truncate">{children}</span>
      {aside && <span className="ml-auto normal-case tracking-normal">{aside}</span>}
    </div>
  );
}

/** Compact inline label/value pair. */
export function Stat({
  label,
  value,
  className,
  title,
}: {
  label: ReactNode;
  value: ReactNode;
  className?: string;
  title?: string;
}) {
  return (
    <div className={cn("flex min-w-0 items-baseline gap-1.5 text-[11.5px]", className)} title={title}>
      <span className="shrink-0 text-faint">{label}</span>
      <span className="min-w-0 truncate font-medium text-fg tabular-nums">{value}</span>
    </div>
  );
}

/** Styled table shell: sticky header, hairline rows, instant hover. */
export function DataTable({
  children,
  className,
  tableClassName,
  dense,
}: {
  children: ReactNode;
  className?: string;
  tableClassName?: string;
  dense?: boolean;
}) {
  return (
    <div className={cn("min-w-0 overflow-auto rounded-[var(--radius-panel)] border border-line bg-surface", className)}>
      <table
        className={cn(
          "w-full border-collapse text-left text-[12px]",
          "[&_thead_th]:sticky [&_thead_th]:top-0 [&_thead_th]:z-[1] [&_thead_th]:border-b [&_thead_th]:border-line [&_thead_th]:bg-subtle [&_thead_th]:px-3 [&_thead_th]:text-[11.5px] [&_thead_th]:font-medium [&_thead_th]:text-muted",
          "[&_tbody_tr]:border-b [&_tbody_tr]:border-line-subtle [&_tbody_tr:last-child]:border-b-0 [&_tbody_tr:hover]:bg-hover",
          "[&_td]:px-3",
          dense ? "[&_td]:h-7 [&_thead_th]:h-7" : "[&_td]:h-9 [&_thead_th]:h-8",
          tableClassName,
        )}
      >
        {children}
      </table>
    </div>
  );
}

const kpiTones = {
  ok: { text: "text-ok", bar: "before:bg-ok" },
  warn: { text: "text-warn", bar: "before:bg-warn" },
  danger: { text: "text-danger", bar: "before:bg-danger" },
  accent: { text: "text-accent", bar: "before:bg-accent" },
  live: { text: "text-live", bar: "before:bg-live" },
};

const kpiSizes = {
  sm: { box: "px-3 py-2", value: "text-[15px]" },
  md: { box: "px-4 py-3", value: "text-[20px]" },
  lg: { box: "px-5 py-4", value: "text-[26px]" },
};

export function KpiCard({
  label,
  value,
  tone,
  sub,
  className,
  size = "md",
  icon: Icon,
  title,
}: {
  label: ReactNode;
  value: ReactNode;
  tone?: keyof typeof kpiTones;
  sub?: ReactNode;
  className?: string;
  size?: keyof typeof kpiSizes;
  icon?: LucideIcon;
  title?: string;
}) {
  const s = kpiSizes[size];
  const tooltip = title ?? (typeof value === "string" || typeof value === "number" ? String(value) : undefined);
  return (
    <div
      className={cn(
        "relative flex min-w-0 flex-col gap-0.5 overflow-hidden rounded-[var(--radius-panel)] border border-line bg-surface shadow-panel",
        tone && `before:absolute before:inset-y-2 before:left-0 before:w-[2px] before:rounded-r-full ${kpiTones[tone].bar}`,
        s.box,
        className,
      )}
    >
      <span className="flex min-w-0 items-center gap-1.5 text-[11.5px] text-muted">
        {Icon && <Icon className="size-3.5 shrink-0 text-faint" />}
        <span className="truncate">{label}</span>
      </span>
      <span
        title={tooltip}
        className={cn("min-w-0 truncate font-semibold tracking-tight tabular-nums", s.value, tone && kpiTones[tone].text)}
      >
        {value}
      </span>
      {sub && <span className="truncate text-[11px] text-faint">{sub}</span>}
    </div>
  );
}

// ---- Paths ---------------------------------------------------------------------

/** Path text field (paste-friendly) with a native browse button. */
export function PathInput({
  value,
  onChange,
  onBrowse,
  placeholder,
  kind = "file",
  className,
  disabled,
}: {
  value: string;
  onChange: (v: string) => void;
  onBrowse: () => void;
  placeholder?: string;
  kind?: "file" | "folder" | "save";
  className?: string;
  disabled?: boolean;
}) {
  const Icon = kind === "folder" ? FolderOpen : FileUp;
  return (
    <div className={cn("flex min-w-0 items-center gap-1.5", className)}>
      <Input
        mono
        value={value}
        onChange={(e) => onChange(e.target.value)}
        placeholder={placeholder ?? (kind === "folder" ? "/path/to/folder" : "/path/to/file")}
        className="flex-1"
        spellCheck={false}
        disabled={disabled}
      />
      <Button size="md" onClick={onBrowse} disabled={disabled} title="Browse…">
        <Icon className="size-3.5" />
        {kind === "save" ? "Save as…" : "Browse…"}
      </Button>
    </div>
  );
}

/** Two-step destructive button: first click arms it, second click confirms. */
export function ConfirmButton({
  onConfirm,
  children,
  confirmLabel = "Confirm?",
  className,
  size = "sm",
  disabled,
  title,
}: {
  onConfirm: () => void;
  children: ReactNode;
  confirmLabel?: ReactNode;
  className?: string;
  size?: ButtonSize;
  disabled?: boolean;
  title?: string;
}) {
  const [armed, setArmed] = useState(false);
  const [swapped, setSwapped] = useState(false);
  useEffect(() => {
    if (!armed) return;
    const t = window.setTimeout(() => setArmed(false), 3000);
    return () => window.clearTimeout(t);
  }, [armed]);
  const isIcon = size === "icon" || size.startsWith("icon-");
  const armedSize: ButtonSize = isIcon ? (size === "icon-xs" ? "xs" : "sm") : size;
  return (
    <Button
      variant="danger"
      size={armed ? armedSize : size}
      disabled={disabled}
      title={title}
      aria-label={!armed && isIcon ? title : undefined}
      data-armed={armed ? "" : undefined}
      className={className}
      onBlur={() => setArmed(false)}
      onKeyDown={(e) => {
        if (e.key === "Escape" && armed) {
          e.stopPropagation();
          setArmed(false);
        }
      }}
      onClick={(e) => {
        e.stopPropagation();
        setSwapped(true);
        if (armed) {
          setArmed(false);
          onConfirm();
        } else setArmed(true);
      }}
    >
      <span key={armed ? "armed" : "idle"} className={cn("inline-flex items-center gap-[inherit]", swapped && "btn-label")}>
        {armed ? confirmLabel : children}
      </span>
    </Button>
  );
}
