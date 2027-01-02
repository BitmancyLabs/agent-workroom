// What a task's page offers next, decided here and nowhere else: which buttons there are and what they say, the one step
// that takes the task further and whether it stands in the head, and the line under the title. Nothing is drawn and the
// server is not asked here, so tests/web-lib.mjs holds these rules to what they say without a browser.
import { isOpenAttempt, isTrial, taskIn, type AttemptOf } from "../lib/attempts";
import { isArchived } from "../lib/archive";
import { hasAnswer, moveOf, type Move } from "../lib/move";
import type { Tab } from "../lib/openTask";
import { ownWordsOf, ownWordsUsed } from "../lib/ownWords";
import { mayBeCut, type Waiting } from "../lib/restart";
import { restEnds } from "../lib/time";
import { choiceWaits, choiceWords, CLOSE_WORDS, combiner, combinesOf, commandWaits, CUT_FINISH, cutWords, failWords, finishClash, finishLeft, finishPlace, finishTitle, finishWaits, finishWords, goesFirst, goesOnline, isClosed, isResting, KEEP_TITLE, lastPress, lineOf, restWhy, turnCut, turnFailed, type Combines, type CommandWaits, type FinishPlace, type TaskLine, type TaskState, type Waits } from "../lib/words";
import { commandAwaited } from "../lib/workflows";

/** A task as the server gives it, as far as these rules read it. */
export type TaskRow = {
  id: number; state: TaskState; project_id?: number; title?: string; note?: string | null; head_sha?: string | null; merge_sha?: string | null; worktree?: string | null;
  room?: string; lead_of?: number;
  also?: unknown[] | null; update_after?: unknown; archived_ts?: number; attempt?: AttemptOf | null; move?: Move | null; waits?: Waits | null;
  line?: TaskLine | null; finish_line?: FinishPlace | null; command_waits?: CommandWaits | null;
  last_turn?: { state: string; outcome?: string | null } | null; ended_in?: { name?: string; category?: string; changed?: boolean } | null;
};
/** What /api/tasks/:id says, as far as these rules read it. */
export type TaskRead = {
  task: TaskRow; chat?: unknown; check?: { state: string } | null; no_sandbox?: boolean; account_stop?: unknown; agent_off?: unknown;
  project: { base_branch: string; history?: unknown; check_command?: string | null; finish_by?: string };
  workflow?: { builtin?: boolean; held?: boolean; step?: { final?: boolean } | null; combines?: Combines | null; running?: { action?: string; waits?: boolean } | null } | null;
};
/** The page's state (/api/state), as far as these rules read it. */
export type StateRead = { projects?: { id: number; own_words?: string; quick_check?: string }[]; tasks?: TaskRow[]; attempts?: TaskRow[]; restart?: { waiting?: Waiting | null } } | null;
/** What the page knows: `changed` is how many files the change has, undefined until it is read; `detailsShown` and `tab`
 *  say where the details stand. */
export type Known = { id: number; v: TaskRead; st: StateRead; changed: number | undefined; detailsShown: boolean; tab: Tab };

export type Action = "start" | "here" | "stop" | "retry" | "done" | "merge" | "combine" | "check" | "update" | "discard" | "carry" | "archive" | "unkeep" | "keep";
/** What each of them does (task/useTaskActions.ts). */
export type Actions = Record<Action, () => unknown>;
export type Show = Record<Action, boolean>;
export type ButtonWords = { label: string; title?: string; cls?: "primary" | "danger" };
export type NextStep = { key: Action; label: string; title?: string; quiet: boolean };
export type Offers = ReturnType<typeof standing> & {
  show: Show; words: ReturnType<typeof wordsOf>; buttons: Record<Action, ButtonWords>;
  /** The step for the head, or none. */
  next: NextStep | undefined;
  /** Done in its own workflow, and Finish is what is left. */
  toFinish: boolean;
  note: string; restart: string;
};

/** Whether "Run the check" has something to run, by the task's view. Of a task that changes several projects the check may
 *  be another project's: one that ran says so. */
export const hasCheck = (v: Pick<TaskRead, "check"> & { task: { also?: unknown[] | null }; project: { check_command?: string | null } }) => !!v.project.check_command || !!(v.task.also?.length && v.check);

// What a button does, said where it stands in the details and where it stands in the head.
const RETRY_TITLE = "Send the failed turn's prompt again: the agent resumes its conversation";
const CARRY_TITLE = "Start a task on one of your projects with what was said in this chat";
const KEEP_ONE_TITLE = "This attempt goes on as a task like any other, and the others are discarded; you are asked first";
export const CLOSE_TITLE = "It changed no file, so there is nothing to bring into your project. Its answer stays readable, and a message opens it again.";

