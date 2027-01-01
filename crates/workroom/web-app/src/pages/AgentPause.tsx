// Pausing a named agent and starting it again, on the Agents page: the button on its card, what the card says while it is
// paused, and the box each press opens (docs/agents.md, "Pause an agent"). The server holds the agent
// (engine/agent_stop.rs); what is shown here is what it answers.
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Pause, Play, Square } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Label } from "@/components/ui/label";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import { logAction } from "@/components/workbench/log";
import { cn } from "@/lib/utils";
import { act, api } from "../lib/api";
import { againAgents, agentsPath, type AgentPause } from "../lib/queries";
import { place, useNav } from "../lib/route";
import { restEnds } from "../lib/time";
import { toast } from "../lib/toast";

/** The agent a box is about. `life`: which one of its id, for one that is there no more. */
export type PauseOf = { org: string; id: string; name: string; life?: number };
/** The box that is open: for a pause, or for the start after it. */
export type PauseAsk = PauseOf & { what: "pause" | "again" };

const count = (n: number, one: string, more = `${one}s`) => `${n} ${n === 1 ? one : more}`;
const running = (p: AgentPause) => (p.turns ? `${count(p.turns, "turn")} of it ${p.turns === 1 ? "runs" : "run"} now, in ${count(p.tasks, "task")}.` : "No turn of it runs now.");
const pathOf = (a: PauseOf) => `${agentsPath(a.org)}/${encodeURIComponent(a.id)}`;
const pauseQuery = (a: PauseOf) => ({
  queryKey: ["org-agents", a.org, "pause", a.id, a.life ?? ""],
  queryFn: () => api<AgentPause>("GET", `${pathOf(a)}/pause${a.life === undefined ? "" : `?life=${a.life}`}`),
});

/** Pauses the agent, and says what became of its turns: one that could not be stopped is named. */
async function pauseNow(a: PauseOf, how: "stop" | "finish"): Promise<boolean> {
  logAction("agent.pause", { id: a.id, how });
  const r = await act(() => api<AgentPause>("POST", `${pathOf(a)}/pause`, { how, ...(a.life === undefined ? {} : { life: a.life }) }), null);
  if (!r) return false;
  const left = r.not_stopped ?? [], ended = r.ended?.length ?? 0;
  if (left.length) toast(`Paused ${a.name}, but ${left.length === 1 ? "one turn" : `${left.length} turns`} could not be stopped: ${left.map((t) => `“${t.title}”`).join(", ")}. Open ${left.length === 1 ? "that task" : "those tasks"} and press Stop.`, true);
  else toast(`Paused ${a.name}: nothing starts as it until you start it again.${ended ? ` ${ended === 1 ? "One turn was" : `${ended} turns were`} stopped, and ${ended === 1 ? "goes" : "go"} on then.` : ""}`);
  await againAgents(a.org);
  return true;
}

/** The button on the card of an agent that is not paused. */
export function PauseButton({ name, onPress }: { name: string; onPress: () => void }) {
  return (
    <Button variant="ghost" size="icon-sm" className="ag-pause wb-press rounded-full" title={`Pause ${name}: nothing starts as it until you start it again`} aria-label={`Pause ${name}`} onClick={onPress}>
      <Pause />
    </Button>
  );
}

/** What the card says while its agent is paused, and what can be done about it. */
export function PausedStrip({ of, p, onAgain, className }: { of: PauseOf; p: AgentPause; onAgain: () => void; className?: string }) {
  const [busy, setBusy] = useState(false);
  const waits = (p.stopped?.length ?? 0) + (p.waiting?.length ?? 0);
  const stop = async () => { setBusy(true); await pauseNow(of, "stop"); setBusy(false); };
  return (
    <div data-slot="agent-paused" className={cn("flex w-full flex-wrap items-center gap-x-3 gap-y-2 rounded-xl bg-muted px-3 py-2 text-sm", className)}>
      <span role="status" className="min-w-0 flex-1 basis-48">
        <b className="font-semibold">{`Paused since ${restEnds(p.since ?? 0)}`}</b>
        <span className="block text-xs text-muted-foreground">
          {p.turns ? <span data-slot="still-runs">{`${count(p.turns, "turn")} still ${p.turns === 1 ? "runs" : "run"}. `}</span> : null}
          <span data-slot="waits">{waits ? `${count(waits, "thing")} ${waits === 1 ? "waits" : "wait"} for it.` : "Nothing waits for it."}</span>
        </span>
      </span>
      <span className="flex flex-wrap items-center gap-2">
        {p.turns ? <Button size="sm" variant="outline" className="ag-stop-now wb-press rounded-full" disabled={busy} onClick={() => void stop()}><Square />{busy ? "Stopping…" : "Stop now"}</Button> : null}
        <Button size="sm" className="ag-again wb-press rounded-full" onClick={onAgain}><Play />Start again</Button>
      </span>
    </div>
  );
}

