// Where an item stands in a workflow of the person's own, and what the person can do there: choose one of the step's
// outcomes (with a reason for the next agent, if they like), run the step once more when its agent could not start or
// its command failed, move the item to another step, or let in an item that came from outside. Each is one request of
// the API (docs/workflows.md); Workroom adds no step of its own.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { ArrowRight, CircleAlert, CircleStop, GitMerge, Hand, Play, RotateCw, Workflow as WorkflowIcon } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Label } from "@/components/ui/label";
import { Textarea } from "@/components/ui/textarea";
import { Picker } from "@/components/workbench/picker";
import { cn } from "@/lib/utils";
import { Said } from "@/components/app/said";
import { act, api, takenOut } from "../lib/api";
import { useAgentsOf } from "../lib/queries";
import { checkWaits, commandWaits, isClosed, isResting, KEEP_TITLE, quickWaits, restWords, type CommandWaits } from "../lib/words";
import { awaited, CATEGORY_DOT, commandAwaited, workflowPlace } from "../lib/workflows";
import { finishNext, useFinish } from "./finish";

type FlowStep = { id: string; name: string; category: string; manual: boolean; final: boolean; agent?: string | null; starts?: boolean };

const RUNNING_WORDS: Record<string, string> = {
  start_agent: "its agent is working", run_command: "it runs a command", actions: "it carries out the step's actions",
  run_check: "it waits for the project's check, and goes on by what that says",
  run_quick_check: "it waits for the project's quick check, and goes on by what that says",
};

// Which of the project's two checks the step waits for, alone or beside its agent.
const isQuick = (flow: any) => [flow.running?.action, flow.running?.beside?.check].includes("run_quick_check");

// What the workflow does on an item now. A check can run beside the step's agent: the item goes on once both have ended.
// `room`: the check has not begun, it waits until the machine has room. `asks`: the agent stands still until the person
// answers it, in the step's own turn or in one a message began while the step waits for a check.
function runningWords(flow: any, room: boolean, asks: boolean): string {
  const { action, beside, said } = flow.running ?? {};
  const check = isQuick(flow) ? "the project's quick check" : "the project's check";
  const inLine = `${check} waits for room on this machine`;
  const agent = asks ? "its agent waits for your answer" : "its agent is working";
  if (action === "start_agent" && beside) {
    if (room) return `${agent}, and ${inLine}`;
    return flow.can_stop_check ? `${agent}, and ${check} runs at the same time` : `${agent}; the item goes on once it and ${check} have ended`;
  }
  if (asks) return !awaited(flow) || commandAwaited(flow) ? agent : `${agent}, and ${room ? inLine : `the item waits for ${check}`}`;
  if (awaited(flow) && said) return `its agent has reported ${said.word}, and ${room ? inLine : `it waits for ${check}`}`;
  return RUNNING_WORDS[action] ?? "the workflow is acting";
}

// What a command that has not begun waits for: the restart that is about to come, or room on this machine. With no place
// in the line, something else comes first, and the program does not say which: these words are true of each.
const placeWords = (w: CommandWaits | null) => (!w ? "a command waits for what comes first (a paused project, “Before you start”, or work that still ends or is being brought back)"
  : / about to restart/.test(w.words) ? "a command waits until Workroom has restarted" : `a command waits for room on this machine (${w.ahead ? `${w.ahead} ahead of it` : "it is next"})`);

