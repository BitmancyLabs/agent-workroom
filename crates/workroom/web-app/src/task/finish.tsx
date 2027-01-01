// Finish, wherever the page offers it (Review & finish, the task's buttons, Needs you, a board card's panel): the
// merge of the task's branch into its project's base branch, asked first in the page's own confirm, naming the branch,
// the commit, the base branch and how many commits and files it brings. And the words for an item whose own workflow
// has ended in a final step with its work not merged yet: Finish is what is left, and it is the person's.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useCallback, type ReactNode } from "react";
import { GitMerge } from "lucide-react";
import { useConfirm } from "@/components/workbench/confirm";
import { Pill } from "@/components/app/pill";
import { act, api, type ApiError } from "../lib/api";
import { toast } from "../lib/toast";
import { isAside, isMakers } from "../lib/move";
import { readTask } from "../lib/queries";
import { capital, choiceWaits, combiner, finishBack, finishLeft, finishPlace, finishWaits, lineOf, plural, short, stageOf, turnFailed } from "../lib/words";
import { CLOSED } from "./done";
import { CLOSE_TITLE, hasCheck } from "./offers";
import { sentWords, useOnlineAsk, type Words } from "./onlineAsk";
import { StatePill } from "./pills";
import { partsOf } from "./Diff";
import { keepChoice, letAgentCombine, useChooseVersions, type Pick, type Versions } from "./versions";

const CLOSE_ASK = { title: "Close this task?", body: CLOSE_TITLE, yes: "Close it" };

// The project's own commands that run once the work is in, for the task and once for all that are finished together.
const commandsAfter = (diff: any, folder: string) =>
  (diff?.after_finish ? ` Then Workroom runs this project's command for after Finish in ${folder}, outside the sandbox: ${diff.after_finish}` : "")
  + (diff?.after_group ? `${diff.after_finish ? ". And once" : " Then, once"} for all that is finished together, it runs there: ${diff.after_group}` : "");

// In a project whose check waits for Finish: it runs first, and nothing goes in before it has passed.
const checkFirst = (diff: any) =>
  (diff?.check_first ? " First the project's full check runs on exactly this work, and the task waits in line for it. Once it has passed, the work goes in by itself; if it fails, nothing goes in." : "");

// Work whose check did not pass on it goes in all the same when the person says so: named before anything else. Where it
// failed on this version and can run again (`again`, set in `useFinish`), that way comes first. It says to finish once the
// check has passed, not that Finish waits. A check that fails while the question stands open refuses the Finish
// (`checked` in `useFinish`), and the next question names it.
// Before that, what its agent wrote and Workroom could not bring back (`left_behind`, the server's words): it is not in this.
const checkStands = (diff: any, whose = "The project's check", goes = "takes the work in") =>
  (!diff?.left_behind ? "" : `${diff.left_behind} Finish ${goes} without them. `) + (!diff?.not_passed ? "" : `${whose} ${diff.not_passed.words}${diff.not_passed.current ? " on this version" : ""}. ` + (diff.again
    ? `It can run again first: press “Run the check” in the task's details, and finish once it has passed. Only what that check finds counts. Or Finish ${goes} as it is, although its check failed. `
    : `Finish ${goes} all the same. `));

/** The projects a task's work goes into: how many files change in each, and where they go there. */
export const changesByProject = (diff: any, base: string): { name: string; count: number; where: string }[] =>
  [{ name: diff?.project ?? "", base, d: diff }, ...partsOf(diff).map((p) => ({ name: p.project, base: p.into, d: p }))]
    .map(({ name: n, base: b, d }) => ({ name: n, count: d?.files?.length ?? 0, where: d?.kept ? "its folder" : b }))
    .filter((x) => x.count > 0);

