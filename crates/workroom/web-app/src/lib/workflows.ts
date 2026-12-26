import { useQuery } from "@tanstack/react-query";
import { api, at } from "./api";
import { queryClient } from "./query";
import { place } from "./route";
import { useLiveReread } from "./soon";
import type { Item } from "./workflowItems";
import type { Edge, Step } from "./workflowText";

// An organization's workflows as the program reads its files (GET /api/orgs/ORG/workflows and /ID): the file is
// the truth, these are views of it. Everything here is asked again when the program says a workflow changed.

export type Said = { line: number; step: string; text: string };
export type Listed = {
  id: string; builtin: boolean; file: string | null; sha: string; ok: boolean; default: boolean;
  name?: string; about?: string; start?: string; steps?: number; warnings?: Said[]; problem?: string; problems?: Said[];
  // The workspace it is for, by its id; "" is everybody's.
  workspace?: string;
};
// `for_others`: of a project's list, how many are left out because they are for other workspaces.
type WorkflowList = { org: string; folder: string; default: string; categories: string[]; workflows: Listed[]; elsewhere?: number; for_others?: number };
export type WorkflowView = Listed & {
  org: string; text: string; projects: number[];
  workflow: { id: string; name: string; about: string; workspace?: string; start: string; steps: Step[]; schedules?: unknown[] } | null;
  edges: (Edge & { back: boolean })[];
  layout: { schema: 1; positions: Record<string, { x: number; y: number }>; problem: string | null };
};
export type Checked = { ok: boolean; problem?: string; problems?: Said[]; warnings?: Said[]; workflow?: { name: string; about: string; workspace?: string; start: string; steps: Step[] } };

export const useWorkflows = (org: string) =>
  useQuery<WorkflowList>({ queryKey: ["workflows", org], queryFn: () => api("GET", `/api/orgs/${encodeURIComponent(org)}/workflows`) });

/** The workflows a project may use, as the program says: of its organization's, or with `to` of the one it would go to.
 *  Read afresh each time: a file may have been changed in a text editor. */
const mayUse = (p: { id: number; org?: string }, to = ""): Promise<WorkflowList> =>
  api("GET", at(p.org || "default", `/api/projects/${p.id}/workflows${to ? `?to=${encodeURIComponent(to)}` : ""}`));
export const useWorkflowsFor = (p: { id: number; org?: string } | null | undefined, to = "") =>
  useQuery<WorkflowList>({ queryKey: ["workflows", "project", p?.id ?? 0, p?.org ?? "", to], enabled: !!p, staleTime: 0, queryFn: () => mayUse(p!, to) });
/** Which of these projects of an organization may use a workflow, by their ids. */
export const useProjectsFor = (org: string, id: string | undefined, projects: { id: number }[]) =>
  useQuery<number[]>({
    queryKey: ["workflows", "may-use", org, id ?? "", projects.map((p) => p.id).join(",")], enabled: !!id, staleTime: 0,
    queryFn: async () => {
      const lists = await Promise.all(projects.map((p) => mayUse({ id: p.id, org })));
      return projects.filter((_, i) => lists[i].workflows.some((w) => w.id === id)).map((p) => p.id);
    },
  });

export const useWorkflow = (org: string, id: string) =>
  useQuery<WorkflowView>({ queryKey: ["workflow", org, id], queryFn: () => api("GET", `/api/orgs/${encodeURIComponent(org)}/workflows/${encodeURIComponent(id)}`) });

/** The items under way in a workflow, for its picture, asked for anew each time that is opened. */
export const useWorkflowItems = (org: string, id: string) =>
  useQuery<{ items: Item[]; last: number }>({ queryKey: ["workflow-items", org, id], refetchOnMount: "always", queryFn: () => api("GET", `/api/orgs/${encodeURIComponent(org)}/workflows/${encodeURIComponent(id)}/items`) });

// Examples a workflow can start from: a workflow with the named agents and prompt files it names, written into the
// organization where it has none of them.
// `takes_check`: the dialog may give it a check command, which becomes a step that runs it before the review.
export type Example = { id: string; name: string; about: string; steps: number; prompts: string[]; agents: { id: string; name: string }[]; takes_check?: boolean };
// An example organization to start from: its name, line and notes, and the example workflows it starts with.
export type OrgExample = { id: string; name: string; about: string; notes: string; workflows: string[] };
export const useWorkflowExamples = () =>
  useQuery<{ examples: Example[]; orgs: OrgExample[] }>({ queryKey: ["workflow-examples"], queryFn: () => api("GET", "/api/workflow-examples"), staleTime: Infinity });

// What a project's new tasks get: the workflow it names (none: its organization's default), and the one that is.
export type ProjectWorkflow = { id: number; name: string; workflow: string | null; now: string; gets: Gets };
// The workflow new tasks get as the program works it out (`new_tasks` of a project's settings), who says so, and why a new
// task would be refused with it.
export type Gets = { id: string; name: string; from: string; problem: string | null };
const FROM: Record<string, string> = { project: "the project's own", workspace: "from its workspace", organization: "the organization's default", "built in": "built in" };
export const getsWords = (g: Gets) => (g.problem ? `new tasks are refused: ${g.problem}` : `now: ${g.name || g.id} (${FROM[g.from] ?? g.from})`);
/** What a new task of a project gets where it says nothing: its named agent (an empty id is none) and its workflow. */
export const useNewTasksGet = (p: { id: number; org?: string } | undefined) =>
  useQuery<{ agent: Gets; workflow: Gets }>({ queryKey: ["project-workflows", "gets", p?.id ?? 0, p?.org ?? ""], enabled: !!p, staleTime: 0,
    queryFn: () => api("GET", at(p!.org || "default", `/api/projects/${p!.id}/settings`)).then((s) => s.new_tasks) });
