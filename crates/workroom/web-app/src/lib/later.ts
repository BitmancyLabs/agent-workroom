// Parts of the page that are files of their own beside ui.js, fetched when they are first needed, so a first visit
// fetches less. A part that did not come (the connection dropped, or Workroom was updated since this tab was loaded) is
// asked for again the next time it is needed; what the person sees meanwhile is components/app/fetched.tsx.
import { useEffect, useSyncExternalStore, type ComponentType } from "react";
import { getAppState } from "./appState";
import { loadedBuild } from "./pageBuild";

export type Later<T> = {
  /** Fetch it now, once. Null when it did not come; never throws. */
  fetch: () => Promise<T | null>;
  /** The part, "coming" while it is on its way, or "missing". */
  now: () => T | "coming" | "missing";
  listen: (fn: () => void) => () => void;
};

export function later<T extends object>(get: () => Promise<T>): Later<T> {
  let now: T | "coming" | "missing" = "coming";
  let asked: Promise<T | null> | null = null;
  const fns = new Set<() => void>();
  const set = (to: typeof now) => { now = to; for (const fn of fns) fn(); };
  const fetch = async () => {
    // The file served now belongs to the page served now: with this tab's ui.js from before it would not work.
    const served = getAppState()?.page_build;
    if (served && loadedBuild() && served !== loadedBuild()) return null;
    return get().catch(() => null);
  };
  return {
    now: () => now,
    listen: (fn) => { fns.add(fn); return () => { fns.delete(fn); }; },
    fetch: () => (asked ??= (now === "missing" && set("coming"), fetch()).then((part) => {
      set(part ?? "missing");
      if (!part) asked = null;
      return part;
    })),
  };
}

export function useLater<T>(part: Later<T>) {
  useEffect(() => { void part.fetch(); }, [part]);
  return useSyncExternalStore(part.listen, part.now);
}

/** The pages a visit does not start with, by the address that opens each. */
export const LATER = ["board", "workflows", "triggers", "accounts", "usage", "tools", "orgs", "agents", "team", "goals"] as const;
export type LaterPage = (typeof LATER)[number];
/** What pages/registry.tsx holds: those pages, and the dialogs that are not there at first either. */
export type Pages = {
  KIT_PAGES: Record<LaterPage, ComponentType>;
  Setup: ComponentType; SettingsDialog: ComponentType<{ openSetup: () => void }>; ProjectSettingsDialog: ComponentType;
};

/** They are in ui-pages.js. */
export const laterPages = later(() => bring());
// Said by main.tsx: what is in lib/ stands below the pages and does not import them.
let bring = (): Promise<Pages> => Promise.reject(new Error("nobody said where the pages are"));
export const pagesFrom = (from: () => Promise<Pages>) => { bring = from; };

/** Fetch them a moment after the page shows, so that they open at once, and also when Workroom is updated meanwhile. */
export const fetchSoon = () => { setTimeout(() => void laterPages.fetch(), 1000); };
