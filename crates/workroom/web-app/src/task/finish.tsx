// Finish, wherever the page offers it (Review & finish, the task's buttons, Needs you, a board card's panel): the
// merge of the task's branch into its project's base branch, asked first in the page's own confirm, naming the branch,
// the commit, the base branch and how many commits and files it brings. And the words for an item whose own workflow
// has ended in a final step with its work not merged yet: Finish is what is left, and it is the person's.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useCallback, useRef, useState, type ReactNode } from "react";
import { GitMerge } from "lucide-react";
import { useConfirm } from "@/components/workbench/confirm";
import { AlertDialog, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle } from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { Pill } from "@/components/app/pill";
import { act, api, type ApiError } from "../lib/api";
import { toast } from "../lib/toast";
import { doneNothingLeft, finishLeft, lineOf, plural, short } from "../lib/words";
import { StatePill } from "./pills";

// What the confirm says a Finish does, from the task's diff: the branch at the commit read, into the base branch.
export function finishAsk(diff: any, base: string): { title: string; body: string; yes: string } {
  const files = diff?.files?.length ?? 0;
  // A plain folder Workroom keeps the history of: said without git, to someone who need not know it is there.
  if (diff?.kept) {
    return {
      title: "Keep this task's work?",
      body: `The agent's work as you read it goes into your folder: ${plural(files, "file")} changed. Files you changed meanwhile stay as you left them.`
        + (diff?.after_finish ? ` Then Workroom runs this project's command for after Finish in your folder, outside the sandbox: ${diff.after_finish}` : ""),
      yes: "Keep the work",
    };
  }
  const commits = typeof diff?.commits === "number" ? `${plural(diff.commits, "commit")}, ` : "";
  return {
    title: `Add this task's work to ${base}?`,
    body: `The task's work as you read it (${diff?.branch || "its branch"} at ${short(diff?.head).slice(0, 7)}) goes into ${base} in the project folder: ${plural(files, "file")} changed. `
      + `In git words: ${commits}a merge of the branch with a merge commit on ${base}. Workroom does not take it back; git can revert it.`
      // Edited in the work copy by hand since the agent's last turn: not in any commit, so not in the finish.
      + (diff?.uncommitted ? ` ${plural(diff.uncommitted, "file")} in its work copy ${diff.uncommitted === 1 ? "is" : "are"} not committed and ${diff.uncommitted === 1 ? "is" : "are"} not part of this: `
        + "send a follow-up first (the end of the agent's turn commits them), or they stay behind in the work copy." : "")
      // The project's own command after Finish runs once the work is in: named here, before anything happens.
      + (diff?.after_finish ? ` Then Workroom runs this project's command for after Finish in the project folder, outside the sandbox: ${diff.after_finish}` : ""),
    yes: `Add to ${base}`,
  };
}

/** Finish refused for newer work in the base on the same files (the answer's `api.combine`): what the page asks then,
 *  so that one press goes on, where the person was before told to find another button. */
export type Combine = { base: string; files: string[]; under_way: boolean; why?: string };
export function combineAsk({ base, files, under_way, why }: Combine): { title: string; body: string; yes: string } {
  // The project's command that writes some of these files did not work: that is why they are the agent's to combine.
  if (why) return { title: "Files a command writes were not written again", body: `${why} Nothing was added to ${base}. The agent can see to it; you finish when it is done.`, yes: "Let the agent see to it" };
  const some = files.slice(0, 4).map((f) => f.split("/").pop()).join(", ") + (files.length > 4 ? ` and ${files.length - 4} more` : "");
  const which = files.length ? ` (${some})` : "";
  return under_way ? {
    title: "The two versions are not combined yet",
    body: `The agent has not finished combining this task with the newer work in ${base}${which}. Nothing was added to ${base}. It can go on with it now; you finish when it is done.`,
    yes: "Let the agent go on",
  } : {
    title: `Newer work changed the same ${files.length === 1 ? "file" : "files"}`,
    body: `Since this task started, ${base} got other work that changed ${files.length === 1 ? "a file" : files.length ? `${files.length} files` : "files"} this task changed too${which}. Nothing was added to ${base}. `
      + "The agent can combine the two so that both are kept; you finish when it is done.",
    yes: "Let the agent combine them",
  };
}

type Pick = "mine" | "agent" | "both";
const PICKS: [Pick, string][] = [["mine", "Mine"], ["agent", "The agent's"], ["both", "Both"]];