function finishSeveralAsk(diff: any, base: string): { title: string; body: string; yes: string } {
  const all = changesByProject(diff, base);
  const left = [diff, ...partsOf(diff)].reduce((n, d) => n + (d?.uncommitted ?? 0), 0);
  if (diff?.files && !all.length && !left) return CLOSE_ASK;
  // Work in the others alone: the task's own project under git still gets the commit that every finished task has there.
  const marked = !diff?.kept && all.length > 0 && !diff?.files?.length;
  const commands = [{ name: diff.project, d: diff }, ...partsOf(diff).map((p) => ({ name: p.project, d: p }))].filter(({ d }) => d?.after_finish || d?.after_group).map(({ name }) => name);
  return {
    title: all.length > 1 ? `Add this task's work to ${all.length} projects?` : `Add this task's work to ${all[0]?.name ?? diff.project}?`,
    body: checkStands(diff, "The check of this task's work") + `The task's work as you read it goes into ${all.map((x) => `${x.name} (${x.where}, ${plural(x.count, "file")})`).join(", ") || diff.project}. `
      + "Workroom tries all of it first: where one of them has newer work that doesn't fit, nothing goes in anywhere."
      + checkFirst(diff)
      + (marked ? ` No file of ${diff.project} changed: it gets a commit without files, which says that the task is finished.` : "")
      + (left ? ` ${plural(left, "file")} in the work copies ${left === 1 ? "is" : "are"} not committed and not part of this: send a follow-up first, or they stay behind.` : "")
      + (commands.length ? ` Then Workroom runs the commands for after Finish of ${commands.join(" and ")}, outside the sandbox.` : ""),
    yes: all.length > 1 ? "Add to all of them" : "Add the work",
  };
}

// What the confirm says a Finish does, from the task's diff: the branch at the commit read, into the base branch.
export function finishAsk(diff: any, base: string): { title: string; body: string; yes: string } {
  // Of several projects where only this one changed, the work goes where this one's does.
  if (partsOf(diff).length && !diff.online) return finishSeveralAsk(diff, base);
  const files = diff?.files?.length ?? 0;
  // Finish of a task that changed no file closes it: nothing goes into the project, and nothing waits in line.
  if (diff?.files && !files && !diff.uncommitted) return CLOSE_ASK;
  // A plain folder Workroom keeps the history of: said without git, to someone who need not know it is there.
  if (diff?.kept) {
    return {
      title: "Keep this task's work?",
      body: checkStands(diff) + `The agent's work as you read it goes into your folder: ${plural(files, "file")} changed. Files you changed meanwhile stay as you left them.`
        + checkFirst(diff) + commandsAfter(diff, "your folder"),
      yes: "Keep the work",
    };
  }
  const left = diff?.uncommitted ? ` ${plural(diff.uncommitted, "file")} in its work copy ${diff.uncommitted === 1 ? "is" : "are"} not committed and ${diff.uncommitted === 1 ? "is" : "are"} not part of this: `
    + "send a follow-up first (the end of the agent's turn commits them), or they stay behind in the work copy." : "";
  if (diff?.online) return onlineAsk(diff, left);
  const commits = typeof diff?.commits === "number" ? `${plural(diff.commits, "commit")}, ` : "";
  return {
    title: `Add this task's work to ${base}?`,
    body: checkStands(diff) + `The task's work as you read it (${diff?.branch || "its branch"} at ${short(diff?.head).slice(0, 7)}) goes into ${base} in the project folder: ${plural(files, "file")} changed. `
      + `In git words: ${commits}a merge of the branch with a merge commit on ${base}. Workroom does not take it back; git can revert it.`
      // Edited in the work copy by hand since the agent's last turn: not in any commit, so not in the finish.
      + left
      + checkFirst(diff)
      // The project's own command after Finish runs once the work is in: named here, before anything happens.
      + commandsAfter(diff, "the project folder"),
    yes: `Add to ${base}`,
  };
}

// The project's finished work goes online as a pull request: which repository and which change, before anything is sent.
// The title and the text of a new one stand under it, to be changed (onlineAsk.tsx).
function onlineAsk(diff: any, left: string): { title: string; body: string; yes: string } {
  const { repo, base, number, rules, url, held } = diff.online as { held?: string | null; repo: string; base: string; url?: string | null; number?: number | null; rules?: boolean };
  const change = `${plural(diff?.files?.length ?? 0, "file")} changed, as you read ${diff?.files?.length === 1 ? "it" : "them"} (${short(diff?.head).slice(0, 7)})`;
  // Who merges it: what they press is that person's yes to it (`engine/pull_rules.rs`).
  const then = (held ? ` It changes ${held}, which a person merges in this project.` : "") + (rules ? " GitHub merges it by itself once the rules of the repository are met, or at once where it has none. Your project folder stays as it is until then." : " Your project folder stays as it is until somebody merges it there.") + " Then the work comes into the project and this task is finished by itself.";
  return {
    title: number ? `Add this to pull request #${number}?` : `Send this task's work to ${repo}?`,
    body: checkStands(diff, undefined, "sends the work") + (number ? `What the task did goes to pull request #${number} on ${repo}: ${change}. Its title and text stay as they are${url ? `; you can change them there: ${url}` : ""}.`
      : `A pull request into ${base} is opened on ${repo}: ${change}. Whoever can read ${repo} can read it.`)
      + then + left + (diff.check_first ? " First the project's full check runs on exactly this work. Once it has passed, the work is sent by itself; if it fails, nothing is sent." : "")
      + (diff.after_finish || diff.after_group ? " The project's command for after Finish runs then, and not before." : ""),
    yes: number ? "Add to it" : "Open the pull request",
  };
}

