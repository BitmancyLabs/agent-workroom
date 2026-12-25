// What the open organization holds, and nothing of another: its projects, their tasks, its quick chats and team chats,
// what waits on the person in it. Every list, count, menu and search on the page takes them from here, so switching
// organization switches them all, and a new list has nothing to remember. Of the other organizations a page of work
// says one thing at most: how many wait there (`waitingElsewhere`, `openElsewhere`), a number with no name to it. Only
// the menu that switches and the Organizations page name them. What is about this whole computer (its accounts, tools,
// usage, the record) starts with the open organization's part and says it shows a part (components/app/scope.tsx).
//
// The server gives the page only this in the first place: of a thing elsewhere the state has a row that names nothing
// (`elsewhere`), so that it can be counted, and its address opens the organization it is in.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useLayoutEffect, useRef } from "react";
import { getAppState, useAppState } from "./appState";
import { usableIn } from "./accounts";
import { isArchived } from "./archive";
import { taskIn, titleIn } from "./attempts";
import { isChatProject, placeName } from "./chats";
import { chooseOrg, setOrg, useOrg, useOrgs, type Org, type Orgs, type Workspace } from "./org";
import { queryClient } from "./query";
import { yoursOf } from "./move";
import { dropBeside, getRoute, go, useRoute, type Beside, type Route, type View } from "./route";
import { roomsNow, useRooms, type RoomRow } from "./rooms";
import { isClosed, isHeld } from "./words";

export type Elsewhere = { org: Org; open: number; waiting: number };
export type Here = {
  id: string; name: string; orgs: Org[];
  // Whether there is more than one organization: with one, the page does not speak of organizations.
  many: boolean;
  // Workroom's state with only what the open organization holds: `projects`, `tasks`, `attempts`, what waits (`waiting`,
  // `held_messages`, `proposals`, `shares`, `suggestions`), `links`, `requests` and what its quick chats can run as
  // (`chat_kinds`). The rest of it is this computer's, as it is.
  st: any;
  // Its workspaces that can be used, by name; and the one a project is in. None: the page does not speak of workspaces.
  workspaces: Workspace[]; workspaceOf: (project: any) => Workspace | undefined;
  // Its projects, and their tasks with its quick chats.
  projects: any[]; tasks: any[];
  // The other organizations, each with its open tasks and what waits on the person there: for the menu that switches.
  others: Elsewhere[];
  // The same of all of them together, for a page of work, which names none.
  openElsewhere: number; waitingElsewhere: number;
  // And the items a webhook made in them that wait to be let in, for the page of schedules and webhooks.
  heldElsewhere: number;
  // Whether a project, a task, or a thing that names its organization itself (a team chat) is in the open one.
  holds: (projectId: number | null | undefined) => boolean;
  holdsTask: (taskId: number) => boolean;
  holdsOrg: (org: string | null | undefined) => boolean;
  // A project's name (or "Quick chat"); of one in another organization only that it is there.
  nameOf: (projectId: number) => string;
};

/** What a page says of a thing that is in another organization, in place of its name or title. */
export const ELSEWHERE = "another organization";
export const taskTitle = (here: Here | null, st: any, id: number): string =>
  (here && !here.holdsTask(id) ? `a task in ${ELSEWHERE}` : titleIn(st, id));

// An organization's name, or its id where its file cannot be read.
export const orgName = (o: Org) => o.name || o.id;
/** An organization's workspaces that a project can be put in, by name. */
export const usableWorkspaces = (o: { workspaces?: Workspace[] } | undefined): Workspace[] =>
  (o?.workspaces ?? []).filter((w) => w.ok).sort((a, b) => (a.name ?? a.id).localeCompare(b.name ?? b.id));

// An organization by its id as a thing names it. One that is not there any more counts as the built-in one, as on the
// Organizations page: nothing is out of every list.
const listed = (orgs: Org[], org: string | null | undefined): string => (org && orgs.some((o) => o.id === org) ? org : "default");
// The organization a project is in, or null for the quick chats' own and for one this page does not know. While the
// organizations could not be read it is in none that is known, and every list shows every project.
function orgOfProject(st: any, orgs: Org[], id: number | null | undefined): string | null {
  const p = id == null || isChatProject(st, id) ? null : st?.projects?.find((x: any) => x.id === id);
  return p && orgs.length ? listed(orgs, p.org) : null;
}
// The organization of a task: its project's. A project's coordinator talks in a quick chat, which is that project's;
// any other quick chat is in the organization it was begun in.
function orgOfTask(st: any, orgs: Org[], t: any): string | null {
  if (!t || !orgs.length) return null;
  return orgOfProject(st, orgs, t.lead_of || t.project_id) ?? listed(orgs, t.org);
}
/** Opens the organization a project is in, for a page that shows every organization's: what is done with the project next
 *  is done there. */
export async function openOrgOf(project: number): Promise<boolean> {
  const org = orgOfProject(getAppState(), orgsNow(), project);
  return !org || setOrg(org);
}
/** The organization an item is in, for a page that shows every organization's: null where it cannot be told. */
export const orgOfItem = (id: number): string | null => orgOfTask(getAppState(), orgsNow(), taskOf(getAppState(), id));
const taskOf = taskIn;