export const useProjectWorkflows = (org: string, projects: { id: number; name: string }[]) =>
  useQuery<ProjectWorkflow[]>({
    queryKey: ["project-workflows", org, projects.map((p) => p.id).join(",")],
    queryFn: () => Promise.all(projects.map(async (p) => {
      const s = await api("GET", `/api/projects/${p.id}/settings`);
      return { id: p.id, name: p.name, workflow: s.workflow ?? null, now: s.workflow_now ?? "", gets: s.new_tasks.workflow };
    })),
  });

// What shows a workflow, read again after one is changed.
export const WORKFLOW_KEYS = [["workflows"], ["workflow"], ["project-workflows"], ["board"]];
export const againWorkflows = () => {
  for (const queryKey of WORKFLOW_KEYS) void queryClient.invalidateQueries({ queryKey });
};

// A change the program announces (a file written, a task moved, a project's workflow named) reads these again: at
// most once in 400 ms however many events come, so a busy agent does not keep the board from being read.
export function useWorkflowsLive(keys: string[]) {
  useLiveReread(keys.map((k) => [k]), (e) => e.kind === "state" || !!e.task_id, { ms: 400, mode: "throttle" });
}

// The program's words for what is wrong, one line each.
export const saidLine = (s: Said) => [s.line ? `line ${s.line}` : "", s.step ? `step ${s.step}` : ""].filter(Boolean).join(", ") + (s.line || s.step ? ": " : "") + s.text;

export const CATEGORY_WORDS: Record<string, string> = {
  backlog: "Not started", active: "Being worked on", waiting: "Waiting", done: "Done (final)", stopped: "Stopped (final)",
};
// What a step lets its agent do with the work (`access`), as the person picks it: in words that fit any kind of work. A
// step that does not say changes it.
export type Access = "write" | "read" | "try";
export const ACCESS_WORDS: Record<Access, { pick: string; about: string; turn: string }> = {
  write: { pick: "Changes the work", about: "What it does goes into the item, and stays there.", turn: "In this turn the agent changes the work." },
  read: { pick: "Only reads it", about: "It says what it found, and changes nothing. For a review, say.", turn: "In this turn the agent only reads the work." },
  try: { pick: "Tries things in a copy, keeps nothing", about: "It may change anything there to try it out, and says what it found. The copy is thrown away when it is done.", turn: "In this turn the agent tries things in a copy, and nothing of it is kept." },
};
export const accessOf = (word: string | undefined | null): Access => (word === "read" || word === "try" ? word : "write");
// Who has the next move on an item in a step, as the program works it out from what the step does (docs/workflows.md,
// Who has the next move). The agent's own name is put in where the step has one.
export function nextMoveWords(next: string | undefined | null, agentName?: string): string {
  switch (next) {
    case "agent": return agentName ? `${agentName} works on it` : "Its agent works on it";
    case "person": return "You move it on";
    case "workroom": return "Workroom runs it on";
    case "nobody": return "Nobody: it has ended";
    default: return "";
  }
}
type Runs = { running?: { action?: string; waits?: boolean } | null } | null | undefined;
/** The item's command waits for its place on this machine: it has not begun. */
export const commandAwaited = (status: Runs): boolean => status?.running?.action === "run_command" && status.running.waits === true;
/** The item waits in its step for the project's own check, its quick check, or for its command's place: nothing acts on it
 *  meanwhile, no agent is held, and it goes on by itself. */
export const awaited = (status: Runs): boolean => ["run_check", "run_quick_check"].includes(status?.running?.action ?? "") || commandAwaited(status);
// The dot that says a step's category, in the theme's roles.
export const CATEGORY_DOT: Record<string, string> = {
  backlog: "bg-muted-foreground", active: "bg-primary", waiting: "bg-wb-s-amber", done: "bg-wb-s-green", stopped: "bg-wb-dim",
};

// The address of an organization's workflow, at a step and in its Text tab where given: #workflows/ORG/ID?step=S&view=text.
export type WorkflowTab = "graph" | "text";
// `workspace`: the one the list looks at, which is there again on the way back.
export const workflowPlace = (org: string, id?: string | null, at: { step?: string | null; tab?: WorkflowTab | null; workspace?: string } = {}) =>
  place("workflows", [org, id], { step: id ? at.step : null, view: id && at.tab === "text" ? "text" : null, workspace: at.workspace });

// Giving a project a schedule's word takes away the word it carries now: asked first, on Schedules and in the
// project's settings alike.
export const intakeReplaceAsk = (project: string, had: string, word: string) => ({
  name: "intake-replace", yes: `Give it ${word}`, title: `${project} carries the word ${had} now`,
  body: `A project carries one word. Giving it ${word} takes ${had} away, so a schedule that names ${had} makes nothing until another project carries it.`,
});
