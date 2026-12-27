// The key a model server of the person's own may ask for, in the form that adds or changes its account. It is kept where a
// provider's keys are, outside every sandbox, and never shown back: of one that is kept, the form says only that. (In the
// settings it is `wants_password`: it is one word that the server's own settings chose.)
import { Button } from "@/components/ui/button";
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

/** Of an account that has a key: whether it stays. `elsewhere`: the form's address is of another server than the key's. */
export function KeptPassword({ kept, elsewhere, onKeep }: { kept: boolean; elsewhere: boolean; onKeep: (keep: boolean) => void }) {
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
      <span id="account-password-kept">{kept ? (elsewhere ? "The key that is kept is for the old address alone." : "A key is kept for it.") : "Saving takes the key away from this computer."}</span>
      <Button type="button" id="account-password-keep" size="sm" variant="outline" onClick={() => onKeep(!kept)}>{kept ? "The server asks for none now" : "Keep it"}</Button>
    </div>
  );
}
