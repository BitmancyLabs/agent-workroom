// The conversation, always in the main column: what the agent does now, what it waits on, and the reply box.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useLayoutEffect, useRef, type RefObject } from "react";
import { ChatBox, type Bridge, type View } from "../chat/Composer";
import { isOpenAttempt, isTrial } from "../lib/attempts";
import { ONLY_MARKS } from "../lib/marks";
import type { Place } from "../lib/openTask";
import { useNav } from "../lib/route";
import { spentWords, timeSpent } from "../lib/time";
import { agentName, isResting, lineOf, restWhy } from "../lib/words";
import { commandAwaited } from "../lib/workflows";
import { AsideButton } from "../shell/AsideButton";
import { AgentOff } from "./AgentOff";
import { AskCard } from "./Asks";
import { Says } from "./WaitCard";
import { WRITTEN_OUT, writtenOut } from "../lib/unseen";
import { WriteOnceKept } from "./AttemptLine";
import { AttachedChip, BlockView } from "./Conversation";
import { STREAM_KINDS, type Block, type Ev, type nowDoing } from "./conversation";
import { CrossingCards } from "./Crossings";
import { useSelected, wordsMarked } from "./marking";
import { OwnWordsCard } from "./OwnWords";
import type { Pending } from "./replyBridge";
import { ReplyTo } from "./ReplyTo";
import { AccountStop } from "./RunsAs";
import { SaidMarks } from "./SaidMarks";
import { ShareAskCards } from "./Shares";
import { SHOWN_MS, showPlace } from "./showPlace";

// Why an item on a workflow of the person's own has not started, as its workflow says: only a step that starts its agent
// when an item comes in (`starts`, a start_agent under on: enter) starts anything.
type FlowStepSeen = { id: string; name?: string; agent?: string | null; starts?: boolean; manual?: boolean; final?: boolean };
function waitsWords(flow: any): string {
  const step: FlowStepSeen = flow.step ?? { id: "" };
  const here = step.name || step.id || "its first step";
  const who = flow.reply_to?.name || step.agent || "";
  if (commandAwaited(flow)) return `It is in ${here}, where a command comes first. It starts by itself.`;
  if (step.starts) return flow.busy ? `It is in ${here}, and its agent is starting.` : `It waits in ${here}, and its agent has not started: run the step again, or move it.`;
  if (step.agent) {
    return `It waits in ${here}. That step names ${who}, but its workflow does not start ${who} when an item comes in, so nothing runs here by itself. `
      + `Turn on “Start ${who} when an item comes in” for the step in the workflow, or run the agent here.`;
  }
  const next = ((flow.steps ?? []) as FlowStepSeen[]).find((s) => s.starts && s.manual && !s.final && s.id !== step.id);
  return next
    ? `It waits in ${here}, which starts nothing by itself. Move it to a step that starts its agent, such as ${next.name || next.id}, and that step's prompt and agent take it from there.`
    : `It waits in ${here}. No step of its workflow starts an agent by itself: move it by hand, or run the agent here.`;
}

// The person's message as it shows while it is being sent: as a sent one does, with "Sending…" where its time goes, and
// what Workroom says it is doing meanwhile under it.
function PendingMsg({ p, preparing }: { p: Pending; preparing: string }) {
  return <div className="msg you pending" data-pending={p.key} aria-busy="true">
    <div className="avatar">Y</div>
    <div><div className="who">You<span className="sending">{" · Sending…"}</span></div>
      <div className="body"><div data-kind="prompt">
        {p.attachments.length ? <div className="sent-with">{p.attachments.map((a, i) => <AttachedChip key={`${i}-${a.name}`} a={a} />)}</div> : null}
        <SaidMarks marks={p.marks} />
        {p.marks.length && p.text === ONLY_MARKS ? null : <div className="say">{p.text}</div>}
        {preparing ? <div className="dim small preparing" role="status">{preparing}</div> : null}
      </div></div></div>
  </div>;
}

