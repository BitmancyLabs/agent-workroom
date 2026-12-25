import { useSyncExternalStore } from "react";

// Whether this browser's sign-in with the page password still holds. When the live connection drops or a call is
// refused, the server is asked (GET /api/signin). Only its own word that this browser is not signed in counts: one that
// does not answer, or a proxy's error page, is a server out of reach, and the page tries again as it always did.
//
// When it ended, shell/SignIn.tsx covers the page with the sign-in form. The page itself stays as it was under it, so
// nothing typed anywhere on it is lost, and goes on once the person signed in.

/** Why the page is covered. `password`: it can be signed in to here; else `why` says what to do. */
export type Ended = { password: boolean; why: string };

/** The cover's element. */
export const COVER = "signed-out";
/** The notice of a key in a message (shell/KeyNotice.tsx), which lies over the page as the cover does. */
export const KEY_NOTICE = "key-notice";
const SIGNED_IN = "workroom.signed-in";

let ended: Ended | null = null;
let back: Promise<void> | null = null;
let uncover = () => {};
const fns = new Set<() => void>();
const set = (now: Ended | null) => { ended = now; for (const fn of fns) fn(); };
export const useEnded = () => useSyncExternalStore((fn) => { fns.add(fn); return () => fns.delete(fn); }, () => ended);

/** What the server says: signed in, not (and why), or null when it did not say. */
async function ask(): Promise<Ended | "in" | null> {
  try {
    const r = await fetch("/api/signin", { signal: AbortSignal.timeout(10_000) });
    const d = await r.json();
    if (r.ok && d.signed_in === true) return "in";
    if (r.ok && d.password_set === true) return { password: true, why: "" };
    if (r.ok && d.password_set === false) return { password: false, why: "This Workroom has no page password now. Open the one-time setup link printed where Workroom was started." };
    if (r.status === 403 && typeof d.error === "string") return { password: false, why: d.error };
  } catch { /* out of reach, or not Workroom's answer */ }
  return null;
}

let asking: Promise<Ended | "in" | null> | null = null;
/** Did this browser's sign-in end? If so the page is covered, and the answer (true) comes once it is signed in again. */
export async function signInEnded(): Promise<boolean> {
  if (!back) {
    // The sign-in of before ends as the password changes, and the new one comes with the answer: asked in between, the
    // server would say that this browser is signed out.
    if (changing) await changing;
    asking ??= ask().finally(() => { asking = null; });
    const said = await asking;
    if (!said || said === "in") return false;
    if (!back) { back = new Promise((ok) => { uncover = ok; }); set(said); }
  }
  await back;
  return true;
}

function signedInAgain() {
  told = Date.now();
  back = null;
  set(null);
  uncover();
}

/** While covered: ask again, for a sign-in in another tab or a password set or cleared meanwhile. */
export async function lookAgain() {
  const said = await ask();
  if (!ended || !said) return;
  if (said === "in") signedInAgain();
  else if (said.password !== ended.password || said.why !== ended.why) set(said);
}

/** Sign in from the cover. Returns what is wrong, or "" when the page goes on. */
export async function signInAgain(typed: string): Promise<string> {
  let r: Response;
  try {
    r = await fetch("/api/signin", { method: "POST", headers: { "content-type": "application/json" },
      body: JSON.stringify({ password: typed }) }); // leak-gate: allow form field name, no secret
  } catch (e) { return `cannot reach Workroom: ${(e as Error).message}`; }
  if (r.ok) {
    try { localStorage.setItem(SIGNED_IN, "1"); } catch { /* private mode: no Sign out offered */ }
    signedInAgain();
    return "";
  }
  const d = await r.json().catch(() => ({}));
  await lookAgain(); // signed in by another tab meanwhile, or the password is gone
  return ended ? d.error || `failed (${r.status})` : "";
}

let changing: Promise<unknown> | null = null;
/** What came of a change: nothing wrong, and whether this browser came with a sign-in; or what is wrong, and with which
 *  field, if it is one's. */
export type Changed = { ok: true; signedIn: boolean } | { ok: false; error: string; field: "now" | "new" | null };

/** Change the page password. This browser stays signed in, with a new sign-in; every other one ends. */
export async function changePassword(typedNow: string, typedNew: string): Promise<Changed> {
  const sent = fetch("/api/password", { method: "POST", headers: { "content-type": "application/json" },
    body: JSON.stringify({ now: typedNow, new: typedNew }) });
  const mine = changing = sent.catch(() => {});
  void mine.finally(() => { if (changing === mine) changing = null; });
  let r: Response;
  try { r = await sent; } catch {
    return { ok: false, error: "No answer came from Workroom, so the password may have changed or not. If this page asks for it, try the new one first.", field: null };
  }
  const d = await r.json().catch(() => ({}));
  if (r.ok) return { ok: true, signedIn: d.signed_in === true };
  if (r.status === 401 && await signInEnded()) return { ok: false, error: "Not done: your sign-in had ended. Do it again now that you are signed in.", field: null };
  const field = r.status === 401 || r.status === 429 ? "now" : r.status === 400 ? "new" : null;
  return { ok: false, error: d.error || `failed (${r.status})`, field };
}

// What is pressed on the cover (or on the notice of a key) is not the page's: a dialog open under it would take a press
// outside it, Escape or the focus leaving it as a reason to close, and lose what was typed. Heard first, as this runs
// before the page is drawn; the browser's own part (typing, the form's submit) goes on.
if (typeof window !== "undefined") {
  const over = (t: EventTarget | null) => t instanceof Element && !!t.closest(`#${COVER}, #${KEY_NOTICE}`);
  for (const kind of ["keydown", "keyup", "pointerdown", "pointerup", "mousedown", "mouseup", "click", "touchstart", "touchend", "focusin", "focusout"]) {
    window.addEventListener(kind, (e) => {
      if (!(over(e.target) || over((e as FocusEvent).relatedTarget ?? null))) return;
      e.stopImmediatePropagation();
      if (ended && kind === "keydown" && (e as KeyboardEvent).key === "Escape") e.preventDefault();
    }, { capture: true, passive: false });
  }
}

// A sign-in lasts while a person uses the page. Loading it is use, which the server sees; after that the page says so
// (POST /api/used) when the person presses, types or scrolls, at most once an hour. What the page does by itself is not
// use: only the browser's own events count (`isTrusted`), and not `scroll`, which a conversation that follows its agent
// makes too: the wheel, a touch, a key or a press on the scroll bar does it for a person.
const USED_MS = 3600_000;
const USED_AGAIN_MS = 60_000;
let told = Date.now();
async function used(e: Event) {
  if (!e.isTrusted || ended || Date.now() - told < USED_MS) return;
  const at = told = Date.now();
  const r = await fetch("/api/used", { method: "POST", headers: { "content-type": "application/json" }, body: "{}" }).catch(() => null);
  // Out of reach: said again by what the person does a minute from now. (A sign-in that ended is the live stream's to notice.)
  if (!r?.ok && told === at) told = at - USED_MS + USED_AGAIN_MS;
}
if (typeof window !== "undefined") {
  for (const kind of ["pointerdown", "keydown", "input", "wheel", "touchstart", "click"]) {
    window.addEventListener(kind, (e) => void used(e), { capture: true, passive: true });
  }
}
