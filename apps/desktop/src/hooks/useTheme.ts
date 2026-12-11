import { useCallback, useEffect, useState } from "react";

export type ThemePreference = "light" | "dark" | "system";
const KEY = "azimuth.theme";

function readPreference(): ThemePreference {
  try {
    const v = localStorage.getItem(KEY);
    if (v === "light" || v === "dark" || v === "system") return v;
  } catch {
    /* ignore */
  }
  return "system";
}

const systemDark = () => window.matchMedia("(prefers-color-scheme: dark)").matches;

function apply(pref: ThemePreference) {
  const dark = pref === "dark" || (pref === "system" && systemDark());
  const root = document.documentElement;
  if (root.classList.contains("dark") === dark && root.style.colorScheme) return dark;
  // Suspend every transition for the flip so surfaces snap to the new palette
  // instead of sweeping through intermediate colors.
  root.classList.add("no-transitions");
  root.classList.toggle("dark", dark);
  root.style.colorScheme = dark ? "dark" : "light";
  // Force a style flush while transitions are disabled, then re-enable them.
  void getComputedStyle(root).opacity;
  requestAnimationFrame(() => root.classList.remove("no-transitions"));
  return dark;
}

export function useTheme() {
  const [preference, setPreference] = useState<ThemePreference>(readPreference);
  const [isDark, setIsDark] = useState(() => apply(readPreference()));

  useEffect(() => {
    setIsDark(apply(preference));
    try {
      localStorage.setItem(KEY, preference);
    } catch {
      /* ignore */
    }
    if (preference !== "system") return;
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const onChange = () => setIsDark(apply("system"));
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, [preference]);

  /** Flip between light and dark (leaving "system" mode). */
  const toggle = useCallback(() => setPreference(isDark ? "light" : "dark"), [isDark]);

  return { preference, setPreference, isDark, toggle };
}
