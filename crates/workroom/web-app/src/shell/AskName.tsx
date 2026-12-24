// The page asks once what to call the person: a line under the top bar with one field, one button and Later. It is no
// dialog and takes no focus, so whatever they came to do goes on beside it. In a new Workroom it waits until the setup
// steps and "Before you start" are done. Either answer is kept with the person (lib/me.ts), and the line does not come
// back; Settings has the name from then on.
import { useEffect, useRef, useState, type FormEvent } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { logAction } from "@/components/workbench/log";
import { useAppState } from "../lib/appState";
import { neverAccepted, useConsent } from "../lib/consent";
import { ASK_NAME, nameLater, sayName, useMe } from "../lib/me";
import { firstRun } from "../lib/openSetup";
import { byId, useOpen } from "../lib/overlay";
import { toast } from "../lib/toast";
import { capital } from "../lib/words";

// Where somebody who uses only the keyboard goes on once the line is gone: the page's main part, or the page that lies
// over it. The next Tab goes to the first thing in it. It takes the focus this once, not whenever it is clicked.
function focusPage() {
  const main = byId("main");
  const to = main?.closest("[inert]") ? byId("beside") : main;
  if (!to) return;
  if (!to.hasAttribute("tabindex")) {
    to.tabIndex = -1;
    to.addEventListener("blur", () => to.removeAttribute("tabindex"), { once: true });
  }
  to.focus({ preventScroll: true });
}

export function AskName() {
  const st = useAppState();
  const ask = !!useMe()?.ask;
  const consent = useConsent();
  const inSetup = useOpen(byId("setup"));
  const field = useRef<HTMLInputElement>(null);
  // The keyboard was in the line when it went, whichever page answered.
  const within = useRef(false);
  const [typed, setTyped] = useState("");
  const [busy, setBusy] = useState(false);
  const [wrong, setWrong] = useState("");
  useEffect(() => {
    if (ask || !within.current) return;
    within.current = false;
    if (!document.activeElement || document.activeElement === document.body) focusPage();
  }, [ask]);
  if (!ask || inSetup || firstRun(st) || neverAccepted(consent)) return null;
  const refuse = (why: string) => { setWrong(why); field.current?.focus(); };
  const answer = async (send: () => Promise<void>, said: string) => {
    setBusy(true); setWrong("");
    try { await send(); toast(said); } catch (e) { refuse(capital((e as Error).message)); }
    setBusy(false);
  };
  const save = (e: FormEvent) => {
    e.preventDefault();
    if (busy) return;
    if (!typed.trim()) return refuse("Write a name first, or choose Later.");
    logAction("name.save");
    void answer(() => sayName(typed), "Saved. You can change your name in Settings.");
  };
  const later = () => { logAction("name.later"); void answer(nameLater, "You can say your name in Settings at any time."); };
  return (
    <form id="ask-name" onSubmit={save} noValidate className="kit flex flex-none flex-col items-center gap-2 border-b bg-muted px-4 py-3 text-sm"
      onFocus={() => { within.current = true; }} onBlur={(e) => { if (e.relatedTarget && !e.currentTarget.contains(e.relatedTarget)) within.current = false; }}>
      <label htmlFor="ask-name-field" className="font-medium">{ASK_NAME}</label>
      <div className="flex w-full max-w-sm items-center gap-2">
        <Input ref={field} id="ask-name-field" dir="auto" autoComplete="name" placeholder="Your name" className="h-10 flex-1 bg-background" value={typed}
          aria-invalid={!!wrong} aria-describedby={wrong ? "ask-name-wrong" : undefined} onChange={(e) => { setTyped(e.target.value); setWrong(""); }} />
        <Button type="submit" className="wb-press h-10 rounded-full px-4" disabled={busy}>Save</Button>
        <Button id="ask-name-later" type="button" variant="ghost" className="wb-press h-10 rounded-full px-3" disabled={busy} onClick={later}>Later</Button>
      </div>
      {wrong ? <p id="ask-name-wrong" role="alert" className="max-w-sm text-center text-pretty text-destructive wrap-anywhere">{wrong}</p> : null}
    </form>
  );
}
