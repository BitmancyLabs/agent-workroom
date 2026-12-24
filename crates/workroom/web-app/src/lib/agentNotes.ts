// An agent's notes (docs/agents.md, "Notes"): short lessons the person approved, which the agent is told in each new task.
// What GET /api/orgs/ORG/agents/ID/notes answers, and what agents suggest for them (`suggestions` of /api/state).
import { useQuery } from "@tanstack/react-query";
import { act, api } from "./api";
import { agentsPath } from "./queries";
import { queryClient } from "./query";
import { useLiveReread } from "./soon";

export type AgentNote = {
  /** The file's name without `.md`; empty where the folder of the notes cannot be used. */
  id: string; file: string;
  /** Why it is not used; empty when it is. */
  problem: string;
  says: string; date: string;
  /** The task it came from, "#134 Fix the export"; its number too where this Workroom has it. */
  task: string; task_id: number | null;
};
export type NoteChange = { id: number; note: string; was: string | null; is_now: string | null; how: string; suggestion: number; ts: number; can_undo: boolean };
export type AgentNotes = { notes: AgentNote[]; changes: NoteChange[]; length: number; most: number; most_note: number };

export type Suggestion = {
  id: number; kind: string; action: "add" | "change" | "remove" | "advice"; org: string;
  agent: string; agent_name: string; by_agent: string; by_name: string;
  /** The note's name, what it said when this was suggested, and what it says now (null: it is gone). */
  note: string; was: string; now: string | null; changed: boolean;
  text: string; why: string; happened: string; tasks: { id: number; title: string }[];
  from_task: number; from_title: string | null; ts: number;
  /** The agent it is for is not there any more. */
  gone: boolean;
};
export const suggestionsOf = (st: any): Suggestion[] => st?.suggestions ?? []; // eslint-disable-line @typescript-eslint/no-explicit-any

const enc = encodeURIComponent;
export const notesPath = (org: string, agent: string) => `${agentsPath(org)}/${enc(agent)}/notes`;
export const notePath = (org: string, agent: string, note: string) => `${notesPath(org, agent)}/${enc(note)}`;

export function useAgentNotes(org: string, agent: string) {
  useLiveReread([["agent-notes"]], (e) => e.kind === "state", { ms: 400, mode: "throttle" });
  return useQuery<AgentNotes>({ queryKey: ["agent-notes", org, agent], queryFn: () => api("GET", notesPath(org, agent)), refetchOnMount: "always" });
}

/** Do something with an agent's notes; whatever came of it, what is shown of them is read again. Whether it was done. */
export async function noteAct(org: string, path: string, body: unknown, said: string): Promise<boolean> {
  const r = await act(() => api("POST", path, body), said);
  void queryClient.invalidateQueries({ queryKey: ["agent-notes"] });
  void queryClient.invalidateQueries({ queryKey: ["track-record", org] });
  return r !== null;
}
