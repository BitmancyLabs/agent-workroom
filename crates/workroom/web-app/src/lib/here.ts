// What the open organization holds: its projects, their tasks, and what goes on in the others. Every list of projects
// or tasks on the page takes them from here, so switching organization switches them all, and a new list has nothing
// to remember. What is shown across all organizations on purpose (Needs you, the bell, the search, the places about
// this whole computer) takes them from the state itself, and says with `nameOf` which organization a thing is in when
// that is not the open one.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useRef } from "react";
import { getAppState, useAppState } from "./appState";
import { isArchived } from "./archive";
import { isChatProject, placeName } from "./chats";
import { chooseOrg, setOrg, useOrg, useOrgs, type Org, type Orgs } from "./org";
import { queryClient } from "./query";
import { getRoute, go, useRoute, type Route } from "./route";
import { waitsOnYou } from "./words";

export type Elsewhere = { org: Org; open: number; waiting: number };
export type Here = {
  id: string; name: string; orgs: Org[];
  // Whether there is more than one organization: with one, the page does not speak of organizations.
  many: boolean;
  // The open organization's projects, and their tasks with the quick chats, which are no project's.
  projects: any[]; tasks: any[];
  // The other organizations, each with its open tasks and what waits on the person there.
  others: Elsewhere[];
  // The name of the organization a project or a task is in, when that is another one than the open one; else "".
  otherOf: (projectId: number | null | undefined) => string;
  otherOfTask: (taskId: number) => string;
  // The same of a thing that names its organization itself, such as a team chat.
  otherOrg: (org: string) => string;
  // A project's name (or "Quick chat"), with its organization's when that is another one.
  nameOf: (projectId: number) => string;
};

// An organization's name, or its id where its file cannot be read.
export const orgName = (o: Org) => o.name || o.id;

// The organization a project is in, or null for the quick chats' own. One that names an organization that is not there
// any more counts as the built-in one's, as on the Organizations page: no project is out of every list. While the
// organizations could not be read it is in none that is known, and every list shows every project.
function orgOfProject(st: any, orgs: Org[], id: number | null | undefined): string | null {
  const p = id == null || isChatProject(st, id) ? null : st?.projects?.find((x: any) => x.id === id);
  if (!p || !orgs.length) return null;
  const org = p.org || "default";
  return orgs.some((o) => o.id === org) ? org : "default";
}
// The organization of a task: its project's. A project's coordinator talks in a quick chat, which is that project's.
const orgOfTask = (st: any, orgs: Org[], t: any): string | null => (t ? orgOfProject(st, orgs, t.lead_of || t.project_id) : null);
const taskOf = (st: any, id: number) => st?.tasks?.find((t: any) => t.id === id);

const orgsNow = (): Org[] => queryClient.getQueryData<Orgs>(["orgs"])?.orgs ?? [];
/** The projects of an organization, for a page that shows one by its address. */
export const projectsIn = (st: any, org: string): any[] => {
  const orgs = orgsNow();
  return (st?.projects ?? []).filter((p: any) => !orgs.length || orgOfProject(st, orgs, p.id) === org);
};

