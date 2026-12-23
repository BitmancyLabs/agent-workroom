// The look: light or dark as the system is, unless this browser chose one in Settings. The design system's colours
// follow the `dark` class on <html>; the page's own shades (page.css) follow its color-scheme, which data-theme sets.
// Both are set from one choice, and a "system" choice follows the system when it changes.
import { useSyncExternalStore } from "react";

const THEME_KEY = "workroom.theme";
export type Theme = "system" | "light" | "dark";
export function themeChoice(): Theme {
  try { return (localStorage.getItem(THEME_KEY) as Theme | null) ?? "system"; } catch { return "system"; }
}
const dark = matchMedia("(prefers-color-scheme: dark)");
const fns = new Set<() => void>();
function apply() {
  const v = themeChoice();
  const root = document.documentElement;
  if (v === "light" || v === "dark") root.dataset.theme = v; else delete root.dataset.theme;
  root.classList.toggle("dark", v === "dark" || (v === "system" && dark.matches));
  for (const fn of fns) fn();
}
dark.addEventListener("change", apply);
export function setTheme(v: Theme) {
  try { if (v === "system") localStorage.removeItem(THEME_KEY); else localStorage.setItem(THEME_KEY, v); } catch { /* private mode */ }
  apply();
}
export const isDark = () => document.documentElement.classList.contains("dark");
/** Whether the page is dark now, wherever it was changed. */
export const useDark = () => useSyncExternalStore((fn) => { fns.add(fn); return () => fns.delete(fn); }, isDark);
/** From light to dark, or back. */
export const otherTheme = () => (isDark() ? "light" : "dark");
