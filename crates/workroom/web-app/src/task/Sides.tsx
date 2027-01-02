// Side questions: something the person asks about a task beside it, while the task goes on and never sees it
// (docs/architecture.md, "Side questions"). The way in from the task's head, the list in its details, and the page they
// open in, which stands beside the conversation as any other (lib/beside.ts): #side/7 has the side questions of task 7
// and asks a new one, #side/7/12 is one of them. The server says in words what a first question costs and why nothing
// can be asked now.
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { ArrowLeft, CornerDownLeft, MessagesCircle, Quote, RotateCcw, Send, Square, Trash2 } from "lucide-react";
import { Pill } from "@/components/app/pill";
import { Refusal } from "@/components/app/form";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { useConfirm } from "@/components/workbench/confirm";
import { EmptyState } from "@/components/workbench/empty-state";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import { logAction } from "@/components/workbench/log";
import { addBelow, below, keepWords, openBox, readDraft } from "../chat/drafts";
import { act, api, send, takenOut } from "../lib/api";
import { bringBack, openBeside, putAside } from "../lib/beside";
import { cost, dollars, whole } from "../lib/figures";
import { taskTitle, useHere } from "../lib/here";
import { queryClient } from "../lib/query";
import { getBeside, go, isCovered, useNav, useRoute } from "../lib/route";
import { useLiveReread } from "../lib/soon";
import { ago } from "../lib/time";
import { toast } from "../lib/toast";
import { useAppState } from "../lib/appState";
import { BlockView } from "./Conversation";
import { FromTask } from "./startFrom";
import { buildConversation, nowDoing, type Block, type Ev } from "./conversation";

type Turn = { id: number; session_id: number; prompt: string; state: string; outcome: string; cost_usd: number | null; no_cost?: string; started_ts: number; ended_ts: number | null };
type Line = { id: number; title: string; created_ts: number; running: boolean; speaker: string; turns: Turn[] };
type Told = { files: string; cost?: string; again?: string; tokens?: number | null; as_text?: string };
type Sides = { sides: Line[]; why_not: string | null; told: Told };
type One = Line & { events: Ev[]; why_not: string | null };

const listKey = (task: number) => ["sides", task];
const PACE = { ms: 250, mode: "throttle", min: 60 } as const;
const placeOf = (task: number, side?: number) => `side/${task}${side ? `/${side}` : ""}`;

/** The task's side questions, read again when one is asked, answered or discarded. */
function useSides(task: number) {
  const q = useQuery<Sides>({ queryKey: listKey(task), queryFn: () => api("GET", `/api/tasks/${task}/sides`) });
  const ids = new Set(q.data?.sides.map((s) => s.id));
  useLiveReread([listKey(task)], (e) => (e.task_id === task ? e.kind === "sides" || e.kind === "result" || e.kind === "state" : e.kind === "state" && ids.has(e.task_id ?? 0)), PACE);
  return q;
}

/** What is put aside comes back as it was left; else the page opens on the list. */
function openSides(task: number) {
  const now = getBeside();
  if (now?.aside && now.route.view === "side" && now.route.path[0] === String(task)) bringBack(); else openBeside(placeOf(task));
}

/** The way in, in the task's head: with its words as long as they take no line more there, else its icon alone. How much
 *  room there is goes by the title and what stands beside it, so it is measured, and not told by the width. */
export function AskAside({ task }: { task: number }) {
  const label = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    const el = label.current, head = el?.closest<HTMLElement>(".task-head");
    if (!el || !head) return;
    const fit = () => {
      el.style.display = "none";
      const without = head.offsetHeight;
      el.style.display = "";
      if (head.offsetHeight > without) el.style.display = "none";
    };
    const sized = new ResizeObserver(fit), changed = new MutationObserver(fit);
    sized.observe(head);
    changed.observe(head, { childList: true, characterData: true, subtree: true });
    fit();
    return () => { sized.disconnect(); changed.disconnect(); };
  }, []);
  return (
    <Button id="t-ask-aside" variant="ghost" size="sm" className="wb-press h-8 rounded-full px-2.5 text-muted-foreground max-[640px]:h-10 max-[640px]:min-w-10" aria-label="Ask on the side"
      title="Ask something about this task while it goes on. The task never sees it." onClick={(e) => { e.stopPropagation(); logAction("side.open"); openSides(task); }}>
      <MessagesCircle /><span ref={label} className="max-[640px]:hidden">Ask on the side</span>
    </Button>
  );
}

