// The sign-in page over a page whose sign-in ended (lib/signin.ts): the whole window, with the page left as it was under
// it. A browser that opens Workroom without a sign-in gets web/signin.html instead, whose words these are.
import { useEffect, useLayoutEffect, useRef, useState, type FormEvent } from "react";
import { createPortal } from "react-dom";
import { Button } from "@/components/ui/button";
import { Field, Refusal, TextInput } from "@/components/app/form";
import { pressed, ShownCode } from "@/components/app/shown-code";
import { COVER, goOn, lookAgain, newPasswordWithCode, signInAgain, useEnded, type Ended } from "../lib/signin";

const LOOK_MS = 5000;
const CARD = "wb-lift grid w-full max-w-sm gap-4 rounded-2xl bg-card p-6 [&_h2]:m-0 [&_p]:m-0";
const TITLE = "text-balance font-display text-xl font-bold tracking-tight";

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
  // The password was forgotten: the form that takes the backup code. Then the code it brought, until the person goes on.
  const [forgot, setForgot] = useState(false);
  const [next, setNext] = useState("");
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
    if (pressed(e) === "signed-out-forgot") return setForgot(true);
    setBusy(true); setError("");
    const wrong = ended.password ? await signInAgain(typed) : (await lookAgain(), "");
    setBusy(false); setError(wrong);
  };
  return (
    <dialog ref={el} id={COVER} aria-labelledby="signed-out-title" tabIndex={-1} onCancel={(e) => e.preventDefault()}
      onClose={() => { if (el.current?.isConnected && !el.current.open) el.current.showModal(); }}
      className="kit fixed inset-0 m-0 grid h-dvh max-h-none w-screen max-w-none place-items-center overflow-y-auto border-0 bg-background p-4 text-foreground outline-none">
      {next ? (
        <div className={CARD}><h2 id="signed-out-title" className={TITLE}>You are signed in</h2>
          <ShownCode code={next} said="Your new password is saved, and every other browser is signed out. The code you used is used up: this one takes its place." done="Go on to the page" onDone={goOn} /></div>
      ) : forgot && ended.password ? <WithCode onCode={setNext} back={() => { setForgot(false); requestAnimationFrame(() => document.getElementById("signed-out-forgot")?.focus()); }} /> : (
        <form noValidate onSubmit={(e) => void submit(e)} className={CARD}>
          <h2 id="signed-out-title" className={TITLE}>{ended.password ? "Sign in again" : "Signed out"}</h2>
          <p className="text-sm text-muted-foreground">
            {ended.password ? "Your sign-in to this page has ended. The page is kept as you left it, with what you typed." : ended.why}
          </p>
          {ended.password && (
            <Field label="Page password" id="signed-out-password" error={error}>
              {(p) => <TextInput {...p} type="password" autoComplete="current-password" value={typed} onChange={(e) => setTyped(e.target.value)} />}
            </Field>
          )}
          <Button type="submit" id="signed-out-go" className="wb-glow wb-press h-10 rounded-full px-5">{ended.password ? (busy ? "Signing in…" : "Sign in") : "Try again"}</Button>
          {ended.password && <p className="text-xs text-muted-foreground">Forgot it? Use your backup code, if you made one. Or on the machine that runs Workroom: <code>workroom password set</code>.</p>}
          {ended.password && <Button type="submit" id="signed-out-forgot" variant="ghost" className="h-10 rounded-full px-5">Use a backup code</Button>}
        </form>
      )}
    </dialog>
  );
}

const EMPTY = { code: "", next: "", twice: "" };

// The backup code and the new password, in one step.
function WithCode({ onCode, back }: { onCode: (code: string) => void; back: () => void }) {
  const [typed, setTyped] = useState(EMPTY);
  const [wrong, setWrong] = useState<Partial<typeof EMPTY> & { all?: string }>({});
  const [busy, setBusy] = useState(false);
  const form = useRef<HTMLFormElement>(null);
  useEffect(() => { if (matchMedia("(pointer: fine)").matches) form.current?.querySelector("input")?.focus(); }, []);
  const refuse = (w: typeof wrong) => {
    setWrong(w);
    requestAnimationFrame(() => form.current?.querySelector<HTMLElement>("[aria-invalid=true]")?.focus());
  };
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (busy) return;
    if (pressed(e) === "signed-out-back") return back();
    const w: typeof wrong = {};
    if (!typed.code.trim()) w.code = "Type your backup code.";
    if (!typed.next) w.next = "Type a new password.";
    else if (typed.next !== typed.twice) w.twice = "This is not the same as the new password above.";
    if (Object.keys(w).length) return refuse(w);
    setBusy(true); setWrong({});
    const r = await newPasswordWithCode(typed.code, typed.next);
    setBusy(false);
    if (r.ok) return onCode(r.code);
    refuse(r.field === "code" ? { code: r.error } : r.field === "new" ? { next: r.error } : { all: r.error });
  };
  const field = (key: keyof typeof EMPTY, label: string, more: React.ComponentProps<"input">, hint?: string) => (
    <Field label={label} id={`signed-out-${key}`} hint={hint} error={wrong[key]}>
      {(p) => <TextInput {...p} name={`signed-out-${key}`} autoCorrect="off" spellCheck={false} value={typed[key]} {...more}
        onChange={(e) => { const value = e.target.value; setTyped((t) => ({ ...t, [key]: value })); setWrong((was) => ({ ...was, [key]: undefined })); }} />}
    </Field>
  );
  return (
    <form ref={form} id="signed-out-with-code" noValidate onSubmit={(e) => void submit(e)} className={CARD}>
      <h2 id="signed-out-title" className={TITLE}>Choose a new password</h2>
      <p className="text-sm text-muted-foreground">With the backup code you wrote down or kept. Every other browser is signed out then.</p>
      {field("code", "Backup code", { autoComplete: "off", autoCapitalize: "characters", className: "font-mono" })}
      {field("next", "New password", { type: "password", autoComplete: "new-password" }, "At least 15 characters.")}
      {field("twice", "New password again", { type: "password", autoComplete: "new-password" })}
      <Refusal id="signed-out-wrong" text={wrong.all} />
      <Button type="submit" id="signed-out-save" className="wb-glow wb-press h-10 rounded-full px-5">{busy ? "Saving…" : "Save and sign in"}</Button>
      <Button type="submit" id="signed-out-back" variant="ghost" className="h-10 rounded-full px-5">Back to the password</Button>
    </form>
  );
}
