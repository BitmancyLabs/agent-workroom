import { go } from "./route";

// Opening a task, from any part of the page. The shell shows it (shell/Shell.tsx).

/** The tabs of a task's view. */
export type Tab = "session" | "changes" | "record" | "messages";

// A tab asked for along with a task (a Needs-you card opens a task on its Changes tab). It is for that task only, and
// only until the page goes somewhere else: a task opened later opens on its conversation.
export let want: { tab: Tab; n: number; id: number } | undefined;
let wantN = 0;
export function openTask(id: number, tab?: Tab) {
  want = tab ? { tab, n: ++wantN, id } : undefined;
  go(`task-${id}`);
}
/** The page went somewhere else: the tab asked for is forgotten. */
export function dropWant() { want = undefined; }