/** Finish refused for newer work in the base on the same files (the answer's `api.combine`): what the page asks then,
 *  so that one press goes on, where the person was before told to find another button. */
export type Combine = { base: string; in?: string; files: string[]; under_way: boolean; why?: string; who?: string; by?: string | null };
export function combineAsk({ base: branch, in: other, files, under_way, why, who, by }: Combine): { title: string; body: string; yes: string } {
  // `in`: the project it is in, of a task that changes several. Nothing went into any of them, then.
  const base = other ? "any of its projects" : branch;
  // `by`: the agent that wrote the work, where the task goes through several.
  const agent = by || "The agent", it = combiner(by);
  // The project's command that writes some of these files did not work: that is why they are the agent's to combine.
  if (why) return { title: "Files a command writes were not written again", body: `${why} Nothing was added to ${base}. ${agent} can see to it; you finish when it is done.`, yes: `Let ${it} see to it` };
  const some = files.slice(0, 4).map((f) => f.split("/").pop()).join(", ") + (files.length > 4 ? ` and ${files.length - 4} more` : "");
  const which = files.length ? ` (${some})` : "";
  return under_way ? {
    title: "The two versions are not combined yet",
    body: `${agent} has not finished combining this task with the newer work in ${other ? `the project ${other}` : base}${which}. Nothing was added to ${base}. It can go on with it now; you finish when it is done.`,
    yes: `Let ${it} go on`,
  } : {
    title: `Newer work changed the same ${files.length === 1 ? "file" : "files"}`,
    // `who`: the server's sentence that names the other task, or the person, where that is known.
    body: `${other ? `In the project ${other}: ` : ""}${who || `${other ? "since" : "Since"} this task started, ${other ? "it" : base} got other work that changed ${files.length === 1 ? "a file" : files.length ? `${files.length} files` : "files"} this task changed too${which}`}. Nothing was added to ${base}. `
      + `${agent} can combine the two so that both are kept; you finish when it is done.`,
    yes: `Let ${it} combine them`,
  };
}

// Finish is offered by what is so of the item, also while something is at it that its badge says instead.
export function finishOffered({ task: t, permissions }: any): boolean {
  return finishLeft(t) && !permissions?.length && !lineOf(t) && !choiceWaits(t) && !finishWaits(t) && !finishBack(t) && !turnFailed(t) && !isMakers(t);
}

// After a choice that ends a workflow in a done step, go straight on to Finish's question when Finish is offered.
export async function finishNext(id: number, finish: (id: number, base: string) => Promise<boolean>): Promise<boolean> {
  let v: any;
  try { v = await readTask(id); } catch { return false; }
  if (!v || v.chat || v.task?.attempt || !finishOffered(v)) return false;
  return finish(id, v.project?.base_branch ?? "");
}