const orgsNow = (): Org[] => queryClient.getQueryData<Orgs>(["orgs"])?.orgs ?? [];
/** The projects of an organization, for a page that shows one by its address. */
export const projectsIn = (st: any, org: string): any[] => {
  const orgs = orgsNow();
  return (st?.projects ?? []).filter((p: any) => !orgs.length || orgOfProject(st, orgs, p.id) === org);
};

// What waits on the person, of a state or of one organization's part of it. Which tasks do is the server's word.
const waitsIn = (st: any): any[] => [...yoursOf(st), ...(st.held_messages ?? []), ...(st.proposals ?? []), ...(st.shares ?? []), ...(st.suggestions ?? [])];
/** How many cards Needs you has. */
export const needsCount = (here: Here | null): number => (here ? waitsIn(here.st).length : 0);

function hereOf(st: any, orgs: Org[], id: string): Here {
  const all: any[] = st.tasks ?? [];
  const ofProject = (p: number | null | undefined) => orgOfProject(st, orgs, p);
  const placed = new Map([...all, ...(st.attempts ?? [])].map((t) => [t.id, orgOfTask(st, orgs, t)]));
  const ofTask = (t: number) => placed.get(t) ?? null;
  const known = orgs.length > 0;
  // The state's part in one organization. A thing whose task and project are both gone is the built-in one's.
  const part = (org: string) => {
    const at = (o: string | null) => !known || (o ?? "default") === org;
    // The server's word goes before the page's own reading: what it says is elsewhere has nothing to show here.
    const of = (key: string, place: (x: any) => string | null) => (st[key] ?? []).filter((x: any) => at(place(x)) && !(x.elsewhere && org === id));
    return {
      projects: of("projects", (p) => ofProject(p.id)), tasks: of("tasks", (t) => ofTask(t.id)), attempts: of("attempts", (t) => ofTask(t.id)), waiting: of("waiting", (w) => ofTask(w.task_id)),
      held_messages: of("held_messages", (m) => ofTask(m.to_task)), proposals: of("proposals", (p) => ofTask(p.from_task) ?? ofProject(p.project_id)),
      shares: of("shares", (s) => ofTask(s.task_id) ?? ofProject(s.project_id)), requests: of("requests", (r) => ofProject(r.to_project ?? r.from_project)),
      // What an agent suggests is where the agent is that it is about.
      suggestions: of("suggestions", (s) => listed(orgs, s.org)),
      // A link is seen from both its ends.
      links: (st.links ?? []).filter((l: any) => at(ofTask(l.from)) || at(ofTask(l.to))),
    };
  };
  const mine = part(id);
  const others = orgs.filter((o) => o.id !== id).map((org) => {
    const its = part(org.id);
    return { org, waiting: waitsIn({ ...st, ...its }).length, open: its.tasks.filter((t: any) => !t.chat && !isClosed(t) && !isArchived(t)).length };
  });
  const heldElsewhere = all.filter((t) => placed.get(t.id) !== id && isHeld(t)).length;
  const holds = (p: number | null | undefined) => !known || isChatProject(st, p as number) || (ofProject(p) ?? id) === id;
  const now = orgs.find((o) => o.id === id);
  const workspaces = usableWorkspaces(now);
  return {
    workspaces, workspaceOf: (p) => (p?.workspace ? workspaces.find((w) => w.id === p.workspace) : undefined),
    id, name: now ? orgName(now) : id, orgs, many: orgs.length > 1, st: { ...st, ...mine, chat_kinds: (st.chat_kinds ?? []).filter((k: any) => !known || usableIn({ orgs: k.orgs ?? undefined }, id)) }, projects: mine.projects, tasks: mine.tasks, others,
    openElsewhere: others.reduce((n, o) => n + o.open, 0), waitingElsewhere: others.reduce((n, o) => n + o.waiting, 0),
    heldElsewhere, holds, holdsTask: (t) => !known || (ofTask(t) ?? id) === id, holdsOrg: (o) => !known || listed(orgs, o) === id,
    nameOf: (p) => (holds(p) ? placeName(st, p) : ELSEWHERE),
  };
}

// The same answer for every list of one drawing of the page.
let kept: { st: any; orgs: Org[]; id: string; here: Here } | null = null;
// Whether the organizations could not be read, and have not been since. A read asked for again (any part of the page
// that comes to use them asks) is not "being read for the first time": what is shown stays while it is tried.
let unread = false;
/** What the open organization holds; null until the state and the organizations are read (or cannot be). */
export function useHere(): Here | null {
  const st = useAppState();
  const { id, orgs } = useOrg();
  const { isError } = useOrgs();
  unread = !orgs.length && (unread || isError);
  if (!st || !(orgs.length || unread)) return null;
  if (!kept || kept.st !== st || kept.orgs !== orgs || kept.id !== id) kept = { st, orgs, id, here: hereOf(st, orgs, id) };
  return kept.here;
}