const HOW = [
  { how: "stop", name: "Stop now", about: "What each has written so far is kept, and it goes on from there when you start the agent again." },
  { how: "finish", name: "Let running turns finish", about: "They end as usual. What would come after them waits." },
] as const;

function PauseForm({ of, p, onClose }: { of: PauseOf; p: AgentPause; onClose: () => void }) {
  const [how, setHow] = useState<"stop" | "finish">("stop");
  const [busy, setBusy] = useState(false);
  const pause = async () => { setBusy(true); if (await pauseNow(of, how)) onClose(); else setBusy(false); };
  return (
    <>
      <p id="pause-runs" role="status" className="text-sm font-semibold">{running(p)}</p>
      <div role="radiogroup" aria-label="Its running turns" className="grid gap-2">
        {HOW.map((h) => (
          <Label key={h.how} htmlFor={`pause-${h.how}`} className="flex min-h-10 cursor-pointer items-start gap-2.5 rounded-xl border p-3 text-sm">
            <input id={`pause-${h.how}`} type="radio" name="pause-how" className="mt-0.5 size-4 flex-none accent-primary" checked={how === h.how} onChange={() => setHow(h.how)} />
            <span className="grid gap-0.5"><span className="font-semibold">{h.name}</span><span className="text-xs font-normal text-muted-foreground">{h.about}</span></span>
          </Label>
        ))}
      </div>
      <Foot onClose={onClose}><Button id="pause-yes" type="button" className="wb-press h-10 rounded-full px-5" disabled={busy} onClick={() => void pause()}><Pause />{busy ? "Pausing…" : "Pause"}</Button></Foot>
    </>
  );
}

function Held({ title, id, list, onOpen }: { title: string; id: string; list: NonNullable<AgentPause["waiting"]>; onOpen: (where: string) => void }) {
  return (
    <section id={id} aria-label={title} className="grid grid-cols-[minmax(0,1fr)] gap-1">
      <h3 className="text-xs font-semibold text-muted-foreground">{`${title} (${list.length})`}</h3>
      <ul className="divide-y rounded-xl border">
        {list.map((h, i) => (
          <li key={`${h.task}-${i}`} data-task={h.task} className="flex min-w-0 items-center gap-3 px-3 py-2 text-sm">
            <button type="button" className="min-h-6 min-w-0 flex-1 truncate text-left font-medium underline-offset-4 hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" title={h.title}
              onClick={() => onOpen(h.room ? place("team", [String(h.room)]) : `task-${h.task}`)}>{h.title}</button>
            <span className="max-w-1/2 flex-none truncate text-xs text-muted-foreground">{h.what}</span>
          </li>
        ))}
      </ul>
    </section>
  );
}

function AgainForm({ of, p, onClose }: { of: PauseOf; p: AgentPause; onClose: () => void }) {
  const { go } = useNav();
  const [busy, setBusy] = useState(false);
  const stopped = p.stopped ?? [], waiting = p.waiting ?? [];
  const open = (where: string) => { onClose(); go(where); };
  const again = async () => {
    setBusy(true);
    logAction("agent.resume", { id: of.id });
    const r = await act(() => api("POST", `${pathOf(of)}/resume`, { how: "all", ...(of.life === undefined ? {} : { life: of.life }) }), `Started ${of.name} again.`);
    await againAgents(of.org);
    if (r) onClose(); else setBusy(false);
  };
  return (
    <>
      {stopped.length || waiting.length ? (
        <>
          <Label htmlFor="again-all" className="flex min-h-10 items-start gap-2.5 rounded-xl border p-3 text-sm">
            <input id="again-all" type="radio" name="again-how" className="mt-0.5 size-4 flex-none accent-primary" checked readOnly />
            <span className="grid gap-0.5"><span className="font-semibold">Go on with everything</span>
              <span className="text-xs font-normal text-muted-foreground">The stopped turns first, then what waited, in the line's order. Each starts once, as there is room.</span></span>
          </Label>
          <div className="grid max-h-72 grid-cols-[minmax(0,1fr)] gap-3 overflow-y-auto">
            {stopped.length ? <Held id="again-stopped" title="Stopped turns" list={stopped} onOpen={open} /> : null}
            {waiting.length ? <Held id="again-waiting" title="Waited meanwhile" list={waiting} onOpen={open} /> : null}
          </div>
        </>
      ) : <p id="again-nothing" className="text-sm">Nothing was stopped, and nothing waits for it.</p>}
      <Foot onClose={onClose}><Button id="again-yes" type="button" className="wb-press h-10 rounded-full px-5" disabled={busy} onClick={() => void again()}><Play />{busy ? "Starting…" : "Start again"}</Button></Foot>
    </>
  );
}