// The Finish of one task: `[dialog, finish]`; render the dialog, call `finish(id, base, head?)`. `head` is the commit
// the person read; without it the diff's own head is merged, as the confirm names it. True when it went in, or stands in
// the line of finished work and goes in by itself.
export function useFinish(): [ReactNode, (id: number, base: string, head?: string | null) => Promise<boolean>] {
  const [dialog, confirm] = useConfirm();
  const [chooser, choose] = useChooseVersions();
  const [online, askOnline] = useOnlineAsk();
  const finish = useCallback(async (id: number, base: string, head?: string | null) => {
    let diff: any;
    try {
      diff = await api("GET", `/api/tasks/${id}/diff`);
      if (diff?.not_passed?.current && diff.not_passed.state === "failed") diff.again = hasCheck(await api("GET", `/api/tasks/${id}`));
    } catch (e) { toast((e as Error).message, true); return false; }
    // It can't go in so: said at once, before anything is asked.
    if (diff?.online?.why) { toast(capital(diff.online.why), true); return false; }
    // What is named in the confirm is what is merged: the commit read, else the one the diff shows now.
    const at = head || diff?.head;
    if (!at) { toast("The task has no work to merge yet.", true); return false; }
    const ask = finishAsk({ ...diff, head: at }, base);
    // What a new pull request says is the person's to change, and what stands there is what is sent.
    let says: Words | null = null;
    if (diff?.online?.says && ask !== CLOSE_ASK) {
      says = await askOnline({ id, ...ask, says: diff.online.says });
      if (!says) return false;
    } else if (!(await confirm({ name: "task-finish", ...ask, no: "Not yet" }))) return false;
    const ok = partsOf(diff).length ? "Added to its projects." : diff?.kept ? "Kept in your folder." : `Added to ${base}.`;
    const merge = (choices?: Record<string, Pick>) => api("POST", `/api/tasks/${id}/merge`, { head: at, checked: diff?.checked, choices, online: diff?.online?.goes, says: says ?? undefined });
    // Some files have two versions: the answer names them, and the person chooses before anything changes.
    const asked: { versions?: Versions; combine?: Combine } = {};
    const merged = await act(() => merge().catch((e: ApiError) => {
      if (e.api?.versions) asked.versions = e.api as unknown as Versions;
      if (e.api?.combine) asked.combine = { ...(e.api.combine as Combine), who: e.api.who as string | undefined };
      if (asked.versions || asked.combine) return null;
      throw e;
    }), null);
    // Others are ahead, or its check still runs: it has its place, and nothing went in yet.
    // Or it was sent back at once (its check could not be started), or its agent combines it first: neither goes in by itself.
    const place = (done: any) => finishPlace(done)?.state ?? "";
    const said = (done: any) => place(done) === "left" ? toast(`${finishPlace(done)?.words}.`, true)
      : toast(done.closed ? CLOSED : done.in_line ? `${finishPlace(done)?.words ?? "In line to finish"}.${place(done) === "combines" ? "" : finishPlace(done)?.online ? ` ${finishPlace(done)?.why}.` : " It goes in by itself."}`
      : done.changed === false ? "Finished. There was nothing new to add." : ok);
    if (merged) { said(merged); sentWords(id); }
    // The base has newer work on the same files: the agent combines the two in the task, when the person says so.
    if (asked.combine) {
      if (await confirm({ name: "task-combine", ...combineAsk(asked.combine), no: "Not now" })) await letAgentCombine(id, asked.combine.by);
      return false;
    }
    if (merged || !asked.versions) return !!merged && place(merged) !== "left";
    const picks = await choose(asked.versions);
    if (picks === "agent" || picks === "look") await letAgentCombine(id, null, picks === "look");
    if (!picks || typeof picks === "string") return false;
    // Chosen for the task's own copy: the person looks at the result first, and finishes that.
    if (asked.versions.under_way) { await keepChoice(id, picks); return false; }
    const chosen = await act(() => merge(picks), null);
    if (chosen) said(chosen);
    return !!chosen && place(chosen) !== "left";
  }, [confirm, choose, askOnline]);
  return [<>{dialog}{chooser}{online}</>, finish];
}

// The pill of a task's state, saying "done: finish to merge" for an item whose workflow ended with its work unmerged.
export function TaskStatePill({ task, id, base, plain }: { task: any; id?: string; base?: string; plain?: boolean }) {
  const stage = stageOf(task);
  const where = task.ended_in?.name || "a final step";
  if (stage === "finish") {
    return <span id={id} className="pill ok" data-finish-left title={plain ? `Its workflow ended in ${where}; Keep the work puts it in your folder` : `Its workflow ended in ${where}; Finish merges its work into ${base || "the base branch"}`}>{plain ? "done: keep its work" : "done: finish to merge"}</span>;
  }
  if (stage === "ended") {
    return <span id={id} className="pill" title={plain ? `Its workflow ended in ${where}; it changed no file` : `Its workflow ended in ${where}; its branch has no change to merge`}>done in its workflow</span>;
  }
  return <StatePill id={id} task={task} />;
}

// The same on the board's cards and panel, beside the kit's state badges.
export function FinishBadge({ className, plain }: { className?: string; plain?: boolean }) {
  return <Pill tone="green" icon={GitMerge} className={className} data-finish-left>{plain ? "Keep the work" : "Finish to merge"}</Pill>;
}
