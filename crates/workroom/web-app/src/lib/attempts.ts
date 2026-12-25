// One task given to two or three agents: a list has one row for all attempts at it, which the server makes
// (engine/attempts_row.rs). That row is in the state's `tasks`, with the number of the attempt that needs the person
// most, how all of them stand (`try`) and the attempts by number and state (`attempts`). Each attempt whole, as a task
// is, is in the state's own list `attempts`: for what is about one of them, such as a question it asks. After the choice
// the one that was kept is a task like any other, and the others say so where discarded tasks show (`attempt`).
/* eslint-disable @typescript-eslint/no-explicit-any */

export type Attempt = { task: number; n: number; state: string; stands: string; says: string; waits: string; name?: string | null };
/** Which attempt a task is: `state` is `open` while the choice is, then `kept` or `none`. */
export type AttemptOf = { try: number; n: number; of: number; state: string; kept: number; kept_n: number | null; words: string; page: string;
  /** It only tries a suggestion for an agent ("Try it first"), so it is never kept; and what it is called then, "With the note". */
  trial?: boolean; name?: string | null;
  /** Who does it is hidden until the person has chosen. Its row in the state has it all the same; no list shows it. */
  hidden?: boolean };

export const attemptOf = (t: any): AttemptOf | null => t?.attempt ?? null;
export const attemptsOf = (t: any): Attempt[] => t?.attempts ?? [];
/** How all attempts of a row stand, such as "3 attempts: 1 working, 2 done"; empty for any other task. */
export const tryWords = (t: any): string => t?.try?.words ?? "";
/** Where the row or card of a task leads: to its own page, and for several attempts at one task to the page that has them
 *  beside each other (pages/Attempts.tsx), at the address the server gives it. */
export const placeOfRow = (t: any): string => t?.try?.page ?? `task-${t.id}`;
/** The one row of a piece of work, by the work's own number; none once the choice is made. */
export const workOf = (st: any, id: number): any => st?.tasks?.find((t: any) => t.try?.id === id);
/** Nothing of the attempts goes on any more: the person can choose. */
export const canChoose = (t: any): boolean => !!t?.try?.choose;
/** One of the attempts of a row works, also where another one has the row. */
export const anyWorks = (t: any): boolean => !!t?.try?.works;
/** One attempt of several whose choice is open. */
export const isOpenAttempt = (t: any): boolean => attemptOf(t)?.state === "open";
/** An attempt, or the one row of several, of which it is hidden who does it until the person has chosen. */
export const isHidden = (t: any): boolean => !!t?.hidden || !!attemptOf(t)?.hidden;
/** What stands in the place of an agent, a model or a use that is hidden. */
export const SHOWN_LATER = "Shown after you choose";
/** An attempt on the page of its work, where one is shown at a time that one. */
export const placeOfAttempt = (t: any): string => (attemptOf(t) ? `${attemptOf(t)!.page}?attempt=${attemptOf(t)!.n}` : placeOfRow(t));
/** One of the two of a trial: none of them is ever kept. */
export const isTrial = (t: any): boolean => !!attemptOf(t)?.trial;
/** What an attempt is called: "Attempt 2", or in a trial "With the note". `inside`: in the middle of a sentence. */
export const attemptName = (a: { n: number; name?: string | null }, inside = false): string =>
  a.name ? (inside ? `“${a.name}”` : a.name) : `${inside ? "attempt" : "Attempt"} ${a.n}`;
/** The start of an attempt was refused, by a budget for example, and nothing goes on by itself. Of no other task the
 *  server says that it is the person's before it has begun. */
export const couldNotStart = (t: any): boolean => t?.state === "new" && t.move?.who === "you" && t.move.why === "not_started";

/** An attempt that can be started: one that was, and waits in line for room, begins by itself. */
export const canStart = (a: { state: string; says: string }): boolean => a.state === "new" && a.says !== "waiting";

/** A task by its number, also an attempt that has no row of its own. */
export const taskIn = (st: any, id: number): any =>
  st?.attempts?.find((t: any) => t.id === id) ?? st?.tasks?.find((t: any) => t.id === id);
/** The attempt by its number while it is hidden who does it. One that was discarded by itself is in no list any more: for
 *  it the row of its work, which still names it. None for any other task. */
export const hiddenIn = (st: any, id: number): any => {
  const t = taskIn(st, id);
  return isHidden(t) ? t : st?.tasks?.find((r: any) => r.hidden && attemptsOf(r).some((a) => a.task === id));
};
/** What a task is called where one line has to say which it is. */
export const titleIn = (st: any, id: number): string => {
  const t = taskIn(st, id), a = attemptOf(t);
  return t ? `${t.title}${a ? ` (${a.name ? a.name.charAt(0).toLowerCase() + a.name.slice(1) : `attempt ${a.n} of ${a.of}`})` : ""}` : "";
};
/** Whose doing and since when "Running now" says: for the row of several attempts, the first that works. */
export const atWork = (st: any, t: any): any => {
  const one = anyWorks(t) && attemptsOf(t).find((a) => a.says === "working");
  return one ? taskIn(st, one.task) ?? t : t;
};
/** `tasks` as a list shows them: for an attempt the row of its piece of work, once. */
export function rowsFor(st: any, tasks: any[]): any[] {
  const rows = tasks.map((t) => (isOpenAttempt(t) ? st?.tasks?.find((x: any) => x.try?.id === t.attempt.try) ?? t : t));
  return rows.filter((t, i) => rows.indexOf(t) === i);
}
