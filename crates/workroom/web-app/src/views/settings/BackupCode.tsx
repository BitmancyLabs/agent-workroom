// The backup code, in Settings, Signing in: whether there is one, and making or deleting it, each with the password of now.
// The code itself comes in the answer that made it alone, and is handed to `onCode`, which shows it once.
import { useEffect, useRef, useState, type FormEvent } from "react";
import { Field, Refusal, TextInput } from "@/components/app/form";
import { Button } from "@/components/ui/button";
import { logAction } from "@/components/workbench/log";
import { api, type ApiError } from "../../lib/api";
import { byId, onShown } from "../../lib/overlay";
import { dateTime, dayWords } from "../../lib/time";

export const BACKUP_CODE = "Backup code";

/** `made`: when the code there is was made, null for none. `used`: when the password was last changed with one. `again`:
 *  read both again. */
export function BackupCode({ made, used, onCode, again }: { made: number | null; used: number | null; onCode: (code: string, said: string) => void; again: () => void }) {
  const [typed, setTyped] = useState("");
  const [busy, setBusy] = useState<"make" | "delete" | null>(null);
  const [wrong, setWrong] = useState<{ now?: string; all?: string }>({});
  const [said, setSaid] = useState("");
  const form = useRef<HTMLFormElement>(null);
  // Closed, Settings keeps nothing of what was typed.
  useEffect(() => onShown(byId("settings"), () => { if (byId("settings")?.hidden) { setTyped(""); setSaid(""); setWrong({}); } }), []);
  const refuse = (w: typeof wrong) => {
    setWrong(w);
    requestAnimationFrame(() => form.current?.querySelector<HTMLElement>("[aria-invalid=true]")?.focus());
  };
  const ask = async (what: "make" | "delete") => {
    if (busy) return;
    setSaid("");
    if (!typed) return refuse({ now: "Type the password you have now." });
    setBusy(what); setWrong({});
    try {
      const r = await api<{ code?: string }>("POST", `/api/backup-code/${what}`, { now: typed });
      logAction(`page.backup_code_${what}`);
      setTyped("");
      if (r.code) onCode(r.code, made === null ? "Your backup code is made." : "Your new backup code is made. The one before no longer works.");
      else setSaid("Backup code deleted.");
    } catch (e) {
      const err = e as ApiError;
      refuse(err.status === 401 || err.status === 429 ? { now: err.message } : { all: err.message });
    }
    setBusy(null);
    again();
  };
  return (
    <>
      <h3 className="settings-sub text-balance">{BACKUP_CODE}</h3>
      <p className="setting-help">If you forget the password, you can choose a new one with this code, from any browser that reaches this page.</p>
      <p id="backup-code-state" className="mt-2 text-sm font-medium">{made === null ? "You have none." : `You have one, made ${dayWords(made)}.`}</p>
      {used === null ? null : <p id="backup-code-used" className="mt-1 text-sm">{`The password was last changed with a backup code on ${dateTime(used)}. If that wasn't you, change the password now.`}</p>}
      <form ref={form} id="backup-code" noValidate onSubmit={(e: FormEvent) => { e.preventDefault(); void ask("make"); }} className="kit mt-3 grid max-w-sm gap-4 [&_p]:m-0">
        <Field label="Password you have now" id="backup-code-now" error={wrong.now} hint={made === null ? undefined : "A new code ends the one you have."}>
          {(p) => <TextInput {...p} name="backup-code-now" type="password" autoComplete="current-password" value={typed}
            onChange={(e) => { setTyped(e.target.value); setWrong({}); }} />}
        </Field>
        <div className="flex flex-wrap items-center gap-2">
          <Button type="submit" id="backup-code-make" variant="outline" className="wb-press h-10 rounded-full px-5">{busy === "make" ? "Making…" : made === null ? "Make a backup code" : "Make a new code"}</Button>
          {made === null ? null : <Button type="button" id="backup-code-delete" variant="ghost" className="h-10 rounded-full px-4" onClick={() => void ask("delete")}>{busy === "delete" ? "Deleting…" : "Delete the code"}</Button>}
        </div>
        <Refusal id="backup-code-wrong" text={wrong.all} />
        <p role="status" id="backup-code-said" className="text-sm font-medium">{said}</p>
      </form>
    </>
  );
}