/** Where the task stands now, which the rules below and what is drawn go by. */
function standing({ id, v, st }: Known) {
  const { task, project } = v;
  return {
    running: task.state === "working",
    ready: task.state === "idle",
    // It changes other projects too, and goes into all of them with one Finish.
    several: !!task.also?.length,
    failed: turnFailed(task),
    // Its place in the line for room moves with the other tasks', which the app's state follows and this task's view does
    // not: the view says whether it waits, the state how many are ahead now.
    line: lineOf(task) && (lineOf(taskIn(st, id)) ?? lineOf(task)),
    // Its place in the line of finished work moves with the other tasks' too.
    place: finishPlace(task) && (finishPlace(taskIn(st, id)) ?? finishPlace(task)),
    // A heavy command of its own that waits for the machine: the same, and nothing the person has to do.
    heavy: commandWaits(task) && (commandWaits(taskIn(st, id)) ?? commandWaits(task)),
    // The last turn was cut by a restart or a Stop: a follow-up goes on, and Finish, still offered, is not the first thing.
    cut: turnCut(task),
    // A quick chat: no project of the person's, so nothing to check, update or finish; it can become a task.
    chat: !!v.chat,
    // An item on a workflow of the person's own starts by moving it to a step (the bar above says how): its plain start
    // runs the agent on the item's text where it is, outside the workflow's steps, so it is offered as that and no more.
    // A held item starts nothing until it is let in.
    own: !!v.workflow && !v.workflow.builtin,
    // Who combines its work with newer work, where the item goes through several agents.
    combines: combinesOf(v),
    // Not while the person has two versions of a file to choose from, for which the conversation asks.
    toChoose: choiceWaits(task),
    archived: isArchived(task),
    // A plain folder Workroom keeps the history of: its buttons say what they do without git words.
    kept: !!project.history,
  };
}
type Standing = ReturnType<typeof standing>;

function shown({ v, changed }: Known, { running, ready, several, failed, line, place, chat, own }: Standing): Show {
  const { task, project, check } = v;
  // Nothing to finish while the branch holds no change. Until the diff is read, the buttons stay as they were.
  const unchanged = changed === 0;
  const show = {
    start: task.state === "new" && !own && !line, here: task.state === "new" && own && !v.workflow!.held && !line && !isResting(task) && !commandAwaited(v.workflow), stop: running, retry: failed,
    // It changed no file: ending it is offered in Finish's place.
    done: !chat && ready && !line && ["answer", "ended"].includes(moveOf(task).why),
    // One that waits in the line of finished work is finished already.
    merge: !chat && ready && !unchanged && !finishWaits({ finish_line: place }),
    // It left that line because newer work changed the same: this is what to do next, and Finish would meet it again.
    combine: !chat && finishClash({ ...task, line, finish_line: place }),
    check: !chat && hasCheck(v) && !!task.worktree && !isClosed(task) && check?.state !== "running",
    // While a turn runs, Update waits for it to end and happens then: no need to stop the agent or start a new task.
    update: !chat && !!task.worktree && (ready || running), discard: !running && !isClosed(task),
    carry: chat && task.state !== "new",
    // Archive only takes the task or quick chat out of the side column's list: offered whatever it is doing, a turn running too.
    archive: task.state !== "discarded" && !task.room && !task.lead_of,
    // A plain folder's kept work can be taken back out again.
    unkeep: !!project.history && !several && task.state === "merged" && !!task.merge_sha,
    // One of several attempts: the choice stands in Finish's place.
    keep: isOpenAttempt(task) && !isTrial(task) && !["new", "discarded"].includes(task.state),
  };
  // What only a task of its own can do is not offered for one of several attempts before it is kept, nor for one that
  // was not (the server's `not_an_attempt`).
  if (task.attempt) for (const key of ["retry", "done", "merge", "combine", "update"] as const) show[key] = false;
  return show;
}

/** What the buttons say that Review & finish has too. `updating` is Update's without when it happens. */
function wordsOf({ v: { task, project } }: Known, { running, several, kept }: Standing) {
  const updating = several ? "Bring in what is new" : kept ? "Bring in my newest files" : `Update from ${project.base_branch}`;
  return {
    updating,
    merge: lastPress(project, task, several),
    update: !running ? updating
      : task.update_after ? `${updating} waits for this turn` : `${updating} after this turn`,
    carry: "Make it a task",
    keep: "Keep this one",
  };
}

