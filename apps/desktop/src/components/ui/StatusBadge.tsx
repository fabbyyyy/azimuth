import { Ban, CircleCheck, CircleX, Clock, LoaderCircle } from "lucide-react";
import type { JobStatus } from "@/lib/types";
import { cn } from "@/lib/utils";

const config: Record<JobStatus, { label: string; className: string; Icon: typeof Clock }> = {
  pending: { label: "Pending", className: "text-muted", Icon: Clock },
  running: { label: "Running", className: "text-live", Icon: LoaderCircle },
  completed: { label: "Completed", className: "text-ok", Icon: CircleCheck },
  failed: { label: "Failed", className: "text-danger", Icon: CircleX },
  cancelled: { label: "Cancelled", className: "text-warn", Icon: Ban },
};

export function StatusIcon({ status, className }: { status: JobStatus; className?: string }) {
  const { Icon, className: tone, label } = config[status];
  return (
    <Icon
      aria-label={label}
      className={cn("size-3.5 shrink-0", tone, status === "running" && "animate-spin", className)}
    />
  );
}

export function StatusBadge({ status }: { status: JobStatus }) {
  const { label, className } = config[status];
  return (
    <span className={cn("inline-flex items-center gap-1 text-[11px] font-medium", className)}>
      <StatusIcon status={status} />
      {label}
    </span>
  );
}
