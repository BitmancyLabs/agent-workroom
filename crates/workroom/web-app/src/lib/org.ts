import { useCallback, useEffect, useRef, useSyncExternalStore } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "./api";
import { live } from "../live";
import { getAppState, goToState, isGoing, stay } from "./appState";
import { at, callsFrom, EVERY } from "./call";
import { queryClient } from "./query";
import { useNav, useRoute, type View } from "./route";
import { toast } from "./toast";

// Organizations: folders of agents and workflows that projects belong to (GET /api/orgs). The page shows one at a time
// on its organization pages; which one is this browser's choice, kept here. A browser that has made none (another
// device, a new profile) opens where the work is, as a chat app opens the workspace last used: the organization of the
// project worked on most recently, else the only one with projects, else the built-in one. That is worked out as the
// page opens (`openWhereTheWorkIs`), and not saved as a choice: a turn that ends in another organization's project while
// the person works does not move the page (and close what they were writing) under them. The next visit opens where the
// work is then.
//
// The page has the things of one organization at a time, as the server gives them: another one is opened by reading its
// part of the state first, and then all at once (`setOrg`): which one is open, its state, the lists the page keeps by no
// organization's name (`OF_THE_OPEN`), what the calls name and what the live connection tells.
/** A part of an organization that holds some of its projects, by their ids. One that cannot be used has no name, and why. */
export type Workspace = { id: string; ok: boolean; name?: string; about?: string; notes?: string; limits?: Record<string, string>; problem?: string; projects: number[];
  // What new tasks of its projects get, by id, where it names one; and why that one cannot be used any more.
  agent?: string; workflow?: string; agent_problem?: string; workflow_problem?: string };
export type Org = {
  id: string; name: string; about: string; builtin: boolean; folder: string; ok: boolean; problems: string[];
  // Of one that is not open its agents are only counted, and its notes, folder and limits not known.
  agents: unknown[]; projects: number[]; notes: string;
  // Known of the open one only, and of all of them on the Organizations page.
  workspaces?: Workspace[];
  // What it holds its projects' rules and reach to, by key (docs/agents.md, "Limits only narrow").
  limits?: Record<string, string>;
  // Which of them are the same for everyone in it.
  only?: string[];
};
export type Orgs = { folder: string; orgs: Org[] };

const ORGS = { queryKey: ["orgs"], queryFn: () => api<Orgs>("GET", "/api/orgs"), staleTime: 10_000 };
export const useOrgs = () => useQuery<Orgs>(ORGS);
/** All of them with everything each has, for the Organizations page. */
export const useEveryOrg = (enabled = true) => useQuery<Orgs>({ queryKey: ["orgs", EVERY], enabled, queryFn: () => api("GET", at(EVERY, "/api/orgs")), staleTime: 10_000 });
// Read as the page opens, so its lists show the open organization's things from the first.
export const readOrgs = () => queryClient.prefetchQuery(ORGS);

const KEY = "workroom.org";
const saved: string | null = (() => { try { return localStorage.getItem(KEY); } catch { return null; } })();
let current = saved ?? "default";
callsFrom(current);
const fns = new Set<() => void>();
// The lists that are the open organization's, under keys that do not say so. They are read anew in another one.
const OF_THE_OPEN = ["accounts", "account-users", "agent-programs", "budgets", "goals", "hooks", "mcp", "rooms", "schedules"];
function opened(id: string) {
  current = id;
  callsFrom(id);
  for (const fn of fns) fn();
  void queryClient.resetQueries({ predicate: (q) => OF_THE_OPEN.includes(String(q.queryKey[0])) });
  // Named in the menu all the same, so what is there stays until it is read again.
  void queryClient.invalidateQueries({ queryKey: ["orgs"] });
  live.anew();
}
const keep = (id: string) => { try { localStorage.setItem(KEY, id); } catch { /* private mode */ } };
/** Opens an organization, and makes it this browser's choice. Until its things are read the page stays as it is. Whether
 *  it is open then: not when another was asked for meanwhile, or when Workroom could not be asked, which is said. */