// A plain folder where the person and the agent both changed files: which version of each to keep. Both, at first,
// loses nothing: theirs stays where it is and the agent's is saved beside it.
function useChooseVersions(): [ReactNode, (files: string[]) => Promise<Record<string, Pick> | null>] {
  const [files, setFiles] = useState<string[] | null>(null);
  const [picks, setPicks] = useState<Record<string, Pick>>({});
  const done = useRef<(p: Record<string, Pick> | null) => void>(() => undefined);
  const choose = useCallback((f: string[]) => new Promise<Record<string, Pick> | null>((r) => {
    done.current = r; setPicks(Object.fromEntries(f.map((x) => [x, "both" as Pick]))); setFiles(f);
  }), []);
  const end = (p: Record<string, Pick> | null) => { setFiles(null); done.current(p); };
  const dialog = (
    <AlertDialog open={files !== null} onOpenChange={(open: boolean) => { if (!open && files) end(null); }}>
      <AlertDialogContent id="choose-versions">
        <AlertDialogHeader>
          <AlertDialogTitle>You and the agent both changed {files?.length === 1 ? "this file" : "these files"}</AlertDialogTitle>
          <AlertDialogDescription>Choose which version to keep. Both keeps yours where it is and saves the agent's beside it.</AlertDialogDescription>
        </AlertDialogHeader>
        {files?.map((f) => (
          <div key={f} className="flex flex-wrap items-center justify-between gap-2" data-file={f}>
            <span className="min-w-0 truncate font-medium">{f}</span>
            <div role="group" aria-label={`Which version of ${f} to keep`} className="flex gap-1">
              {PICKS.map(([k, label]) => (
                <Button key={k} size="sm" variant={picks[f] === k ? "default" : "outline"} data-pick={k} aria-pressed={picks[f] === k}
                  onClick={() => setPicks((p) => ({ ...p, [f]: k }))}>{label}</Button>
              ))}
            </div>
          </div>
        ))}
        <AlertDialogFooter>
          <Button variant="outline" onClick={() => end(null)}>Not yet</Button>
          <Button onClick={() => end(picks)}>Keep the work</Button>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
  return [dialog, choose];
}

// The Finish of one task: `[dialog, finish]`; render the dialog, call `finish(id, base, head?)`. `head` is the commit
// the person read; without it the diff's own head is merged, as the confirm names it. True when merged.
export function useFinish(): [ReactNode, (id: number, base: string, head?: string | null) => Promise<boolean>] {
  const [dialog, confirm] = useConfirm();
  const [chooser, choose] = useChooseVersions();
  const finish = useCallback(async (id: number, base: string, head?: string | null) => {
    let diff: any;
    try { diff = await api("GET", `/api/tasks/${id}/diff`); } catch (e) { toast((e as Error).message, true); return false; }
    // What is named in the confirm is what is merged: the commit read, else the one the diff shows now.
    const at = head || diff?.head;
    if (!at) { toast("The task has no work to merge yet.", true); return false; }
    if (!(await confirm({ name: "task-finish", ...finishAsk({ ...diff, head: at }, base), no: "Not yet" }))) return false;
    const ok = diff?.kept ? "Kept in your folder." : `Added to ${base}.`;
    const merge = (choices?: Record<string, Pick>) => api("POST", `/api/tasks/${id}/merge`, { head: at, choices });
    // Both changed some files of a plain folder: the answer names them, and the person chooses before anything changes.
    const asked: { files?: string[]; combine?: Combine } = {};
    const merged = await act(() => merge().catch((e: ApiError) => {
      asked.files = e.api?.both_changed as string[] | undefined;
      asked.combine = e.api?.combine as Combine | undefined;
      if (asked.files || asked.combine) return null;
      throw e;
    }), null);
    if (merged) toast(ok);
    // The base has newer work on the same files: the agent combines the two in the task, when the person says so.
    if (asked.combine) {
      if (!(await confirm({ name: "task-combine", ...combineAsk(asked.combine), no: "Not now" }))) return false;
      const v: any = await act(() => api("POST", `/api/tasks/${id}/update`, {}), null);
      if (v) toast(v.task?.state === "working" ? "The agent is combining the two versions. Finish again when it is done."
        : lineOf(v.task) || v.task?.starts_after_restart ? "The agent combines the two versions when its turn comes. Finish again when it is done."
        : "The task has the newest version now. You can finish it.");
      return false;
    }
    if (merged || !asked.files) return !!merged;
    const picks = await choose(asked.files);
    return !!picks && !!(await act(() => merge(picks), ok));
  }, [confirm, choose]);
  return [<>{dialog}{chooser}</>, finish];
}

// The pill of a task's state, saying "done: finish to merge" for an item whose workflow ended with its work unmerged.
export function TaskStatePill({ task, id, base }: { task: any; id?: string; base?: string }) {
  if (lineOf(task)) return <StatePill id={id} task={task} />;
  if (!task.pending && finishLeft(task)) {
    return <span id={id} className="pill ok" data-finish-left title={`Its workflow ended in ${task.ended_in?.name || "a final step"}; Finish merges its work into ${base || "the base branch"}`}>done: finish to merge</span>;
  }
  if (!task.pending && doneNothingLeft(task)) {
    return <span id={id} className="pill" title={`Its workflow ended in ${task.ended_in?.name || "a final step"}; its branch has no change to merge`}>done in its workflow</span>;
  }
  return <StatePill id={id} task={task} />;
}

// The same on the board's cards and panel, beside the kit's state badges.
export function FinishBadge({ className }: { className?: string }) {
  return <Pill tone="green" icon={GitMerge} className={className} data-finish-left>Finish to merge</Pill>;
}
