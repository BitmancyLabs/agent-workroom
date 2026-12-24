import { go, useNav } from "./route";

// Opening a task, from any part of the page. The shell shows it (shell/Shell.tsx).

/** The tabs of a task's view. */
export type Tab = "session" | "changes" | "record" | "messages";

/** A place in a task's conversation: the event it is (0: the task's own text), and the words that were looked for there. */
export type Place = { entry: number; words: string };

// A tab asked for along with a task (a Needs-you card opens a task on its Changes tab), or a place in its conversation
// (Ctrl K found words there). It is for that task only, and only until the page goes somewhere else: a task opened
// later opens on the end of its conversation.
export type Want = { tab: Tab; n: number; id: number; place?: Place };
export let want: Want | undefined;
let wantN = 0;
/** `to`: what goes there, the page itself when it is not said (`useOpenTask`; lib/beside.ts opens one beside). */
export function openTask(id: number, tab?: Tab, to: (where: string) => void = go) {
  want = tab ? { tab, n: ++wantN, id } : undefined;
  to(`task-${id}`);
}
/** `openTask` for a part that may be drawn in the page beside a task: the task opens in the same place. */
export function useOpenTask() {
  const nav = useNav();
  return (id: number, tab?: Tab) => openTask(id, tab, nav.go);
}
/** Opens the task's conversation at a place in it, which is shown for a moment. */
export function openPlace(id: number, place: Place, to: (where: string) => void = go) {
  want = { tab: "session", n: ++wantN, id, place };
  to(`task-${id}`);
}
/** The page went somewhere else: what was asked for is forgotten. */
export function dropWant() { want = undefined; }
