import { createContext, useContext, useSyncExternalStore } from "react";

// Where the page is: one view at a time beside the left column, said by the address (#overview, #needs, #task-7), so a
// reload or the browser's back button lands where the person was. Six flat views need no router of their own: the
// address is read as it is, and the links people keep (#task-7) stay what they were. The views after "sandbox" are the
// pages built from the design source's kit (pages/registry.tsx).
const VIEWS = ["overview", "needs", "tasks", "agents", "record", "sandbox",
  "board", "workflows", "triggers", "accounts", "usage", "tools", "orgs", "team", "goals", "project", "side", "attempts"] as const;
export type View = (typeof VIEWS)[number] | "task";
// A view's own place in it comes after its name: #workflows/ORG/ID?step=S&view=text is one workflow of one
// organization, at one step, in its Text tab. `path` is the parts after the name, each decoded; `query` is what follows
// the `?`. A page that has places reads them here and writes them with `replace` as the person moves about in it.
export type Route = { view: View; task: number | null; n: number; path: string[]; query: Record<string, string> };

// Beside an open task one other page may stand (shell/Beside.tsx), and the task's address says which:
// #task-7?beside=PLACE, where PLACE is that page's own address, encoded. Put aside, it is #task-7?aside=PLACE. Opening,
// closing, putting aside and bringing back are each a step of the history, so Back undoes the last of them.
export type Beside = { where: string; aside: boolean; route: Route };

const home = (): View => (matchMedia("(max-width: 640px)").matches ? "needs" : "overview");
const decode = (s: string) => { try { return decodeURIComponent(s); } catch { return s; } };
let n = 0, besideN = 0;
// Views that were renamed, by their old address: a link kept from before (#cockpit) opens the view under its new name,
// and the address is put right in place, so Back does not step through the old one.
const RENAMED: Record<string, string> = { cockpit: "overview" };
function renamed() {
  const m = /^#([^/?]+)(.*)$/.exec(location.hash);
  if (m && RENAMED[m[1]]) history.replaceState(history.state, "", `#${RENAMED[m[1]]}${m[2]}`);
}
/** The place an address names; null when there is no such view. */
function parse(raw: string, n: number): Route | null {
  const m = /^task-(\d+)$/.exec(raw);
  if (m) return { view: "task", task: Number(m[1]), n, path: [], query: {} };
  const cut = raw.indexOf("?");
  const [name, ...path] = (cut < 0 ? raw : raw.slice(0, cut)).split("/");
  if (!(VIEWS as readonly string[]).includes(name)) return null;
  return {
    view: name as View, task: null, n, path: path.filter(Boolean).map(decode),
    query: cut < 0 ? {} : Object.fromEntries(new URLSearchParams(raw.slice(cut + 1))),
  };
}
// What may stand beside a task: every view but the organizations' own page, where one is opened (what is beside belongs
// to the open one), and never the same task twice.
const standsBeside = (main: string, where: string) => where !== main && parse(where, 0) !== null && !/^orgs\b/.test(where);
const TASK = /^(task-\d+)\?(?:(beside|aside)=([^&]+))?/;

let main = "";
let route!: Route;
let beside: Beside | null = null;
function read() {
  renamed();
  const raw = location.hash.slice(1), m = TASK.exec(raw);
  const now = m ? m[1] : raw;
  // The same place with another page beside it stays the same route: nothing in it is read or drawn afresh.
  if (!route || main !== now || route.n !== n) { main = now; route = parse(main, n) ?? { view: home(), task: null, n, path: [], query: {} }; }
  const where = m?.[3] ? decode(m[3]).replace(TASK, "$1") : "";
  if (!where || !standsBeside(main, where)) { beside = null; return; }
  const aside = m![2] === "aside", same = beside?.where === where && beside.route.n === besideN;
  if (!same || beside!.aside !== aside) beside = { where, aside, route: same ? beside!.route : parse(where, besideN)! };
}
read();
const fns = new Set<() => void>();
function again() { read(); for (const fn of fns) fn(); }
window.addEventListener("hashchange", again);
const listen = (fn: () => void) => { fns.add(fn); return () => fns.delete(fn); };

const withBeside = (where: string, aside: boolean) => `${main}?${aside ? "aside" : "beside"}=${encodeURIComponent(where).replace(/%2F/g, "/")}`;

