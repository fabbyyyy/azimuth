import { cn } from "@/lib/utils";

interface Props {
  value: number;
  /** Animate as indeterminate (e.g. pending or unknown total). */
  indeterminate?: boolean;
  tone?: "live" | "ok" | "danger" | "muted";
  className?: string;
}

const tones = {
  live: "bg-live",
  ok: "bg-ok",
  danger: "bg-danger",
  muted: "bg-faint",
};

export function ProgressBar({ value, indeterminate, tone = "live", className }: Props) {
  const pct = Math.max(0, Math.min(100, value));
  return (
    <div
      className={cn("relative h-1 w-full overflow-hidden rounded-full bg-line", className)}
      role="progressbar"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={indeterminate ? undefined : Math.round(pct)}
    >
      {indeterminate ? (
        <div className={cn("animate-indeterminate absolute inset-y-0 w-2/5 rounded-full", tones[tone])} />
      ) : (
        <div
          className={cn("h-full rounded-full transition-[width] duration-300 ease-out", tones[tone])}
          style={{ width: `${pct}%` }}
        />
      )}
    </div>
  );
}
