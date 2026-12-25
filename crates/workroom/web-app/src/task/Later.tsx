// Later: put aside what a task waits for, until a time or until something happens (engine/later.rs). One menu, on the cards
// of Needs you and with the buttons of a task's page; the line at the end of Needs you that opens what is put aside; and
// the line on a task's own page that says so.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState, type ReactElement } from "react";
import { Clock3 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuGroup, DropdownMenuItem, DropdownMenuLabel, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import { Field, FormDialog } from "@/components/app/form";
import { cn } from "@/lib/utils";
import { useHere } from "../lib/here";
import { asidesOf, moveOf } from "../lib/move";
import { useNav } from "../lib/route";
import { restEnds } from "../lib/time";
import { asideWords, bringBack, fieldsOf, laterTimes, momentOf, putAside, untilWords } from "../lib/putAside";
import { CardButton } from "./WaitCard";

/** `trigger`: the button that opens it, in the look of the place it is in. */
export function LaterMenu({ task, trigger }: { task: any; trigger?: ReactElement }) {
  const [picking, setPicking] = useState(false);
  // Worked out each time it opens, by the clock of that moment.
  const [now, setNow] = useState(() => new Date());
  const move = moveOf(task);
  // What waited on it when the menu was opened: what comes while it stands open they may not have seen.
  const [shown, setShown] = useState<string[]>();
  const waits = move.why === "asks";
  return (
    <>
      <DropdownMenu onOpenChange={(open) => { if (open) { setNow(new Date()); setShown(move.waits_for); } }}>
        <DropdownMenuTrigger render={trigger ?? <CardButton quiet className="need-aside ml-auto" title="Put this aside: it leaves Needs you and comes back by itself" />}>{trigger ? "Later…" : <><Clock3 aria-hidden />Later</>}</DropdownMenuTrigger>
        <DropdownMenuContent align="end" collisionPadding={8} className="w-72" data-later={task.id}>
          {move.not_later ? <DropdownMenuGroup><DropdownMenuLabel className="whitespace-normal text-pretty" data-not-later>{`This can't be put aside. ${move.not_later}.`}</DropdownMenuLabel></DropdownMenuGroup> : (
            <DropdownMenuGroup>
              <DropdownMenuLabel className="whitespace-normal text-pretty">{waits ? "Leaves Needs you until then. The agent waits meanwhile." : "Leaves Needs you until then."}</DropdownMenuLabel>
              {move.goes_on ? <DropdownMenuLabel className="whitespace-normal text-pretty" data-goes-on>{`Its workflow moves it on by itself ${restEnds(move.goes_on)}. It comes back before that.`}</DropdownMenuLabel> : null}
              {laterTimes(now, move.goes_on).map((t) => (
                <DropdownMenuItem key={t.id} data-until={t.id} className="min-h-10 px-2" onClick={() => void putAside(task.id, shown, t.at)}>
                  <span className="flex-1">{t.words}</span><span className="wb-num text-xs text-muted-foreground">{restEnds(t.at)}</span>
                </DropdownMenuItem>
              ))}
              <DropdownMenuItem data-until="pick" className="min-h-10 px-2" onClick={() => setPicking(true)}>Pick a time…</DropdownMenuItem>
              <DropdownMenuItem data-until="something" className="min-h-10 px-2" onClick={() => void putAside(task.id, shown)}>Until something happens</DropdownMenuItem>
            </DropdownMenuGroup>
          )}
        </DropdownMenuContent>
      </DropdownMenu>
      {picking ? <PickTime task={task} shown={shown} onClose={() => setPicking(false)} /> : null}
    </>
  );
}

function PickTime({ task, shown, onClose }: { task: any; shown?: string[]; onClose: () => void }) {
  const [start] = useState(() => fieldsOf(laterTimes().find((t) => t.id === "tomorrow")!.at));
  const [day, setDay] = useState(start.day);
  const [time, setTime] = useState(start.time);
  const [wrong, setWrong] = useState("");
  const [busy, setBusy] = useState(false);
  const at = momentOf(day, time);
  const save = async () => {
    if (!at) return setWrong("Pick a day and a time.");
    if (at * 1000 <= Date.now()) return setWrong("That time is over already. Pick a later one.");
    setBusy(true);
    await putAside(task.id, shown, at);
    onClose();
  };
  const field = "h-10 border-solid";
  return (
    <FormDialog id="later-pick" open onOpenChange={(open) => { if (!open) onClose(); }} title="Put aside until" description={task.title} submit="Put aside" busy={busy} onSubmit={() => void save()} className="sm:max-w-sm">
      <div className="grid items-start gap-4 min-[26rem]:grid-cols-2">
        <Field label="Day" id="later-day" error={wrong}>{(p) => <Input {...p} type="date" className={field} value={day} min={fieldsOf(Date.now() / 1000).day} onChange={(e) => { setDay(e.target.value); setWrong(""); }} />}</Field>
        <Field label="Time" id="later-time">{(p) => <Input {...p} type="time" className={field} value={time} onChange={(e) => { setTime(e.target.value); setWrong(""); }} />}</Field>
      </div>
      {at && move(task) && at > move(task)! ? <p className="text-sm text-muted-foreground">{`Its workflow moves it on by itself ${restEnds(move(task)!)}. It comes back before that.`}</p> : null}
    </FormDialog>
  );
}
const move = (task: any) => moveOf(task).goes_on;

/** What is put aside, behind one quiet line at the end of Needs you. `st`: the open organization's part of the state. */
export function PutAside({ st }: { st: any }) {
  const { go } = useNav();
  const here = useHere();
  const [open, setOpen] = useState(false);
  // The one that comes back first, first; those that wait for something to happen, last.
  const due = (t: any) => moveOf(t).later?.until || Infinity;
  const list = [...asidesOf(st)].sort((a, b) => (due(a) === due(b) ? a.id - b.id : due(a) - due(b)));
  if (!list.length) return null;
  return (
    <section id="needs-aside" aria-label="Put aside" className="flex w-full min-w-0 flex-col items-start gap-2">
      <Button type="button" variant="ghost" size="sm" className="min-h-10 rounded-full px-3 text-muted-foreground" aria-expanded={open} onClick={() => setOpen(!open)}>
        <Clock3 aria-hidden /><span><span className="aside-n wb-num">{list.length}</span> put aside</span></Button>
      {open ? <ul className="m-0 flex w-full max-w-3xl min-w-0 list-none flex-col divide-y divide-border rounded-2xl border border-border bg-card p-0">{list.map((t) => (
        <li key={t.id} data-task={t.id} className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 px-4 py-2">
          <button type="button" onClick={() => go(`task-${t.id}`)} className="min-w-0 flex-[1_1_16rem] rounded-lg border-0 bg-transparent p-0 py-1 text-left hover:underline focus-visible:outline-2 focus-visible:outline-ring">
            <span className="text-sm font-medium text-foreground wrap-anywhere">{t.title}</span><span className="text-xs text-muted-foreground">{` · ${here?.nameOf(t.project_id) ?? ""}`}</span></button>
          <span className="aside-until text-xs text-muted-foreground">{untilWords(moveOf(t).later!.until).replace(/^until (?!something)/, "back ")}</span>
          <Button type="button" variant="outline" size="sm" className="aside-back wb-press min-h-9 rounded-full px-3" aria-label={`Bring back ${t.title} now`} onClick={() => void bringBack(t.id)}>Bring back now</Button>
        </li>
      ))}</ul> : null}
    </section>
  );
}

/** On the task's own page, where it stands as it did: that it is put aside, and the way back. */
export function AsideLine({ task, className }: { task: any; className?: string }) {
  if (!moveOf(task).later) return null;
  return (
    <div id="t-aside" className={cn("dim small flex flex-wrap items-center gap-x-2", className)}>
      <span>{asideWords(task).replace(/^p/, "P")}</span>
      <Button type="button" variant="link" size="sm" className="aside-back h-7 px-0" onClick={() => void bringBack(task.id)}>Bring back now</Button>
    </div>
  );
}
