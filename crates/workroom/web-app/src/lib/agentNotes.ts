// What an agent learned (docs/agents.md, "Notes" and "Skills"): notes, short lessons the person approved, which the agent is
// told in each new task; and skills, longer how-tos it opens when it needs one. What GET /api/orgs/ORG/agents/ID/notes and
// .../skills answer, and what agents suggest for them (`suggestions` of /api/state).
import { useQuery } from "@tanstack/react-query";
import { act, api } from "./api";
import { agentsPath } from "./queries";
import { queryClient } from "./query";
import { useLiveReread } from "./soon";

export type Learned = "note" | "skill";
export type AgentNote = {
  /** The file's name without `.md`, or a skill's name; empty where the folder of the notes cannot be used. */
  id: string; file: string;
  /** Why it is not used; empty when it is. */
  problem: string;
  says: string; date: string;
  /** The task it came from, "#134 Fix the export"; its number too where this Workroom has it. */
  task: string; task_id: number | null;
  /** What is in a skill's header or folder that is kept and not used. */
  unused: string[];
};
export type NoteChange = { id: number; note: string; was: string | null; is_now: string | null; how: string; suggestion: number; ts: number; can_undo: boolean };
export type AgentNotes = { notes: AgentNote[]; changes: NoteChange[]; length: number; most: number; most_note: number };

export type Suggestion = {
  id: number; kind: Learned | "advice"; action: "add" | "change" | "remove" | "advice"; org: string;
  agent: string; agent_name: string; by_agent: string; by_name: string;
  /** The name of the note or skill, what it said when this was suggested, and what it says now (null: it is not there). */
  note: string; was: string; now: string | null; changed: boolean;
  text: string; why: string; happened: string; tasks: { id: number; title: string }[];
  from_task: number; from_title: string | null; ts: number;
  /** The agent it is for is not there any more. */
  gone: boolean;
  /** The last trial of it ("Try it first"), where there was one. */
  trial?: Trial;
};
/** A trial as its card knows it: what each attempt did is in the answer of their page (`engine/attempts_view.rs`). */
export type Trial = {
  /** Its project is in another organization now, and nothing more is said here. */
  moved?: boolean;
  try: number; project_id: number; page: string;
  /** It is not over; and something of it still goes on. */
  open: boolean; runs: boolean;
  /** How the two stand, "Without the note: working · With the note: done", while it is open. */
  words: string;
  /** The task that was done again, and what was tried in place of what. */
  task: { id: number; title: string | null }; text: string; was: string; stepless: boolean; names: string[];
};
export const suggestionsOf = (st: any): Suggestion[] => st?.suggestions ?? []; // eslint-disable-line @typescript-eslint/no-explicit-any

const enc = encodeURIComponent;
export const notesPath = (org: string, agent: string, kind: Learned) => `${agentsPath(org)}/${enc(agent)}/${kind}s`;
export const notePath = (org: string, agent: string, kind: Learned, note: string) => `${notesPath(org, agent, kind)}/${enc(note)}`;

/** The most a person writes for a skill, in characters (`agent_files/skills.rs`). */
export const SKILL_ABOUT = 1024, SKILL_TEXT = 20000;
/** What a skill says is one text: the line that says what it is for, an empty line, and its steps. None where it is not
 *  so, as in a file that cannot be read. */
export function skillParts(says: string): { about: string; text: string } | null {
  const at = says.indexOf("\n\n");
  return at < 0 || says.slice(0, at).includes("\n") ? null : { about: says.slice(0, at), text: says.slice(at + 2) };
}
export const skillSays = (about: string, text: string) => `${about.replace(/\s+/g, " ")}\n\n${text}`;

/** What a pasted text says when it is a whole SKILL.md: the server reads it, and saves nothing. Else why it could not be read.
 *  Only a text that begins as such a file does, with a line of ---, is asked about; none for another. */
export async function readSkillFile(org: string, agent: string, file: string): Promise<{ name: string; text: string; unused: string[] } | string | null> {
  if (!/^\uFEFF?---[^\S\n]*\n/.test(file)) return null;
  return api("POST", notesPath(org, agent, "skill"), { file }).catch((e: Error) => e.message.replace(/\.$/, ""));
}

export function useAgentNotes(org: string, agent: string, kind: Learned) {
  useLiveReread([["agent-notes"]], (e) => e.kind === "state", { ms: 400, mode: "throttle" });
  return useQuery<AgentNotes>({ queryKey: ["agent-notes", org, agent, kind],
    queryFn: async () => { const v = await api("GET", notesPath(org, agent, kind)); return { ...v, notes: v[`${kind}s`] }; }, refetchOnMount: "always" });
}

/** Do something with an agent's notes; whatever came of it, what is shown of them is read again. Whether it was done. */
export async function noteAct(org: string, path: string, body: unknown, said: string): Promise<boolean> {
  const r = await act(() => api("POST", path, body), said);
  void queryClient.invalidateQueries({ queryKey: ["agent-notes"] });
  void queryClient.invalidateQueries({ queryKey: ["track-record", org] });
  return r !== null;
}