function Foot({ onClose, children }: { onClose: () => void; children: React.ReactNode }) {
  return <DialogFooter className="-mx-5 -mb-5 rounded-b-2xl px-5"><Button type="button" variant="outline" className="wb-press h-10 rounded-full px-5" onClick={onClose}>Cancel</Button>{children}</DialogFooter>;
}

/** The box a press of Pause or of Start again opens. */
export function PauseBox({ ask, onClose }: { ask: PauseAsk | null; onClose: () => void }) {
  return (
    <Dialog open={ask !== null} onOpenChange={(o: boolean) => { if (!o) onClose(); }}>
      <DialogContent id="agent-pause" className="kit max-h-[calc(100dvh-2rem)] gap-4 overflow-y-auto rounded-2xl p-5 sm:max-w-lg [&_h2]:m-0 [&_h3]:m-0 [&_p]:m-0 [&_ul]:m-0">
        {ask ? <Inside ask={ask} onClose={onClose} /> : null}
      </DialogContent>
    </Dialog>
  );
}

function Inside({ ask, onClose }: { ask: PauseAsk; onClose: () => void }) {
  // What it says is of now: turns end, and messages come, while the box is open.
  const q = useQuery<AgentPause>({ ...pauseQuery(ask), refetchOnMount: "always" });
  return (
    <>
      <DialogHeader>
        <DialogTitle className="pr-8 font-display text-xl font-bold tracking-tight text-balance">{ask.what === "pause" ? `Pause ${ask.name}?` : `Start ${ask.name} again?`}</DialogTitle>
        <DialogDescription>{ask.what === "pause"
          ? "Nothing starts as it, in any project, chat or workflow, until you start it again. What comes for it meanwhile is kept and waits."
          : "New work starts as it from now on."}</DialogDescription>
      </DialogHeader>
      {q.isError ? <ErrorState name="agent-pause" title="What it works on didn’t load" body={(q.error as Error).message} onRetry={() => void q.refetch()} />
        : !q.data || (q.isFetching && !q.isFetchedAfterMount) ? <LoadingRows rows={2} label="Reading what it works on" />
        : ask.what === "pause" ? <PauseForm of={ask} p={q.data} onClose={onClose} /> : <AgainForm of={ask} p={q.data} onClose={onClose} />}
    </>
  );
}

/** Agents that are paused and no longer here: what waits for them can still be started again. */
export function PausedGone({ org, gone, onAgain }: { org: string; gone: AgentPause[]; onAgain: (a: PauseAsk) => void }) {
  if (!gone.length) return null;
  return (
    <section id="agents-paused-gone" aria-label="Paused, and no longer here" className="flex flex-col gap-2 rounded-2xl border bg-card p-3">
      <h2 className="text-sm font-semibold">Paused, and no longer here</h2>
      <p className="text-xs text-muted-foreground">Tasks begun with such an agent still run as it, so its pause holds them until you start it again.</p>
      {gone.map((p) => {
        const of = { org, id: p.id, name: p.name, life: p.life };
        return (
          <div key={`${p.id}-${p.life}`} data-gone={p.id} className="flex flex-col gap-1.5">
            <span className="truncate px-1 font-semibold">{p.name}</span>
            <PausedStrip of={of} p={p} onAgain={() => onAgain({ ...of, what: "again" })} />
          </div>
        );
      })}
    </section>
  );
}