function hereOf(st: any, orgs: Org[], id: string): Here {
  const ofProject = (p: number | null | undefined) => orgOfProject(st, orgs, p), ofTask = (t: any) => orgOfTask(st, orgs, t);
  const tasks: any[] = st.tasks ?? [];
  const byId = new Map(tasks.map((t) => [t.id, t]));
  const waiting = [...tasks.filter(waitsOnYou).map(ofTask), ...(st.held_messages ?? []).map((m: any) => ofTask(byId.get(m.to_task))),
    ...(st.proposals ?? []).map((p: any) => ofTask(byId.get(p.from_task)) ?? ofProject(p.project_id)), ...(st.shares ?? []).map((s: any) => ofProject(s.project_id))];
  const open = tasks.filter((t) => !t.chat && !["merged", "discarded"].includes(t.state) && !isArchived(t)).map(ofTask);
  const other = (org: string | null) => {
    const o = org && org !== id ? orgs.find((x) => x.id === org) : undefined;
    return o ? orgName(o) : "";
  };
  const otherOf = (p: number | null | undefined) => other(ofProject(p));
  const now = orgs.find((o) => o.id === id);
  return {
    id, name: now ? orgName(now) : id, orgs, many: orgs.length > 1,
    projects: (st.projects ?? []).filter((p: any) => !orgs.length || ofProject(p.id) === id),
    tasks: tasks.filter((t) => [id, null].includes(ofTask(t))),
    others: orgs.filter((o) => o.id !== id).map((org) => ({ org, open: open.filter((x) => x === org.id).length, waiting: waiting.filter((x) => x === org.id).length })),
    otherOf, otherOrg: other, otherOfTask: (t) => other(ofTask(byId.get(t))),
    nameOf: (p) => [placeName(st, p), otherOf(p)].filter(Boolean).join(" · "),
  };
}

// The same answer for every list of one drawing of the page.
let kept: { st: any; orgs: Org[]; id: string; here: Here } | null = null;
/** What the open organization holds; null until the state and the organizations are read (or cannot be). */
export function useHere(): Here | null {
  const st = useAppState();
  const { id, orgs } = useOrg();
  const { isError } = useOrgs();
  if (!st || !(orgs.length || isError)) return null;
  if (!kept || kept.st !== st || kept.orgs !== orgs || kept.id !== id) kept = { st, orgs, id, here: hereOf(st, orgs, id) };
  return kept.here;
}

// The organization of the task or project an address opens; null for a place that is no organization's, undefined for
// one the page has not read yet.
function orgOfPlace(st: any, orgs: Org[], route: Route): string | null | undefined {
  if (route.view === "task" && route.task !== null) { const t = taskOf(st, route.task); return t ? orgOfTask(st, orgs, t) : undefined; }
  const project = route.view === "project" ? route.path[0] : route.view === "board" ? route.query.project : undefined;
  return project ? orgOfProject(st, orgs, Number(project)) ?? undefined : null;
}

/** Going to a task or a project of another organization opens that organization, so the lists show where the person is.
 *  It goes by where they go, once each time: a task that moves elsewhere, or a turn that ends, changes nothing. */
export function useOrgOfPlace() {
  const st = useAppState();
  const route = useRoute();
  const { id, orgs } = useOrg();
  const done = useRef<Route | null>(null);
  useEffect(() => {
    if (!st || !orgs.length || done.current === route) return;
    const org = orgOfPlace(st, orgs, route);
    if (org === undefined) return;
    done.current = route;
    if (org && org !== id) setOrg(org);
  }, [st, orgs, route, id]);
}

// Organizations looked for once more: one that is really gone is not asked for again with every change of the state.
const lookedFor = new Set<string>();
/** A project put in an organization this page has not heard of (made in another window, or by a program) has the
 *  organizations read again, so its things are not shown as the built-in one's until the page is opened anew. So does
 *  a first read that failed, such as one made while Workroom restarted. */
export function useNewOrgs() {
  const st = useAppState();
  const { data, isError, refetch } = useOrgs();
  useEffect(() => {
    if (!data) { if (isError) void refetch(); return; }
    const unknown = (st?.projects ?? []).map((p: any) => p.org || "default").filter((org: string) => !lookedFor.has(org) && !data.orgs.some((o) => o.id === org));
    if (!unknown.length) return;
    for (const org of unknown) lookedFor.add(org);
    void queryClient.invalidateQueries({ queryKey: ["orgs"] });
  }, [st, data]); // eslint-disable-line react-hooks/exhaustive-deps
}

/** The person switches organization: a task, project or board of the one before does not stay open under the lists of
 *  this one. */
export function switchOrg(id: string) {
  chooseOrg(id);
  const route = getRoute();
  const org = orgOfPlace(getAppState(), orgsNow(), route);
  if (org && org !== id) go(route.view === "board" ? "board" : "overview");
}
