// What several pages read from Workroom, each under one key and one address, so a change made on one page is read again
// on every page that shows it. A page passes how eagerly it wants its copy (`refetchOnMount`, `staleTime`, `enabled`);
// the key and the address stay the same everywhere.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useQueries, useQuery } from "@tanstack/react-query";
import { api, at, EVERY } from "./api";
import { openNow } from "./call";
import { queryClient } from "./query";
import type { Accounts, KindFacts } from "./accounts";

type Eager = { enabled?: boolean; refetchOnMount?: boolean | "always"; staleTime?: number };
const enc = encodeURIComponent;

// ------------------------------------------------------------------ a task

/** Something happened to task `id` (a live event of it), or, with no id, maybe to any task (the connection dropped):
 *  what the page keeps of it is marked out of date. Only the view that shows a task follows its events, so a task
 *  read earlier and not shown now would otherwise come back as it was when it was left (its agent still working, after
 *  its workflow stopped for the person). Nothing is read here: a view of it reads it again when it opens, and the view
 *  that is open reads it again itself. */
export function taskChanged(id?: number) {
  void queryClient.invalidateQueries({ queryKey: id ? ["task", id] : ["task"], refetchType: "none" });
}

/** Whether the view of a task names task `id` among those that changed the same files. */
export const namesTask = (v: any, id: number): boolean => !!v?.task?.same_files?.some((s: any) => s.task === id);

/** Task `id` began, came to rest or ended: what the page read of tasks that name it is out of date too. */
export function tasksNamingChanged(id: number) {
  void queryClient.invalidateQueries({ queryKey: ["task"], refetchType: "none", predicate: (q) => namesTask(q.state.data, id) });
}

/** The most events of a task the page keeps, as the server's whole view holds (MAX_VIEW_EVENTS). */
const MAX_EVENTS = 3000;

/** Task `id` read from Workroom: the whole view the first time, then the view with only the events newer than the
 *  last one the page has, put after those it keeps. A task with a long conversation weighs megabytes; following it
 *  live this way reads kilobytes each time instead. Where more came than one answer holds, the whole view is read. */
export async function readTask(id: number): Promise<any> {
  const had: any = queryClient.getQueryData(["task", id]);
  const last = lastEventId(had);
  if (last > 0) {
    const r: any = await api("GET", `/api/tasks/${id}?after=${last}`);
    if (!r.events_cut) return withEvents(queryClient.getQueryData(["task", id]) ?? had, r);
  }
  return api("GET", `/api/tasks/${id}`);
}

const lastEventId = (v: any): number => { const evs: any[] | undefined = v?.events; return evs?.length ? Number(evs[evs.length - 1].id) || 0 : 0; };

/** A newer view of a task (`r`) with the events the page had of it before (`had`) kept in front of its own, each once,
 *  in order. Used for an answer that holds only the newest events, and for an action's answer, which holds the whole
 *  view: either way nothing the page shows goes missing. */
export function withEvents(had: any, r: any): any {
  if (!had?.events?.length) return r;
  const all = new Map<number, any>();
  for (const e of had.events) all.set(e.id, e);
  for (const e of r.events ?? []) all.set(e.id, e);
  let events = [...all.values()].sort((a, b) => a.id - b.id);
  const cut = events.length > MAX_EVENTS;
  if (cut) events = events.slice(-MAX_EVENTS);
  return { ...r, events, events_cut: cut || !!had.events_cut || !!r.events_cut };
}

// ------------------------------------------------------------------ checks

/** One check, as every list of checks gives it: the machine's (/api/doctor), a folder's before it is a project, the
 *  record's, and each of /api/health's. `fix` is there only when there is something to do. */
export type Check = { name: string; status: "pass" | "warn" | "fail"; words: string; fix?: string[] };
/** A list of checks: `ok` while none fails, and the worst `status`. */
export type Checks = { ok: boolean; status: Check["status"]; checks: Check[] };

// ------------------------------------------------------------------ named agents of an organization

/** A named agent as its organization's list gives it: a Markdown file with a short header in the `agents/` folder. */
export type NamedAgent = {
  id: string; ok: boolean; file?: string; problem?: string;
  /** A file that reads well but names a login this machine no longer has: picking another login mends it. */
  account_gone?: boolean;
  name: string; about: string; kind: string; account: string; model: string; effort: string; mode: string; tools: string[]; instructions: string;
  // What it may do with messages between agents (docs/messages.md); "" is both. Absent where Workroom has no such key yet.
  messages?: string;
  /** Whose notes and skills it may suggest a change of (docs/agents.md, "Notes"); "" is its own. */
  suggests?: string;
  /** The workspace of its organization it is for (docs/agents.md, "A workspace's own"); "" is everybody's. */
  workspace?: string;
  /** Whether the person has it paused (docs/agents.md, "Pause an agent"). */
  pause?: AgentPause | null;
};
/** How a named agent stands to a pause, as the server says it (engine/agent_stop.rs): how many turns run as it now, in how
 *  many tasks, and while it is paused since when (`since`), the turns that were stopped and what waits. `life` tells an
 *  agent from a removed one of the same id. After a press of Pause also what was stopped, and what could not be. */
