import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { CircleAlert, CircleCheck, LoaderCircle } from "lucide-react";
import { useRoute } from "../lib/route";
import { putAway, shown, useShown, whereOf, type Shown } from "../lib/toast";
import { toastPlaced } from "./viewport";

// The strip at the bottom of the window (#toast, a row of the frame) that shows what the program says back
// (lib/toast.ts, which says what a note is about and when it no longer is), and pushes the page up instead of covering
// it. A note goes after 4 seconds (one that says that an action is still not answered, with the answer), a refusal or
// an error, which says what to do next, after 15; either waits while the pointer or focus is on it. The strip drawn again does not bring back a note put away, and each note slides in once.
// An action ({ label, run }) adds one button, such as Open, Undo or Try again. Each one slides in (unless motion is
// reduced) and is read out by a screen reader: a note politely, a refusal at once.

// Where the pointer was last seen to move, by the whole page: a strip that slides in under a pointer at rest (the
// strip pushes the page up, so it often lands where the button just pressed was) is not one the person points at.
let pointer = { x: NaN, y: NaN };
if (typeof window !== "undefined") window.addEventListener("pointermove", (e) => { pointer = { x: e.clientX, y: e.clientY }; }, { capture: true, passive: true });
const NOTE_MS = 4000;
const BAD_MS = 15000;

// The strip's element is the page's own (its place in the frame is set in page.css); this fills it and shows it. Who
// hides it (its close button, the time running out, a test putting it away) only hides it: the next one shows again.
export function Toast({ el }: { el: HTMLElement }) {
  const t = useShown();
  const [held, setHeld] = useState(false);
  // Dialogs and sheets end where the strip begins (--toast-room), so it is never under one.
  useLayoutEffect(() => toastPlaced(el), [el]);
  // Where the pointer rested when this note came in, and whether the person has pointed at it since.
  const rest = useRef(pointer);
  const pointed = useRef(false);
  // The note that slid in last: the same one drawn again (a note carried to the next view) does not slide in again.
  const slid = useRef(0);
  useLayoutEffect(() => {
    if (!t) return;
    if (t.gone) { el.hidden = true; return; }
    if (slid.current === t.n) return;
    slid.current = t.n;
    // Held only by focus in a strip that was showing, or by a pointer that moves on it: a strip put away with focus on
    // its × hears no focusout in some browsers, a phone keeps :hover on the last place tapped, and a strip that comes in
    // under a pointer at rest is not pointed at, any of which would otherwise keep every later note on screen.
    rest.current = pointer;
    pointed.current = false;
    setHeld(!el.hidden && el.contains(document.activeElement));
    el.className = t.bad ? "bad" : "";
    el.hidden = false;
    // Each new one comes in afresh, also when it replaces one already showing.
    void el.offsetWidth;
    el.classList.add("in");
  }, [el, t]);
  // Hovered or focused, a note waits; it goes 4 seconds after the pointer and focus leave it.
  useEffect(() => {
    const move = (e: PointerEvent) => {
      if (pointed.current || (e.clientX === rest.current.x && e.clientY === rest.current.y)) return;
      pointed.current = true; setHeld(true);
    };
    const off = () => { pointed.current = false; setHeld(el.contains(document.activeElement)); };
    const focusOn = () => setHeld(true), focusOff = () => setTimeout(() => setHeld(pointed.current || el.contains(document.activeElement)));
    el.addEventListener("pointermove", move); el.addEventListener("pointerleave", off);
    el.addEventListener("focusin", focusOn); el.addEventListener("focusout", focusOff);
    return () => { el.removeEventListener("pointermove", move); el.removeEventListener("pointerleave", off); el.removeEventListener("focusin", focusOn); el.removeEventListener("focusout", focusOff); };
  }, [el]);
  useEffect(() => {
    if (!t || t.gone || t.stays || held) return;
    const timer = setTimeout(() => putAway(el), t.bad ? BAD_MS : NOTE_MS);
    return () => clearTimeout(timer);
  }, [el, t, held]);
  // Another view: what was said about the one left is put away. A note carried there is about it from now on.
  const where = whereOf(useRoute());
  const was = useRef(where);
  useEffect(() => {
    if (was.current === where) return;
    was.current = where;
    if (shown && shown.where !== where) { putAway(el); setHeld(false); }
  }, [el, where]);
  // What a screen reader says: one live region that is always there (the strip itself is hidden between toasts, and a
  // region that appears with its words already in it is often not read).
  const [said, setSaid] = useState<HTMLDivElement | null>(null);
  useEffect(() => {
    const node = document.createElement("div");
    node.id = "toast-say";
    document.body.append(node);
    setSaid(node);
    return () => { node.remove(); };
  }, []);
  if (!t) return said ? createPortal(<Say t={null} />, said) : null;
  const Ico = t.bad ? CircleAlert : t.stays ? LoaderCircle : CircleCheck;
  return (
    <>
      <Ico className="t-ico" aria-hidden="true" />
      <span id="toast-text" title={t.bad ? "" : t.text}>{t.text}</span>
      <button id="toast-act" type="button" hidden={!t.action} onClick={() => { putAway(el); t.action?.run(); }}>{t.action?.label ?? ""}</button>
      <button id="toast-close" className="x" type="button" aria-label="Close" onClick={() => putAway(el)}>×</button>
      {said ? createPortal(<Say t={t} />, said) : null}
    </>
  );
}
function Say({ t }: { t: Shown | null }) {
  return (
    <>
      <div className="sr-only" role="status" aria-live="polite" aria-atomic="true">{t && !t.bad ? t.text : ""}</div>
      <div className="sr-only" role="alert" aria-live="assertive" aria-atomic="true">{t?.bad ? t.text : ""}</div>
    </>
  );
}