/** Keeps the conversation (`box`) at its end, or at a place that was asked for. `still` holds it where it is; `asks` is
 *  where the cards stand. */
function useScrolled(box: RefObject<HTMLDivElement | null>, { hidden, blocks, early, place, pending, askKey }: { hidden: boolean; blocks: Block[]; early?: Block[]; place?: Place & { n: number }; pending: number; askKey: string }) {
  const asks = useRef<HTMLDivElement>(null);
  const atEnd = useRef(true);
  const still = useRef(false);
  const toEnd = () => { const el = box.current; if (el && atEnd.current && !still.current) el.scrollTop = el.scrollHeight; };
  // A conversation read to its end stays at its end as it grows and as its box gets smaller (the working row, waiting
  // messages or a longer reply under it, a phone's keyboard), so the last message is not hidden under them.
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    // Only a person scrolling (wheel, touch, a key, the scroll bar) moves it away from its end. A scroll the page's own
    // layout makes (the frame settling as the page starts, a phone's column folding away) keeps it there.
    let byHand = 0;
    const hand = () => { byHand = Date.now(); };
    // A key scrolls the conversation only where nothing takes typing: writing in the reply box is no scroll.
    const SCROLL_KEYS = new Set(["PageUp", "PageDown", "Home", "End", "ArrowUp", "ArrowDown", " "]);
    const key = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement | null;
      if (SCROLL_KEYS.has(e.key) && !t?.closest?.("input, textarea, select, [contenteditable=true], [contenteditable='']")) hand();
    };
    const onScroll = () => {
      if (Date.now() - byHand < 1000) atEnd.current = el.scrollHeight - el.scrollTop - el.clientHeight < 80;
      else toEnd();
    };
    const hands = ["wheel", "touchstart", "touchmove", "pointerdown"] as const;
    for (const h of hands) el.addEventListener(h, hand, { passive: true });
    window.addEventListener("keydown", key);
    el.addEventListener("scroll", onScroll, { passive: true });
    // The box getting smaller, and what is in it getting taller without a new block (a reply's text laid out late, a
    // font arriving, the frame around it settling as the page starts) both keep it at its end.
    const ro = new ResizeObserver(toEnd);
    const watch = () => { ro.observe(el); for (const c of el.children) ro.observe(c); };
    watch();
    const mo = new MutationObserver(() => { watch(); toEnd(); });
    mo.observe(el, { childList: true });
    return () => {
      el.removeEventListener("scroll", onScroll); ro.disconnect(); mo.disconnect();
      for (const h of hands) el.removeEventListener(h, hand); window.removeEventListener("keydown", key);
    };
  }, []);
  useLayoutEffect(toEnd, [blocks]);
  // A message the person just sent is always brought into view, wherever the conversation was scrolled to.
  useLayoutEffect(() => { const el = box.current; if (el && pending) { el.scrollTop = el.scrollHeight; atEnd.current = true; } }, [pending]);
  useLayoutEffect(() => { if (!hidden && box.current) { box.current.scrollTop = box.current.scrollHeight; atEnd.current = true; } }, [hidden]);
  // A new request is brought into view: where the conversation has no scroll of its own (a phone), the cards are.
  useLayoutEffect(() => {
    const el = box.current;
    if (!askKey || !el) return;
    if (el.scrollHeight <= el.clientHeight + 1) asks.current?.scrollIntoView({ block: "center" });
    else el.scrollTop = el.scrollHeight;
  }, [askKey]);
  // A place asked for: shown as soon as the conversation has it, and once; again only where the message was drawn anew
  // while it is still marked (the page read the conversation afresh). It is read there, so the end no longer pulls.
  const shown = useRef<{ n: number; el: HTMLElement; ts: number }>(undefined);
  useEffect(() => {
    if (!place) return;
    const was = shown.current?.n === place.n ? shown.current : undefined;
    if (was && (was.el.isConnected || Date.now() - was.ts > SHOWN_MS)) return;
    const el = box.current?.querySelector<HTMLElement>(`[data-entry="${place.entry}"]`);
    if (!el) return;
    shown.current = { n: place.n, el, ts: Date.now() };
    atEnd.current = false;
    showPlace(el, place.words);
  }, [place, blocks, early]);
  return { asks, still };
}

