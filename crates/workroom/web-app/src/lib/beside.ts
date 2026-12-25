// Opening another page beside the open task, from any part of the page: `openBeside("board")`, or any other address the
// page has (`place(…)` in route.ts makes one). shell/Beside.tsx draws it; docs/architecture.md says how a page uses it.
import { along, dropBeside, getBeside, getRoute, go, setBeside } from "./route";

// The keyboard goes along: into the page as it opens or comes back, and back to where the person was when it goes.
let from: Element | null = null;
let focusNext = false;
/** Whether the person has just moved the page beside, so what shows now takes the keyboard. Said once. */
export function takeFocus() { const was = focusNext; focusNext = false; return was; }
const within = () => !!document.getElementById("beside")?.contains(document.activeElement);

/** Opens the page at `where` beside the open task. With no task open, it goes there. A page of the same kind that was
 *  put aside comes back as it was left, when only the page is asked for and no place in it. */
export function openBeside(where: string) {
  if (!within()) from = document.activeElement;
  focusNext = true;
  const now = getBeside();
  if (now?.aside && (now.where === where || now.route.view === where)) return bringBack();
  const to = along(where, now?.route);
  if (!setBeside(to)) { focusNext = false; go(to); }
}
/** Puts it aside: it stays as it is, out of sight, and a button above the reply box brings it back. */
export function putAside() {
  const now = getBeside();
  if (!now || now.aside) return;
  focusNext = within();
  setBeside(now.where, true);
}
export function bringBack() {
  const now = getBeside();
  if (!now?.aside) return;
  focusNext = true;
  setBeside(now.where);
}
export function closeBeside() {
  const back = within() || document.activeElement?.id === "t-aside-close";
  dropBeside();
  if (!back) return;
  window.addEventListener("hashchange", () => setTimeout(() => {
    const el = from instanceof HTMLElement && from !== document.body && from.isConnected && from.checkVisibility() ? from : document.getElementById("t-panel");
    el?.focus({ preventScroll: true });
  }), { once: true });
}
/** A click that asks for "beside" and not "there": with Ctrl held (Cmd on a Mac). */
export const asksBeside = (e: { ctrlKey: boolean; metaKey: boolean }) => e.ctrlKey || e.metaKey;
/** Where a click on a row leads: there, or beside the open task when the click asks for that. */
export function goOrBeside(e: { ctrlKey: boolean; metaKey: boolean }, where: string) {
  if (asksBeside(e) && getRoute().view === "task") openBeside(where); else go(along(where));
}
