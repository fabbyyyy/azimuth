import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

export function Kbd({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <kbd
      className={cn(
        "inline-flex h-[18px] min-w-[18px] items-center justify-center rounded-[var(--radius-chip)] border border-line bg-surface px-1 font-sans text-[10.5px] leading-none font-medium text-muted shadow-[0_1px_0_var(--border-default)]",
        className,
      )}
    >
      {children}
    </kbd>
  );
}
