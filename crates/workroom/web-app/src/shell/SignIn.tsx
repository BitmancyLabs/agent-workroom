// The sign-in page over a page whose sign-in ended (lib/signin.ts): the whole window, with the page left as it was under
// it. A browser that opens Workroom without a sign-in gets web/signin.html instead, whose words these are.
import { useEffect, useLayoutEffect, useRef, useState, type FormEvent } from "react";
import { createPortal } from "react-dom";
import { Button } from "@/components/ui/button";
import { Field, TextInput } from "@/components/app/form";
import { COVER, lookAgain, signInAgain, useEnded, type Ended } from "../lib/signin";

const LOOK_MS = 5000;

export function SignInAgain() {
  const ended = useEnded();
  // In the body, not the frame: an open dialog hides the frame from a screen reader.
  return ended && createPortal(<Cover ended={ended} />, document.body);
}

function Cover({ ended }: { ended: Ended }) {
  const el = useRef<HTMLDialogElement>(null);
  const [typed, setTyped] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  // A modal <dialog> is over everything, popups included, and nothing under it can be reached. Closing it gives the
  // focus back to where the person was.
  useLayoutEffect(() => {
    const d = el.current!;
    // On a touch screen the field waits for a tap, as on the sign-in page: the focus would pull the keyboard up.
    if (!matchMedia("(pointer: fine)").matches) d.setAttribute("autofocus", "");
    d.showModal();
    return () => d.close();
  }, []);
  useEffect(() => {
    const t = setInterval(() => void lookAgain(), LOOK_MS);
    return () => clearInterval(t);
  }, []);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (busy) return;
    setBusy(true); setError("");
    const wrong = ended.password ? await signInAgain(typed) : (await lookAgain(), "");
    setBusy(false); setError(wrong);
  };
  return (
    <dialog ref={el} id={COVER} aria-labelledby="signed-out-title" tabIndex={-1} onCancel={(e) => e.preventDefault()}
      onClose={() => { if (el.current?.isConnected && !el.current.open) el.current.showModal(); }}
      className="kit fixed inset-0 m-0 grid h-dvh max-h-none w-screen max-w-none place-items-center overflow-y-auto border-0 bg-background p-4 text-foreground outline-none">
      <form noValidate onSubmit={(e) => void submit(e)} className="wb-lift grid w-full max-w-sm gap-4 rounded-2xl bg-card p-6 [&_h2]:m-0 [&_p]:m-0">
        <h2 id="signed-out-title" className="text-balance font-display text-xl font-bold tracking-tight">{ended.password ? "Sign in again" : "Signed out"}</h2>
        <p className="text-sm text-muted-foreground">
          {ended.password ? "Your sign-in to this page has ended. The page is kept as you left it, with what you typed." : ended.why}
        </p>
        {ended.password && (
          <Field label="Page password" id="signed-out-password" error={error}>
            {(p) => <TextInput {...p} type="password" autoComplete="current-password" value={typed} onChange={(e) => setTyped(e.target.value)} />}
          </Field>
        )}
        <Button type="submit" id="signed-out-go" className="wb-glow wb-press h-10 rounded-full px-5">{ended.password ? (busy ? "Signing in…" : "Sign in") : "Try again"}</Button>
        {ended.password && <p className="text-xs text-muted-foreground">Forgot it? On the machine that runs Workroom: <code>workroom password set</code>.</p>}
      </form>
    </dialog>
  );
}
