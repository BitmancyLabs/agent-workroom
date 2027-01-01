import { useEffect, useMemo, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { ArrowRightLeft, Camera, ExternalLink, GitMerge, Paperclip, Play, RotateCw, Send, Zap } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Sheet, SheetContent, SheetDescription, SheetTitle } from "@/components/ui/sheet";
import { Textarea } from "@/components/ui/textarea";
import { AgentAvatar } from "@/components/workbench/agent-avatar";
import { ErrorState } from "@/components/workbench/load-state";
import { Picker, type PickOption } from "@/components/workbench/picker";
import { StateBadge, type RunState } from "@/components/workbench/state-badge";
import { useIsMobile } from "@/hooks/use-mobile";
import { cn } from "@/lib/utils";
import { act, api, takenOut } from "../lib/api";
import { Markdown } from "../lib/Markdown";
import { queryClient } from "../lib/query";
import { useLiveReread } from "../lib/soon";
import { readTask } from "../lib/queries";
import { useNav } from "../lib/route";
import { ago, hm } from "../lib/time";
import { agentName, choiceWaits, combinesOf, finishPlace, finishTitle, finishWords, goesOnline, isClosed, isResting, KEEP_TITLE, lastPress, lineOf, saysFailed, stageOf } from "../lib/words";
import { asItStands, isAside, isMakers, isYours } from "../lib/move";
import { asideWords } from "../lib/putAside";
import { MakerBadge } from "../task/MoveLine";
import { cost, NOT_KNOWN, taskCost } from "../lib/figures";
import { CATEGORY_DOT, awaited, commandAwaited } from "../lib/workflows";
import { Choices } from "../task/FlowBar";
import { joinSpoken, stopDictation } from "../chat/dictation";
import { MIC_ROUND, MicButton } from "../chat/MicButton";
import { FinishBadge, finishNext, finishOffered, useFinish } from "../task/finish";
import { FinishLine } from "../task/FinishLine";
import { RoomLine } from "../task/RoomLine";
import { attachWords } from "../chat/attach";
import { Chips, useHeld } from "../chat/AttachChips";
import { pasteKeys, shortcutWords } from "../chat/screenshot";

// A card of the board, opened beside the board: what the item is doing, what its agent said last, a message to its
// agent, and a move to another step with a note for the next agent. The whole item stays one click away.
type PanelCard = {
  id: number; title: string; state?: string; step: string; current: boolean;
  status: {
    step: { id: string; name: string; category?: string; final?: boolean }; waiting: boolean; needs_person: boolean; held: boolean; why: string | null; busy: boolean;
    running: { action: string; since: number } | null; offered?: { word: string; to: string }[];
  };
};
// Where a card stands, as its badge says it. `finish`: its workflow ended in a final step of the done kind and its work
// is not merged; what is left is the person's Finish.
// `maker`: at rest, and whoever drives it has the next move, not the person.
// `aside`: its agent waits for the person's answer, which they put aside until later.
export type CardState = RunState | "discarded" | "finish" | "maker" | "aside";
type Step = { id: string; name: string; category: string; manual: boolean | null; final: boolean | null };
type Ev = { id: number; kind: string; ts: number; data: any }; // eslint-disable-line @typescript-eslint/no-explicit-any

const MAX_NOTE = 4000;
const ACTIVITY = 6;

