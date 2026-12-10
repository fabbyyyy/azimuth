import { useEffect, useRef } from "react";

/**
 * Registers a global shortcut such as "mod+k" (mod = ⌘ on macOS, Ctrl elsewhere),
 * "mod+shift+j" or "mod+1".
 */
export function useHotkey(combo: string, handler: (e: KeyboardEvent) => void, enabled = true) {
  const ref = useRef(handler);
  ref.current = handler;

  useEffect(() => {
    if (!enabled) return;
    const parts = combo.toLowerCase().split("+");
    const key = parts[parts.length - 1];
    const wantMod = parts.includes("mod");
    const wantShift = parts.includes("shift");
    const wantAlt = parts.includes("alt");
    const onKey = (e: KeyboardEvent) => {
      const mod = e.metaKey || e.ctrlKey;
      if (mod !== wantMod || e.shiftKey !== wantShift || e.altKey !== wantAlt) return;
      if (e.key.toLowerCase() !== key && e.code.toLowerCase() !== `digit${key}`) return;
      e.preventDefault();
      ref.current(e);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [combo, enabled]);
}
