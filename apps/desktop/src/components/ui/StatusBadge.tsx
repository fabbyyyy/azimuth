import { Ban, CircleCheck, CircleX, Clock, LoaderCircle } from "lucide-react";
import type { JobStatus } from "@/lib/types";
import { cn } from "@/lib/utils";

const config: Record<JobStatus, { label: string; text: string; fill: string; Icon: typeof Clock }> = {
  pending: { label: "Pending", text: "text-muted", fill: "bg-active", Icon: Clock },
  running: { label: "Running", text: "text-live", fill: "bg-live-soft", Icon: LoaderCircle },
  completed: { label: "Completed", text: "text-ok", fill: "bg-ok-soft", Icon: CircleCheck },
  failed: { label: "Failed", text: "text-danger", fill: "bg-danger-soft", Icon: CircleX },
  cancelled: { label: "Cancelled", text: "text-warn", fill: "bg-warn-soft", Icon: Ban },
};

export function StatusIcon({ status, className }: { status: JobStatus; className?: string }) {
  const { Icon, text, label } = config[status];
  return (
    <Icon
      role="img"
      aria-label={label}
      className={cn("size-3.5 shrink-0", text, status === "running" && "animate-spin", className)}
    />
  );
}

export function StatusBadge({ status, className }: { status: JobStatus; className?: string }) {
  const { label, text, fill } = config[status];
  return (
    <span
      className={cn(
        "inline-flex h-[18px] shrink-0 items-center gap-1 rounded-[var(--radius-chip)] pr-1.5 pl-1 text-[10.5px] font-medium whitespace-nowrap",
        text,
        fill,
        className,
      )}
    >
      <StatusIcon status={status} className="size-3" />
      {label}
    </span>
  );
}
