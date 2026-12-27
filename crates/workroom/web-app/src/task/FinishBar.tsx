// The bar of Review & finish: what finishing does, on which commit, and the buttons for it. Its words differ for code
// (branches and commits), for a plain folder Workroom keeps the history of (neither), and for a quick chat (nothing to finish).
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState, type ReactNode } from "react";
import { isOpenAttempt, isTrial } from "../lib/attempts";
import { capital, CUT_FINISH, goesOnline, personMerges, short } from "../lib/words";
import { PutInProject } from "./ChatFiles";
import { ClashingFiles, useClashes } from "./ClashCount";
import { filesWord, type Size } from "./Diff";
import { changesByProject } from "./finish";
import { HandOn } from "./HandOn";

/** What the task offers now, by the name of the action: is it shown, its words, and what it does. */
export type Offered = { show: Record<string, boolean>; words: Record<string, string>; actions: Record<string, () => unknown> };

export function FinishBar({ id, v, diff, diffError, size, looked, cut, offered }: {
  id: number; v: any; diff: any; diffError: Error | null; size: Size; looked: string | null; cut: boolean; offered: Offered;
}) {
  const { show, words } = offered;
  const clashes = useClashes(v);
  if (v.chat) return <ChatBar id={id} diff={diff} offered={offered} />;
  // A plain folder Workroom keeps the history of: said without branches, commits or merges.
  const kept = !!v.project.history;
  const several: any[] = v.task.also ?? [];
  const online = goesOnline(v.project, v.task);
  const head = short(looked ?? "").slice(0, 7);
  // One of several attempts: the choice stands where Finish does for any other task.
  if (isOpenAttempt(v.task)) return (
    <div className="box finish-bar">
      <div className="fb-text">
        <div>{isTrial(v.task) ? "This only tries a suggestion. Nothing of it goes into your project." : `This is one of several attempts. Keep it, and you can ${kept ? "put its work into your folder" : "finish it"} then.`}</div>
        <div id="diff-head" className="small dim">{headLine(diff, diffError, () => `${filesWord(size.files)} changed`, "It has not begun yet.")}</div>
      </div>
      {isTrial(v.task) ? null : <div className="row"><ActionButton name="keep" offered={offered}>{words.keep}</ActionButton></div>}
    </div>
  );
  return (
    <div className="box finish-bar">
      <div className="fb-text">
        {cut && show.merge ? <div id="fin-cut" className="warn-text">{CUT_FINISH}</div> : null}
        {diff?.online?.why ? <div id="fin-not-online" className="warn-text">{capital(diff.online.why)}</div>
          : several.length && !online ? <SeveralWords diff={diff} diffError={diffError} size={size} words={words} branch={v.project.base_branch} />
          : kept ? <FolderWords diff={diff} diffError={diffError} size={size} words={words} />
          : <CodeWords diff={diff} diffError={diffError} size={size} words={words} branch={v.project.base_branch} online={online} />}
        {show.merge && personMerges(diff) ? <div id="fin-person-merges" className="small wrap-anywhere">{personMerges(diff)}</div> : null}
        <ClashingFiles id="fin-clashes" clashes={clashes} project={v.project} several={several.length > 0} className="small" />
      </div>
      <div className="row">
        <ActionButton name="update" offered={offered}>{words.update}</ActionButton>
        <ActionButton name="merge" main={!cut} offered={offered}>{head && show.merge && !kept && !several.length ? `Finish ${head}` : words.merge}</ActionButton>
      </div>
      {/* Where Finish itself opens the pull request, there is nothing to hand on. */}
      {online ? null : <HandOn id={id} task={v.task} />}
    </div>
  );
}

/** The files that are there now, without the ones the work took away. */
export const stillThere = (diff: any): string[] => (diff?.files ?? []).filter((f: any) => f.status !== "D").map((f: any) => f.path);