// The pages of one organization's things, whose address names it (`useOrgPlace`).
const OF_ONE: View[] = ["agents", "goals", "workflows"];
// The organization of the task, project or team chat an address opens, or the one it names; null for a place that is no
// organization's, undefined for one the page has not read yet.
function orgOfPlace(st: any, orgs: Org[], route: Route, rooms: RoomRow[] | undefined): string | null | undefined {
  // Side questions are where the task is that they are about.
  const task = route.view === "side" && route.path[0] ? Number(route.path[0]) : route.view === "task" ? route.task : null;
  if (task !== null) { const t = taskOf(st, task); return t ? orgOfTask(st, orgs, t) : undefined; }
  if (route.view === "team" && route.path[0]) { const r = rooms?.find((x) => x.id === Number(route.path[0])); return r ? listed(orgs, r.org) : undefined; }
  // One made a moment ago is not in the list yet: its page is drawn, and it is opened once it is in the list.
  if (OF_ONE.includes(route.view) && route.path[0]) return orgs.some((o) => o.id === route.path[0]) ? route.path[0] : null;
  const project = route.view === "project" ? route.path[0] : route.view === "board" ? route.query.project : undefined;
  return project ? orgOfProject(st, orgs, Number(project)) ?? undefined : null;
}

/** Going to a task, a project or a team chat of another organization opens that organization first, before the place is
 *  drawn, so it never shows inside the wrong one. It goes by where they go, once each time: a turn that ends changes
 *  nothing. A place whose project moves to another organization takes the page along: it is no longer to be had here.
 *  Whether the place can be drawn: not while its organization is being opened. */
export function useOrgOfPlace(): boolean {
  const st = useAppState();
  const route = useRoute();
  const { id, orgs } = useOrg();
  const rooms = useRooms().data?.rooms;
  const done = useRef<{ route: Route; org: string | null } | null>(null);
  const org = st && orgs.length ? orgOfPlace(st, orgs, route, rooms) : undefined;
  useLayoutEffect(() => {
    if (org === undefined || (done.current?.route === route && done.current.org === org)) return;
    done.current = { route, org };
    // Not opened, as while Workroom restarts: the address still leads there, so it is tried again with the next state.
    if (org && org !== id) void setOrg(org).then((open) => { if (!open) done.current = null; });
  }, [st, route, org, id]);
  return !org || org === id;
}

/** Whether the page beside the open task may show: it belongs to the open organization, as the task does. One of another
 *  organization (an old link, a link in the page) never opens there. False too while the organization of the task is
 *  still being opened, so it never shows the lists of the one before. When something in it opens another organization (a
 *  schedule's workflow, a project's settings), the task and it both give way to the Overview, as `switchOrg` has it. */
export function useBesideFits(beside: Beside | null): boolean {
  const st = useAppState();
  const route = getRoute();
  const { id, orgs } = useOrg();
  const rooms = useRooms().data?.rooms;
  const known = !!st && orgs.length > 0 && !!beside;
  const task = known ? orgOfPlace(st, orgs, route, rooms) : null;
  const its = !known ? null : orgOfPlace(st, orgs, beside.route, rooms) ?? (OF_ONE.includes(beside.route.view) ? beside.route.path[0] : null);
  // The task whose organization was the open one, and that one: from then on another one open is the person's change.
  const settled = useRef<{ task: number | null; id: string } | null>(null);
  const opened = !task || task === id;
  const was = settled.current?.task === route.task ? settled.current : null;
  const out = known && (opened ? !!its && its !== id : !!was);
  useLayoutEffect(() => {
    if (known && opened) settled.current = { task: route.task, id };
    if (!out) return;
    if (!opened && was && was.id !== id) go("overview"); else dropBeside(true);
  });
  return !!beside && opened && !out;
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
    const there = new Set(data.orgs.flatMap((o) => [o.id, ...(o.workspaces ?? []).map((w) => `${o.id}/${w.id}`)]));
    // A workspace is looked for the same way, as ORG/ID; of a project elsewhere none is told.
    const unknown = (st?.projects ?? []).flatMap((p: any) => { const org = p.org || "default"; return p.workspace ? [org, `${org}/${p.workspace}`] : [org]; })
      .filter((id: string) => !lookedFor.has(id) && !there.has(id));
    if (!unknown.length) return;
    for (const id of unknown) lookedFor.add(id);
    void queryClient.invalidateQueries({ queryKey: ["orgs"] });
  }, [st, data]); // eslint-disable-line react-hooks/exhaustive-deps
}

/** The person switches organization: a task, project, board or team chat of the one before does not stay open under the lists of
 *  this one. */
export function switchOrg(id: string) {
  const route = getRoute();
  const org = orgOfPlace(getAppState(), orgsNow(), route, roomsNow());
  if (!org || org === id) { void chooseOrg(id); return; }
  // Left first: what is open is not asked for as a thing of the organization switched to.
  addEventListener("hashchange", () => void chooseOrg(id), { once: true });
  go(["board", "team", ...OF_ONE].includes(route.view) ? route.view : "overview");
}
