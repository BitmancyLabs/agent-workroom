// A new backup code, shown this once: in Settings, Signing in, and on the form over a page whose sign-in ended. The
// sign-in page (web/signin.html) shows one in the same words. The code is in the state of whoever shows it and nowhere
// else, and goes with this part.
import { Fragment, useEffect, useRef, useState, type FormEvent } from "react";
import { Check, Copy } from "lucide-react";
import { Button } from "@/components/ui/button";
import { copyText } from "@/components/workbench/copy";

const COPIED = "Copied. Paste it into your password manager.";
const NOT_COPIED = "This browser does not let the page copy. The code is selected: copy it yourself, or write it down.";

/** Copies what `el` shows by selecting it, which works without https and under an open <dialog>, where copyText's own
 *  field cannot be selected. It stays selected, for a browser that refuses this too. */
function copyShown(el: HTMLElement): boolean {
  getSelection()?.selectAllChildren(el);
  try { return document.execCommand("copy"); } catch { return false; }
}

/** Which of a form's buttons sent it, by its id. A click on the cover is kept from the page (lib/signin.ts), so every
 *  button that can stand there sends its form, and is told by this. */
export const pressed = (e: FormEvent) => (e.nativeEvent as SubmitEvent).submitter?.id;

/** `said`: what has happened, in a sentence. `done`: the button that goes on, and what it does. */
export function ShownCode({ code, said, done, onDone }: { code: string; said: string; done: string; onDone: () => void }) {
  const title = useRef<HTMLHeadingElement>(null), shown = useRef<HTMLElement>(null);
  const [copied, setCopied] = useState<boolean | null>(null);
  useEffect(() => { title.current?.focus(); title.current?.scrollIntoView({ block: "nearest" }); }, []);
  const copy = async () => setCopied((window.isSecureContext && await copyText(code)) || copyShown(shown.current!));
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (pressed(e) === "backup-code-copy") void copy(); else onDone();
  };
  const groups = code.split("-");
  return (
    <form id="shown-code" onSubmit={submit} className="kit grid max-w-md gap-4 [&_h3]:m-0 [&_p]:m-0">
      <h3 ref={title} tabIndex={-1} className="text-balance font-display text-lg font-bold tracking-tight outline-none">Your new backup code</h3>
      <p className="text-sm">{said}</p>
      <code ref={shown} id="new-backup-code" className="select-all rounded-lg bg-muted px-3 py-2 font-mono text-lg leading-relaxed">
        {groups.map((g, i) => <Fragment key={i}>{g}{i < groups.length - 1 ? <>-<wbr /></> : null}</Fragment>)}
      </code>
      <p className="text-sm"><b>It is not shown again.</b> Write it down, or keep it in your password manager, but not on a note beside this device. If you forget the password, you choose a new one with it.</p>
      <div className="flex flex-wrap items-center gap-2">
        <Button type="submit" id="backup-code-copy" variant="outline" className="h-10 rounded-full px-4">
          {copied ? <Check /> : <Copy />}Copy
        </Button>
        <Button type="submit" id="backup-code-done" className="wb-press h-10 rounded-full px-5">{done}</Button>
      </div>
      <p role="status" id="backup-code-copied" className="text-sm font-medium">{copied === null ? "" : copied ? COPIED : NOT_COPIED}</p>
    </form>
  );
}
