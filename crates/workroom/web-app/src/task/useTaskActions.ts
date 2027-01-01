// What the buttons of a task's page do (task/offers.ts says which there are, and their words).
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useCallback, useEffect, useRef } from "react";
import { useConfirm } from "@/components/workbench/confirm";
import { act, api } from "../lib/api";
import { setArchived } from "../lib/archive";
import { wireOfMark, type Mark } from "../lib/marks";
import { carry, progress, settle, toast } from "../lib/toast";
import { lineOf } from "../lib/words";
import { carryChat } from "./carryChat";
import type { Ev } from "./conversation";
import { closeTask } from "./done";
import { useFinish } from "./finish";
import { keepThis, useKeep } from "./keepAttempt";
import type { Actions, Offers } from "./offers";
import { readAgain } from "./useTask";
import { letAgentCombine } from "./versions";

/** The questions the buttons ask first, and the ways to send what was pressed. */
export function useAsking(id: number, v: any) {
  // Discarding asks first, in the page's own dialog: the safe choice first, the one that removes in red.
  const [confirmDialog, confirm] = useConfirm();
  // Finish asks first too, naming the branch, the commit, the base branch and what it brings.
  const [finishDialog, finish] = useFinish();
  const [keepDialog, keepOne] = useKeep();
  const taskAct = useCallback((path: string, body?: unknown, ok?: string | null) => act(() => api("POST", `/api/tasks/${id}/${path}`, body ?? {}), ok), [id]);
  // A note that says something is under way (a start, a check) goes once the task shows it began and ended: its work
  // was seen busy, and is not any more. It goes after its 4 seconds anyway, and when the person goes to another page.
  const under = useRef<{ id: number; busy: (v: any) => boolean; seen: boolean } | null>(null);
  useEffect(() => {
    const u = under.current;
    if (!u || !v) return;
    if (u.busy(v)) u.seen = true;
    else if (u.seen) { settle(u.id); under.current = null; }
  });
  const begin = async (r: Promise<unknown>, words: string, busy: (v: any) => boolean) => {
    const done = await r;
    // No room now: the page says where it stands in line, and nothing is under way yet.
    const line = lineOf((done as any)?.task);
    if (line) toast(`${line.words}. It starts by itself.`);
    else if (done) under.current = { id: progress(words), busy, seen: false };
    return done;
  };
  return { confirmDialog, finishDialog, keepDialog, confirm, finish, keepOne, taskAct, begin };
}
export type Asking = ReturnType<typeof useAsking>;

const turnBusy = (x: any) => x.task?.state === "working";

/** `looked`: the commit read in Review & finish, if the person looked. `roles`: each session's, by its number. */
export function actionsOf({ id, v, st, offers, looked, roles, events, go }: { id: number; v: any; st: any; offers: Offers; looked: string | null; roles: Record<string, string>; events: Ev[]; go: (where: string) => void },
  { confirm, finish, keepOne, taskAct, begin }: Asking): Actions {
  const { task, project } = v;
  const { running, several, chat, kept, combines, archived, words } = offers;
  const retry = async () => {
    const last = [...(v.turns ?? [])].reverse().find((t: any) => roles[t.session_id] === "author");
    if (!last) return toast("There is no turn to try again. Send a follow-up instead.", true);
    const marks: Mark[] = events.find((e) => e.kind === "prompt" && e.data?.turn === last.id && e.data.by === "person")?.data.marks ?? [];
    return begin(act(() => api("POST", `/api/tasks/${id}/prompt`, { text: last.prompt, attachments: marks.map(wireOfMark) })), "The turn is tried again.", turnBusy);
  };
  return {
    start: () => begin(taskAct("start", {}, null), v.no_sandbox ? "The agent is starting." : "The agent is starting in its sandbox.", turnBusy),
    here: () => begin(taskAct("start", { here: true }, null), v.no_sandbox ? "The agent is starting, outside the workflow's steps." : "The agent is starting in its sandbox, outside the workflow's steps.", turnBusy),
    stop: () => taskAct("stop", {}, "Stopped."),
    keep: () => keepThis(keepOne, st, task),
    // The commit the person read in Review & finish goes along, or the one this page knows of when they did not look: a merge of
    // anything else is refused.
    retry, merge: () => finish(id, project.base_branch, looked || task.head_sha || undefined), done: () => closeTask(id),
    combine: () => letAgentCombine(id, combines?.name).then(() => readAgain(id)),
    check: () => begin(taskAct("check", {}, null), "The check runs.", (x) => x.check?.state === "running"),
    // An update is done when its answer comes: the conversation says what it brought, or that the agent resolves what
    // clashed.
    update: () => taskAct("update", {}, running ? `${words.updating} happens when this turn ends.`
      : several ? "Checked its projects: see the conversation for what changed."
      : kept ? "Your folder's newest files went to the task: see the conversation for what changed."
      : `Checked ${project.base_branch}: see the conversation for what changed.`),
    discard: async () => {
      const yes = await confirm({ name: chat ? "chat-discard" : "task-discard", danger: true, yes: chat ? "Discard chat" : "Discard task", no: "Keep it",
        title: chat ? "Discard this chat?" : "Discard this task?",
        body: chat ? "Its scratch folder is removed." : kept ? "Its copy of your folder is removed. Nothing in your folder changes."
          : "Its work copy is removed. Its work stays in the project, on the task's branch (in git words), so it can still be found there." });
      if (!yes) return;
      if (await taskAct("discard", {}, chat ? "Chat discarded." : "Task discarded.")) { carry("overview"); go("overview"); }
    },
    carry: () => carryChat(id),
    archive: () => setArchived(id, !archived),
    unkeep: async () => {
      if (!(await confirm({ name: "task-unkeep", yes: "Undo", no: "Leave it", title: "Take the agent's work back out of your folder?",
        body: "The files it brought or changed go back to how they were. What you changed since stays. The task keeps its work, to keep again later." }))) return;
      await taskAct("unkeep", {}, "Your folder is back as it was.");
    },
  };
}