/** The task's side questions in its details: nothing while there are none. */
export function SidesCard({ task }: { task: number }) {
  const sides = useSides(task).data?.sides ?? [];
  if (!sides.length) return null;
  return (
    <section id="d-sides" className="d-card kit" aria-labelledby="d-sides-h">
      <h3 id="d-sides-h" className="d-card-h">{`Side questions (${sides.length})`}</h3>
      <ul className="m-0 flex flex-col p-0">
        {sides.map((s) => (
          <li key={s.id}>
            <button type="button" data-side={s.id} title={s.title} onClick={() => openBeside(placeOf(task, s.id))}
              className="wb-press flex min-h-10 w-full min-w-0 items-center gap-2 rounded-lg text-left text-sm hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
              <span className="min-w-0 flex-1 truncate">{s.title}</span><State side={s} />
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

function State({ side }: { side: Line }) {
  const last = side.turns[side.turns.length - 1];
  if (side.running) return <Pill tone="primary" className="flex-none">answering</Pill>;
  if (last?.state === "interrupted" || last?.state === "failed") return <Pill tone="amber" className="flex-none">not answered</Pill>;
  if (last?.state === "stopped") return <Pill className="flex-none">stopped</Pill>;
  return null;
}

const Note = ({ children, id }: { children: ReactNode; id?: string }) => <p id={id} className="m-0 text-sm text-muted-foreground">{children}</p>;

/** What the person is told before a first question, in the server's words. */
function Before({ told }: { told: Told }) {
  return (
    <div id="side-told" className="flex flex-col gap-1.5 rounded-2xl bg-muted/50 px-4 py-3">
      {told.as_text ? <Note>{told.as_text}</Note> : null}
      {told.cost ? <Note>{told.cost}</Note> : null}
      {told.again ? <Note>{told.again}{told.tokens ? <span className="wb-num text-xs">{` (${whole(told.tokens)} tokens)`}</span> : null}</Note> : null}
      <Note>{told.files} It uses the task's account and counts on its budgets.</Note>
    </div>
  );
}

/** As in the task's reply box (`submitMode` in chat/Composer.tsx): on a touch screen Enter makes a new line, and Ctrl or
 *  Cmd with it asks. */
const asks = (e: { key: string; shiftKey: boolean; ctrlKey: boolean; metaKey: boolean }) =>
  e.key === "Enter" && (matchMedia("(pointer: coarse)").matches ? e.ctrlKey || e.metaKey : !e.shiftKey);

/** The reply box of a side question. What is typed is kept as in a task's box (chat/drafts.ts), under `box`. */
function Ask({ box, path, words, does, asked }: { box: number; path: string; words: string; does: string; asked: (side: number) => void }) {
  const [text, setText] = useState(() => readDraft(box).text);
  const [busy, setBusy] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  const area = useRef<HTMLTextAreaElement>(null);
  const textRef = useRef(text); textRef.current = text;
  const write = (t: string) => { textRef.current = t; setText(t); keepWords(box, t); setRefused(null); };
  useEffect(() => openBox(box, (back) => { if (back.text) write(below(textRef.current, back.text)); }), [box]);
  const ask = async () => {
    if (busy) return;
    if (!text.trim()) { setRefused("Write your question first."); area.current?.focus(); return; }
    setBusy(true);
    logAction("side.ask", { chars: text.length });
    const { r, error } = await send<{ side: number; said?: string }>(path, { text }, [["sides"], ["side"]], null);
    setBusy(false);
    if (r) { write(""); asked(r.side); } else { write(takenOut()(readDraft(box).text)); setRefused(error); }
  };
  return (
    <form id="side-ask" className="flex flex-none flex-col gap-2" onSubmit={(e) => { e.preventDefault(); void ask(); }}>
      <Refusal id="side-refused" text={refused} />
      <div className="wb-float flex items-end gap-1.5 rounded-2xl border bg-background p-2 focus-within:ring-2 focus-within:ring-ring">
        <Textarea id="side-text" ref={area} value={text} aria-label={words} placeholder={words} onChange={(e) => write(e.target.value)}
          className="max-h-40 min-h-10 resize-none border-0 bg-transparent shadow-none focus-visible:ring-0"
          onKeyDown={(e) => { if (asks(e) && !e.nativeEvent.isComposing) { e.preventDefault(); void ask(); } }} />
        <Button id="side-send" type="submit" size="sm" className="wb-glow wb-press h-10 rounded-full px-4" aria-label={does}><Send className="size-3.5" />{busy ? "Asking…" : "Ask"}</Button>
      </div>
    </form>
  );
}

/** Why nothing more can be asked, in place of the box. */
const Closed = ({ why }: { why: string }) => <p id="side-closed" className="m-0 flex-none rounded-2xl bg-muted/50 px-4 py-3 text-sm text-muted-foreground">{`Nothing can be asked now: ${why}.`}</p>;

export function SideView() {
  const { path } = useRoute();
  const nav = useNav();
  const task = Number(path[0] ?? 0), side = Number(path[1] ?? 0);
  if (!task) return <EmptyState icon={<MessagesCircle className="size-5" />} title="Side questions" body="A side question is asked in a task. Open the task it is about first."
    action={<Button variant="outline" className="wb-press h-10 rounded-full px-5" onClick={() => nav.go("tasks")}>Open Tasks</Button>} />;
  return side ? <OneSide key={side} task={task} side={side} /> : <AllSides key={task} task={task} />;
}

const FRAME = "mx-auto flex min-h-0 w-full max-w-3xl flex-1 flex-col gap-3 px-4 pb-4 pt-3";

/** In full, in place of the task: whose side questions these are, and the way back. */
function About({ task }: { task: number }) {
  const { beside } = useNav();
  const title = taskTitle(useHere(), useAppState(), task);
  if (beside) return null;
  return <h1 className="m-0 flex-none text-balance text-lg font-semibold tracking-tight">Side questions about <a href={`#task-${task}`} className="underline decoration-border underline-offset-4 hover:decoration-foreground">{title || `task ${task}`}</a></h1>;
}

function AllSides({ task }: { task: number }) {
  const nav = useNav();
  const q = useSides(task);
  if (!q.data) return <div className={FRAME}>{q.error ? <ErrorState title="The side questions could not be read" body={(q.error as Error).message} onRetry={() => void q.refetch()} /> : <LoadingRows rows={3} />}</div>;
  const { sides, why_not, told } = q.data;
  return (
    <div className={FRAME}>
      <About task={task} />
      <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto">
        {sides.length ? (
          <ul id="side-list" className="m-0 flex flex-col gap-2 p-0" aria-label="Side questions of this task">
            {sides.map((s) => {
              const spent = cost(s.turns.reduce((n, t) => n + (t.cost_usd ?? 0), 0));
              return (
                <li key={s.id}>
                  <button type="button" data-side={s.id} onClick={() => nav.go(placeOf(task, s.id))}
                    className="wb-lift wb-hover-lift wb-press flex min-h-14 w-full min-w-0 items-center gap-3 rounded-2xl bg-card px-4 py-2.5 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
                    <span className="flex min-w-0 flex-1 flex-col gap-0.5"><span className="truncate text-sm font-medium" title={s.title}>{s.title}</span>
                      <span className="wb-num text-xs text-muted-foreground">{[`${ago(s.created_ts)} ago`, s.turns.length > 1 ? `${s.turns.length} questions` : "", spent].filter(Boolean).join(" · ")}</span></span>
                    <State side={s} />
                  </button>
                </li>
              );
            })}
          </ul>
        ) : (
          <EmptyState icon={<MessagesCircle className="size-5" />} title={why_not ? "No side questions" : "Ask about this task"}
            body={why_not ? undefined : "The task goes on while you ask, and never sees the question or the answer. The side agent knows its conversation, may read its files, and changes nothing."} />
        )}
      </div>
      {why_not ? <Closed why={why_not} /> : <>
        <Before told={told} />
        <Ask box={-task} path={`/api/tasks/${task}/sides`} words={sides.length ? "Ask something else…" : "What do you want to know?"} does="Ask a new side question" asked={(id) => nav.go(placeOf(task, id))} />
      </>}
    </div>
  );
}

/** The conversation, a part for each question: the prompt's event says which turn it began. */
function byTurn(events: Ev[]): { turn: number; events: Ev[] }[] {
  const parts: { turn: number; events: Ev[] }[] = [];
  for (const e of events) {
    if (e.kind === "prompt" || !parts.length) parts.push({ turn: Number(e.data?.turn ?? 0), events: [] });
    parts[parts.length - 1].events.push(e);
  }
  return parts;
}

/** The words of an answer: what the agent said after its last step, or all it said where it ended with one. */
function answerOf(blocks: Block[]): string {
  const items = blocks.flatMap((b) => (b.t === "msg" && b.who === "agent" ? b.items : []));
  const said = (from: number) => items.slice(from).flatMap((i) => (i.t === "say" ? [i.text.trim()] : [])).join("\n\n");
  return said(items.map((i) => i.t).lastIndexOf("steps") + 1) || said(0);
}
const quoted = (text: string) => `${text.split("\n").map((l) => (l.trim() ? `> ${l}` : ">")).join("\n")}\n\n`;

/** Puts an answer in the task's reply box, below what is typed there, and shows the box. Nothing is sent. */
function addToTask(task: number, answer: string) {
  logAction("side.add", { chars: answer.length });
  addBelow(task, quoted(answer));
  if (!getBeside()) go(`task-${task}`); else if (isCovered()) putAside();
  toast("It is in the task's reply box, as a quote. Nothing is sent until you send it.");
}

function OneSide({ task, side }: { task: number; side: number }) {
  const nav = useNav();
  const [dialog, confirm] = useConfirm();
  const key = ["side", task, side];
  const q = useQuery<One>({ queryKey: key, queryFn: () => api("GET", `/api/tasks/${task}/sides/${side}`), retry: false });
  useLiveReread([key], (e) => e.task_id === side || (e.task_id === task && e.kind === "sides"), PACE);
  const s = q.data;
  const parts = useMemo(() => byTurn(s?.events ?? []).map((p) => {
    const roles = Object.fromEntries((s?.turns ?? []).map((t) => [t.session_id, "author"]));
    return { turn: s?.turns.find((t) => t.id === p.turn), blocks: buildConversation(p.events, roles, s?.speaker) };
  }), [s]);
  const list = useRef<HTMLDivElement>(null);
  // It stays at its end as it grows, unless the person has scrolled up to read.
  const atEnd = useRef(true);
  useEffect(() => { const el = list.current; if (el && atEnd.current) el.scrollTop = el.scrollHeight; }, [parts]);
  const all = placeOf(task);
  if (!s) {
    return <div className={FRAME}>{q.error ? <><Back all={all} /><ErrorState title="This side question could not be read" body={(q.error as Error).message} onRetry={() => void q.refetch()} /></> : <LoadingRows rows={4} />}</div>;
  }
  const path = `/api/tasks/${task}/sides/${side}`;
  const post = (what: string, body = {}) => act(() => api("POST", `${path}/${what}`, body), null).then((r) => { void queryClient.invalidateQueries({ queryKey: key }); void queryClient.invalidateQueries({ queryKey: listKey(task) }); return r; });
  const discard = async () => {
    const yes = await confirm({ name: "side-discard", danger: true, yes: "Discard", no: "Keep it", title: "Discard this side question?",
      body: `${s.running ? "Its answer is stopped. " : ""}What was asked and answered here is removed. The task stays as it is.` });
    if (!yes) return;
    if (await post("discard")) nav.replace(all);
  };
  const last = s.turns[s.turns.length - 1];
  const doing = nowDoing(s.events)?.words;
  return (
    <div className={FRAME} data-side-open={side}>
      {dialog}
      <About task={task} />
      <div className="flex flex-none items-center gap-2">
        <Back all={all} />
        <span id="side-title" className="min-w-0 flex-1 truncate text-sm font-medium" title={s.title}>{s.title}</span>
        <Button id="side-discard" variant="ghost" size="icon" className="wb-press size-9 flex-none text-muted-foreground max-[640px]:size-10" title="Discard this side question" aria-label="Discard this side question" onClick={() => void discard()}><Trash2 /></Button>
      </div>
      <div id="side-stream" ref={list} className="legacy min-h-0 flex-1 overflow-y-auto pr-1 [overflow-wrap:anywhere]" aria-live="polite" tabIndex={-1}
        onScroll={(e) => { const el = e.currentTarget; atEnd.current = el.scrollHeight - el.scrollTop - el.clientHeight < 80; }}>
        <FromTask value={null}>{parts.map(({ turn, blocks }, i) => {
          const answer = turn && turn.state !== "running" ? answerOf(blocks) : "";
          return (
            <div key={turn?.id ?? `p${i}`} data-turn={turn?.id}>
              {/* What an answer cost is said below it, with what can be done with it. */}
              {blocks.map((b) => (b.t === "turnEnd" && !b.bad ? null : <BlockView key={b.key} b={b} />))}
              {turn && turn.state !== "running" ? (
                <div className="kit mb-2 mt-2 flex flex-wrap items-center gap-x-3 gap-y-1.5 pl-10 max-[640px]:pl-[34px]">
                  {answer ? <Button type="button" variant="outline" size="sm" className="side-add wb-press h-8 rounded-full px-3 max-[640px]:h-10" onClick={() => addToTask(task, answer)}><Quote />Add to the task</Button> : null}
                  {turn === last && !s.why_not && ["interrupted", "failed"].includes(turn.state) ? (
                    <Button id="side-again" type="button" variant="outline" size="sm" className="wb-press h-8 rounded-full px-3 max-[640px]:h-10" onClick={() => void post("ask", { text: turn.prompt })}><RotateCcw />Ask again</Button>
                  ) : null}
                  <span className="side-cost wb-num text-xs text-muted-foreground" title={turn.no_cost || undefined}>{`Cost: ${dollars(turn.cost_usd)}`}</span>
                </div>
              ) : null}
            </div>
          );
        })}</FromTask>
      </div>
      {s.running ? (
        <div id="side-working" role="status" className="flex flex-none items-center gap-2 px-1 text-sm text-muted-foreground">
          <span className="wb-live size-2 flex-none rounded-full bg-primary" aria-hidden="true" />
          <span className="min-w-0 flex-1 truncate">{`${s.speaker || "The agent"} is ${doing ?? "answering"}`}</span>
          <Button id="side-stop" type="button" variant="outline" size="sm" className="wb-press h-8 rounded-full px-3 max-[640px]:h-10" onClick={() => void post("stop")}><Square />Stop</Button>
        </div>
      ) : s.why_not ? <Closed why={s.why_not} />
        : <Ask box={side} path={`${path}/ask`} words="Ask more about this…" does="Ask in this side question" asked={() => { atEnd.current = true; }} />}
      {s.running ? null : <p id="side-hint" className="m-0 hidden flex-none items-center gap-1 text-xs text-muted-foreground @[520px]/main:flex"><span className="flex items-center gap-1 pointer-coarse:hidden"><CornerDownLeft className="size-3" aria-hidden="true" />Enter asks.</span>The task does not see any of this.</p>}
    </div>
  );
}

function Back({ all }: { all: string }) {
  const nav = useNav();
  return <Button id="side-back" type="button" variant="ghost" size="sm" className="wb-press h-9 flex-none rounded-full px-2.5 text-muted-foreground max-[640px]:h-10" onClick={() => nav.go(all)}><ArrowLeft />All</Button>;
}
