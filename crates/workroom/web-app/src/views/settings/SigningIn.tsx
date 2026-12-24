// Signing in, in Settings: where the person is signed in with the page password, with a way to end each, and the change of
// the password. On the computer that runs Workroom the page needs no sign-in, and has the same part.
import { useEffect, useRef, useState, type FormEvent } from "react";
import { useQuery } from "@tanstack/react-query";
import { Field, Refusal, TextInput } from "@/components/app/form";
import { Button } from "@/components/ui/button";
import { logAction } from "@/components/workbench/log";
import { api, type ApiError } from "../../lib/api";
import { byId, onShown } from "../../lib/overlay";
import { queryClient } from "../../lib/query";
import { changePassword } from "../../lib/signin";
import { dayWords } from "../../lib/time";
import { signOut } from "../../shell/signOut";

export const SIGNING_IN: [string, string] = ["signing-in", "Signing in"];
const WHERE = "Where you are signed in", CHANGE = "Change the password", EVERYWHERE = "Sign out everywhere else";
/** What Settings' search finds this part by. */
export const SIGNING_IN_WORDS = [SIGNING_IN[1], WHERE, CHANGE, EVERYWHERE, "page password devices browsers log out"];

// As `password::MIN_LEN` in crates/signin has it, which decides.
const LEAST = 15;

type SignIn = { id: string; device: string | null; made: number; used: number; this: boolean };
type Where = { password: boolean; why?: string; sign_ins: SignIn[] };
const KEY = ["sign-ins"];
const again = () => queryClient.invalidateQueries({ queryKey: KEY });

export function SigningIn() {
  // Read again each time it shows, and when the person comes back to the page: another browser may have signed in. A
  // read that a sign-in's end came in between is made again after it.
  const where = useQuery<Where>({ queryKey: KEY, queryFn: () => api("POST", "/api/sign-ins"), refetchOnMount: "always", refetchOnWindowFocus: "always" });
  const v = where.data;
  if (!v) return where.error ? <Problem text={where.error.message} /> : <p className="dim small">Looking…</p>;
  if (!v.password) return <p id="signing-in-none">No page password is set, so the page only answers on this computer.</p>;
  if (v.why) return <Problem text={v.why} />;
  return <><SignIns all={v.sign_ins} /><ChangePassword here={!v.sign_ins.some((s) => s.this)} /></>;
}

const Problem = ({ text }: { text: string }) => <div className="setting-error" role="alert">{text}</div>;

function SignIns({ all }: { all: SignIn[] }) {
  const [busy, setBusy] = useState(false);
  const [wrong, setWrong] = useState("");
  const [said, setSaid] = useState("");
  const title = useRef<HTMLHeadingElement>(null);
  const end = async (path: string, body: object, words: string) => {
    if (busy) return;
    setBusy(true); setWrong(""); setSaid("");
    try {
      await api("POST", path, body);
      setSaid(words);
      // The button that was pressed goes with its line.
      title.current?.focus();
    } catch (e) { setWrong((e as ApiError).message); }
    await again();
    setBusy(false);
  };
  return (
    <div id="sign-ins">
      <h3 ref={title} tabIndex={-1} className="settings-sub text-balance outline-none">{WHERE}</h3>
      {all.length ? null : <p className="setting-help">No browser is signed in. On this computer the page needs no sign-in.</p>}
      {all.map((s) => {
        const on = s.device ?? "An earlier sign-in";
        return (
          <div key={s.id} className="setting" data-sign-in={s.id}>
            <div className="setting-text">
              <div className="setting-label">{on}{s.this ? <span className="rounded-full bg-muted px-2 py-0.5 text-xs font-medium">This browser</span> : null}</div>
              <div className="setting-help">{`Signed in ${dayWords(s.made)}, last used ${dayWords(s.used)}`}</div>
            </div>
            <div className="setting-control">
              <button type="button" aria-label={s.this ? "Sign out this browser" : `Sign out: ${on}, signed in ${dayWords(s.made)}`} disabled={busy}
                onClick={() => { logAction("page.sign_out"); void (s.this ? signOut() : end("/api/sign-ins/end", { id: s.id }, "Signed out there.")); }}>Sign out</button>
            </div>
          </div>
        );
      })}
      {all.length > 1 ? (
        <div className="setting">
          <div className="setting-text"><div className="setting-help">{all.some((s) => s.this) ? "Every browser but this one has to sign in again." : "Every browser in this list has to sign in again."}</div></div>
          <div className="setting-control"><button type="button" id="sign-out-others" disabled={busy} onClick={() => { logAction("page.sign_out_others"); void end("/api/sign-ins/end-others", {}, "Signed out everywhere else."); }}>{EVERYWHERE}</button></div>
        </div>
      ) : null}
      <div role="status" id="sign-ins-said" className="setting-help">{said}</div>
      {wrong ? <Problem text={wrong} /> : null}
    </div>
  );
}