function ChatBar({ id, diff, offered }: { id: number; diff: any; offered: Offered }) {
  const [putting, setPutting] = useState(false);
  const files = stillThere(diff);
  return (
    <div className="box finish-bar">
      <div className="fb-text"><div>The files this chat's agent made. Open one below and save it, or put them into a project's folder. To have an agent go on with them in a project, make the chat a task.</div></div>
      <div className="row"><ActionButton name="carry" offered={offered}>{offered.words.carry}</ActionButton>
        {files.length ? <button id="chat-put" className="primary" type="button" onClick={() => setPutting(true)}>Put in a project…</button> : null}</div>
      {putting ? <PutInProject of={{ task: id }} org="" at={diff.head} files={files} onClose={() => setPutting(false)} /> : null}
    </div>
  );
}

function ActionButton({ name, main = false, offered, children }: { name: string; main?: boolean; offered: Offered; children: ReactNode }) {
  return <button id={`fin-${name}`} className={main ? "primary" : undefined} type="button" hidden={!offered.show[name]} onClick={() => void offered.actions[name]()}>{children}</button>;
}

type WordsOf = { diff: any; diffError: Error | null; size: Size; words: Record<string, string> };

function FolderWords({ diff, diffError, size, words }: WordsOf) {
  return (
    <>
      <div>Keeping takes <b>the version you read</b>.</div>
      <div id="fin-what" className="small dim">
        <div><b>{words.update}</b>: gives the task your folder's newest files.</div>
        <div><b>{words.merge}</b>: puts the agent's work into your folder. Files you changed meanwhile stay as you left them.</div>
      </div>
      <div id="diff-head" className="small dim">{headLine(diff, diffError, () => `${filesWord(size.files)} changed`, "The task has not started yet.")}</div>
    </>
  );
}

/** Of a task that changes several projects: what it changes in each, and that it goes in whole or not at all. */
function SeveralWords({ diff, diffError, size, words, branch }: WordsOf & { branch: string }) {
  const all = diff ? changesByProject(diff, branch) : [];
  return (
    <>
      <div>Finishing takes <b>the version you read</b>, in every project this task changes.</div>
      <div id="fin-what" className="small dim">
        <div><b>{words.update}</b>: gives the task what is new in each of them.</div>
        <div><b>{words.merge}</b>: puts the work into each of them. Nothing goes in unless all of it fits.</div>
      </div>
      <div id="diff-head" className="small dim">{headLine(diff, diffError, () => `${filesWord(size.files)} changed: ${all.map((x) => `${x.count} in ${x.name}`).join(", ")}`, "The task has not started yet.")}</div>
    </>
  );
}

function CodeWords({ diff, diffError, size, words, branch, online }: WordsOf & { branch: string; online: boolean }) {
  return (
    <>
      <div>Finishing takes <b>the version you read</b> (its commit), not whatever comes after it.</div>
      <div id="fin-what" className="small dim">
        <div><b>{words.update}</b>{`: brings what changed in ${branch} since this task started into the task's work copy. Your project folder is not changed.`}</div>
        <div><b>Finish</b>{online ? ": sends the task's work online as a pull request. Your project folder stays as it is until it is merged there; then the task is done." : `: puts the task's work into ${branch} in your project folder (a git merge), and the task is done.`}</div>
      </div>
      <div id="diff-head" className="mono small dim">{headLine(diff, diffError,
        () => `${diff.branch} @ ${short(diff.head).slice(0, 7)} → ${baseNow(diff, branch)} · ${filesWord(size.files)} +${size.add} −${size.del}`,
        "The task has no worktree yet.")}</div>
    </>
  );
}

/** What is said of the change read here: why it can't be read, nothing while it is on its way, or the change itself
 *  when the task has one. */
function headLine(diff: any, error: Error | null, change: () => string, none: string): string {
  if (error) return error.message;
  if (!diff) return "";
  return diff.head ? change() : none;
}

/** Where a finish puts the work: the base branch as it is now. When it has moved on since the task started, the
 *  commit the task started from is said too, since the change shown is against that one. */
function baseNow(diff: { base?: string; base_tip?: string }, branch: string): string {
  const from = short(diff.base ?? "").slice(0, 7);
  const tip = short(diff.base_tip ?? "").slice(0, 7);
  return tip && diff.base_tip !== diff.base ? `${branch} @ ${tip}, where it is now (the task started from ${from})` : `${branch} @ ${from}`;
}
