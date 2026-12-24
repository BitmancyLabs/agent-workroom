import { useSyncExternalStore } from "react";
import { getRoute } from "./route";

// What the program says back, for any part of the page to say: one short line in the strip at the bottom of the window,
// which shell/toast.tsx draws and times. A note is about the view it was said in: going to another view puts it away,
// however soon the person goes, unless the action that said it moves the page there itself and says so (`carry`:
// Discard, then the Overview). An answer that comes after the person left the view the action was taken in (`act` says
// where: `from`) is about that view: a note of it is not shown on another, a refusal is. A note put away (gone by its
// time, closed, left behind) stays away.
//
// A note that says something is under way ("The agent is starting in its sandbox.") is a progress note: it goes as a
// note does, and also as soon as what it reports is over (`settle`).
type ToastAction = { label: string; run: () => void } | null;
// `where`: the view it was said in, which it is about (`carry` makes it the next one, as the route names it).
export type Shown = { n: number; text: string; bad: boolean; action: ToastAction; at: number; progress: boolean; stays: boolean; gone: boolean; where: string };
export let shown: Shown | null = null;
let n = 0;
const fns = new Set<() => void>();
const say = (next: Shown) => { shown = next; for (const fn of fns) fn(); return next.n; };
export const whereOf = (r: ReturnType<typeof getRoute>) => (r.view === "task" ? `task-${r.task}` : r.view);
/** The view the page shows now, as a note names the one it is about. */
export const whereNow = () => whereOf(getRoute());
/** Show a note, or a refusal with `bad`. Its number is returned. `from`: the view the action that said it was taken
 *  in, when that may not be the one shown now; a note about a view left is kept from the one shown. */
export function toast(text: string, bad = false, action: ToastAction = null, from?: string): number {
  const where = whereNow();
  if (!bad && from !== undefined && from !== where) return ++n;
  return say({ n: ++n, text, bad, action, at: Date.now(), progress: false, stays: false, gone: false, where });
}
/** Show a progress note: what is under way. Its number is what `settle` takes. One that `stays` is there until then. */
export function progress(text: string, stays = false): number {
  return say({ n: ++n, text, bad: false, action: null, at: Date.now(), progress: true, stays, gone: false, where: whereNow() });
}
/** The note shown now is about the view the page goes to next, `to` (as the address names it), by the action that said
 *  it (Discard, then the Overview): it stays there. Called just before that action moves the page. */
export function carry(to: string) {
  if (shown) shown.where = /^task-\d+$/.test(to) ? to : to.split(/[/?]/)[0];
}
/** The note shown is put away: it does not come back when the strip is drawn again. */
export function putAway(el: HTMLElement) {
  el.hidden = true;
  if (shown && !shown.gone) say({ ...shown, gone: true });
}
/** What progress note `id` reported is over: it goes, if it is still the one shown. */
export function settle(id: number) {
  if (shown && shown.n === id && shown.progress && !shown.gone) say({ ...shown, gone: true });
}
/** The note shown, for the strip that draws it. */
export const useShown = () => useSyncExternalStore((fn) => { fns.add(fn); return () => fns.delete(fn); }, () => shown);