// Where a card stands, from the board's card and the item as the state (or the item's own view) has it.
export function stateOf(card: Pick<PanelCard, "state" | "status">, app: any): CardState | null { // eslint-disable-line @typescript-eslint/no-explicit-any
  const state = app?.state ?? card.state;
  if (state === "discarded") return "discarded";
  if (state === "merged" || state === "done") return "done";
  // Its agent stands still until the person answers it, also while its step is busy with that agent.
  if (app?.pending > 0) return isAside(app) ? "aside" : "review";
  const stage = app ? stageOf(asItStands(app)) : "";
  // It waits in line for room, also where its workflow waits for the turn's end already.
  if (stage === "line") return "queued";
  // Something is at it: that is said before what its last turn or its workflow left.
  if (stage === "busy") return state === "new" ? "queued" : "running";
  // Also while its step waits for a check, which is busy too.
  if (app && choiceWaits(app)) return "review";
  // So does a step's start for its account's reset.
  if (stage === "resting" && card.status.busy) return "queued";
  if (card.status.busy || state === "working") return "running";
  // Finished, and in the line of finished work: it goes in by itself, unless the line stands still for the person.
  if (stage === "finishing" || stage === "online") return "queued";
  if (stage === "maker") return "maker";
  if (app && saysFailed(asItStands(app))) return "failed";
  // It waits for the person, also beside a paused agent, of which the server tells nobody; not what they put off until later.
  if (stage === "yours" && state === "idle" && !isAside(app)) return "review";
  // Its workflow ended in a final step of the done kind with work on its branch: Finish is left. With none, it is done.
  if (stage === "finish") return "finish";
  if (stage === "ended") return "done";
  // At rest, "needs you" is the server's to say (lib/move.ts).
  if (card.status.waiting || card.status.needs_person || (state === "idle" && (!app?.move || isYours(app)))) return "review";
  if (state === "new") return "queued";
  return null;
}

/** Where a card stands, on the card and in its panel. */
export function CardBadge({ state, task, plain }: { state: CardState | null; task: any; plain?: boolean }) { // eslint-disable-line @typescript-eslint/no-explicit-any
  if (state === "discarded") return <span className="text-xs text-muted-foreground">Discarded</span>;
  // Until when is the task's to say: nothing before the panel has read it.
  if (state === "aside") return task ? <span className="min-w-0 text-xs text-muted-foreground">{asideWords(task).replace(/^p/, "P")}</span> : null;
  if (state === "maker") return <MakerBadge />;
  if (state === "finish") return <FinishBadge plain={plain} />;
  return state && <StateBadge state={state} className="px-2 py-0.5" />;
}

// The item, read again on each of its events that changes what the panel shows (a turn's start and end, a move, an
// action of its workflow, a question). While something runs on it, it is read again every few seconds too: the
// workflow lets go of an item it acted on without an event of its own.
const LIVE_KINDS = ["say", "state", "result", "note", "queue", "workflow", "prompt", "ask", "answer", "check"];
function useTaskLive(id: number | null) {
  const q = useQuery({
    queryKey: ["task", id], queryFn: () => readTask(id!), enabled: id !== null,
    refetchInterval: (query) => { const d: any = query.state.data; return d?.task?.state === "working" || d?.workflow?.busy ? 4000 : false; }, // eslint-disable-line @typescript-eslint/no-explicit-any
  });
  useLiveReread([["task", id]], (e) => e.task_id === id && LIVE_KINDS.includes(e.kind), { ms: 150, mode: "debounce" }, id !== null);
  return q;
}

// What the agent said last: the text of its newest turn's replies, after the person's newest prompt.
function lastSaid(events: Ev[]): { text: string; ts: number } | null {
  let out: string[] = [];
  let ts = 0;
  for (const e of events) {
    if (e.kind === "prompt") { out = []; ts = 0; }
    else if (e.kind === "say" && typeof e.data?.text === "string") { out.push(e.data.text); ts = e.ts; }
  }
  const text = out.join("\n\n").trim();
  return text ? { text, ts } : null;
}

// The moves, workflow actions and turn ends of the item, newest first: what happened to it, in a few lines.
function activity(events: Ev[]): { id: number; ts: number; text: string }[] {
  const lines: { id: number; ts: number; text: string }[] = [];
  for (const e of events) {
    if (e.kind === "note" && (e.data?.moved || e.data?.text?.startsWith("Agent started"))) lines.push({ id: e.id, ts: e.ts, text: e.data.text });
    else if (e.kind === "prompt") lines.push({ id: e.id, ts: e.ts, text: e.data?.by === "person" ? "You wrote to the agent." : "The workflow started the agent." });
    else if (e.kind === "result") lines.push({ id: e.id, ts: e.ts, text: e.data?.is_error ? "The turn failed." : `The turn ended${e.data?.cost_usd ? ` · ${cost(e.data.cost_usd)}` : ""}.` });
  }
  return lines.slice(-ACTIVITY).reverse();
}

