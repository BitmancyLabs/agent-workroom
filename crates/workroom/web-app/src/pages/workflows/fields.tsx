// The small fields the forms of a workflow and of a step are made of.
import { useEffect, useState, type ReactNode } from "react";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { cn } from "@/lib/utils";

export function Field({ label, htmlFor, children, hint }: { label: string; htmlFor?: string; children: ReactNode; hint?: ReactNode }) {
  return (
    <div className="grid grid-cols-1 gap-1.5">
      <Label htmlFor={htmlFor} className="text-xs font-semibold text-muted-foreground">{label}</Label>
      {children}
      {hint && <p className="text-xs text-muted-foreground">{hint}</p>}
    </div>
  );
}

// A text field that changes the text when the person leaves it or presses Enter, not with each letter.
export function Commit({ id, value, onCommit, label, mono, numeric, placeholder, disabled }: { id: string; value: string; onCommit: (v: string) => void; label: string; mono?: boolean; numeric?: boolean; placeholder?: string; disabled?: boolean }) {
  const [v, setV] = useState(value);
  useEffect(() => setV(value), [value]);
  const done = () => { if (v.trim() !== value) onCommit(v.trim()); };
  return (
    <Input id={id} aria-label={label} value={v} disabled={disabled} placeholder={placeholder} inputMode={numeric ? "numeric" : undefined} className={cn("h-9", mono && "font-mono text-xs")}
      onChange={(e) => setV(e.target.value)} onBlur={done} onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); done(); } }} />
  );
}

// A limit: a whole number, or empty for none. What is no such number goes into the text as it is, and the program says
// what is wrong with it.
export function Limit({ id, label, hint, value, onCommit, disabled }: { id: string; label: string; hint: string; value: number | undefined; onCommit: (v: string | number) => void; disabled?: boolean }) {
  return (
    <Field label={label} htmlFor={id} hint={hint}>
      <Commit id={id} label={label} value={value === undefined ? "" : String(value)} placeholder="No limit" numeric disabled={disabled}
        onCommit={(v) => onCommit(/^\d{1,9}$/.test(v) ? Number(v) : v)} />
    </Field>
  );
}
