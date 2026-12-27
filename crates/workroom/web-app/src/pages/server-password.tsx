// The key a model server of the person's own may ask for, in the form that adds or changes its account. It is kept where a
// provider's keys are, outside every sandbox, and never shown back: of one that is kept, the form says only that. (In the
// settings it is `wants_password`: it is one word that the server's own settings chose.)
import { ShieldAlert } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { Field, TextInput } from "@/components/app/form";

/** `kept`: the account has one that stays, unless another is typed. */
export function ServerPassword({ value, onChange, onKeyDown, kept, error }: {
  value: string; onChange: (v: string) => void; onKeyDown: (e: React.KeyboardEvent) => void; kept: boolean; error?: string;
}) {
  return (
    <Field label="API key" optional error={error} hint="Only if the server asks for one. Agents never see it.">
      {(p) => <TextInput {...p} name="password" type="password" mono className="placeholder:font-sans" autoComplete="new-password" spellCheck={false}
        placeholder={kept ? "one is kept: type another to replace it" : undefined} value={value} onChange={(e) => onChange(e.target.value)} onKeyDown={onKeyDown} />}
    </Field>
  );
}

/** The yes to send a key with nothing encrypted to a server on a private network, with what that means. It is asked only of
 *  who has a key for such a server, and holds for that server alone. */
export function KeyUnencrypted({ yes, onYes }: { yes: boolean; onYes: (yes: boolean) => void }) {
  return (
    <div id="key-unencrypted" className="flex items-start gap-3 rounded-lg bg-wb-s-amber/10 px-3 py-2.5 text-sm">
      <ShieldAlert className="mt-0.5 size-4 shrink-0 text-wb-s-amber" aria-hidden />
      <label htmlFor="key-unencrypted-yes" className="grid min-w-0 flex-1 gap-0.5">
        <span className="font-medium">Send the key unencrypted to this server</span>
        <span className="text-xs text-muted-foreground">Others on the same network could read the key, and what your agents send and get. Allow it only on a network you trust, such as at home or in your office. If the server has an https:// address, use that instead.</span>
      </label>
      <Switch id="key-unencrypted-yes" className="mt-0.5" checked={yes} onCheckedChange={(v: boolean) => onYes(v)} />
    </div>
  );
}

/** Of an account that has a key: whether it stays. `elsewhere`: the form's address is of another server than the key's. */
export function KeptPassword({ kept, elsewhere, onKeep }: { kept: boolean; elsewhere: boolean; onKeep: (keep: boolean) => void }) {
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
      <span id="account-password-kept">{kept ? (elsewhere ? "The key that is kept is for the old address alone." : "A key is kept for it.") : "Saving takes the key away from this computer."}</span>
      <Button type="button" id="account-password-keep" size="sm" variant="outline" onClick={() => onKeep(!kept)}>{kept ? "The server asks for none now" : "Keep it"}</Button>
    </div>
  );
}
