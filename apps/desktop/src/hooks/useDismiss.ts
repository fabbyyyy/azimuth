import { useEffect, useRef } from "react";

/**
 * Dismiss a popover (menu, dropdown) on an outside `pointerdown` or `Escape`
 * while it is open. Attach the returned ref to the element that wraps both the
 * trigger and the popover, so clicks on the trigger keep toggling normally.
 */
export function useDismiss<T extends HTMLElement = HTMLDivElement>(open: boolean, onDismiss: () => void) {
  const ref = useRef<T>(null);
  const cbRef = useRef(onDismiss);
  cbRef.current = onDismiss;

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: PointerEvent) => {
      const el = ref.current;
      // Floating listboxes are portaled to <body>; treat them as inside.
      if (e.target instanceof Element && e.target.closest("[data-select-popover]")) return;
      if (el && e.target instanceof Node && !el.contains(e.target)) cbRef.current();
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        cbRef.current();
      }
    };
    document.addEventListener("pointerdown", onPointerDown, true);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown, true);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  return ref;
}
