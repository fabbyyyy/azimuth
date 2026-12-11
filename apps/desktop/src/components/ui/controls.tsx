import {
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
  type InputHTMLAttributes,
  type ReactNode,
  type SelectHTMLAttributes,
  type TextareaHTMLAttributes,
  useEffect,
  useState,
} from "react";
import { cn, splitList } from "@/lib/utils";
import { Button } from "./Button";

// ---- Text inputs -------------------------------------------------------------

const fieldBase =
  "rounded-md border border-line bg-panel text-[12.5px] text-fg outline-none placeholder:text-faint focus:border-accent disabled:opacity-50";

export const Input = forwardRef<HTMLInputElement, InputHTMLAttributes<HTMLInputElement> & { mono?: boolean }>(
  function Input({ className, mono, ...props }, ref) {
    return <input ref={ref} className={cn(fieldBase, "h-8 min-w-0 px-2.5", mono && "font-mono text-[12px]", className)} {...props} />;
  },
);

export function Textarea({ className, mono, ...props }: TextareaHTMLAttributes<HTMLTextAreaElement> & { mono?: boolean }) {
  return <textarea className={cn(fieldBase, "min-h-[72px] px-2.5 py-2", mono && "font-mono text-[12px]", className)} {...props} />;
}

export function Select({ className, children, ...props }: SelectHTMLAttributes<HTMLSelectElement>) {
  return (
    <select className={cn(fieldBase, "h-8 min-w-0 px-2", className)} {...props}>
      {children}
    </select>
  );
}

