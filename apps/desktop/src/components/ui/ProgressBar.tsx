import { cn } from "@/lib/utils";

interface Props {
  value: number;
  /** Animate as indeterminate (e.g. pending or unknown total). */
  indeterminate?: boolean;
  tone?: "live" | "ok" | "danger" | "muted" | "accent";
  className?: string;
  "aria-label"?: string;
}

const tones = {
  live: "bg-live",
  ok: "bg-ok",
  danger: "bg-danger",
  muted: "bg-faint",
  accent: "bg-accent",
};

export function ProgressBar({ value, indeterminate, tone = "live", className, "aria-label": ariaLabel }: Props) {
  const pct = Math.max(0, Math.min(100, Number.isFinite(value) ? value : 0));
  return (
    <div
      className={cn("relative h-1 w-full overflow-hidden rounded-full bg-active", className)}
      role="progressbar"
      aria-label={ariaLabel}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={indeterminate ? undefined : Math.round(pct)}
    >
      {indeterminate ? (
        <div className={cn("animate-indeterminate absolute inset-y-0 w-2/5 rounded-full", tones[tone])} />
      ) : (
        <div className={cn("progress-fill", tones[tone])} style={{ transform: `scaleX(${pct / 100})` }} />
      )}
    </div>
  );
}
