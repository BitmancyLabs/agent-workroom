// Parts of the page that are files of their own beside ui.js, fetched when they are first needed, so a first visit
// fetches less. A part that did not come (the connection dropped, or Workroom was updated since this tab was loaded) is
// asked for again the next time it is needed; what the person sees meanwhile is components/app/fetched.tsx.
import { useEffect, useSyncExternalStore, type ComponentType } from "react";
import { getAppState } from "./appState";
import { api } from "./call";
import { loadedBuild } from "./pageBuild";
import "./pageSource";
import type { RemarkProps } from "./marks";
import { signInEnded } from "./signin";

export type Later<T> = {
  /** Fetch it now, unless it is here or on its way. Never throws: `now` says how it went. */
  fetch: () => void;
  /** The part, "coming" while it is on its way, or "missing". */
  now: () => T | "coming" | "missing";
  /** Calls `fn` at each change of it, until what this gives back is called. */
  listen: (fn: () => void) => () => void;
};

// A browser waits for a file as long as the connection stands. After this long the person is told, and it is still
// taken when it comes.
const LONG = 15_000;

/** `get` imports the part, which the build writes as `file` beside ui.js. `builtFrom`: PAGE_SOURCE as that file has it. */
export function later<T extends { builtFrom: string }>(file: "ui-pages.js" | "ui-graph.js", get: () => Promise<T>): Later<T> {
  let now: T | "coming" | "missing" = "coming";
  let asked = false;
  // How often it failed to load. Some browsers (Chromium 153) keep that a module failed, and say so again for the same
  // address, without asking for it, until the page is loaded anew. So each try after one that failed has an address of
  // its own; the server looks at the path alone. While a try is on its way the next one waits for the same.
  let failed = 0;
  const load = () => (failed ? import(/* @vite-ignore */ `./${file}?again=${failed}`) as Promise<T> : get());
  const fns = new Set<() => void>();
  const set = (to: typeof now) => { now = to; for (const fn of fns) fn(); };
  const come = async () => {
    // Asked for in the moment a sign-in ends, it would be refused, and a browser does not ask for the same file twice: it
    // waits until the person signed in again.
    const said = await api("GET", "/api/signin").catch(() => null);
    if (said && said.signed_in !== true) await signInEnded();
    // The file served now belongs to the page served now: with this tab's ui.js from before it would not work.
    const served = getAppState()?.page_build;
    if (served && loadedBuild() && served !== loadedBuild()) return null;
    // Updated a moment ago, the state does not say so yet: then the part itself does.
    return load().then((part) => (part.builtFrom === PAGE_SOURCE ? part : null), () => { failed++; return null; });
  };
  return {
    now: () => now,
    listen: (fn) => { fns.add(fn); return () => { fns.delete(fn); }; },
    fetch: () => {
      if (asked) return;
      asked = true;
      if (now === "missing") set("coming");
      // Here once, it stays: nothing said later of another try takes it away.
      const settle = (part: T | null) => { if (typeof now === "object") return; asked = !!part; set(part ?? "missing"); };
      const long = setTimeout(() => settle(null), LONG);
      void come().then((part) => { clearTimeout(long); settle(part); });
    },
  };
}

export function useLater<T>(part: Later<T>) {
  useEffect(() => part.fetch(), [part]);
  return useSyncExternalStore(part.listen, part.now);
}

/** The pages a visit does not start with, by the address that opens each. */
export const LATER = ["board", "workflows", "triggers", "accounts", "usage", "tools", "orgs", "agents", "team", "goals", "attempts"] as const;
export type LaterPage = (typeof LATER)[number];
/** What pages/registry.tsx holds: those pages, and the dialogs that are not there at first either. */
export type Pages = {
  builtFrom: string;
  KIT_PAGES: Record<LaterPage, ComponentType>;
  Setup: ComponentType; SettingsDialog: ComponentType<{ openSetup: () => void }>; ProjectSettingsDialog: ComponentType;
  RemarkBox: ComponentType<RemarkProps>;
};

/** They are in ui-pages.js. */
export const laterPages = later("ui-pages.js", () => bring());
// Said by main.tsx: what is in lib/ stands below the pages and does not import them.
let bring = (): Promise<Pages> => Promise.reject(new Error("nobody said where the pages are"));
export const pagesFrom = (from: () => Promise<Pages>) => { bring = from; };

/** Fetch them a moment after the page shows, so that they open at once, and also when Workroom is updated meanwhile. */
export const fetchSoon = () => { setTimeout(laterPages.fetch, 1000); };
