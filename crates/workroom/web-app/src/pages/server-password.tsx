// The password a model server of the person's own may ask for, in the form that adds or changes its account. It is kept
// where API keys are, outside every sandbox, and never shown back: of one that is kept, the form says only that.
import { Button } from "@/components/ui/button";
import { Field, TextInput } from "@/components/app/form";

/** `had`: the account has one; `kept`: it stays, unless another is typed. */
export function ServerPassword({ value, onChange, kept, had, onKeep, error }: {
  value: string; onChange: (v: string) => void; kept: boolean; had: boolean; onKeep: (keep: boolean) => void; error?: string;
}) {
  return (
    <div className="grid gap-1.5">
      <Field label="Password" optional error={error}
        hint="Only if the server asks for one (vLLM and llama.cpp: --api-key; LM Studio: an API token). Workroom keeps it outside every sandbox and adds it to each request: agents never see it.">
        {(p) => <TextInput {...p} name="password" type="password" mono className="placeholder:font-sans" autoComplete="new-password" spellCheck={false}
          placeholder={kept ? "one is kept: type another to replace it" : undefined} value={value} onChange={(e) => onChange(e.target.value)} />}
      </Field>
      {had && !value.trim() && (
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
          <span id="account-password-kept">{kept ? "A password is kept for it." : "Saving takes the password away from this computer."}</span>
          <Button type="button" id="account-password-keep" size="sm" variant="outline" onClick={() => onKeep(!kept)}>{kept ? "The server asks for none now" : "Keep it"}</Button>
        </div>
      )}
    </div>
  );
}
