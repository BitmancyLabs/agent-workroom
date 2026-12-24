// Opening the New task dialog from any part of the page, with what to start it from. The form itself is
// views/NewTask.tsx, which takes what was asked for here.
import { byId, show } from "./overlay";
import { queryClient } from "./query";

// The project picker's value for "no project": a quick chat.
export const CHAT = "chat";
// What the form is filled in with: what was said in the chat `from`, the named agent it was held with (`agent`), and the files made there (`left`: the names of
// the ones that do not go along), or, with no chat, a task Workroom offers.
export type Carry = { from?: number; title: string; prompt: string; kind?: string; agent?: string; files?: File[]; left?: string[] };

// Letting an agent edit without asking is chosen for one task: the form never carries it over to the next one.
export let asked: { project?: string; carry?: Carry; agent?: string; goal?: string; n: number } = { n: 0 };
export const askFns = new Set<() => void>();
// A goal asked for (from the Goals page) is chosen when the project picked is in its organization.
export function newTask(projectId?: number | typeof CHAT, carry?: Carry, agentId?: string, goal?: string) {
  const el = byId("task-dialog");
  asked = { project: projectId === undefined ? undefined : String(projectId), carry, agent: agentId, goal, n: el?.hidden || carry ? asked.n + 1 : asked.n };
  for (const fn of askFns) fn();
  // Agents are files a person may have just changed: the form reads each project's list afresh when it opens.
  void queryClient.invalidateQueries({ queryKey: ["named-agents", "project"] });
  void queryClient.invalidateQueries({ queryKey: ["goals"] });
  show("task-dialog");
  setTimeout(() => byId("task-prompt")?.focus());
}
