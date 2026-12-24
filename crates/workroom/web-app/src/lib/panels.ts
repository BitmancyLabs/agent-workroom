// The two panels beside the page, as Claude's app has them: the side column on the left and a task's details on
// the right. Each is shown or hidden by a button or its keys (lib/keys.ts), and this browser remembers the choice, so a
// reload or the next task opens them as they were left.
import { useCallback, useState } from "react";

export const SIDE_KEY = "workroom.side";
export const DETAILS_KEY = "workroom.details";

// What this browser keeps: "open" or "shut". Anything else (nothing kept yet, storage blocked) is the default, open.
export function readOpen(key: string): boolean {
  try { return localStorage.getItem(key) !== "shut"; } catch { return true; }
}
export function keepOpen(key: string, open: boolean) {
  try { localStorage.setItem(key, open ? "open" : "shut"); } catch { /* private mode: kept for this visit only */ }
}

// A panel's open state, read once from this browser and written back on each change.
export function useKeptOpen(key: string): [boolean, (open: boolean | ((was: boolean) => boolean)) => void] {
  const [open, set] = useState(() => readOpen(key));
  const setOpen = useCallback((next: boolean | ((was: boolean) => boolean)) => {
    set((was) => { const now = typeof next === "function" ? next(was) : next; keepOpen(key, now); return now; });
  }, [key]);
  return [open, setOpen];
}