// The words a step offers the person, as buttons: choosing one asks for an optional note (the next agent is told
// it), then sends `POST /api/tasks/N/outcome`. The item's page and a board card's panel both offer them so.
const spoken = (word: string) => word.replace(/[-_]+/g, " ");
export function Choices({ id, ids, org, offered, name, steps, strong, busy, onChosen, className }: {
  id: number; ids: string; org: string; offered: { word: string; to: string }[]; name: (step: string) => string;
  steps: { id: string; final?: boolean | null; starts?: boolean | null; agent?: string | null }[];
  strong?: boolean; busy?: boolean; onChosen?: (to: string) => void; className?: string;
}) {
  const [choosing, setChoosing] = useState<{ word: string; to: string } | null>(null);
  const [open, setOpen] = useState(false);
  const [reason, setReason] = useState("");
  const [sending, setSending] = useState(false);
  const agents = useAgentsOf([org], { enabled: offered.length > 0 });
  const next = steps.find((s) => s.id === choosing?.to);
  const named = next?.agent ? agents.find((a) => a.id === next.agent)?.name : undefined;
  const agent = named || "its agent";
  const choose = async () => {
    if (!open || !choosing) return;
    setSending(true);
    const r = await act(() => api("POST", `/api/tasks/${id}/outcome`, { word: choosing.word, message: reason.trim() || undefined }), `${choosing.word}: on to ${name(choosing.to)}.`)
      .finally(() => setSending(false));
    if (r) { setOpen(false); setReason(""); onChosen?.(choosing.to); } else setReason(takenOut());
  };
  return (
    <>
      {offered.map((o) => (
        <Button key={o.word} data-outcome={o.word} size="sm" variant={strong ? "default" : "outline"} className={cn("wb-press h-8 rounded-full text-xs", className)}
          disabled={busy || sending} onClick={() => { setReason(""); setChoosing(o); setOpen(true); }}
          title={`Choose ${o.word}: the item goes on to ${name(o.to)}`}>
          {spoken(o.word)}<ArrowRight className="size-3.5" aria-hidden /><span>{name(o.to)}</span>
        </Button>
      ))}
      <Dialog open={open} onOpenChange={(o: boolean) => { if (!o) setOpen(false); }}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>Choose {choosing ? spoken(choosing.word) : ""}?</DialogTitle>
            <DialogDescription>{next?.final
              ? `The workflow ends in ${choosing ? name(choosing.to) : ""}.`
              : next?.starts
                ? `It goes on to ${choosing ? name(choosing.to) : ""}, where ${agent} works on it next.`
                : `It goes on to ${choosing ? name(choosing.to) : ""}.`}</DialogDescription>
          </DialogHeader>
          <form className="grid gap-4" onSubmit={(e) => { e.preventDefault(); void choose(); }}>
            <div className="grid gap-1.5">
              <Label htmlFor={`${ids}-reason`}>{next?.final ? "A note for the record (optional)" : next?.starts ? `What should ${agent} do? (optional)` : "Why (optional)"}</Label>
              <Textarea id={`${ids}-reason`} rows={3} value={reason} autoFocus onChange={(e) => setReason(e.target.value)}
                placeholder={next?.final ? undefined : next?.starts ? `${named || "Its agent"} is told this.` : "The next agent is told this."} />
            </div>
            <DialogFooter className="gap-2">
              <Button type="button" variant="outline" onClick={() => setOpen(false)}>Cancel</Button>
              <Button id={`${ids}-choose`} type="submit" disabled={sending}>Choose {choosing ? spoken(choosing.word) : ""}</Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </>
  );
}

