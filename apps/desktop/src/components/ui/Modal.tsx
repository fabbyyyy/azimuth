import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { cn } from "@/lib/utils";

interface Props {
  open: boolean;
  onClose: () => void;
  children: ReactNode;
  className?: string;
  /** Vertical placement: palettes sit higher than dialogs. */
  placement?: "top" | "center";
  labelledBy?: string;
  describedBy?: string;
  /** Animate enter/exit. Disable for surfaces that must feel instant (palettes). */
  animated?: boolean;
  /** Preset panel width; `className` can still override it. */
  size?: ModalSize;
  /**
   * Bare panel shell: no padding and a horizontal flex container, so the content
   * can supply its own panes and header instead of the default stacked layout.
   */
  frameless?: boolean;
}

export type ModalSize = "sm" | "md" | "lg" | "xl";

const SIZE_CLASS: Record<ModalSize, string> = {
  sm: "max-w-[440px]",
  md: "max-w-[560px]",
  lg: "max-w-[680px]",
  xl: "max-w-3xl",
};

type Phase = "opening" | "open" | "closing" | "closed";

const EXIT_MS = 130;

const FOCUSABLE =
  'a[href], button:not([disabled]), input:not([disabled]):not([type="hidden"]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"]), [contenteditable="true"]';

function focusables(root: HTMLElement): HTMLElement[] {
  return [...root.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(
    (el) => !el.hasAttribute("inert") && el.getClientRects().length > 0,
  );
}

export function Modal({
  open,
  onClose,
  children,
  className,
  placement = "center",
  labelledBy,
  describedBy,
  animated = true,
  size,
  frameless = false,
}: Props) {
  const panelRef = useRef<HTMLDivElement>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  const [phase, setPhase] = useState<Phase>(open ? (animated ? "opening" : "open") : "closed");

  // Drive the enter/exit state machine from the `open` prop.
  useLayoutEffect(() => {
    if (open) {
      if (!animated) {
        setPhase("open");
        return;
      }
      setPhase((p) => (p === "open" ? p : "opening"));
      let raf2 = 0;
      const raf1 = requestAnimationFrame(() => {
        raf2 = requestAnimationFrame(() => setPhase("open"));
      });
      return () => {
        cancelAnimationFrame(raf1);
        cancelAnimationFrame(raf2);
      };
    }
    if (!animated) {
      setPhase("closed");
      return;
    }
    setPhase((p) => (p === "closed" ? p : "closing"));
    const t = window.setTimeout(() => setPhase("closed"), EXIT_MS);
    return () => window.clearTimeout(t);
  }, [open, animated]);

  // Escape, focus trap and focus restore while open.
  useEffect(() => {
    if (!open) return;
    const previous = document.activeElement as HTMLElement | null;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        // An open listbox inside the dialog consumes Escape first.
        const t = e.target instanceof Element ? e.target : null;
        if (t?.closest('[aria-haspopup="listbox"][aria-expanded="true"], [data-select-popover]')) return;
        e.stopPropagation();
        onCloseRef.current();
        return;
      }
      if (e.key !== "Tab") return;
      const panel = panelRef.current;
      if (!panel) return;
      const items = focusables(panel);
      if (items.length === 0) {
        e.preventDefault();
        panel.focus();
        return;
      }
      const first = items[0]!;
      const last = items[items.length - 1]!;
      const active = document.activeElement;
      if (!panel.contains(active)) {
        e.preventDefault();
        (e.shiftKey ? last : first).focus();
      } else if (e.shiftKey && active === first) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && active === last) {
        e.preventDefault();
        first.focus();
      }
    };
    window.addEventListener("keydown", onKey, true);
    const raf = requestAnimationFrame(() => {
      const panel = panelRef.current;
      if (!panel || panel.contains(document.activeElement)) return;
      const target = panel.querySelector<HTMLElement>("[data-autofocus]") ?? focusables(panel)[0] ?? panel;
      target.focus({ preventScroll: true });
    });
    return () => {
      cancelAnimationFrame(raf);
      window.removeEventListener("keydown", onKey, true);
      if (previous && document.contains(previous)) previous.focus?.({ preventScroll: true });
    };
  }, [open]);

  if (phase === "closed" && !open) return null;
  return (
    <div
      className={cn("modal-overlay", placement === "top" ? "items-start pt-[12vh]" : "items-center")}
      data-state={phase === "closed" ? (animated ? "opening" : "open") : phase}
      data-placement={placement}
      data-animated={animated ? undefined : "false"}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        ref={panelRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby={labelledBy}
        aria-describedby={describedBy}
        tabIndex={-1}
        data-frameless={frameless ? "" : undefined}
        className={cn(
          "modal-panel outline-none",
          frameless && "flex overflow-hidden p-0",
          size && SIZE_CLASS[size],
          className,
        )}
      >
        {children}
      </div>
    </div>
  );
}