function buttonsOf({ v }: Known, now: Standing, show: Show, words: ReturnType<typeof wordsOf>): Record<Action, ButtonWords> {
  const { cut, toChoose, kept, several, archived } = now, base = v.project.base_branch, by = combiner(now.combines?.name);
  return {
    start: { cls: "primary", label: "Start the agent" },
    here: { label: "Run the agent here", title: "Run the agent of the step the item is in on the item's own text, where it is: the step's prompt is not given. To start the workflow's work, move the item to a step that starts its agent." },
    done: { label: CLOSE_WORDS, title: CLOSE_TITLE },
    combine: { cls: "primary", label: `Let ${by} combine them`, title: `Brings the newer work into the task, and ${now.combines?.name ?? "its agent"} brings the two together. Finish it again after that.` },
    keep: { label: words.keep, title: KEEP_ONE_TITLE },
    merge: { cls: cut || toChoose || show.combine ? undefined : "primary", label: words.merge, title: cut ? CUT_FINISH : kept && !several ? KEEP_TITLE : finishTitle(base, goesOnline(v.project, v.task), several) },
    retry: { cls: "primary", label: "Retry the turn", title: RETRY_TITLE },
    stop: { label: "Stop" },
    carry: { label: words.carry, title: CARRY_TITLE },
    check: { label: "Run the check", title: v.no_sandbox ? "Run the project's check command on this task's work now, as you: the sandbox is off" : "Run the project's check command on this task's work now, in a sandbox of its own" },
    update: { label: words.update, title: several ? `Gives the task what is new in each project it changes. Where both changed the same part of a file, ${by} brings the two together.`
      : kept ? `Gives the task your folder's newest files. Where you both changed the same part of a file, ${by} brings the two together.`
      : now.running ? `When this turn ends, brings what changed in this project's local ${base} branch since the task started into its work copy, before anything else goes to the agent. The turn is not stopped.`
      : `Brings what changed in this project's local ${base} branch since the task started into its work copy (in git words: merges ${base} into the task's branch), and checks if ${base} is behind its remote. Where both changed the same lines, ${by} is asked to resolve it.` },
    archive: now.chat
      ? { label: archived ? "Unarchive" : "Archive", title: archived ? "Put this chat back in the side column" : "Take this chat out of the side column and out of Needs you. Nothing else changes: what was said and its files stay, and a message to it brings it back." }
      : { label: archived ? "Unarchive" : "Archive", title: archived ? "Put this task back in its project's list in the side column" : "Take this task out of its project's list and out of Needs you. Nothing else changes: its work, branch and conversation stay, and a message to it brings it back." },
    unkeep: { label: "Undo keeping", title: "Take this task's work back out of your folder" },
    discard: { cls: "danger", label: "Discard", title: "Give this task up: its work copy is removed; its work stays in the project, on its branch." },
  };
}

// The button that takes the task further is in the details, and Finish and Make it a task under Changes too. Out of
// sight (a narrow page, a page beside, hidden by the person, another tab), it stands in the head, or on a phone on the
// line under it, with its words. Not while the task goes on by itself, nor where the page says already what comes next.
function nextOf({ id, v, st, changed, detailsShown, tab }: Known, now: Standing, show: Show, buttons: Record<Action, ButtonWords>): NextStep | undefined {
  const { task } = v;
  const step = (["start", "keep", "retry", "merge", "carry"] as const).find((k) => show[k]);
  const inPanel = detailsShown && (tab === "session" || (tab === "changes" && (step === "merge" || step === "carry")));
  const goesOn = now.running || !!now.line || !!now.place || isResting(task) || !!v.account_stop;
  // The bar of a workflow of the person's own says it, but for a turn that failed after the workflow's end.
  const inBar = now.own && !(step === "retry" && v.workflow!.step?.final);
  // The card of an agent that is off says how it takes a turn again; the one of the quick check it made has its Finish.
  const inProject = st?.projects?.find((p) => p.id === task.project_id), ownWords = ownWordsOf(inProject);
  const inCard = step === "merge" ? ownWords?.task === id && !ownWordsUsed(inProject, ownWords, true) : step !== "carry" && !!v.agent_off;
  // Whether there is anything to finish is known once the change is read.
  if (!step || inPanel || goesOn || now.toChoose || inBar || inCard || (step === "merge" && changed === undefined)) return undefined;
  return { key: step, label: buttons[step].label, title: step === "start" ? "Start the agent on this task's text" : buttons[step].title,
    quiet: step === "carry" || step === "keep" || (step === "merge" && (!!now.cut || show.combine)) };
}

/** The line under the title, and the one of a restart. */
function underTitle({ id, v: { task, project }, st }: Known, { toChoose, cut, running, chat, line, place, kept, several }: Standing, toFinish: boolean) {
  const left = !goesFirst(task);
  const note = toChoose ? choiceWords(task) : isResting(task) ? restWhy(task)
    : turnFailed(task) && left ? failWords(task.last_turn) : cut && left ? cutWords(task) : toFinish && left && !hasAnswer(task) ? finishWords({ ...task, chat, line, finish_line: place }, project.base_branch, kept && !several) : task.note && !["finished", "merged"].includes(task.note) ? task.note : "";
  // A restart that waits may cut it; else, for a turn that goes on with one a restart cut, how often that was.
  const restart = mayBeCut(st?.restart?.waiting, id, restEnds)
    || (running && task.last_turn?.state === "interrupted" && task.last_turn.outcome ? `${task.last_turn.outcome}.` : "");
  return { note: line ? "" : note, restart };
}

export function offersOf(known: Known): Offers {
  const now = standing(known), show = shown(known, now), words = wordsOf(known, now), buttons = buttonsOf(known, now, show, words);
  // Its own workflow ended in a final step with the work not merged: Finish is what is left, and the page says so.
  const toFinish = finishLeft({ ...known.v.task, chat: now.chat, line: now.line, finish_line: now.place }) && !now.failed && !now.place && !now.toChoose;
  return { ...now, show, words, buttons, next: nextOf(known, now, show, buttons), toFinish, ...underTitle(known, now, toFinish) };
}