export type AgentPause = {
  org: string; id: string; life: number; name: string; paused: boolean; turns: number; tasks: number; since?: number; why?: string;
  stopped?: HeldTurn[]; waiting?: HeldTurn[]; ended?: number[]; not_stopped?: { task: number; title: string }[];
};
type HeldTurn = { task: number; title: string; what: string; since: number; room?: number };
/** An organization's named agents, and the words each choice of one may take: `modes` (the first, `ask`, is what an
 *  agent does when its file names none), `messages` (the first, `both`, likewise), `suggests` (`self`, for none) and
 *  `efforts`, the thinking levels any program takes (a program that says which it offers adds its own: `efforts` of
 *  /api/agent-programs). `paused_gone`: the pauses of agents that are there no more. */
type OrgAgents = { agents: NamedAgent[]; paused_gone?: AgentPause[]; kinds: { kind: string; name: string }[]; modes: string[]; messages: string[]; suggests: string[]; efforts: string[] };

/** Where an organization's agents are read and written. */
export const agentsPath = (org: string) => `/api/orgs/${enc(org)}/agents`;
const agentsQuery = (org: string) => ({ queryKey: ["org-agents", org], queryFn: () => api<OrgAgents>("GET", agentsPath(org)) });
export const useOrgAgents = (org: string, eager: Eager = {}) => useQuery<OrgAgents>({ ...agentsQuery(org), ...eager });

/** The agents a team chat may be made with: its organization's, or those that the project it is about may use, as the program
 *  says; `for_others` then counts the ones left out, which are for other workspaces. While another project's are read, the
 *  ones before stay. */
export const useAgentsForRoom = (org: string, project: string, eager: Eager = {}) =>
  useQuery<OrgAgents & { for_others?: number }>({ ...(project
    ? { queryKey: ["named-agents", "room", org, project], queryFn: () => api("GET", `/api/projects/${enc(project)}/agents`), staleTime: 0 }
    : agentsQuery(org)), placeholderData: (was, of) => (of?.queryKey.includes(org) ? was : undefined), ...eager });

/** Every named agent of each of these organizations, with the organization it is of. One that did not load has none. */
export function useAgentsOf(orgs: string[], eager: Eager = {}): (NamedAgent & { org: string })[] {
  return useQueries({
    queries: orgs.map((org) => ({ ...agentsQuery(org), ...eager })),
    combine: (rs) => rs.flatMap((r, i) => (r.data?.agents ?? []).map((a) => ({ ...a, org: orgs[i] }))),
  });
}

/** An agent added, changed or removed: every list of agents is read again, New task's for each project too. */
export function againAgents(org?: string) {
  void queryClient.invalidateQueries({ queryKey: ["named-agents"] });
  return queryClient.invalidateQueries({ queryKey: org ? ["org-agents", org] : ["org-agents"] });
}

// ------------------------------------------------------------------ this machine's settings

// `every`: every organization's, for a page's "Show all"; else the open one's and those all of them may use.
const part = (every: boolean, key: string, path: string) => ({ queryKey: every ? [key, EVERY] : [key], queryFn: () => api("GET", every ? at(EVERY, path) : path) });
/** Read again soon while a program is asked how much of its plan is used: what is shown meanwhile is its last answer. */
export const useAccounts = (eager: Eager = {}, every = false) =>
  useQuery<Accounts>({ ...part(every, "accounts", "/api/accounts"),
    refetchInterval: (q) => (q.state.data?.accounts.some((a) => a.usage.asking) ? 3000 : false), ...eager });

/** A running turn said how much of its account's plan is used: put into the lists the page has. They are not read again
 *  for it, as that may have the account's program asked. */
export const turnSaid = (id: string, from_turn: Accounts["accounts"][number]["usage"]["from_turn"]) =>
  queryClient.setQueriesData<Accounts>({ queryKey: ["accounts"] }, (d) =>
    d && { ...d, accounts: d.accounts.map((a) => a.id === id ? { ...a, usage: { ...a.usage, from_turn } } : a) });

/** "Check again": Workroom shows what each program said a short while ago and asks again in the background; this asks
 *  every program and model server now (`?fresh=1`) and waits for the answers. Accounts and Agents read the same answers.
 *  They are the organization's that was open: with another one open when they come, they are dropped. With "programs",
 *  as when a program's sign-in has ended and nobody pressed it, no model server is asked for it. */
export async function checkAgain(what: "everything" | "programs" = "everything") {
  const org = openNow();
  const [accounts, programs] = await Promise.allSettled([
    api<Accounts>("GET", `/api/accounts?fresh=${what === "programs" ? "programs" : "1"}`),
    api<{ agents: Program[]; kinds: KindFacts[] }>("GET", "/api/agent-programs?fresh=1"),
  ]);
  if (org !== openNow()) return;
  if (accounts.status === "fulfilled") queryClient.setQueryData(["accounts"], accounts.value);
  void queryClient.invalidateQueries({ queryKey: ["accounts", EVERY] });
  if (programs.status === "fulfilled") queryClient.setQueryData(["agent-programs"], programs.value);
}

