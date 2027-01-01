// What stands beside the tasks that need the person: those that wait for whoever drives them (another task, a
// coordinator, a script), shown apart and never counted as the person's, and the card of an answer that is ready to read.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { type ReactNode } from "react";
import { MessageSquareText } from "lucide-react";
import { cn } from "@/lib/utils";
import { placeOfRow } from "../lib/attempts";
import { placeName } from "../lib/chats";
import { useHere } from "../lib/here";
import { othersOf } from "../lib/move";
import { useNav } from "../lib/route";
import { CLOSE_WORDS } from "../lib/words";
import { closeTask } from "../task/done";
import { MoveLine } from "../task/MoveLine";
import { CLOSE_TITLE } from "../task/offers";
import { CardButton, WaitCard } from "../task/WaitCard";

/** `st`: the open organization's part of the state (`here.st`). */
export function OtherMoves({ st, id, className }: { st: any; id: string; className?: string }) {
  const { go } = useNav();
  const here = useHere();
  const others = othersOf(st);
  if (!others.length) return null;
  return (
    <section id={id} aria-labelledby={`${id}-h`} className={cn("flex min-w-0 flex-col gap-2", className)}>
      <div className="flex flex-wrap items-baseline gap-x-2 gap-y-0.5">
        <h2 id={`${id}-h`} className="m-0 font-display text-base font-semibold tracking-tight">Waiting for someone else</h2>
        <span className="others-n wb-num rounded-full bg-muted px-2 text-xs font-semibold leading-5 text-muted-foreground">{others.length}</span>
        <span className="text-xs text-muted-foreground">nothing for you to do: whoever started them looks at them next</span>
      </div>
      <div className="flex min-w-0 flex-col divide-y divide-border rounded-2xl border border-border bg-card">{others.map((t) => (
        <button key={t.id} type="button" data-task={t.id} onClick={() => go(placeOfRow(t))}
          className="flex min-h-11 min-w-0 flex-wrap items-baseline gap-x-3 gap-y-0.5 rounded-lg border-0 bg-transparent px-4 py-2 text-left hover:bg-muted focus-visible:outline-2 focus-visible:outline-ring">
          <span className="min-w-0 flex-[1_1_16rem]"><span className="text-sm font-medium text-foreground wrap-anywhere">{t.title}</span>
            <span className="text-xs text-muted-foreground">{` · ${here?.nameOf(t.project_id) ?? placeName(st, t.project_id)}`}</span></span>
          <MoveLine task={t} className="min-w-0" />
        </button>
      ))}</div>
    </section>
  );
}

/** A task that changed no file has an answer to read: nothing waits on it, so none of its buttons is the main one. */
export function AnswerCard({ t, at, said, open }: { t: any; at: { "data-task": number; project: string; ts: number; title: string; from?: string; later: ReactNode }; said: ReactNode; open: (label: string) => ReactNode }) {
  return (
    <WaitCard {...at} data-answer="" tone="grey" icon={MessageSquareText} kind="Answer ready to read"
      actions={<>{open("Read it")}<CardButton className="need-close" title={CLOSE_TITLE} onClick={() => void closeTask(t.id)}>{CLOSE_WORDS}</CardButton></>}>
      {said}
      <MoveLine task={t} />
    </WaitCard>
  );
}