export function CardPanel({ card: boardCard, state: boardState, agent, steps, builtin, onClose }: {
  card: PanelCard | null; state: CardState | null; agent: string; steps: Step[]; builtin: boolean; onClose: () => void;
}) {
  const phone = useIsMobile();
  const { go } = useNav();
  const q = useTaskLive(boardCard?.id ?? null);
  const v: any = q.data?.task?.id === boardCard?.id ? q.data : undefined; // eslint-disable-line @typescript-eslint/no-explicit-any
  // The item as its own view has it, read on its own events: the board's card can lag behind a move the workflow made
  // (the board reads again at most every 400 ms, and not after the workflow lets go of the item), as can the state.
  const card: PanelCard | null = boardCard && v?.workflow?.step
    ? { ...boardCard, state: v.task.state, step: v.task.step ?? boardCard.step, status: { ...boardCard.status, ...v.workflow } }
    : boardCard;
  const state = card && v ? stateOf(card, { ...v.task, pending: v.permissions?.length ?? 0 }) : boardState;
  // A board that shows the item elsewhere, or still busy, reads again.
  const lag = !!boardCard && !!card && card !== boardCard && (boardCard.step !== card.step || boardCard.status.busy !== card.status.busy);
  useEffect(() => { if (lag) void queryClient.invalidateQueries({ queryKey: ["board"] }); }, [lag, card?.step, card?.status.busy]);
  // An item with no named agent runs as the project's agent program: it is named as the item's page names it.
  agent = agent || v?.task?.agent_name || agentName("author", v?.task?.speaker);
  const [finishDialog, finish] = useFinish();
  const base: string = v?.project?.base_branch ?? "", plain = !!v?.project?.history && !v?.task?.also?.length;
  // The step's words are offered while nothing runs on the item, as on the item's page.
  const idle = v?.task?.state !== "working" && !card?.status.busy && !isClosed(v?.task) && v?.task?.state !== "new";
  const offered = idle && !card?.status.held ? card?.status.offered ?? [] : [];
  const stepName = (id: string) => steps.find((s) => s.id === id)?.name || id;
  const endsDone = (to: string) => (v?.workflow?.steps ?? steps).some((s: Step) => s.id === to && s.final && s.category === "done");
  const reread = () => void queryClient.invalidateQueries({ queryKey: ["board"] });
  return (
    <Sheet open={!!card} onOpenChange={(o: boolean) => { if (!o) onClose(); }}>
      <SheetContent id="card-panel" data-card-panel={card?.id ?? ""} side={phone ? "bottom" : "right"}
        className={cn("gap-0 overflow-y-auto p-0 [&_ol]:m-0 [&_ol]:list-none [&_ol]:p-0 [&_p]:m-0 [&_ul]:m-0 [&_ul]:list-none [&_ul]:p-0", phone ? "max-h-[88dvh] rounded-t-2xl" : "w-[min(32rem,92vw)] sm:max-w-none")}>
        {finishDialog}
        {card && (
          <>
            <header className="flex flex-col gap-3 border-b px-5 pb-4 pt-5 pr-12">
              <div className="flex flex-wrap items-center gap-2">
                {/* A merged item's step is often called Done too: its badge says merged, so "Done" is not said twice. */}
                {state === "done" ? <span id="cp-ended" className="text-xs text-muted-foreground">{v?.task?.state === "merged" ? (plain ? "Kept in your folder" : `Merged${base ? ` into ${base}` : ""}`) : "Nothing to bring in"}</span>
                  : <CardBadge state={state} task={v?.task} plain={plain} />}
                <span className="inline-flex items-center gap-1.5 rounded-full bg-muted px-2.5 py-0.5 text-xs font-medium" id="cp-step">
                  <span aria-hidden className={cn("size-2 rounded-full", CATEGORY_DOT[steps.find((s) => s.id === card.step)?.category ?? ""] ?? "bg-muted-foreground")} />
                  {card.status.step.name || card.step}
                </span>
                <span className="font-mono text-xs text-muted-foreground">#{card.id}</span>
              </div>
              <SheetTitle className="text-balance break-words font-display text-2xl font-bold tracking-tight">{card.title}</SheetTitle>
              <SheetDescription render={<div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground" />}>
                <span className="inline-flex items-center gap-1.5"><AgentAvatar name={agent} className="size-5 text-[9px]" /><span className="text-foreground">{agent}</span></span>
                {v?.task?.created_ts ? <span>made {ago(v.task.created_ts)}</span> : null}
                {v ? <span className="wb-num" id="cp-cost">{((c) => (c === NOT_KNOWN ? `cost ${c}` : c || "no cost yet"))(taskCost(v))}</span> : null}
              </SheetDescription>
              {(card.status.needs_person || card.status.held || card.status.waiting) && card.status.why && (
                <p role="status" className="rounded-xl bg-wb-s-amber/10 px-3 py-2 text-sm" id="cp-why">{card.status.why}</p>
              )}
              {lineOf(v?.task) && <RoomLine id={card.id} line={v.task.line} onDone={() => void q.refetch()} />}
              {finishPlace(v?.task) && <FinishLine id={card.id} place={v.task.finish_line} combines={combinesOf(v)} onDone={() => void q.refetch()}
                onFinish={idle ? () => void finish(card.id, base).then(() => void q.refetch()) : undefined} />}
              {state === "finish" && (
                <p role="status" className="rounded-xl bg-wb-s-green-bg px-3 py-2 text-sm" id="cp-finish-why">
                  {finishWords({ ended_in: v?.task?.ended_in ?? { name: card.status.step.name || card.step } }, base, plain)}
                </p>
              )}
              {offered.length > 0 && (
                <div id="cp-choices" className="flex flex-wrap gap-2" aria-label="Choose an outcome of this step">
                  <Choices id={card.id} ids="cp-choice" org={v?.task?.org || "default"} offered={offered} name={stepName} steps={v?.workflow?.steps ?? steps} strong={card.status.waiting}
                    onChosen={(to) => { reread(); if (endsDone(to)) void finishNext(card.id, finish).then((done) => { if (done) reread(); }); }}
                    className="h-9" />
                </div>
              )}
              <div className="flex flex-wrap gap-2">
                {v && idle && finishOffered(v) && (
                  <Button id="cp-finish" className="wb-press wb-glow h-9 rounded-full" title={plain ? KEEP_TITLE : finishTitle(base, goesOnline(v.project, v.task), !!v.task.also?.length)}
                    onClick={() => void finish(card.id, base).then((done) => { if (done) reread(); })}>
                    <GitMerge />{lastPress(v.project, v.task, !!v.task.also?.length)}
                  </Button>
                )}
                <Button id="cp-open" variant="outline" className="wb-press h-9 rounded-full" onClick={() => { onClose(); go(`task-${card.id}`); }}>
                  <ExternalLink />Open the item
                </Button>
                {/* On a workflow of the person's own, an item starts by a move to a step that starts its agent (Move it,
                    below); a plain start runs the agent on its text outside the workflow's steps, so it is offered as
                    that, as the item's page offers it. */}
                {v?.task?.state === "new" && !card.status.held && !lineOf(v.task) && !isResting(v.task) && !commandAwaited(card.status) && (builtin ? (
                  <Button id="cp-start" className="wb-press wb-glow h-9 rounded-full" onClick={() => void act(() => api("POST", `/api/tasks/${card.id}/start`), "Started.")}>
                    <Play />Start
                  </Button>
                ) : (
                  <Button id="cp-here" variant="outline" className="wb-press h-9 rounded-full"
                    title="Run the agent of the step the item is in on the item's own text, where it is: the step's prompt is not given. To start the workflow's work, move the item to a step that starts its agent."
                    onClick={() => void act(() => api("POST", `/api/tasks/${card.id}/start`, { here: true }), "The agent is starting in its sandbox, outside the workflow's steps.")}>
                    <Play />Run the agent here
                  </Button>
                ))}
              </div>
            </header>
            {q.isError ? (
              <div className="p-5"><ErrorState name="card-panel" title="The item didn’t load" body={(q.error as Error).message} onRetry={() => void q.refetch()} /></div>
            ) : !v ? (
              <div role="status" aria-busy="true" className="flex flex-col gap-3 p-5">
                <span className="sr-only">Reading the item…</span>
                <span className="h-4 w-32 animate-pulse rounded bg-muted" /><span className="h-24 animate-pulse rounded-xl bg-muted" /><span className="h-20 animate-pulse rounded-xl bg-muted" />
              </div>
            ) : (
              <Body key={card.id} card={card} v={v} agent={agent} steps={steps} builtin={builtin} />
            )}
          </>
        )}
      </SheetContent>
    </Sheet>
  );
}

function Section({ id, title, children, hint }: { id: string; title: string; children: React.ReactNode; hint?: string }) {
  return (
    <section id={id} aria-labelledby={`${id}-h`} className="flex flex-col gap-2 border-b px-5 py-4 last:border-b-0">
      <h3 id={`${id}-h`} className="text-balance font-mono text-xs font-semibold uppercase tracking-wide text-muted-foreground">{title}</h3>
      {hint && <p className="text-xs text-muted-foreground">{hint}</p>}
      {children}
    </section>
  );
}

function Body({ card, v, agent, steps, builtin }: { card: PanelCard; v: any; agent: string; steps: Step[]; builtin: boolean }) { // eslint-disable-line @typescript-eslint/no-explicit-any
  const events: Ev[] = v.events ?? [];
  const said = useMemo(() => lastSaid(events), [events]);
  const lines = useMemo(() => activity(events), [events]);
  const running = (card.status.busy && !awaited(card.status) && !isResting(v.task ?? {})) || v.task?.state === "working";
  const fresh = v.task?.state === "new";
  const ended = isClosed(v.task);
  // Discarded before its agent had a turn: no message opens it again.
  const never = ended && !(v.turns ?? []).length;
  const queued: { id: number; text: string }[] = v.queued ?? [];
  const [text, setText] = useState("");
  const [sending, setSending] = useState(false);
  // Files and pictures that go with the message: pasted, dropped, picked or a screenshot.
  const held = useHeld();
  const picker = useRef<HTMLInputElement>(null);
  const images = v.task?.agent_report?.images !== false;
  const send = async () => {
    const t = text.trim();
    if ((!t && !held.files.length) || sending) return;
    stopDictation();
    setSending(true);
    const r = await act(() => api("POST", `/api/tasks/${card.id}/prompt`, { text: t, ...(held.files.length ? { attachments: held.wire() } : {}) }),
      running ? "It waits for the turn that is running, then goes." : ended ? "Sent: the item is open again." : "Sent.");
    setSending(false);
    if (r) { setText(""); held.clear(); } else { setText(takenOut()); held.mend(takenOut()); }
  };
  const who = agent;
  return (
    <>
      <Section id="cp-said" title={v.permissions?.length ? `${who} waits for your answer` : running ? `${who} is working` : "Said last"}>
        {said ? (
          <div className="max-h-64 overflow-y-auto overscroll-contain rounded-xl bg-muted/50 px-3 py-2.5 text-sm [&_p+p]:mt-2">
            <Markdown text={said.text} />
          </div>
        ) : <p className="text-sm text-muted-foreground">{fresh ? "Nothing yet: the item has not started." : running ? "Nothing said yet in this turn." : "Nothing said yet."}</p>}
        {said && <p className="font-mono text-[11px] text-muted-foreground">{hm(said.ts)} · <a href={`#task-${card.id}`} className="underline-offset-2 hover:underline">the whole conversation</a></p>}
      </Section>

      <Section id="cp-message" title={`Message ${who}`}
        hint={fresh ? (builtin ? "Start the item first: its agent has not begun." : "Its agent has not begun: move it to a step that starts its agent first (Move it, below).") : running ? "It waits for the turn that is running and goes when it ends, unless you send it now." : never ? NEVER_RAN : ended ? "A message opens the item again." : "It goes to the agent now."}>
        <input ref={picker} id="cp-file" type="file" multiple hidden tabIndex={-1} aria-label="Files or pictures to attach"
          onChange={(e) => { const list = [...(e.currentTarget.files ?? [])]; e.currentTarget.value = ""; void held.take(list); }} />
        <Chips id="cp-chips" files={held.files} onRemove={held.remove} off="the message" />
        <Textarea id="cp-text" aria-label={`Message ${who}`} placeholder={running ? "Message the running agent…" : `Message ${who}…`} value={text} disabled={fresh}
          onChange={(e) => setText(e.target.value)} onPaste={fresh ? undefined : held.onPaste} onDragOver={fresh ? undefined : held.onDragOver} onDrop={fresh ? undefined : held.onDrop} onKeyDown={(e) => { if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) { e.preventDefault(); void send(); } }}
          className="min-h-20 rounded-xl" />
        <div className="flex items-center gap-2">
          <Button id="cp-attach" type="button" size="icon" variant="ghost" className="wb-press size-8 rounded-full text-muted-foreground" disabled={fresh}
            aria-label="Attach files or pictures" title={`${attachWords(images)}. You can also paste a screenshot (${pasteKeys()}) or drop files on the box.`}
            onClick={() => picker.current?.click()}><Paperclip className="size-4" /></Button>
          <Button id="cp-shot" type="button" size="icon" variant="ghost" className="wb-press size-8 rounded-full text-muted-foreground" disabled={fresh}
            aria-label="Take a screenshot" title={`Take a screenshot of a window or screen and attach it. Or: ${shortcutWords()}.`}
            onClick={() => void held.screenshot()}><Camera className="size-4" /></Button>
          <span className="text-[11px] text-muted-foreground"><kbd className="rounded border bg-muted px-1 font-mono">Ctrl</kbd>+<kbd className="rounded border bg-muted px-1 font-mono">Enter</kbd> sends</span>
          <MicButton id="cp-mic" clear="#cp-text" className={cn(MIC_ROUND, "ml-auto")} disabled={fresh} onWords={(w) => setText((t) => joinSpoken(t, w))} />
          <Button id="cp-send" size="sm" className="wb-press h-8 rounded-full" disabled={fresh || sending} onClick={() => void send()}
            aria-label={text.trim() || held.files.length ? "Send" : "Send (write a message first)"}><Send />Send</Button>
        </div>
        {queued.length > 0 && (
          <ul id="cp-queued" className="flex flex-col gap-1.5">
            {queued.map((m) => (
              <li key={m.id} data-queued={m.id} className="flex items-center gap-2 rounded-xl border border-dashed px-3 py-2 text-sm">
                <span className="min-w-0 flex-1 truncate">{m.text}</span>
                <span className="text-[11px] text-muted-foreground">waits</span>
                <Button size="sm" variant="ghost" className="h-7 rounded-full px-2 text-xs" title="Claude Code takes it into the running turn; another agent is stopped first"
                  onClick={() => void act(() => api("POST", `/api/tasks/${card.id}/queued/${m.id}/now`), "Sent now.")}><Zap />Send now</Button>
              </li>
            ))}
          </ul>
        )}
      </Section>

      {!builtin && <Move card={card} steps={steps} running={running} ended={ended} never={never} />}

      <Section id="cp-activity" title="What happened">
        {lines.length ? (
          <ol className="flex flex-col gap-1.5">
            {lines.map((l) => (
              <li key={l.id} className="grid grid-cols-[3.5rem_1fr] gap-2 text-sm">
                <span className="font-mono text-[11px] leading-5 text-muted-foreground">{hm(l.ts)}</span>
                <span className="min-w-0 break-words">{l.text}</span>
              </li>
            ))}
          </ol>
        ) : <p className="text-sm text-muted-foreground">Nothing yet.</p>}
      </Section>
    </>
  );
}