type Typed = { now: string; next: string; twice: string };
const EMPTY: Typed = { now: "", next: "", twice: "" };

// `here`: on the computer that runs Workroom, where this browser has no sign-in.
function ChangePassword({ here }: { here: boolean }) {
  const [typed, setTyped] = useState(EMPTY);
  const [seen, setSeen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [wrong, setWrong] = useState<Partial<Typed> & { all?: string }>({});
  const [said, setSaid] = useState("");
  const form = useRef<HTMLFormElement>(null);
  // Closed, Settings keeps nothing of what was typed.
  useEffect(() => onShown(byId("settings"), () => { if (byId("settings")?.hidden) { setTyped(EMPTY); setSeen(false); setSaid(""); setWrong({}); } }), []);
  const refuse = (w: typeof wrong) => {
    setWrong(w);
    requestAnimationFrame(() => form.current?.querySelector<HTMLElement>("[aria-invalid=true]")?.focus());
  };
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (busy) return;
    setSaid("");
    const w: typeof wrong = {};
    if (!typed.now) w.now = "Type the password you have now.";
    if ([...typed.next].length < LEAST) w.next = `It needs at least ${LEAST} characters.`;
    else if (typed.next !== typed.twice) w.twice = "This is not the same as the new password above.";
    if (Object.keys(w).length) return refuse(w);
    setBusy(true); setWrong({});
    // Hidden again before it goes, so that the browser takes the fields for passwords and offers to save the new one.
    setSeen(false);
    const r = await changePassword(typed.now, typed.next);
    setBusy(false);
    if (!r.ok) return refuse(!r.field ? { all: r.error } : r.field === "now" ? { now: r.error } : { next: r.error });
    logAction("page.password_change");
    setTyped(EMPTY);
    setSaid(r.signedIn ? "Password changed. This browser stays signed in. Every other one is signed out, and signs in with the new password."
      : "Password changed. Every browser that was signed in is signed out, and signs in with the new password. On this computer the page needs none.");
    void again();
  };
  const field = (key: keyof Typed, label: string, complete: string, hint?: string) => (
    <Field label={label} id={`password-${key}`} hint={hint} error={wrong[key]}>
      {(p) => <TextInput {...p} name={`password-${key}`} type={seen ? "text" : "password"} autoComplete={complete} autoCapitalize="none" autoCorrect="off" spellCheck={false}
        value={typed[key]} onChange={(e) => { const value = e.target.value; setTyped((t) => ({ ...t, [key]: value })); setWrong((was) => ({ ...was, [key]: undefined })); }} />}
    </Field>
  );
  return (
    <>
      <h3 className="settings-sub text-balance">{CHANGE}</h3>
      <p className="setting-help">Every other browser is signed out when you change it.</p>
      <form ref={form} id="change-password" noValidate onSubmit={(e) => void submit(e)} className="kit mt-3 grid max-w-sm gap-4 [&_p]:m-0">
        {field("now", "Password you have now", "current-password")}
        {field("next", "New password", "new-password", `At least ${LEAST} characters.`)}
        {field("twice", "New password again", "new-password")}
        <div className="flex flex-wrap items-center gap-2">
          <Button type="submit" id="password-save" className="wb-press h-10 rounded-full px-5">{busy ? "Changing…" : "Change password"}</Button>
          <Button type="button" id="password-see" variant="ghost" className="h-10 rounded-full px-4" aria-pressed={seen} onClick={() => setSeen(!seen)}>{seen ? "Hide what I type" : "Show what I type"}</Button>
        </div>
        <Refusal id="password-wrong" text={wrong.all} />
        <p role="status" id="password-said" className="text-sm font-medium">{said}</p>
        <p className="text-xs text-muted-foreground">Forgot it? {here ? "On this computer" : "On the computer that runs Workroom"}, type <code>workroom password set</code> in a terminal to choose a new one.</p>
      </form>
    </>
  );
}
