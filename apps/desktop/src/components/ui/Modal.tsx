import { useEffect, useRef, type ReactNode } from "react";
import { cn } from "@/lib/utils";

interface Props {
  open: boolean;
  onClose: () => void;
  children: ReactNode;
  className?: string;
  /** Vertical placement: palettes sit higher than dialogs. */
  placement?: "top" | "center";
  labelledBy?: string;
}

export function Modal({ open, onClose, children, className, placement = "center", labelledBy }: Props) {
  const panelRef = useRef<HTMLDivElement>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  useEffect(() => {
    if (!open) return;
    const previous = document.activeElement as HTMLElement | null;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onCloseRef.current();
      }
    };
    window.addEventListener("keydown", onKey, true);
    // Focus the first focusable element in the panel.
    requestAnimationFrame(() => {
      panelRef.current?.querySelector<HTMLElement>("[data-autofocus], input, button")?.focus();
    });
    return () => {
      window.removeEventListener("keydown", onKey, true);
      previous?.focus?.();
    };
  }, [open]);

  if (!open) return null;
  return (
    <div
      className={cn(
        "animate-fade-in fixed inset-0 z-50 flex justify-center bg-[var(--overlay)] px-4",
        placement === "top" ? "items-start pt-[12vh]" : "items-center",
      )}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        ref={panelRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby={labelledBy}
        className={cn(
          "animate-pop-in w-full overflow-hidden rounded-xl border border-line bg-elevated shadow-pop",
          className,
        )}
      >
        {children}
      </div>
    </div>
  );
}