export async function setOrg(id: string, then?: () => void): Promise<boolean> {
  if (id === current) { stay(); keep(id); then?.(); return true; }
  try { return await goToState(id, () => { opened(id); keep(id); then?.(); }); }
  catch (e) { toast(`The organization was not opened: ${(e as Error).message}`, true); return false; }
}
// The person choosing an organization in the left column: counted, so a page of one organization's things can tell it
// from the organization this browser looks at changing for another reason (the one it had chosen was removed, and the
// built-in one is shown once the organizations are read; an address names another).
let chosen = 0;
export const chooseOrg = (id: string) => setOrg(id, () => { chosen++; });
// Where the work is, for a browser that has chosen no organization: the organization of the project whose task moved
// last (quick chats are no project's), else the only one that has projects, else none.
export function usualOrg(orgs: Org[], st: any): string | undefined { // eslint-disable-line @typescript-eslint/no-explicit-any
  const projects: { id: number; org?: string }[] = st?.projects ?? [];
  const orgOf = (projectId: number) => projects.find((p) => p.id === projectId)?.org || "default";
  const tasks: { project_id: number; state_ts?: number; created_ts?: number }[] = (st?.tasks ?? []).filter((t: { project_id: number }) => t.project_id !== st?.chats_project);
  const last = tasks.reduce<(typeof tasks)[number] | null>((a, t) => (!a || (t.state_ts ?? t.created_ts ?? 0) > (a.state_ts ?? a.created_ts ?? 0) ? t : a), null);
  if (last && orgs.some((o) => o.id === orgOf(last.project_id))) return orgOf(last.project_id);
  const withProjects = orgs.filter((o) => o.projects.some((id) => id !== st?.chats_project));
  return withProjects.length === 1 ? withProjects[0].id : undefined;
}
/** As the page opens, once the organizations and the state are read: a browser that has chosen none, or one that is
 *  gone, opens where the work is. An address that leads into an organization goes before it (`useOrgOfPlace`). */
export async function openWhereTheWorkIs() {
  const orgs = queryClient.getQueryData<Orgs>(ORGS.queryKey)?.orgs ?? [];
  if (!orgs.length || isGoing() || (saved !== null && orgs.some((o) => o.id === saved))) return;
  const id = usualOrg(orgs, getAppState()) ?? "default";
  if (id !== current) await goToState(id, () => opened(id));
}
// The same empty list each time: a new one would make what is worked out from it (lib/here.ts) new with every drawing.
const NONE: Org[] = [];
// The organization this browser looks at. One that is removed while it is open gives way to the built-in one.
export function useOrg(): { id: string; org: Org | undefined; orgs: Org[] } {
  const id = useSyncExternalStore((fn) => { fns.add(fn); return () => fns.delete(fn); }, () => current);
  const { data, isFetching } = useOrgs();
  const orgs = data?.orgs ?? NONE;
  const org = orgs.find((o) => o.id === id);
  // One made a moment ago is not in the list yet.
  const gone = orgs.length > 0 && !org && !isFetching;
  useEffect(() => { if (gone && !isGoing()) void setOrg("default"); }, [gone]);
  return { id, org, orgs };
}

// A page of one organization's things, by its address: #VIEW/ORG/THING?... The organization the address names is the
// one shown, and becomes this browser's choice (`useOrgOfPlace`, lib/here.ts), so a link to another organization's
// workflow opens it there. Another organization picked in the left column takes the address back to the page itself: its
// list, not a thing of the one before; nothing else does. `rest` is the parts after the organization; `query` what
// follows the `?`.
//
// `placeHere(org, where)` writes a place of the page over the address, as `replace` does, but only while the address is
// still on this page and on that organization: an answer that comes after a wait (a save, a removal) does not pull
// back a person who went elsewhere meanwhile, nor write over the place they went to.
export function useOrgPlace(view: View): {
  org: string; orgs: Org[]; rest: string[]; query: Record<string, string>; placeHere: (org: string, where: string) => void;
} {
  const route = useRoute();
  const { getRoute, replace } = useNav();
  const { id, orgs } = useOrg();
  const here = route.view === view;
  const named = here ? route.path[0] : undefined;
  const pick = useSyncExternalStore((fn) => { fns.add(fn); return () => fns.delete(fn); }, () => chosen);
  const was = useRef(pick);
  useEffect(() => {
    if (was.current === pick) return;
    was.current = pick;
    if (named && named !== current) replace(view);
  }, [pick, named, view, replace]);
  const org = named ?? id;
  const shown = useRef({ org, mounted: true });
  shown.current.org = org;
  useEffect(() => { shown.current.mounted = true; return () => { shown.current.mounted = false; }; }, []);
  const placeHere = useCallback((o: string, where: string) => {
    if (!shown.current.mounted || getRoute().view !== view || shown.current.org !== o) return;
    replace(where);
  }, [view, getRoute, replace]);
  return { org, orgs, rest: here ? route.path.slice(1) : [], query: here ? route.query : {}, placeHere };
}