/** An agent program of this machine, as GET /api/agent-programs reports it. */
export type Program = { kind: string; name: string; found: boolean; version: string | null; default?: boolean; [more: string]: any };
export const useAgentPrograms = (eager: Eager = {}) =>
  useQuery<{ agents: Program[]; kinds: KindFacts[] }>({ queryKey: ["agent-programs"], queryFn: () => api("GET", "/api/agent-programs"), ...eager });

export type Tool = {
  id: string; kind: "stdio" | "http"; command?: string; args?: string[]; env?: Record<string, string>; url?: string; place?: string;
  in_sandbox?: string; ok: boolean; problem?: string; name: string | null;
  /** Who may use it: every agent, or the named agents whose files name it (kept beside `every`, for when it is taken back). */
  every: boolean; agents: { org: string; id: string; name: string }[];
  /** How many agents of other organizations have it too, where only the open one's are listed. */
  elsewhere?: number;
  /** Of a service that wants a key: the header it goes in, the organizations whose agents may use it, and what is told
   *  of the key itself. */
  key_header?: string; orgs?: string[]; key?: { set: boolean; usable: boolean; why?: string; set_at?: number; last4?: string };
  /** Of a service the person signed in to: where and since when, the rights, those it wanted later, and whether it can be used. */
  sign_in?: { usable: boolean; ended: boolean; why?: string; site?: string; since?: number; rights?: string[]; more?: string[] };
  /** Of a service: its tools as it said when Workroom last asked it, and how that went (null: never asked). */
  offers?: { tools: ServiceTool[]; look: { ts: number; problem: string; details: string; wants?: "sign_in" | "again" | "more" | null } | null } | null;
};
/** One tool of a service, in the service's own words. `was`: what it said when the person last had a say, when that differs. */
export type ServiceTool = {
  name: string; description: string; takes: string[]; reads_only: boolean; print: string; gone: boolean;
  choice: "ask" | "allow" | "off"; was?: { description: string; takes: string[]; reads_only: boolean };
};
export type Tools = { tools: Tool[]; problems: { file: string; org: string; agent: string; problem: string }[]; elsewhere?: number; problems_elsewhere?: number; problem: string | null; consent_needed: boolean };
export const useTools = (eager: Eager = {}, every = false) => useQuery<Tools>({ ...part(every, "mcp", "/api/mcp"), ...eager });

/** What every agent can already do with Workroom's own tools, as the settings are now: the words are the server's. */
export type LedTo = { key: string; label: string; section: string };
export type Ability = {
  id: string; name: string; short: string; about: string; state: "on" | "ask" | "off" | "some"; said: string; differs: string;
  settings: LedTo[]; calls: { name: string; words: string }[];
};
export type Abilities = { abilities: Ability[]; note: { text: string; settings: LedTo[] } | null };
export const useAbilities = (eager: Eager = {}) =>
  useQuery<Abilities>({ queryKey: ["abilities"], queryFn: () => api("GET", "/api/abilities"), ...eager });

// Turns and searches of an account a budget counts that reported nothing of its measure (an answer without `searches` counts as 0).
type Unmeasured = { account: string; turns: number; searches?: number; why: string };
export type BudgetStatus = {
  spent: number | null; percent: number | null; state: "ok" | "warn" | "stopped" | "allowed"; turns: number;
  period_start?: number | null; period_end?: number | null; period_end_shown?: string | null; period_start_shown?: string | null; allowed_turns_left: number; unmeasured: Unmeasured[];
};
export type Budget = Partial<BudgetStatus> & {
  id: string; scope: string; measure: "usd" | "tokens" | "turns"; limit: number; period: "day" | "week" | "month" | "total";
  tz: string | null; warn_at: number; in_words: string; cannot_measure?: string; problem?: string; org?: string;
  // What people call the account, workflow, workspace or project it counts, and what tells that from another of the name
  // (an id, a folder). Of a workspace's or a project's also the project's number, and whether it is not there any more.
  name?: string; beside?: string; project?: number | null; gone?: boolean;
  items?: (BudgetStatus & { item: number })[];
};
// `cannot`: for each account offered for tasks, why a measure cannot count its turns (null: it can), and whether a
// budget in that measure is refused outright (`usd_refused`: certain before any turn).
export type Cannot = { usd: string | null; tokens: string | null; usd_refused: boolean; tokens_refused: boolean };
export type Budgets = { budgets: Budget[]; problem: string | null; keys: string[]; cannot?: Record<string, Cannot>; elsewhere?: number };
/** The budgets; with `org` ("&org=ID", components/app/scope.tsx) those of one organization and of this computer. */
export const useBudgets = (eager: Eager = {}, org = "") =>
  useQuery<Budgets>({ queryKey: ["budgets", org], queryFn: () => api("GET", `/api/budgets${org && `?${org.slice(1)}`}`), ...eager });
