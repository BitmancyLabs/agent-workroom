// Under the head of a task that is one of several attempts at the same work: which it is, and the others by number and
// state, one press away. After the choice: which one was kept. How all attempts stand is said on their row in every list.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { attemptName, attemptOf, attemptsOf, canChoose } from "../lib/attempts";
import { useNav } from "../lib/route";

const LINK = "link min-h-8 rounded px-1 text-left hover:underline focus-visible:outline-2 focus-visible:outline-ring";

/** `st`: the page's state, which knows of the other attempts as they change; the task's own view is read on its events. */
export function AttemptLine({ task, st }: { task: any; st: any }) {
  const { go } = useNav();
  const at = attemptOf(task);
  if (!at) return null;
  if (at.state !== "open") {
    return <div id="t-attempts" className="flex flex-wrap items-center gap-x-2 text-xs text-muted-foreground">
      <span>{at.words}</span>
      {at.kept ? <button type="button" className={LINK} data-attempt={at.kept_n ?? ""} data-task={at.kept} onClick={() => go(`task-${at.kept}`)}>Open the kept one</button> : null}
      {at.trial ? <button type="button" className={LINK} onClick={() => go(at.page)}>See the two beside each other</button> : null}
    </div>;
  }
  const row = st?.tasks?.find((t: any) => t.try?.id === at.try) ?? task;
  return (
    <div id="t-attempts" className="flex flex-wrap items-center gap-x-2 text-xs text-muted-foreground">
      <span className="font-semibold text-foreground">{at.words}</span>
      {attemptsOf(row).filter((a) => a.task !== task.id).map((a) => (
        <button key={a.task} type="button" className={LINK} data-attempt={a.n} data-task={a.task} title={a.waits || undefined} onClick={() => go(`task-${a.task}`)}>
          {`${attemptName(a)}: ${a.says}`}</button>
      ))}
      <button id="t-choose" type="button" className={`${LINK} font-semibold ${canChoose(row) ? "text-wb-s-amber" : "text-foreground"}`} onClick={() => go(at.page)}>
        {canChoose(row) ? "You can choose now" : "See them beside each other"}</button>
    </div>
  );
}

/** In the place of an open attempt's reply box: it takes no message before it is kept, and one of a trial never does. */
export function WriteOnceKept({ page, trial }: { page: string; trial?: boolean }) {
  const { go } = useNav();
  return <p id="once-kept" className="m-0 py-2 text-sm text-muted-foreground">{trial ? "It only tries a suggestion, so it takes no messages." : "You can write to it once you have kept it."}{" "}
    <button type="button" className={`${LINK} font-medium text-foreground`} onClick={() => go(page)}>See all attempts</button></p>;
}