// As the server refuses a message or a move there (engine/tasks.rs).
const NEVER_RAN = "This task was discarded before it started; make a new task for the work.";

// A move by hand, with a note the next agent started on the item is told. The step the item is in is offered too:
// "Run again" starts its actions once more, as the board's own move does.
function Move({ card, steps, running, ended, never }: { card: PanelCard; steps: Step[]; running: boolean; ended: boolean; never: boolean }) {
  const takes = steps.filter((s) => s.manual !== false && s.id !== card.step);
  const here = steps.find((s) => s.id === card.step);
  const options: PickOption[] = [
    ...takes.map((s) => ({ value: s.id, label: s.name, description: s.final ? "a last step" : undefined })),
    ...(here ? [{ value: card.step, label: `${here.name} (here now)`, description: "run again: its actions once more" }] : []),
  ];
  // The step it is in, until another is chosen: the picker says where the item is, and nothing moves by default.
  const [to, setTo] = useState(here ? card.step : takes[0]?.id ?? "");
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => { setTo(here ? card.step : options[0]?.value ?? ""); }, [card.step]); // eslint-disable-line react-hooks/exhaustive-deps
  const again = to === card.step;
  const target = steps.find((s) => s.id === to);
  // One that has ended is only tidied away: into a last step, with no note, as nobody would be told it.
  const stays = ended && (again || !target?.final || !!note.trim());
  const go = async () => {
    if (busy || !to) return;
    setBusy(true);
    const body: Record<string, unknown> = { step: to };
    if (again) body.again = true;
    if (note.trim()) body.message = note.trim();
    const r = await act(() => api("POST", `/api/tasks/${card.id}/move`, body), again ? `${target?.name} runs again.` : `Moved to ${target?.name}.`);
    setBusy(false);
    if (r) { setNote(""); void queryClient.invalidateQueries({ queryKey: ["board"] }); } else setNote(takenOut());
  };
  return (
    <Section id="cp-move" title="Move it"
      hint={running ? "A turn is running: wait for it or stop it from the item first." : ended ? `${never ? NEVER_RAN : "It has ended: message it first, which opens it again."} Without a note it can still go into a last step.` : "The note goes to the next agent the workflow starts on it, once, as your words."}>
      {options.length === 0 ? <p className="text-sm text-muted-foreground">No step of this workflow takes an item by hand.</p> : (
        <>
          <Picker name="cp-to" label="To" variant="field" className="max-w-none" options={options} value={to} onChange={setTo} />
          <Textarea id="cp-note" aria-label="A note for the next agent" placeholder="A note for the next agent (optional)…" value={note} maxLength={MAX_NOTE}
            onChange={(e) => setNote(e.target.value)} className="min-h-16 rounded-xl" />
          <div className="flex">
            <Button id="cp-move-go" size="sm" variant="outline" className="wb-press ml-auto h-8 rounded-full" disabled={busy || running || stays} onClick={() => void go()}>
              {again ? <RotateCw /> : <ArrowRightLeft />}{again ? "Run again" : note.trim() ? "Move with the note" : "Move"}
            </Button>
          </div>
        </>
      )}
    </Section>
  );
}
