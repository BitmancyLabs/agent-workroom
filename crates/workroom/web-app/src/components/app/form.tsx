// The parts every form of the page is drawn with: a dialog that holds one form, a labelled field, a text input sized for
// it, a short choice drawn as pills, and the server's refusal said inside the form. Built from shadcn/ui; the page's own,
// not the design source's kit (components/workbench), which is a copy.
import { useEffect, useId, useRef, type FormEvent, type ReactNode, type RefObject } from "react";
import { flushSync } from "react-dom";
import { AlertTriangle } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";

/** A refusal of the server, in its own words, inside the form that was refused. It comes into view by itself: the button
 *  that was pressed is in view wherever a long form is scrolled to. */
export function Refusal({ text, id }: { text: string | null | undefined; id?: string }) {
  const at = useRef<HTMLParagraphElement>(null);
  useEffect(() => { if (text) at.current?.scrollIntoView({ block: "nearest" }); }, [text]);
  if (!text) return null;
  return (
    <p ref={at} id={id} role="alert" className="flex items-start gap-2 rounded-lg bg-destructive/10 px-3 py-2 text-sm text-destructive">
      <AlertTriangle className="mt-0.5 size-4 shrink-0" /><span className="min-w-0 break-words">{text}</span>
    </p>
  );
}

/** Draw what is wrong in a form (`say`), and put the focus into the first field it is about. Drawn at once: what the server
 *  answered is otherwise drawn a moment later, on a slow computer after the next frame, and the focus finds no such field. */
export function sayWrong(form: RefObject<HTMLFormElement | null>, say: () => void) {
  flushSync(say);
  form.current?.querySelector<HTMLElement>("[aria-invalid=true]")?.focus();
}

/** A dialog that holds one form: its title, a line of what it does, the fields, then Cancel and the one action, which stay
 *  in view while a form longer than the window scrolls behind them. `extra` is a second, quieter action, at the start of
 *  the row. Pressed with something missing, the first field that says so comes into view. */
export function FormDialog({ open, onOpenChange, title, description, children, submit, busy, busyText = "Saving…", onSubmit, id, submitId, wide, extra, className, cancel = "Cancel" }: {
  open: boolean; onOpenChange: (open: boolean) => void; title: ReactNode; description?: ReactNode; children: ReactNode;
  submit: string; busy?: boolean; busyText?: string; onSubmit: () => void; id: string; submitId?: string; wide?: boolean; extra?: ReactNode; className?: string;
  /** The button that closes it without its action, in words that fit: "Cancel" before anything is done, another word
   *  ("Close", "Later") once the thing is saved and there is nothing left to cancel, or null for none. */
  cancel?: string | null;
}) {
  const form = useRef<HTMLFormElement>(null);
  const go = (e: FormEvent) => {
    e.preventDefault();
    if (busy) return;
    onSubmit();
    // Once what is missing is drawn.
    requestAnimationFrame(() => {
      const missing = form.current?.querySelector<HTMLElement>("[aria-invalid=true]");
      missing?.focus({ preventScroll: true });
      missing?.scrollIntoView({ block: "center" });
    });
  };
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className={cn("kit max-h-[calc(100dvh-2rem)] scroll-pb-24 gap-5 [&_h2]:m-0 [&_p]:m-0 overflow-y-auto rounded-2xl p-5", wide ? "sm:max-w-xl" : "sm:max-w-lg", className)}>
        <form ref={form} id={id} noValidate onSubmit={go} className="grid gap-5">
          <DialogHeader>
            <DialogTitle className="text-balance font-display text-xl font-bold tracking-tight">{title}</DialogTitle>
            {description && <DialogDescription>{description}</DialogDescription>}
          </DialogHeader>
          {children}
          {/* In a window too low for both (a phone on its side, the keyboard open), the fields get the room. */}
          <DialogFooter className="sticky -bottom-5 z-10 -mx-5 -mb-5 flex-row flex-wrap justify-end rounded-b-2xl bg-[color-mix(in_oklab,var(--muted)_50%,var(--popover))] px-5 [@media(max-height:26rem)]:static">
            {extra}
            {cancel ? <Button type="button" variant="ghost" className="h-10 rounded-full px-4" onClick={() => onOpenChange(false)}>{cancel}</Button> : null}
            <Button type="submit" id={submitId ?? `${id}-save`} className="wb-glow wb-press h-10 rounded-full px-5">{busy ? busyText : submit}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** A labelled field: the label, a hint under it, the control, and what is wrong once there is something. */
export function Field({ label, hint, error, children, optional, id: given }: {
  label: string; hint?: ReactNode; error?: string | null; optional?: boolean; id?: string;
  children: (props: { id: string; "aria-describedby"?: string; "aria-invalid"?: boolean }) => ReactNode;
}) {
  const made = useId();
  const id = given ?? made;
  const hintId = `${id}-hint`, errId = `${id}-err`;
  const described = [hint ? hintId : "", error ? errId : ""].filter(Boolean).join(" ") || undefined;
  return (
    <div className="grid gap-1.5">
      <label htmlFor={id} className="text-sm font-semibold">
        {label}{optional && <span className="font-normal text-muted-foreground"> (optional)</span>}
      </label>
      {hint && <p id={hintId} className="-mt-1 text-xs text-muted-foreground">{hint}</p>}
      {children({ id, "aria-describedby": described, "aria-invalid": error ? true : undefined })}
      {error && <p id={errId} role="alert" className="text-xs font-medium text-destructive">{error}</p>}
    </div>
  );
}

/** A text input sized for a form in a dialog. */
export function TextInput({ mono, className, ...props }: React.ComponentProps<"input"> & { mono?: boolean }) {
  return <Input {...props} className={cn("h-10 rounded-lg", mono && "font-mono text-sm", className)} />;
}

/** A choice of two to four, drawn as pills in a row (a radio group): for the few choices a form leads with. */
export function Segmented<T extends string>({ name, label, options, value, onChange }: {
  name: string; label: string; options: { value: T; label: string }[]; value: T; onChange: (v: T) => void;
}) {
  return (
    <div role="radiogroup" aria-label={label} className="inline-flex w-fit flex-wrap gap-1 justify-self-start rounded-[1.25rem] bg-muted p-1">
      {options.map((o) => (
        <button
          key={o.value} type="button" role="radio" aria-checked={value === o.value} data-slot="segment" data-name={name} data-value={o.value}
          onClick={() => onChange(o.value)}
          className={cn(
            "wb-press min-h-8 rounded-2xl px-3 py-1.5 text-left text-sm font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
            value === o.value ? "bg-background text-foreground shadow-sm" : "text-muted-foreground hover:text-foreground",
          )}
        >{o.label}</button>
      ))}
    </div>
  );
}

/** The words for a name not given: the same in every form. */
export const NAME_FIRST = "Give it a name first.";
