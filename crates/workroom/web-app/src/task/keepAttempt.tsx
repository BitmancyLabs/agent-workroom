// The choice between several attempts at one task: "Keep this one" and "Keep none", asked once in plain words, since it
// can't be taken back. On the page of the work (pages/Attempts.tsx) and on an attempt's own (task/TaskView.tsx).
import type { ReactNode } from "react";
import { useConfirm } from "@/components/workbench/confirm";
import { act, api } from "../lib/api";
import { attemptOf, attemptsOf, workOf } from "../lib/attempts";
import { queryClient } from "../lib/query";

/** An attempt as the question names it: its number, its task, and where that task stands. */
type One = { n: number; task: number; state: string };
type Work = { project: number; id: number };

const ended = (a: One) => a.state === "discarded";
/** "Attempt 1", "Attempts 1 and 3". */
const named = (of: One[]) => `Attempt${of.length === 1 ? "" : "s"} ${of.map((a) => a.n).join(" and ")}`;
const STAY = "You can still look at what each one did. This can't be taken back.";

/** What happens to the attempts that are not kept: stopped first, where one still works, and then discarded. */
function goes(of: One[]): string {
  const left = of.filter((a) => !ended(a)), busy = left.filter((a) => a.state === "working");
  if (!left.length) return "";
  const stopped = busy.length ? `${named(busy)} still ${busy.length === 1 ? "works and is" : "work and are"} stopped now. ` : "";
  return `${stopped}${named(left)} ${left.length === 1 ? "is" : "are"} discarded. `;
}

export const KEEP_ONE_TITLE = "This attempt goes on as a task like any other, and the others are discarded; you are asked first";

/** `keep` for the page of one attempt: the others are read from the row of the work, which knows how each stands now. */
export function keepThis(keep: ReturnType<typeof useKeep>[1], st: any, task: any) { // eslint-disable-line @typescript-eslint/no-explicit-any
  const at = attemptOf(task)!;
  const others = attemptsOf(workOf(st, at.try) ?? task).filter((a) => a.task !== task.id);
  return keep({ project: task.project_id, id: at.try }, { n: at.n, task: task.id, state: task.state }, others);
}

/** `none`: keep none of them; for a trial, of which nothing is ever kept, stop it. */
export function useKeep():[ReactNode, (work: Work, one: One, others: One[]) => Promise<boolean>, (work: Work, all: One[], trial?: boolean) => Promise<boolean>] {
  const [dialog, confirm] = useConfirm();
  const choose = async (work: Work, what: string, body: unknown) => {
    const done = await act(() => api("POST", `/api/projects/${work.project}/tries/${work.id}/${what}`, body), null);
    // Refused too: somebody may have chosen just before.
    void queryClient.invalidateQueries({ queryKey: ["try"] });
    return !!done;
  };
  const keep = async (work: Work, one: One, others: One[]) =>
    (await confirm({ name: "attempt-keep", yes: "Keep this one", no: "Not now", title: `Keep attempt ${one.n}?`,
      body: `Attempt ${one.n} goes on as a task like any other. ${goes(others)}${STAY}` })) && choose(work, "keep", { task: one.task });
  const none = async (work: Work, all: One[], trial = false) =>
    (await confirm(trial ? { name: "trial-stop", danger: true, yes: "Stop the trial", no: "Not now", title: "Stop the trial?",
      body: `What still works is stopped, and both attempts are discarded. The suggestion goes on waiting for you. ${STAY}` } : { name: "attempt-none", danger: true, yes: "Keep none", no: "Not now", title: "Keep none of them?",
      body: `Nothing of this work goes into your project. ${goes(all)}${STAY}` })) && choose(work, "none", {});
  return [dialog, keep, none];
}