function OwnText({ task }: { task: any }) {
  const own = String(task.prompt ?? ""), out = writtenOut(own);
  return <div className="say prompt-preview" data-entry="0">{out}{out === own ? null : <Says data-written-out>{WRITTEN_OUT}</Says>}</div>;
}

/** A task nobody has begun: what it waits for, and its text. */
function NotBegun({ v }: { v: any }) {
  const { task } = v;
  return <div className="chat-empty"><p>{v.chat && v.no_sandbox ? "The chat has not started. Start the agent, and it gets a scratch folder of its own. The sandbox is off, so it runs as you. It will be asked:"
    : v.chat ? "The chat has not started. Start the agent, and it gets a scratch folder of its own in a sandbox. It will be asked:"
    : v.workflow?.held ? "It came from outside and waits for you to let it in. Nothing of it runs until you do. Read what it brought first:"
    : v.workflow?.needs_person ? `It is in ${v.workflow.step?.name || "its step"} and waits for you: ${String(v.workflow.why || "the workflow could not go on by itself").replace(/\.$/, "")}. Run the step again, or move it to another step. Its text:`
    : lineOf(task)?.begins ? "It has not begun: it starts by itself once its workflow has room for it. Its text:"
    : isResting(task) ? `It has not begun. ${restWhy(task)} Its text:`
    : v.workflow && !v.workflow.builtin ? `${waitsWords(v.workflow)} Its text:`
    : lineOf(task)?.for === "after" ? "The agent has not started. It starts by itself once the tasks it waits for are finished, and gets a copy of the project with their work in it, and a sandbox. It will be asked:"
    : v.no_sandbox ? "The agent has not started. Start the agent, and it gets a copy of the project to work in. The sandbox is off, so it runs as you. It will be asked:"
    : v.project?.history ? "The agent has not started. Start the agent, and it gets its own copy of your folder to work in, inside a sandbox. Your folder changes only when you keep its work. It will be asked:"
    : "The agent has not started. Start the agent, and it gets its own branch, a copy of the project and a sandbox. It will be asked:"}</p>
    {task.prompt_attachments?.length ? <div className="sent-with" id="prompt-attachments">{task.prompt_attachments.map((a: any, i: number) => <AttachedChip key={`${i}-${a.name}`} a={a} />)}</div> : null}
    <OwnText task={task} /></div>;
}

type Doing = ReturnType<typeof nowDoing>;
/** What the agent does now and for how long, with Stop. */
function WorkingRow({ v, doing, now, hidden, onStop }: { v: any; doing: Doing; now: number; hidden: boolean; onStop: () => void }) {
  const s = timeSpent(v, now).current;
  const who = agentName("author", v.task.speaker);
  const what = doing?.words === "check" ? "Workroom is running the project's check" : `${who} is ${doing?.words ?? "working"}`;
  // A tool call still running that began well after the turn did: its own time beside the turn's, so a long turn is
  // not read as the time one step took.
  const stepRun = doing?.since != null ? Math.max(0, Math.floor(now - doing.since)) : null;
  const stepS = stepRun !== null && s - stepRun >= 5 ? stepRun : null;
  return (
    <div id="working" className="working" role="status" hidden={hidden}>
      <span className="spin" aria-hidden="true" /><span className="w-what" title={what}>{what}</span>
      {stepS !== null && <span className="w-step mono" title="time on this step">{`this step ${spentWords(stepS)} ·`}</span>}
      <span className="w-time mono" title={stepS !== null ? "time worked this turn" : undefined}>{spentWords(s)}</span>
      <button id="working-stop" type="button" onClick={onStop}>Stop</button>
    </div>
  );
}

