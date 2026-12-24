// The note that a newer version of the project is online, and its button: Workroom fetches again and brings the
// project's copy up to date, then this task from it when its work is at rest. What it did, or why not, comes back in the
// server's words. Where work finished here and the newest version changed the same things, the person is asked what
// becomes of the two: a finished task's agent combines them, or the newest version is used and the finished work is set
// aside, only from the version named in the question, or nothing changes.
import { useRef, useState, type ReactNode } from "react";
import {
  AlertDialog, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { Said } from "@/components/app/said";
import { logAction } from "@/components/workbench/log";
import { act, api, type ApiError } from "../lib/api";
import { openTask, useOpenTask } from "../lib/openTask";
import { toast } from "../lib/toast";
import { NOTE_MAX, type Block } from "./conversation";

// `combine`: the finished task whose agent can combine the two; `under_way`: it is at it, or waits to be finished.
type Combine = { task: number; title: string; under_way: boolean };
type Clash = { head: string; files: string[]; work: string[]; commits: number; kept: string; combine?: Combine | null };
type Answer = "combine" | "newest" | "open" | "";

export function Behind({ b }: { b: Block & { t: "behind" } }) {
  const [busy, setBusy] = useState(false);
  const [dialog, ask] = useClashAsk();
  const openHere = useOpenTask();
  const go = async () => {
    setBusy(true);
    let clash = undefined as Clash | undefined;
    const update = (more = {}) => api<{ said: string; combines?: number }>("POST", `/api/projects/${b.project}/update-base`, { ...(b.task ? { task: b.task } : {}), ...more });
    let r = await act(() => update().catch((e: ApiError) => {
      clash = e.api?.clash as Clash | undefined;
      if (clash) return null;
      throw e;
    }));
    if (clash) {
      const { head, combine } = clash, answer = await ask(clash);
      if (answer === "open" && combine) openHere(combine.task);
      if (answer === "newest") r = await act(() => update({ set_aside: head }));
      if (answer === "combine" && combine) r = await act(() => update({ combine: combine.task }));
    }
    setBusy(false);
    const other = r?.combines && r.combines !== b.task ? r.combines : 0;
    if (r?.said) toast(r.said, false, other ? { label: "Open it", run: () => openTask(other) } : null);
  };
  return <div className="event warn behind" data-kind="note">
    <Said text={b.text} more={b.more} max={NOTE_MAX} />
    {b.done ? null : <button type="button" className="link base-update" disabled={busy} onClick={() => void go()}
      title={b.clash ? "Asks you first what becomes of the two versions" : "Brings the newer changes into this project, and into this task (when the agent's turn ends, if one runs)"}>
      {busy ? "Getting it…" : b.clash ? "Combine the two" : "Get the newest version"}</button>}
    {dialog}
  </div>;
}

function useClashAsk(): [ReactNode, (c: Clash) => Promise<Answer>] {
  const [clash, setClash] = useState<Clash | null>(null);
  const resolve = useRef<(a: Answer) => void>(() => undefined);
  const ask = (c: Clash) => new Promise<Answer>((r) => { resolve.current = r; setClash(c); });
  const answer = (a: Answer) => {
    logAction("confirm.newest-version", { answer: a || "leave" });
    setClash(null);
    resolve.current(a);
  };
  return [clash ? <ClashAsk c={clash} answer={answer} /> : null, ask];
}

const list = (items: string[]) => <span className="my-2 block">{items.map((x, i) => <span key={i} className="block break-words">• {x}</span>)}</span>;

// What is asked before anything becomes of the two versions. The safe answer comes first; the last is the way on that
// loses nothing, where there is one.
function ClashAsk({ c, answer }: { c: Clash; answer: (a: Answer) => void }) {
  const more = c.commits - c.work.length, who = c.combine;
  return (
    <AlertDialog open onOpenChange={(open: boolean) => { if (!open) answer(""); }}>
      <AlertDialogContent className="max-h-[calc(100dvh-2rem)] overflow-y-auto data-[size=default]:sm:max-w-xl">
        <AlertDialogHeader>
          <AlertDialogTitle>{who ? "Combine the work finished here with the newest version?" : "Use the newest version instead of the work finished here?"}</AlertDialogTitle>
          <AlertDialogDescription>
            <span className="block">This was finished here and is not online:</span>
            {list(more > 0 && c.work.length >= 6 ? [...c.work, `and ${more} more`] : c.work)}
            <span className="block">The newest version changed the same {c.files.length === 1 ? "file" : "files"} in its own way, so Workroom cannot join the two by itself:</span>
            {list(c.files.length > 6 ? [...c.files.slice(0, 6), `and ${c.files.length - 6} more`] : c.files)}
            {who?.under_way ? <span className="mb-2 block">The agent of “{who.title}” is asked to combine them already. Open that task to see how far it is, and press Finish there when the result is right.</span>
              : who ? <span className="mb-2 block">The agent that did “{who.title}” can combine them, so that both stay. You look at the result before it goes in, and nothing changes in the project until then.</span> : null}
            <span className="block">If you use the newest version, the work finished here is set aside, not deleted. It is kept as {c.kept}, and an agent can bring back anything you miss.</span>
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter className="flex-wrap">
          <Button variant="outline" onClick={() => answer("")}>Leave it as it is</Button>
          <Button variant={who ? "outline" : "default"} onClick={() => answer("newest")}>Use the newest version</Button>
          {who ? <Button onClick={() => answer(who.under_way ? "open" : "combine")}>{who.under_way ? "Open that task" : "Have its agent combine them"}</Button> : null}
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
