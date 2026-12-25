// What a Finish that opens a pull request asks: the repository and the change, as every Finish says them, and the title
// and the text it is opened with, which the person may change. Both are shown as they are written, not as GitHub draws
// them: a comment or a name in them is seen here. What they do online, and why they cannot be sent, is the server's to
// say (engine/pull_text.rs).
import { useCallback, useEffect, useId, useRef, useState, type ReactNode } from "react";
import { AlertDialog, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle } from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Textarea } from "@/components/ui/textarea";
import { api } from "../lib/api";
import { capital } from "../lib/words";

export type Words = { title: string; text: string };
/** The words as the server has them: `by` whom, `old` where the work changed after them, what they do online, and the
 *  repository's own template where nobody wrote any. */
export type Says = Words & { by: "agent" | "person" | ""; old: boolean; does: string[]; template: string | null };
type Ask = { id: number; title: string; body: string; yes: string; says: Says };
type Look = { does: string[]; why: string };

// What was typed and not sent yet, by task: closing the question, or a refusal, loses nothing.
const typed = new Map<number, Words>();
export const sentWords = (id: number) => typed.delete(id);

const whose = ({ by, old }: Says) =>
  (by === "agent" ? "The agent drafted these words. Read them: they are sent in your name." : by === "person" ? "These are the words you wrote before." : "Nobody wrote anything for it yet, so it says only this.")
  + (old ? " The work changed after that." : "");

/** `[dialog, ask]`: render the dialog; `ask` gives the title and the text to send, or null for not yet. */
export function useOnlineAsk(): [ReactNode, (ask: Ask) => Promise<Words | null>] {
  const [ask, setAsk] = useState<Ask | null>(null);
  const [words, setWords] = useState<Words>({ title: "", text: "" });
  const [look, setLook] = useState<Look>({ does: [], why: "" });
  const [busy, setBusy] = useState(false);
  const [back, setBack] = useState(false);
  const done = useRef<(w: Words | null) => void>(() => undefined);
  const now = useRef(words);
  const field = useId();
  const open = useCallback((a: Ask) => new Promise<Words | null>((r) => {
    const first = typed.get(a.id) ?? { title: a.says.title, text: a.says.text };
    done.current = r; now.current = first; setWords(first); setLook({ does: a.says.does, why: "" }); setBusy(false); setBack(typed.has(a.id)); setAsk(a);
  }), []);
  const end = (w: Words | null) => { setAsk(null); done.current(w); };
  const change = (part: Partial<Words>) => {
    const next = { ...words, ...part };
    now.current = next; setWords(next);
    if (ask) typed.set(ask.id, next);
  };
  const asked = useCallback((id: number, w: Words) => api<Look>("POST", `/api/tasks/${id}/pull-words`, w), []);
  // Said again a moment after the typing stops.
  const id = ask?.id;
  useEffect(() => {
    if (id === undefined) return;
    const t = setTimeout(() => void asked(id, words).then((l) => { if (now.current === words) setLook(l); }, () => undefined), 300);
    return () => clearTimeout(t);
  }, [id, words, asked]);
  const send = async () => {
    if (!ask) return;
    setBusy(true);
    try {
      const l = await asked(ask.id, words);
      setLook(l);
      if (!l.why) return end(words);
    } catch (e) { setLook({ does: [], why: (e as Error).message }); }
    setBusy(false);
  };
  const template = ask?.says.template;
  const dialog = (
    <AlertDialog open={ask !== null} onOpenChange={(o: boolean) => { if (!o && ask) end(null); }}>
      <AlertDialogContent id="online-ask" className="max-h-[85dvh] grid-cols-[minmax(0,1fr)] overflow-y-auto data-[size=default]:sm:max-w-xl">
        <AlertDialogHeader>
          <AlertDialogTitle>{ask?.title}</AlertDialogTitle>
          <AlertDialogDescription>{ask?.body}</AlertDialogDescription>
        </AlertDialogHeader>
        {ask ? <div className="flex min-w-0 flex-col gap-3">
          <p data-whose className="text-xs text-muted-foreground">{back ? "This is what you typed here before and did not send." : whose(ask.says)}</p>
          <div className="flex min-w-0 flex-col gap-1.5">
            <Label htmlFor={`${field}-title`}>Title</Label>
            <Input id={`${field}-title`} data-online-title value={words.title} disabled={busy} onChange={(e) => change({ title: e.target.value })} />
          </div>
          <div className="flex min-w-0 flex-col gap-1.5">
            <Label htmlFor={`${field}-text`}>Text</Label>
            <Textarea id={`${field}-text`} data-online-text className="max-h-[40dvh] min-h-28 font-mono text-xs" value={words.text} disabled={busy} onChange={(e) => change({ text: e.target.value })} />
          </div>
          {template ? <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
            <span>The repository has a template for this text, and nobody filled it in.</span>
            <Button size="sm" variant="outline" data-use-template disabled={busy || words.text === template} onClick={() => change({ text: template })}>Start from it</Button>
          </div> : null}
          {look.does.length ? <ul data-online-does className="list-disc pl-4 text-xs break-words">{look.does.map((d) => <li key={d}>{d}</li>)}</ul> : null}
          {look.why ? <p role="alert" data-online-why className="text-sm break-words text-destructive">{`${capital(look.why)}.`}</p> : null}
        </div> : null}
        <AlertDialogFooter>
          <Button variant="outline" onClick={() => end(null)}>Not yet</Button>
          <Button disabled={busy || !words.title.trim()} onClick={() => void send()}>{ask?.yes}</Button>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
  return [dialog, open];
}
