// The keyboard in the page's own windows (lib/overlay.ts: New task, Settings, "Before you start", setup, ...), for all of
// them in one place. While one is open, what lies behind it is `inert`: no key, pointer or screen reader gets there. The
// focus goes into a window that opens, and back to what opened it once it is closed. Left out of `inert` are the strip at
// the foot of the page, which says what came of a press, and what the kit draws at the end of <body> (menus, confirms,
// tooltips), which lies over the windows and looks after its own focus.
import { focusPage, focusWords, inPopup, OPEN_POPUPS } from "./overlay";

const WINDOWS = "body > :is(.overlay, .setup-screen)";
const windowOf = (el: Element | null) => el?.closest<HTMLElement>(WINDOWS) ?? null;

// Where the keyboard was last, menus and the strip left out, and the window that is in (none: the page). Nowhere, once it
// was let go.
type Place = { el: HTMLElement | null; win: HTMLElement | null };
let last: Place = { el: null, win: null };
const openers = new Map<HTMLElement, Place>();
let open: HTMLElement[] = [];
let behind = new Set<HTMLElement>();
// The focus is still to be put somewhere; what it was put on, until it moves on; the menu or confirm it is in.
let due = false;
let put: HTMLElement | null = null;
let popup: Element | null = null;

/** Takes the focus, unless it cannot have it: gone, hidden, switched off or behind a window. */
function takes(el: HTMLElement | null | undefined, focus = (x: HTMLElement) => x.focus()): boolean {
  if (!el?.checkVisibility()) return false;
  focus(el);
  return document.activeElement === el;
}
// A box to write in first, else the title, else a button. Never a tick box, which may be the one that accepts something.
function enter(win: HTMLElement) {
  const ways: [string, ((el: HTMLElement) => void)?][] = [["input:not([type=checkbox], [type=radio], [type=file]), textarea"], ["h1, h2", focusWords], ["button"]];
  for (const [what, focus] of ways) for (const el of win.querySelectorAll<HTMLElement>(what)) if (takes(el, focus)) { put = el; return true; }
  return false;
}
function settle() {
  if (!due) return;
  const top = open.at(-1), at = document.activeElement;
  // A menu, a confirm or a cover over the window has the focus: it goes into the window once that is closed.
  if (at?.closest(`${OPEN_POPUPS}, dialog[open]`)) return;
  const has = !!at && at !== document.body && at.checkVisibility() && !at.closest("[inert]");
  if (has && (!top || top.contains(at))) { due = false; return; }
  const back = last.win === (top ?? null) && takes(last.el, (el) => el.focus({ preventScroll: true }));
  if (!back && top && !enter(top)) return;
  if (!back && !top) focusPage();
  due = false;
}
// After what opened or closed the window has put the focus where it wants it.
function soon() { due = true; setTimeout(settle); }

// All that is beside the strip in the frame, up to the frame itself.
function besideStrip(strip: HTMLElement): HTMLElement[] {
  const all: HTMLElement[] = [];
  for (let el = strip; el.id !== "app" && el.parentElement; el = el.parentElement) {
    for (const x of el.parentElement.children) if (x !== el) all.push(x as HTMLElement);
  }
  return all;
}
function look(strip: HTMLElement) {
  const was = open;
  // They lie over each other in the order of index.html: the last one is on top.
  open = [...document.querySelectorAll<HTMLElement>(`${WINDOWS}:not([hidden])`)];
  for (const win of was.filter((w) => !open.includes(w))) {
    const from = openers.get(win)!;
    openers.delete(win);
    // What was opened out of a window that is closed now goes back to what opened that one.
    for (const [w, by] of openers) if (by.win === win) openers.set(w, from);
    if (last.win === win) last = from;
  }
  for (const win of open) if (!openers.has(win)) openers.set(win, last);
  const now = new Set(open.length ? [...open.slice(0, -1), ...besideStrip(strip)] : []);
  for (const el of behind) if (!now.has(el)) el.inert = false;
  for (const el of now) el.inert = true;
  behind = now;
  if (was.length !== open.length || was.some((w, i) => w !== open[i])) soon();
}

/** Keeps the keyboard in the topmost open window, until what this gives back is called. `strip`: the toast's. */
export function keepKeysInWindows(strip: HTMLElement): () => void {
  const ends = new AbortController(), { signal } = ends;
  const keep = (el: HTMLElement) => { if (!strip.contains(el)) last = { el, win: windowOf(el) }; };
  document.addEventListener("focusin", ({ target }) => {
    if (!(target instanceof HTMLElement)) return;
    if (target !== put) put = null;
    popup = inPopup(target);
    if (!popup) keep(target);
  }, { signal });
  document.addEventListener("focusout", (e) => { if (!e.relatedTarget && e.target === last.el) last = { el: null, win: last.win }; }, { signal });
  // Safari gives a button that is pressed no focus.
  document.addEventListener("click", ({ target }) => {
    const pressed = target instanceof Element && document.activeElement === document.body ? target.closest<HTMLElement>("button, a[href]") : null;
    if (pressed && !inPopup(pressed)) keep(pressed);
  }, { capture: true, signal });

  const windows = new MutationObserver(() => look(strip));
  for (const win of document.querySelectorAll(WINDOWS)) windows.observe(win, { attributeFilter: ["hidden"] });
  // A part of the frame that comes while a window is open is behind it too.
  for (let el = strip.parentElement; el && el !== document.body; el = el.parentElement) windows.observe(el, { childList: true });
  // What a window shows can come after it opened, in place of a panel that said so; a menu that closed can leave the
  // focus nowhere, when what it was opened from is behind a window.
  const drawn = new MutationObserver(() => {
    const left = !!popup && !popup.isConnected, gone = !!put && !put.isConnected;
    if (left) popup = null;
    if (gone) put = null;
    if (open.length && (due || left || gone)) soon();
  });
  drawn.observe(document.body, { childList: true });
  for (const win of document.querySelectorAll(WINDOWS)) drawn.observe(win, { childList: true, subtree: true });
  look(strip);
  return () => { ends.abort(); windows.disconnect(); drawn.disconnect(); };
}