// Whether the page beside lies over the conversation now, as on a phone (shell/Beside.tsx says).
let covered = false;
export function setCovered(is: boolean) { covered = is; }
export const isCovered = () => covered;

// Going where the page already is draws that view again (a second tap on Overview reads it afresh). Going to the task
// that is open leaves the page beside it where it is, or puts it aside where it covers the task.
export function go(where: string) {
  if (beside && where === main) {
    n++;
    if (covered && !beside.aside) location.hash = withBeside(beside.where, true); else again();
  } else if (location.hash !== `#${where}`) location.hash = where;
  else { n++; again(); }
}
// The address of a place in a view: its parts up to the first one missing, and the query's values that are set.
export function place(view: View, path: (string | null | undefined)[] = [], query: Record<string, string | null | undefined> = {}): string {
  const parts: string[] = [view];
  for (const p of path) { if (!p) break; parts.push(encodeURIComponent(p)); }
  const q = new URLSearchParams(Object.entries(query).filter((e): e is [string, string] => !!e[1])).toString();
  return parts.join("/") + (q ? `?${q}` : "");
}
/** The address of what a route opens, without the place in it: `task-7`, `team/3`. */
export const addressOf = (r: Route) => (r.view === "task" ? `task-${r.task}` : place(r.view, r.path));
// Where the person is inside a view, written in the address in place of the one before: a reload comes back to it,
// and Back leaves the view rather than stepping through every pick made in it.
export function replace(where: string) {
  if (location.hash === `#${where}`) return;
  history.replaceState(history.state, "", `#${where}`);
  again();
}
export const getRoute = () => route;
/** The pages that can show one workspace of the organization, which their address names: `workspace=ID`
 *  (`useLookedAt` in here.ts reads it). */
export const BY_WORKSPACE: readonly View[] = ["overview", "tasks", "board", "usage", "agents", "workflows"];
/** A page as the side column, a phone's tabs and Ctrl K go to it: from one of those pages to another, the workspace
 *  looked at goes along. `left`: the page it takes the place of. */
export function along(where: string, left = route): string {
  const looked = BY_WORKSPACE.includes(left.view) ? left.query.workspace : undefined;
  const view = BY_WORKSPACE.find((v) => v === where);
  return looked && view ? place(view, [], { workspace: looked }) : where;
}

// ------------------------------------------------------------------ the page beside a task

export const getBeside = () => beside;
export const useBeside = (): Beside | null => useSyncExternalStore(listen, getBeside);
/** Puts the page at `where` beside the open task; false where there is no task open, or it cannot stand there. */
export function setBeside(where: string, aside = false): boolean {
  if (route.view !== "task" || !standsBeside(main, where)) return false;
  if (beside?.where === where && beside.aside === aside) { besideN++; again(); } else location.hash = withBeside(where, aside);
  return true;
}
/** Takes the page beside away: a step of the history, or, for one that cannot stay there, in place of the address. */
export function dropBeside(quietly = false) {
  if (!beside) return;
  if (quietly) replace(main); else location.hash = main;
}

// A page does not know whether it is the main one or the one beside a task. It reads where it is with `useRoute` and
// moves with what `useNav` gives, and each means the place it is drawn in: a link in the page beside opens beside too.
export type Nav = { go: (where: string) => void; replace: (where: string) => void; getRoute: () => Route; beside: boolean };
const MAIN: Nav = { go, replace, getRoute, beside: false };
// The last page beside, for the moment in which it is being taken away.
let last: Route | null = null;
const besideRoute = () => (last = beside?.route ?? last ?? route);
const BESIDE: Nav = {
  beside: true, getRoute: besideRoute,
  // An answer that comes after the page beside was closed moves nothing.
  go(where) {
    if (beside && !setBeside(where, beside.aside)) go(where);
  },
  replace(where) {
    if (!beside || where === beside.where) return;
    history.replaceState(history.state, "", `#${withBeside(where, beside.aside)}`);
    again();
  },
};
/** Whether this part of the page is drawn in the page beside a task: shell/Beside.tsx says so around it. */
export const InBeside = createContext(false);
/** Whether this place can be seen: not the main one under a page that lies over it, nor a page beside that is put aside. */
export const InSight = createContext(true);
export const useNav = (): Nav => (useContext(InBeside) ? BESIDE : MAIN);
export function useRoute(): Route {
  return useSyncExternalStore(listen, useContext(InBeside) ? besideRoute : getRoute);
}