/** Label + control + optional hint, stacked. */
export function Field({
  label,
  hint,
  children,
  className,
}: {
  label: ReactNode;
  hint?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <label className={cn("flex min-w-0 flex-col gap-1", className)}>
      <span className="text-[11.5px] font-medium text-muted">{label}</span>
      {children}
      {hint && <span className="text-[11px] text-faint">{hint}</span>}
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

// ---- Toggles & pills ---------------------------------------------------------

export function Toggle({
  checked,
  onChange,
  label,
  hint,
  disabled,
  className,
}: {
  checked: boolean;
  onChange: (v: boolean) => void;
  label?: ReactNode;
  hint?: ReactNode;
  disabled?: boolean;
  className?: string;
}) {
  return (
    <label className={cn("flex cursor-pointer items-start gap-2.5", disabled && "pointer-events-none opacity-50", className)}>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        onClick={() => onChange(!checked)}
        className={cn(
          "relative mt-px h-[18px] w-8 shrink-0 rounded-full border transition-colors duration-100",
          checked ? "border-accent bg-accent" : "border-line-strong bg-subtle",
        )}
      >
        <span
          className={cn(
            "absolute top-[1px] size-[14px] rounded-full bg-white shadow-sm transition-transform duration-100",
            checked ? "translate-x-[15px]" : "translate-x-[1px]",
          )}
        />
      </button>
      {(label || hint) && (
        <span className="flex min-w-0 flex-col">
          {label && <span className="text-[12.5px]">{label}</span>}
          {hint && <span className="text-[11px] text-faint">{hint}</span>}
        </span>
      )}
    </label>
  );
}

export interface SegmentOption<T extends string> {
  value: T;
  label: ReactNode;
  title?: string;
}

export function Segmented<T extends string>({
  value,
  onChange,
  options,
  size = "md",
  className,
}: {
  value: T;
  onChange: (v: T) => void;
  options: SegmentOption<T>[];
  size?: "sm" | "md";
  className?: string;
}) {
  return (
    <div className={cn("inline-flex shrink-0 rounded-md border border-line bg-subtle p-0.5", className)} role="radiogroup">
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          role="radio"
          aria-checked={value === o.value}
          title={o.title}
          onClick={() => onChange(o.value)}
          className={cn(
            "rounded-[5px] font-medium whitespace-nowrap transition-colors duration-100",
            size === "sm" ? "h-6 px-2 text-[11.5px]" : "h-7 px-2.5 text-[12px]",
            value === o.value ? "bg-panel text-fg shadow-sm" : "text-muted hover:text-fg",
          )}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

/** Underlined sub-tabs used at the top of a module. */
export function Tabs<T extends string>({
  value,
  onChange,
  tabs,
  className,
}: {
  value: T;
  onChange: (v: T) => void;
  tabs: { value: T; label: ReactNode; icon?: LucideIcon; badge?: ReactNode }[];
  className?: string;
}) {
  return (
    <div className={cn("flex items-center gap-1 border-b border-line px-6", className)} role="tablist">
      {tabs.map((t) => (
        <button
          key={t.value}
          type="button"
          role="tab"
          aria-selected={value === t.value}
          onClick={() => onChange(t.value)}
          className={cn(
            "-mb-px flex h-9 items-center gap-1.5 border-b-2 px-2.5 text-[12.5px] font-medium transition-colors",
            value === t.value ? "border-accent text-fg" : "border-transparent text-muted hover:text-fg",
          )}
        >
          {t.icon && <t.icon className="size-3.5" />}
          {t.label}
          {t.badge != null && (
            <span className="rounded-full bg-subtle px-1.5 text-[10.5px] text-muted tabular-nums">{t.badge}</span>
          )}
        </button>
      ))}
    </div>
  );
}

// ---- Feedback ------------------------------------------------------------------

export function Spinner({ className }: { className?: string }) {
  return <LoaderCircle className={cn("size-3.5 animate-spin", className)} />;
}

const bannerTones = {
  error: { cls: "border-danger/30 bg-danger/10 text-danger", Icon: TriangleAlert },
  warn: { cls: "border-warn/30 bg-warn/10 text-warn", Icon: TriangleAlert },
  success: { cls: "border-ok/30 bg-ok/10 text-ok", Icon: CircleCheck },
  info: { cls: "border-accent/25 bg-accent-soft text-fg", Icon: Info },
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
  const { cls, Icon } = bannerTones[tone];
  return (
    <div className={cn("flex items-start gap-2 rounded-md border px-3 py-2 text-[12px]", cls, className)} role={tone === "error" ? "alert" : "status"}>
      <Icon className="mt-px size-3.5 shrink-0" />
      <div className="selectable min-w-0 flex-1 break-words">{children}</div>
      {action}
      {onClose && (
        <button type="button" onClick={onClose} className="shrink-0 opacity-70 hover:opacity-100" aria-label="Dismiss">
          <X className="size-3.5" />
        </button>
      )}
    </div>
  );
}

export function Badge({
  children,
  tone = "muted",
  className,
  title,
}: {
  children: ReactNode;
  tone?: "muted" | "accent" | "ok" | "warn" | "danger" | "live";
  className?: string;
  title?: string;
}) {
  const tones = {
    muted: "bg-subtle text-muted border-line",
    accent: "bg-accent-soft text-accent border-accent/20",
    ok: "bg-ok/10 text-ok border-ok/25",
    warn: "bg-warn/10 text-warn border-warn/25",
    danger: "bg-danger/10 text-danger border-danger/25",
    live: "bg-live/10 text-live border-live/25",
  };
  return (
    <span
      title={title}
      className={cn("inline-flex h-[18px] shrink-0 items-center gap-1 rounded border px-1.5 text-[10.5px] font-medium whitespace-nowrap", tones[tone], className)}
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
      <div className="flex size-10 items-center justify-center rounded-xl border border-line bg-panel text-faint">
        <Icon className="size-5" />
      </div>
      <div className="mt-1 text-[13.5px] font-medium">{title}</div>
      {children && <div className="max-w-[420px] text-[12.5px] text-muted">{children}</div>}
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
    <section className={cn("flex min-w-0 flex-col rounded-lg border border-line bg-panel", className)}>
      {(title || aside) && (
        <div className="flex min-h-10 items-center gap-2 border-b border-line px-4 py-2">
          {Icon && <Icon className="size-3.5 text-accent" />}
          {title && <h2 className="text-[12.5px] font-medium">{title}</h2>}
          <div className="ml-auto flex items-center gap-2">{aside}</div>
        </div>
      )}
      <div className={cn("min-w-0", bodyClassName)}>{children}</div>
    </section>
  );
}

export function KpiCard({
  label,
  value,
  tone,
  sub,
  className,
}: {
  label: ReactNode;
  value: ReactNode;
  tone?: "ok" | "warn" | "danger" | "accent" | "live";
  sub?: ReactNode;
  className?: string;
}) {
  const tones = { ok: "text-ok", warn: "text-warn", danger: "text-danger", accent: "text-accent", live: "text-live" };
  return (
    <div className={cn("flex min-w-0 flex-col gap-0.5 rounded-lg border border-line bg-panel px-4 py-3", className)}>
      <span className="truncate text-[11.5px] text-muted">{label}</span>
      <span className={cn("truncate text-[20px] font-semibold tracking-tight tabular-nums", tone && tones[tone])}>{value}</span>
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
  size?: "sm" | "md" | "icon";
  disabled?: boolean;
  title?: string;
}) {
  const [armed, setArmed] = useState(false);
  useEffect(() => {
    if (!armed) return;
    const t = window.setTimeout(() => setArmed(false), 3000);
    return () => window.clearTimeout(t);
  }, [armed]);
  return (
    <Button
      variant="danger"
      size={armed && size === "icon" ? "sm" : size}
      disabled={disabled}
      title={title}
      className={cn(armed && "bg-danger/10 font-semibold", className)}
      onClick={(e) => {
        e.stopPropagation();
        if (armed) {
          setArmed(false);
          onConfirm();
        } else setArmed(true);
      }}
    >
      {armed ? confirmLabel : children}
    </Button>
  );
}
