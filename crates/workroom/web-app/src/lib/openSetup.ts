// Opening the setup steps from any part of the page, and which step shows. The steps themselves are in views/Setup.tsx.
import { useSyncExternalStore } from "react";
import { hide, show } from "./overlay";

export const setupDone = () => { try { return localStorage.getItem("workroom.setup") === "done"; } catch { return false; } };
/** A first run: no project yet, and the steps neither done nor skipped in this browser. The page opens them then. */
export const firstRun = (st: { projects: unknown[] } | null) => !!st && !st.projects.length && !setupDone();
// Which step shows, and a count of the times a step was gone to, so going to the same one again reads it afresh.
let at = { i: 0, n: 0 };
const fns = new Set<() => void>();
export function stepTo(i: number) { at = { i, n: at.n + 1 }; for (const fn of fns) fn(); }
export const useStep = () => useSyncExternalStore((fn) => { fns.add(fn); return () => fns.delete(fn); }, () => at);
export function openSetup(i = 0) { hide("settings"); hide("consent"); show("setup"); stepTo(i); }
export function closeSetup() {
  hide("setup");
  try { localStorage.setItem("workroom.setup", "done"); } catch { /* private mode */ }
}