export function SessionPane({ hidden, v, st, events, blocks, early, place, doing, projectName, view, bridge, onStop, onFinish, now, pending, preparing, replies }: {
  hidden: boolean; v: any; st: any; events: Ev[]; blocks: Block[]; early?: { blocks: Block[]; more: boolean }; place?: Place & { n: number }; doing: Doing; projectName: string;
  view: View; bridge: Bridge; onStop: () => void; onFinish?: () => void; now: number; pending: Pending[]; preparing: string; replies: boolean;
}) {
  const { beside: inBeside } = useNav();
  const box = useRef<HTMLDivElement>(null);
  // Words of an answer that the person marks, to reply to them. Meanwhile nothing moves the conversation under them.
  const marked = useSelected(box, replies, (range) => wordsMarked(box.current!, range));
  const task = v.task;
  const perms: any[] = v.permissions ?? [];
  const working = task.state === "working" && !perms.length;
  const { asks, still } = useScrolled(box, { hidden, blocks, early: early?.blocks, place, pending: pending.length, askKey: perms.map((p) => p.id).join(",") });
  // The task's own text, which is in no message yet, or in none of the person's (a workflow started the agent).
  const unstarted = !events.some((e) => STREAM_KINDS.has(e.kind)) || task.state === "new";

  return (
    <section id="pane-session" className="pane-chat" hidden={hidden}>
      <div id="stream" className="chat" aria-live="polite" ref={box}>
        {/* What is shown for a place that was looked for is not new: it is not read out as it comes, only the place is,
            which gets the keyboard. It is always there, so that its own word on that is known before anything is in it. */}
        <div id="early" aria-live="off">
        {early ? <>
          <div className="cutnote">{early.more ? "An early part of this conversation, around what you looked for. What was said before it is not shown here." : "The beginning of this conversation."}</div>
          {early.blocks.map((b) => <BlockView key={`early-${b.key}`} b={b} />)}
          <div className="cutnote" id="early-end">What was said between that part and the next may not be shown here. The Record tab has every step.</div>
        </> : v.events_cut ? <div className="cutnote">Earlier output of this task is not shown here. The Record tab has every step.</div> : null}
        {place?.entry === 0 && !unstarted ? <div className="chat-empty"><p>The task’s own text:</p><OwnText task={task} /></div> : null}
        </div>
        {unstarted ? <NotBegun v={v} /> : null}
        {blocks.map((b) => <BlockView key={b.key} b={b} />)}
        {pending.map((p, i) => <PendingMsg key={p.key} p={p} preparing={i === pending.length - 1 ? preparing : ""} />)}
      </div>
      <ReplyTo task={task.id} found={marked} root={box} held={(on) => { still.current = on; }} />
      <WorkingRow v={v} doing={doing} now={now} hidden={!working} onStop={onStop} />
      <div id="asks" ref={asks}>{perms.map((p) => <AskCard key={p.id} p={p} v={v} projectName={projectName} speaker={task.speaker} />)}<ShareAskCards st={st} taskId={task.id} /><CrossingCards st={st} taskId={task.id} />
        <OwnWordsCard project={st?.projects?.find((p: any) => p.id === task.project_id)} task={task} asks={perms.length} onFinish={onFinish} /></div>
      {v.agent_off ? <AgentOff off={v.agent_off} st={st} task={task} />
        : v.account_stop ? <AccountStop stop={v.account_stop} st={st} task={task} fixed={!!v.step_agent} /> : null}
      {inBeside ? null : <AsideButton />}
      <div className="composer" id="composer">{isOpenAttempt(task) ? <WriteOnceKept page={task.attempt.page} trial={isTrial(task)} /> : <ChatBox key={task.id} view={view} bridge={bridge} />}</div>
      <div className="cm-hint dim small" hidden={isOpenAttempt(task)}><span><kbd>Enter</kbd> send</span><span><kbd>Shift</kbd>+<kbd>Enter</kbd> new line</span><span><kbd>/</kbd> commands</span><span><kbd>@</kbd> files and tasks</span>
        <span id="cm-hint-run">{task.state === "working" ? <><kbd>Esc</kbd> stop</> : null}</span></div>
    </section>
  );
}
