// Where a task stands and how its check went, as the short pills its head, the details and the lists show.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { attemptOf, canChoose, couldNotStart, tryWords } from "../lib/attempts";
import { asideWords } from "../lib/putAside";
import { isAside, moveOf } from "../lib/move";
import { atRest, atRestWords, busyWords, CHAT_IDLE, CHECK_WORDS, checkWait, choiceWaits, choiceWords, failedWhy, finishBack, finishClosed, finishPlace, finishWaits, goesFirst, INTERRUPTED, STOPPED, isResting, lineOf, QUICK_WORDS, restWhy, restWords, saysFailed, stageOf, STATE_WORDS, turnCut, type TaskState, COMMAND_WAIT, finishCombined } from "../lib/words";

export function StatePill({ task, id }: { task: any; id?: string }) {
  if (isAside(task)) return <span id={id} className="pill">{asideWords(task)}</span>;
  if (task.pending > 0) return <span id={id} className="pill bad">needs your answer</span>;
  // On an attempt's own page the line under its title says it, as the way to the choice (AttemptLine.tsx).
  if (canChoose(task) && !attemptOf(task) && moveOf(task).who === "you") return <span id={id} className="pill warn" title={tryWords(task)}>you can choose now</span>;
  if (couldNotStart(task)) return <span id={id} className="pill bad" title={task.note}>could not start</span>;
  if (choiceWaits(task)) return <span id={id} className="pill warn" title={choiceWords(task)}>waits for your choice</span>;
  const line = lineOf(task), stage = stageOf(task);
  if (stage === "line") return <span id={id} className="pill info" title={line?.why}>{line?.words ?? "waits in line"}</span>;
  if (stage === "busy") return <span id={id} className="pill info">{busyWords(task)}</span>;
  // What goes on by itself is said in its own words below, and not where its finished work stands.
  const place = ["resting", "checking", "command", "running"].includes(stage) ? null : finishPlace(task);
  const failed = saysFailed(task);
  if (place && finishWaits(task)) return <span id={id} className={`pill ${stage === "yours" ? "warn" : "info"}`} title={place.why}>{place.words}</span>;
  if (place && finishCombined(task) && !failed) return <span id={id} className="pill ok" title={place.words}>combined: look at it</span>;
  if (place && finishClosed(task) && finishBack(task) && !failed) return <span id={id} className="pill warn" title={place.why}>{place.words}</span>;
  if (place && finishBack(task) && !failed) return <span id={id} className="pill warn" title={place.words}>left the line</span>;
  if (stage === "resting" && isResting(task)) return <span id={id} className="pill info" title={restWhy(task)}>{restWords(task)}</span>;
  if (stage === "checking") return <span id={id} className="pill info" title="Its workflow goes on by what this check says">{checkWait(task)}</span>;
  if (stage === "command") return <span id={id} className="pill info" title="Its workflow's command waits for its place on this machine, and starts by itself">{COMMAND_WAIT}</span>;
  if (failed) return <span id={id} className="pill bad" title={failedWhy(task.last_turn)}>turn failed</span>;
  if (stage === "held") return <span id={id} className="pill warn">waits to be let in</span>;
  // A turn the person stopped, or one a restart of Workroom cut, did not answer: it was cut off, and says so, but where
  // the task waits for the items it made.
  const cut = goesFirst(task) ? null : turnCut(task);
  // At rest: whose move it is, as the server says; "ready for you" only where it is the person's.
  const [word, cls] = cut === "stopped" ? STOPPED
    : stage === "chat" && !cut ? CHAT_IDLE
    : stage !== "yours" && atRest(task) ? [atRestWords(task), ""]
    : cut === "interrupted" ? INTERRUPTED
    : stage === "maker" ? ["waiting for someone else", ""]
    : stage === "answer" ? ["answer ready to read", "info"]
    : STATE_WORDS[task.state as TaskState] ?? [task.state, ""];
  return <span id={id} className={`pill ${cls} ${task.state === "working" ? "live" : ""}`}>{word}</span>;
}
/** What only the quick check has said of a task's work: the server sends it where no check has looked at that work, and
 *  its title says when the check does. It is never green, whatever it found. */
export function QuickPill({ q }: { q: any }) {
  if (!q) return null;
  const [text, cls] = QUICK_WORDS[q.state] ?? ["quick check", ""];
  return <span className={`pill quick ${q.current ? cls : ""}`} title={q.words}>{q.current ? text : `${text} (earlier work)`}</span>;
}
/** `finished`: the task is, and what it made was put together with newer work at Finish. That its check ran before
 *  that is as it should be, and no news to act on. */
export function CheckPill({ c, title, waits, finished }: { c: any; title?: string; waits?: boolean; finished?: boolean }) {
  if (!c) return null;
  if (waits && c.state === "running") return <span className="pill info" title={title}>check waits for room</span>;
  const [text, cls] = CHECK_WORDS[c.state] ?? [`check: ${c.state}`, ""];
  if (finished && !c.current && c.state !== "running") return <span className={`pill ${cls}`} title={title ?? "on the work as it was before Finish"}>{`${text} (before Finish)`}</span>;
  return <span className={`pill ${c.current || c.state === "running" ? cls : ""}`} title={title ?? (c.current ? "on the commit the task is at" : "on an earlier commit")}>{c.current || c.state === "running" ? text : `${text} (earlier commit)`}</span>;
}