export function FlowBar({ id, task, flow, asks, finish }: { id: number; task: any; flow: any; asks: boolean; finish?: { words: string; run: () => void; plain?: boolean } }) {
  const [busyHere, setBusyHere] = useState(false);
  const [finishDialog, askFinish] = useFinish();
  if (!flow || flow.builtin) return null;
  // The workflow, at the step the item is in, on the Workflows page of the organization the item was made in: it
  // keeps that one's workflow when its project moves to another (empty: the built-in one, from before there were).
  const org: string = task.org || "default";
  const there = `#${workflowPlace(org, flow.id, { step: flow.step?.id })}`;
  const steps: FlowStep[] = flow.steps ?? [];
  const name = (sid: string) => steps.find((s) => s.id === sid)?.name || sid;
  const endsDone = (sid: string) => steps.some((s) => s.id === sid && s.final && s.category === "done");
  const open = !isClosed(task);
  const working = task.state === "working";
  // While it waits for the project's check, or for its command's place, nothing acts on the item: it can be moved, and
  // the wait ended. A command that has not begun also gives way to an outcome.
  const command = open && commandAwaited(flow);
  const waits = open && awaited(flow);
  // Nor does anything while its agent is paused, however long: the person can take it to another step meanwhile.
  const paused = open && !working && task.line?.for === "paused";
  // Nor while its account rests until its limit resets: the step can be run again too, once its agent has another account.
  const rests = open && !flow.held && isResting(task) && task.waits.for === "limit";
  const canRunAgain = flow.can_run_again || (rests && !flow.step?.final);
  const idle = open && (!flow.busy || waits || paused || rests) && !working;
  // An outcome is chosen while nothing runs on the item: the program refuses one while a turn runs, whoever began it.
  const offered: { word: string; to: string }[] = idle && (!waits || command) ? flow.offered ?? [] : [];
  const moveTo = steps.filter((s) => s.manual && s.id !== flow.step?.id);
  const asked = flow.waiting && !flow.needs_person && !flow.held;
  // An item not started yet starts by moving to a step: the first one in the file that a person may move it to and
  // that starts its agent when an item comes in is offered as the start. A step with an agent that nothing starts is
  // not: moving there would start nothing. The others stay in Move to.
  const first = task.state === "new" && idle && !flow.held && !rests ? moveTo.find((s) => !!s.starts && !s.final) : undefined;
  const run = async (fn: () => Promise<unknown>, ok: string) => {
    setBusyHere(true);
    try { return await act(fn, ok); } finally { setBusyHere(false); }
  };
  const again = () => run(() => api("POST", `/api/tasks/${id}/move`, { step: flow.step.id, again: true }), `${flow.step.name || flow.step.id} runs again.`);
  const move = (to: string) => run(() => api("POST", `/api/tasks/${id}/move`, { step: to }), `Moved to ${name(to)}.`);
  const stopWait = () => run(() => api("POST", `/api/tasks/${id}/stop`), command ? "Its command does not run." : "It waits for the check no longer.");
  const stopCheck = () => run(() => api("POST", `/api/tasks/${id}/check/stop`), "The check is stopped.");
  const release = () => run(() => api("POST", `/api/tasks/${id}/release`), "Let in: its first step runs.");

  let status: { tone: "live" | "warn" | "bad" | "quiet"; text: string } | null = null;
  const quick = isQuick(flow), room = quick ? quickWaits(task) : checkWaits(task);
  // The agent goes on while the check beside it waits, but not while the project's setup does, which comes before its turn.
  const goesOn = !!flow.running?.said || (!!flow.running?.beside && room);
  if (flow.busy && asks) status = { tone: "warn", text: `In this step ${runningWords(flow, room, true)}.` };
  else if (command) status = { tone: "quiet", text: `In this step ${placeWords(commandWaits(task))}, and starts by itself.` };
  else if (flow.busy && commandWaits(task) && !goesOn) status = { tone: "quiet", text: "In this step a command waits for room on this machine." };
  else if (flow.busy && paused) status = { tone: "quiet", text: "This step waits for its agent, which you paused." };
  else if (flow.busy && rests) status = { tone: "quiet", text: `This step waits for its account, ${restWords(task)}.` };
  else if (flow.busy) status = { tone: "live", text: `In this step ${runningWords(flow, room, false)}.` };
  else if (flow.held) status = { tone: "warn", text: flow.why || "It came from outside and waits for you to let it in." };
  else if (flow.needs_person) status = { tone: "bad", text: flow.why || "The workflow could not go on by itself." };
  else if (asked) status = { tone: "warn", text: flow.why || "The step waits for you: choose an outcome or move it." };
  // A final step ends the workflow, not the work: what is left is the person's Finish, which no step does.
  else if (finish) status = { tone: "warn", text: finish.plain
    ? `The workflow ended in ${flow.step?.name || flow.step?.id}. Its work is not in your folder yet: press Keep the work to put it there.`
    : `The workflow ended in ${flow.step?.name || flow.step?.id}. What is left is yours: Finish merges the work, if you want it.` };

  return (
    <section id="t-flow" className="kit mt-2 flex flex-col gap-2 rounded-xl border bg-card p-3" aria-label="Where this item is in its workflow">
      {finishDialog}
      <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-sm">
        <WorkflowIcon className="size-4 shrink-0 text-muted-foreground" aria-hidden />
        <span className="text-muted-foreground">Step</span>
        <span className={cn("size-2 shrink-0 rounded-full", CATEGORY_DOT[flow.step?.category] ?? "bg-muted-foreground")} aria-hidden />
        <a id="t-flow-step" href={there} className="min-w-0 truncate font-medium hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          title="Open this step in its workflow">{flow.step?.name || flow.step?.id || "not in a step"}</a>
        <a href={`#${workflowPlace(org, flow.id)}`} className="font-mono text-xs text-muted-foreground hover:text-foreground hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          title="Open its workflow">{flow.id}</a>
      </div>
      {status && (
        <div id="t-flow-why" className={cn("m-0 flex items-start gap-1.5 text-sm",
          status.tone === "bad" ? "text-destructive" : status.tone === "warn" ? "text-foreground" : "text-muted-foreground")}>
          {status.tone === "bad" ? <CircleAlert className="mt-0.5 size-4 shrink-0" aria-hidden />
            : status.tone === "warn" ? <Hand className="mt-0.5 size-4 shrink-0 text-wb-s-amber" aria-hidden />
            : <span className="mt-1.5 size-2 shrink-0 rounded-full bg-primary wb-live" aria-hidden />}
          {/* A limit that was reached says in full what went wrong before it: that is what the person decides about. */}
          <Said className="min-w-0 break-words" text={status.text} max={flow.limit ? 1500 : undefined} />
        </div>
      )}
      {open && (flow.held || offered.length > 0 || canRunAgain || (idle && moveTo.length > 0) || flow.can_stop_check || finish) && (
        <div className="flex flex-wrap items-center gap-2">
          {first && (
            <Button id="t-flow-start" size="sm" className="wb-press h-8 rounded-full" disabled={busyHere}
              title={`Move the item to ${first.name || first.id}: that step's prompt and agent take it from there`} onClick={() => void move(first.id)}>
              <Play />Start: move to {first.name || first.id}
            </Button>
          )}
          {flow.held && (
            <Button id="t-flow-release" size="sm" className="wb-press h-8 rounded-full" disabled={busyHere} onClick={() => void release()}><Play />Let it in</Button>
          )}
          {finish && (
            <Button id="t-flow-finish" size="sm" className="wb-press h-8 rounded-full" title={finish.plain ? KEEP_TITLE : "Merge the task's branch into the base branch: you are asked first"} onClick={finish.run}>
              <GitMerge />{finish.words}
            </Button>
          )}
          {!flow.held && <Choices id={id} ids="t-flow" org={org} offered={offered} name={name} steps={steps} strong={!!asked} busy={busyHere}
            onChosen={(to) => { if (endsDone(to)) void finishNext(id, askFinish); }} />}
          {!flow.held && !asked && !first && canRunAgain && (
            <Button id="t-flow-again" size="sm" variant={flow.needs_person ? "default" : "outline"} className="wb-press h-8 rounded-full" disabled={busyHere}
              title="Enter this step once more: its prompt, its agent and its actions, as when the item first came in" onClick={() => void again()}>
              <RotateCw />Run this step again
            </Button>
          )}
          {waits && (
            <Button id="t-flow-stop-wait" size="sm" variant="outline" className="wb-press h-8 rounded-full" disabled={busyHere}
              title={command ? "The item stays in this step and waits for you; its command does not run" : "The item stays in this step and waits for you; what the check says moves nothing then"} onClick={() => void stopWait()}>
              <Hand />Stop waiting
            </Button>
          )}
          {flow.can_stop_check && (
            <Button id="t-flow-stop-check" size="sm" variant="outline" className="wb-press h-8 rounded-full" disabled={busyHere}
              title={`Ends the project's ${quick ? "quick check" : "check"} alone: an agent at work goes on, and the item then waits for you`} onClick={() => void stopCheck()}>
              <CircleStop />Stop the {quick ? "quick check" : "check"}
            </Button>
          )}
          {!flow.held && idle && moveTo.length > 0 && (
            <div id="t-flow-move" className="w-44">
              <Picker name="t-flow-move" label="Move to" placeholder="Move to…" value=""
                options={moveTo.map((s) => ({ value: s.id, label: s.name || s.id, description: s.id }))}
                onChange={(to) => void move(to)} />
            </div>
          )}
        </div>
      )}
    </section>
  );
}
