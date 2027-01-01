// What the page of schedules and webhooks works out from the server's answers, with nothing drawn: Triggers.tsx draws it.
import { isChatProject } from "@/lib/chats";
import { flowOf, isClosed } from "@/lib/words";
import type { Change } from "@/components/app/change-there";

export type Last = { id: number; title: string; step: string; state: string; created_ts: number; ended: boolean } | null;
export type Schedule = {
  id: string; org: string; workflow: string; actor: string; cron: string; tz: string; title: string; prompt: string; project: string;
  agent: string; overlap: string; line: number; next_ts: number | null; fires: boolean; problem: string | null; project_id: number | null;
  // Where its items are made and whether they start there; whether no project carries its word yet.
  lands?: { step: string; name: string; then: "starts" | "asks" | "nothing" }; needs_project?: boolean;
  missed_ts: number | null; last: Last;
  // Where what the problem is about is changed, if that is one place.
  change: Change | null;
};
export type Schedules = { on: boolean; said: string; setting: string; schedules: Schedule[]; elsewhere?: number };
export type Hook = {
  id: string; project: string; workflow: string; org: string; title: string; project_id: number | null; path: string; has_key: boolean;
  problem: string | null; change: Change | null; last: Last;
  since_start: { taken: number; refused: number; too_many: number; last_refused_ts: number; last_refusal: string };
};
export type Hooks = {
  start: "wait" | "run"; setting: string; said: string; hooks: Hook[]; elsewhere?: number;
  limits: { body_bytes: number; per_minute: number; tolerance_secs: number };
  unknown_since_start: { refused: number; too_many: number };
};
export type Project = { id: number; name: string; path: string; org: string };
export type Held = { id: number; title: string; source: string; project_id: number; org: string; created_ts: number; why: string };
// Of Workroom's state, what is read here.
type State = { projects?: { id: number; name: string; path: string; org?: string }[]; tasks?: Record<string, unknown>[] } | null | undefined;

export const projectsOf = (st: State): Project[] => (st?.projects ?? [])
  .filter((p) => !isChatProject(st, p.id))
  .map((p) => ({ id: p.id, name: p.name, path: p.path, org: p.org || "default" }));
export const projectName = (projects: Project[], id: number | null, fallback: string) => projects.find((p) => p.id === id)?.name ?? fallback;
// A hook belongs to the organization it was made for; one written by hand without it, to its project's.
export const hookOrg = (h: Hook, projects: Project[]) => h.org || projects.find((p) => p.path === h.project)?.org || "default";

/** The items a webhook made that wait to be let go. */
export const heldOf = (st: State, projects: Project[]): Held[] => (st?.tasks ?? []).flatMap((t) => {
  const source = String(t.source ?? "");
  if (!source.startsWith("hook:") || isClosed(t)) return [];
  const flow = flowOf(t);
  if (flow.waiting !== "held") return [];
  return [{ id: Number(t.id), title: String(t.title ?? ""), source, project_id: Number(t.project_id), org: projects.find((p) => p.id === t.project_id)?.org ?? "default", created_ts: Number(t.created_ts), why: flow.why ?? "" }];
});

// ------------------------------------------------------------------------------------------------------------
// What the person is asked before each thing is done.

export const runAsk = (s: Schedule, projects: Project[]) => ({
  name: "schedule-fire", yes: "Run now", title: `Run “${s.title}” now?`,
  body: `It makes one item in ${projectName(projects, s.project_id, s.project)} on the workflow ${s.workflow}, as at its own time, with you as the one who started it. ${s.lands?.then === "nothing" ? `It waits in ${s.lands.name} until someone moves it.` : `It is made in ${s.lands?.name ?? "the workflow’s first step"}, which then does what it says.`}`,
});
export const replaceKeyAsk = (h: Hook) => ({
  name: "hook-key-replace", danger: true, yes: "Replace key", title: `Replace the key of ${h.id}?`,
  body: "The key it has now stops working at once: a sender that still signs with it is refused until it has the new one.",
});
export const removeAsk = (h: Hook) => ({
  name: "hook-remove", danger: true, yes: "Remove webhook", title: `Remove the webhook ${h.id}?`,
  body: "It is taken out of the settings file with its key, so its address takes nothing from now on. The items it made stay.",
});
export const letGoAsk = (t: Held) => ({
  name: "task-release", yes: "Let it go", title: `Let “${t.title}” go?`,
  body: "Its first step runs now, with you as the one who started it, agents included. Its text was written outside: read it first.",
});
