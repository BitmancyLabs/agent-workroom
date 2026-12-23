// The Overview (what runs, what waits on the person, what just happened, a board of all work), Needs you (every agent
// that waits, oldest first) and Tasks (every task, and the projects' table under it, views/Projects.tsx).
/* eslint-disable @typescript-eslint/no-explicit-any */
import { placeName } from "../lib/chats";
import { useHere, type Here } from "../lib/here";
import { useEffect, useMemo, useState, type ComponentType, type ReactNode } from "react";
import { useQueries, useQuery } from "@tanstack/react-query";
import { act, api } from "../lib/api";
import { useAppState } from "../lib/appState";
import { later, reread } from "../lib/soon";
import { go, place } from "../lib/route";
import { rollUp, tasksOfGoal, useAllGoals, useGoalsLive } from "../lib/goals";
// A row or card that opens its task: a link to the pointer and to the keyboard (Enter), as the task's own link would be.
const opens = (id: number) => ({ role: "link", tabIndex: 0, onClick: () => go(`task-${id}`), onKeyDown: (e: { key: string }) => { if (e.key === "Enter") go(`task-${id}`); } });
import { capital, checkWaits, choiceWaits, choiceWords, cutWords, failWords, finishBack, finishCombined, finishLabel, finishPlace, finishWaits, finishWords, flowOf, goesOn, isClosed, lineOf, local, notStarted, restWhy, restWords, STATE_WORDS, type TaskState, stageOf, turnCut, turnFailed } from "../lib/words";
import { moveOf, needsCount, othersOf, yoursOf } from "../lib/move";
import { MoveLine } from "../task/MoveLine";
import { AnswerCard, OtherMoves } from "./OtherMoves";
import { ago, clockTime } from "../lib/time";
import { plainWhy } from "../lib/plain";
import { actionWords, happenedAt, useRecordActions, whoWords } from "../lib/recordWords";
import { useSettingWords } from "../lib/settingWords";
import { AskNew, askTitle, AskWrites, commandOf, COMMAND_TOOLS, PLAN_TOOL, planOf, useAnswer, webAsk } from "../task/Asks";
import { CardButton, CardGrid, Exactly, Fold, MD_IN_CARD, WaitCard, widest } from "../task/WaitCard";
import { Markdown } from "../lib/Markdown";
import { Page } from "../pages/Page";
import { taskAgentName } from "../task/chatView";
import { stepWords } from "../task/conversation";
import { CheckPill } from "../task/pills";
import { TaskStatePill, useFinish } from "../task/finish";
import { toast } from "../lib/toast";
import { openTask } from "../lib/openTask";
import { openProjectDialog } from "./AddProject";
import { useConfirm } from "@/components/workbench/confirm";
import { NothingYet } from "@/components/app/nothing-yet";
import { EmptyState } from "@/components/workbench/empty-state";
import { cn } from "@/lib/utils";
import { CheckCheck, CircleAlert, CircleCheck, CircleStop, FilePen, FileText, FolderGit2, Globe, Hand, Inbox, ListChecks, ListTodo, MessageCircleQuestion, MessageSquareText, Terminal, Wrench } from "lucide-react";
import { HeldCard } from "../task/Messages";
import { ProposalCards, proposalsOf } from "../task/Proposals";
import { ShareAskCards, shareAsksOf } from "../task/Shares";
import { CHAT, newTask } from "../lib/newTask";
import { OtherTasks } from "../pages/OtherOrgs";
import { addedHere, noProjectYet, ProjectTable } from "./Projects";
import { openSetup } from "./Setup";
import { GettingStarted } from "./GettingStarted";

type Task = any;
const LEVEL: Record<string, number> = { stops: 0, turn: 1, read: 2 };
const ORDER: Record<string, number> = { asks: 0, held: 1, failed: 2, yours: 3, finish: 4 };
const baseOf = (st: any, projectId: number): string => st?.projects?.find((p: any) => p.id === projectId)?.base_branch ?? "";
const projectNameOf = placeName;
// A task is called by its title; a discarded one is not in the list any more.
const taskTitleOf = (st: any, id: number) => st?.tasks?.find((t: any) => t.id === id)?.title ?? "";

// What waits on the person, as the server says (lib/move.ts): what stops work first, then their turn, then answers to
// read; oldest wait first in each.
function needsOf(st: any): Task[] {
  const at = (t: Task) => (LEVEL[moveOf(t).level] ?? 1) * 10 + (ORDER[stageOf(t)] ?? 5);
  return yoursOf(st).sort((a: Task, b: Task) => at(a) - at(b) || (a.state_ts ?? 0) - (b.state_ts ?? 0));
}

// What each waiting task asks, read once per set of open requests: the Overview shows the command or the question
// itself, so it can be answered without opening the task. The set is known by the requests' ids, not by how many there
// are: an agent that asks again right after an answer still has one request open, but a new one, and a card that kept
// the old one would offer an Allow that answers nothing.
function useAsks(st: any, needs: Task[]) {
  const ids: Record<number, number[]> = {};
  for (const w of st?.waiting ?? []) (ids[w.task_id] ??= []).push(w.permission_id);
  const asking = needs.filter((t) => t.pending > 0);
  const qs = useQueries({
    queries: asking.map((t) => ({ queryKey: ["asks", t.id, (ids[t.id] ?? []).join(",") || `n${t.pending}`], queryFn: () => api("GET", `/api/tasks/${t.id}`) })),
  });
  const out: Record<number, any[] | undefined> = {};
  asking.forEach((t, i) => (out[t.id] = qs[i].data?.permissions));
  return out;
}

// The last thing an agent did, in one line; what it said comes as one, in plain words (engine/glance.rs).
function activityWords(a: any) {
  if (!a) return "";
  const d = a.data ?? {};
  if (a.kind === "tool") return stepWords(d.name, d.input, d.kind).done;
  if (a.kind === "ask") return d.question ? `asks you: ${d.input?.questions?.[0]?.question ?? ""}` : `asks: ${stepWords(d.tool, d.input, d.tool?.startsWith("acp:") ? d.tool : null).done}`;
  return String(d.text ?? "");
}
// A card's plain words, folded when they are long.
const What = ({ children }: { children: ReactNode }) => <Fold><div className="what whitespace-pre-line text-sm leading-5 text-muted-foreground wrap-anywhere">{children}</div></Fold>;
// What a request asks: its icon, its name, and what exactly it is about. All of it: the card folds what is long, with
// Show all, and cuts nothing without saying so.
type Icon = ComponentType<{ className?: string }>;
function askWhat(p: any): [Icon, string, ReactNode] {
  const i = p.input ?? {};
  if (p.tool === "AskUserQuestion") return [MessageCircleQuestion, "Has a question", <Fold><div className="what"><Markdown answered className={MD_IN_CARD} text={(i.questions?.length ? i.questions : [{}]).map((q: any) => q.question ?? "A question").join("\n\n")} /></div></Fold>];
  if (p.tool === PLAN_TOOL) {
    const plan = planOf(p);
    return [ListChecks, "Wants to start on its plan", plan ? <Fold><div className="what plan-what"><Markdown answered className={MD_IN_CARD} text={plan} /></div></Fold> : <What>No plan text was sent with this request.</What>];
  }
  const kind = p.tool === "Read" ? "Asks to read a file" : capital(askTitle(p)[0].replace(/^wants/, "asks"));
  const command = COMMAND_TOOLS.includes(p.tool) ? commandOf(p) : "";
  if (command) return [Terminal, kind, <Exactly text={`$ ${local(command)}`} />];
  if (i.file_path) return [p.tool === "Read" ? FileText : FilePen, kind, <Exactly text={local(i.file_path)} />];
  const web = webAsk(p);
  if (web) return [Globe, kind, <><Exactly text={web.text} />{web.note ? <What>{web.note}</What> : null}</>];
  return [Wrench, kind, <Exactly text={local(JSON.stringify(i, null, 2))} />];
}
// A failed turn is tried again by sending its prompt once more: the agent resumes its conversation and the work so far.
async function retryTurn(id: number) {
  const v = await api("GET", `/api/tasks/${id}`).catch((e) => (toast(e.message, true), null));
  if (!v) return;
  const roles = Object.fromEntries(v.sessions.map((s: any) => [s.id, s.role]));
  const last = [...(v.turns ?? [])].reverse().find((t: any) => roles[t.session_id] === "author");
  if (!last) return toast("There is no turn to try again. Send a follow-up instead.", true);
  return act(() => api("POST", `/api/tasks/${id}/prompt`, { text: last.prompt }), "The turn is tried again.");
}

// One card for one task that waits on the person, with the buttons that answer it.
function NeedCard({ t, st, perms }: { t: Task; st: any; perms?: any[] }) {
  const stage = stageOf(t);
  const here = useHere();
  // What every card of this task says: the task, its project and since when.
  const at = { "data-task": t.id, project: here?.nameOf(t.project_id) ?? projectNameOf(st, t.project_id), ts: t.state_ts, title: t.title };
  const open = (label: string, main = false, tab?: "changes") => <CardButton main={main} className="need-open" onClick={() => openTask(t.id, tab)}>{label}</CardButton>;
  if (stage === "asks") {
    const p = perms?.[0];
    if (!p) return <WaitCard {...at} tone="amber" icon={Hand} kind="Asks you" actions={open("Answer", true)} />;
    return <AskCard key={p.id} t={t} p={p} at={at} open={open} />;
  }
  if (stage === "held") {
    return (
      <WaitCard {...at} tone="amber" icon={Inbox} kind="Waits to be let in" actions={open("Read it", true)}>
        <What>{plainWhy(flowOf(t).why).head || "It came from outside. Nothing of it runs until you have read it and let it in."}</What>
      </WaitCard>
    );
  }
  if (stage === "finish") return <FinishCard t={t} st={st} at={at} open={open} />;
  if (stage === "failed") {
    return (
      <WaitCard {...at} tone="red" icon={CircleAlert} kind="Turn failed"
        actions={<><CardButton main className="need-retry" onClick={() => void retryTurn(t.id)}>Retry the turn</CardButton>{open("Open")}</>}>
        <What>{plainWhy(failWords(t.last_turn)).head}</What>
        <MoveLine task={t} />
      </WaitCard>
    );
  }
  // Its next turn waits for "Before you start", which only the person can accept: no turn has ended.
  const start = t.waits?.for === "consent" ? restWhy(t) : lineOf(t)?.for === "consent" ? lineOf(t)!.why : "";
  if (start) return <WaitCard {...at} tone="amber" icon={Hand} kind="Waits to start" actions={open("Open", true)}><What>{capital(start)}</What></WaitCard>;
  if (stage === "answer") return <AnswerCard t={t} at={at} open={open} said={<What>{activityWords(t.activity) || "The agent's turn ended."}</What>} />;
  const place = finishPlace(t);
  if (place && (finishWaits(t) || finishBack(t))) {
    return (
      <WaitCard {...at} data-finish-line={place.state} tone="amber" icon={Hand} kind={finishCombined(t) ? "Combined, ready for you" : place.state === "left" ? "Did not go in" : "Finished work waits"} actions={open("Open", true)}>
        <What>{`${place.state === "left" ? place.words : place.why}.`}</What>
        <MoveLine task={t} />
      </WaitCard>
    );
  }
  if (choiceWaits(t)) {
    return (
      <WaitCard {...at} tone="amber" icon={Hand} kind="Your choice" actions={open("Choose", true)}>
        <What>{choiceWords(t)}</What>
      </WaitCard>
    );
  }
  // A turn a restart or a Stop cut: what it last did may be an ask already answered; what is left is a follow-up. A
  // workflow that stopped for the person may do so before any agent said a word: its Open is filled. Where
  // an agent only replied or was cut it is not: a filled button marks a decision, and there can be many of these cards.
  const cut = turnCut(t);
  const flow = ["flagged", "asked"].includes(flowOf(t).waiting ?? "");
  return (
    <WaitCard {...at} data-cut={cut ?? undefined} tone="grey" icon={cut ? CircleStop : MessageSquareText}
      kind={cut === "interrupted" ? "Needs you" : cut === "stopped" ? "Stopped" : flow ? "Your turn" : "Agent replied"} actions={open("Open", flow && !cut)}>
      <What>{cut ? cutWords(t) : activityWords(t.activity) || "The agent's turn ended."}</What>
      <MoveLine task={t} />
    </WaitCard>
  );
}
type At = { "data-task": number; project: string; ts: number; title: string };
type Open = (label: string, main?: boolean, tab?: "changes") => ReactNode;
// An item whose own workflow ended in a final step, its work not merged: Finish is left, and it is offered here, asked
// first as everywhere.
function FinishCard({ t, st, at, open }: { t: Task; st: any; at: At; open: Open }) {
  const [dialog, finish] = useFinish();
  const base = baseOf(st, t.project_id);
  return (
    <WaitCard {...at} data-finish-left="" tone="green" icon={CircleCheck} kind="Ready to finish"
      actions={<><CardButton main className="need-finish" onClick={() => void finish(t.id, base)}>{finishLabel(base)}</CardButton>{open("Review", false, "changes")}</>}>
      {dialog}
      <What>{finishWords(t, base)}</What>
      <MoveLine task={t} />
    </WaitCard>
  );
}
function AskCard({ t, p, at, open }: { t: Task; p: any; at: At; open: Open }) {
  const [busy, ans] = useAnswer(p.id);
  const [icon, kind, what] = askWhat(p);
  // Offered here only when it lets the whole line through from now on; the task's page has the rest.
  const always: string[] = p.still_asks?.length ? [] : p.prefixes ?? [];
  const card = { ...at, "data-perm": p.id, tone: "amber" as const, icon, kind };
  const more = t.pending > 1 ? <div className="text-xs text-muted-foreground">{`and ${t.pending - 1} more`}</div> : null;
  if (p.tool === "AskUserQuestion") return <WaitCard {...card} actions={open("Answer", true)}>{what}{more}</WaitCard>;
  // A plan is read whole, on the task's page, before work starts on it: no answer from here.
  if (p.tool === PLAN_TOOL) return <WaitCard {...card} actions={open("Read the plan", true)}>{what}{more}</WaitCard>;
  return (
    <WaitCard {...card} actions={<>
      <CardButton main className="need-allow" disabled={busy} onClick={() => ans({ decision: "allow" })}>Allow</CardButton>
      {COMMAND_TOOLS.includes(p.tool) && !always.length ? null
        : <CardButton className="need-always" disabled={busy} title={always.length ? `Allow commands that start with ${always.map((w) => `"${w}"`).join(" or ")} for the rest of this task` : `Allow ${p.tool} for the rest of this task`}
          onClick={() => ans({ decision: "allow_always", ...(always.length > 1 ? { prefixes: always } : always.length ? { prefix: always[0] } : {}) })}>{always.length > 1 ? "Always allow these" : always.length ? `Always "${always[0]}" here` : "Always in this task"}</CardButton>}
      {open("Deny…")}
    </>}><AskNew p={p} />{what}<AskWrites p={p} busy={busy} ans={ans} />
      {always.length > 1 ? <div className="need-words text-xs text-muted-foreground wrap-anywhere">{`“Always allow these” lets every command go ahead in this task that starts with ${always.map((w) => `“${w}”`).join(" or ")}.`}</div> : null}{more}</WaitCard>
  );
}
const Empty = ({ text }: { text: string }) => <div className="empty-note">{text}</div>;
// Messages between agents held for the person (docs/messages.md), oldest first, each waiting for Release or Drop, and
// the tasks agents proposed, each waiting for Start or Dismiss, and the folders agents asked to read.
const heldOf = (st: any): any[] => [...(st?.held_messages ?? []), ...proposalsOf(st), ...shareAsksOf(st)];
function HeldMessages({ st, confirm }: { st: any; confirm: ReturnType<typeof useConfirm>[1] }) {
  return <>{(st?.held_messages ?? []).map((m: any) => <HeldCard key={`m${m.id}`} m={m} st={st} confirm={confirm} onOpen={() => openTask(m.to_task, "messages")} />)}</>;
}
const startOfToday = () => { const d = new Date(); d.setHours(0, 0, 0, 0); return d.getTime() / 1000; };

// The last few entries of the record that are the open organization's or no organization's, in words, read again at most
// once every few seconds while the state changes. With several organizations more are read, to have a few of this one.
const HAPPENED = 8;
function useHappened(st: any, here: Here | null) {
  const limit = here?.many ? HAPPENED * 12 : HAPPENED;
  const q = useQuery({ queryKey: ["happened", limit], enabled: !!here, queryFn: () => api("GET", `/api/record?limit=${limit}`) });
  const [again] = useState(() => later(reread([["happened"]]), { ms: 3000, min: 300, mode: "throttle" }));
  useEffect(() => { if (st) again.soon(); }, [st, again]);
  useEffect(() => again.cancel, [again]);
  const elsewhere = (e: any) => {
    const task = taskSubject(e);
    if (task && st?.tasks?.some((t: any) => t.id === task)) return !!here?.otherOfTask(task);
    const project = Number(/^project\/(\d+)$/.exec(e.subject ?? "")?.[1] ?? 0);
    return !!here?.otherOf(project) || (!project && !!here?.others.some((o) => o.org.id === e.detail?.org));
  };
  return (q.data?.entries as any[] | undefined)?.filter((e) => !elsewhere(e)).slice(-HAPPENED);
}
const taskSubject = (e: any) => Number(/^task\/(\d+)$/.exec(e.subject ?? "")?.[1] ?? 0);
function Happened({ st, here }: { st: any; here: Here | null }) {
  useSettingWords();
  useRecordActions();
  const entries = useHappened(st, here);
  return (
    <div id="happened" className="happened">
      {!entries ? null : entries.length ? [...entries].reverse().map((e) => {
        const task = taskSubject(e);
        const you = e.actor === "person";
        const title = task ? taskTitleOf(st, task) : "";
        const who = you ? "you" : whoWords(e);
        const words = local(actionWords(e));
        return [<span key={`t${e.seq}`} className="ts">{clockTime(happenedAt(e))}</span>,
          <span key={`w${e.seq}`} className={`who ${you ? "you" : task ? "task" : ""} ${/problem|refus|deny/.test(e.action) ? "bad" : ""}`}>{who}</span>,
          <span key={`x${e.seq}`} className="what" title={words}>{task && title ? `${words} · ${title}` : words}</span>];
      }) : <span className="empty-note">Nothing yet.</span>}
    </div>
  );
}

// Each active goal of the open organization, with where its work stands across projects: what waits on the person, what
// runs, what is open and finished, in how many projects. A row opens the Goals page. None is shown until a goal is made.
function GoalRows({ st, here }: { st: any; here: Here | null }) {
  const all = useAllGoals().data?.goals;
  useGoalsLive();
  const active = (all ?? []).filter((g) => g.ok && g.status === "active" && g.org === here?.id);
  if (!active.length) return null;
  return (
    <div id="overview-goals" className="box mt-[22px]">
      <h4 className="sec">Goals · <span id="goals-n">{String(active.length)}</span></h4>
      <div className="mini-list max-w-none">{active.map((g) => {
        const r = rollUp(tasksOfGoal(st, g.org, g.id));
        const parts = [r.needs ? `${r.needs} need${r.needs === 1 ? "s" : ""} you` : "", r.running ? `${r.running} running` : "", `${r.open} open`, `${r.finished} finished`,
          `${r.projects} project${r.projects === 1 ? "" : "s"}`].filter(Boolean);
        return (
          <button key={`${g.org}/${g.id}`} type="button" className="mini" data-goal={g.id} data-org={g.org} onClick={() => go(place("goals", [g.org]))}>
            <span className={`dot ${r.needs ? "warn" : r.running ? "info" : r.open ? "" : "ok"}`}></span>
            <span className="t">{g.name}</span>
            <span className="dim goal-figures">{parts.join(" · ")}</span>
          </button>
        );
      })}</div>
    </div>
  );
}

// What waits on other tasks, in any project of the open organization: each task a link says another blocks, while that one has not ended, with
// the tasks it waits on. Shown only while something waits.
export function waitsOn(st: any): Map<number, number[]> {
  const open = new Set((st?.tasks ?? []).filter((t: any) => !isClosed(t)).map((t: any) => t.id));
  const out = new Map<number, number[]>();
  for (const l of st?.links ?? []) {
    if (l.kind !== "blocks" || l.ended || !open.has(l.to)) continue;
    out.set(l.to, [...(out.get(l.to) ?? []), l.from]);
  }
  return out;
}
function Waiting({ st, here }: { st: any; here: Here | null }) {
  const waits = new Map([...waitsOn(st)].filter(([id]) => !here?.otherOfTask(id)));
  if (!waits.size) return null;
  const title = (id: number) => taskTitleOf(st, id) || `task ${id}`;
  const projectOf = (id: number) => st?.tasks?.find((t: any) => t.id === id)?.project_id;
  const nameOf = (id: number) => here?.nameOf(projectOf(id)) ?? projectNameOf(st, projectOf(id));
  return (
    <div id="overview-waiting" className="box mt-[22px]">
      <h4 className="sec warn">Waiting on other tasks · <span id="waiting-n">{String(waits.size)}</span></h4>
      <div className="mini-list max-w-none">{[...waits].map(([id, on]) => (
        <button key={id} type="button" className="mini" data-task={id} onClick={() => go(`task-${id}`)}>
          <span className="dot warn"></span>
          <span className="t">{title(id)}<span className="dim">{` · ${nameOf(id)}`}</span></span>
          <span className="dim waits-on">{`waits on ${on.map((b) => `“${title(b)}”${projectOf(b) !== projectOf(id) ? ` (${nameOf(b)})` : ""}`).join(", ")}`}</span>
        </button>
      ))}</div>
    </div>
  );
}

// Requests between goals (docs/requests.md): open ones, and those answered in the last day, each with the goal asked
// and where it stands. Shown only while there is one.
const REQ_DOT: Record<string, string> = { open: "", working: "info", needs_input: "warn", done: "ok", declined: "bad" };
const REQ_WORD: Record<string, string> = { open: "not started", working: "working", needs_input: "waits on you", done: "answered", declined: "declined" };
function Requests({ st, here }: { st: any; here: Here | null }) {
  const list: any[] = (st?.requests ?? []).filter((r: any) => !here?.otherOf(r.to_project ?? r.from_project));
  if (!list.length) return null;
  return (
    <div id="overview-requests" className="box mt-[22px]">
      <h4 className="sec">Requests between goals · <span id="requests-n">{String(list.length)}</span></h4>
      <div className="mini-list max-w-none">{list.map((r) => (
        <button key={r.id} type="button" className="mini" data-request={r.id} data-task={r.to_task} data-status={r.status} onClick={() => go(`task-${r.to_task}`)}>
          <span className={`dot ${REQ_DOT[r.status] ?? ""}`}></span>
          <span className="t">{r.to_title || `task ${r.to_task}`}<span className="dim">{` · ${r.to_goal_name || r.to_goal}`}</span></span>
          <span className="dim">{`${REQ_WORD[r.status] ?? r.status} · asked by “${r.from_title || `task ${r.from_task}`}”${r.from_goal_name ? ` (${r.from_goal_name})` : ""}`}</span>
        </button>
      ))}</div>
    </div>
  );
}

const BOARD: [string, string, string][] = [["new", "Not started", ""], ["needs", "Needs you", "warn"], ["running", "Running", "info"], ["finished", "Ended today", "dim"]];
export function Overview({ el }: { el: HTMLElement }) {
  const st = useAppState();
  const [mode, setMode] = useState<"summary" | "board">("summary");
  useEffect(() => { el.classList.toggle("board-only", mode === "board"); }, [el, mode]);
  // The open organization's own work; what waits on the person is every organization's, as on Needs you.
  const here = useHere();
  const tasks: Task[] = here?.tasks ?? [];
  const needs = useMemo(() => needsOf(st), [st]);
  const asks = useAsks(st, needs);
  const [confirmDialog, confirm] = useConfirm();
  const all = needsCount(st);
  const waitingElsewhere = (here?.others ?? []).reduce((n, o) => n + o.waiting, 0);
  const running = tasks.filter(goesOn);
  // Every project of it, with tasks or not: one just added counts.
  const projects = here?.projects.length ?? 0;
  const hasProjects = (st?.projects ?? []).length > 0;
  const today = startOfToday();
  const col: Record<string, Task[]> = {
    // One that waits in line for room, or whose first turn waits for something else, has not started its turn either,
    // and its card says so.
    new: tasks.filter((t) => notStarted(t) || stageOf(t) === "line"), needs: needs.filter((t) => !here?.otherOfTask(t.id)),
    // Finished, with its work on its way into the project by itself: it is under way too, and its card says so.
    running: tasks.filter((t) => ["running", "finishing"].includes(stageOf(t))),
    finished: tasks.filter((t) => isClosed(t) && (t.state_ts ?? 0) >= today),
  };
  const name = (id: number) => projectNameOf(st, id);
  const waits = waitsOn(st);
  // Where a running item runs and as what: its project, its agent and its model, on one line.
  const sub = (t: Task) => [name(t.project_id), t.kind ? taskAgentName(st, t) : "", t.model].filter(Boolean).join(" · ");
  return (
    <>
      <div className="view-head">
        <div><h1 className="text-balance">Overview</h1><p id="overview-sum" className="dim">{here ? `${tasks.length} task${tasks.length === 1 ? "" : "s"} across ${projects} project${projects === 1 ? "" : "s"} · ${running.length} running · ${all} need${all === 1 ? "s" : ""} you${waitingElsewhere ? `, ${waitingElsewhere === all ? (all === 1 ? "in another organization" : "all in other organizations") : `${waitingElsewhere} of them in other organizations`}` : ""}` : ""}</p></div>
        <div className="seg" id="overview-mode" role="tablist">
          <button data-mode="summary" className={mode === "summary" ? "on" : ""} type="button" onClick={() => setMode("summary")}>Summary</button>
          <button data-mode="board" className={mode === "board" ? "on" : ""} type="button" onClick={() => setMode("board")}>Board</button>
        </div>
      </div>
      <OtherTasks id="overview-elsewhere" here={here} />
      <GettingStarted st={st} />
      <div id="empty" className="panel welcome" hidden={!st || hasProjects}>
        <h2 className="text-balance">Your agents work, you decide</h2>
        <p className="dim">Add a project, make a task in it, and start the agent. Each task works on a copy of the project of its own, so nothing in your folder changes until you keep the work. The agent runs in a sandbox: it sees only that copy, and reaches the network only where the Sandbox page says.</p>
        <div className="tiles">
          <div className="tile"><b>Agents work behind a wall</b><span className="dim">Each task runs in a sandbox on a copy of your project. Its only network is a proxy you control.</span></div>
          <div className="tile"><b>You decide</b><span className="dim">Permission asks, questions and finishing come to you. Your rules say what passes without asking.</span></div>
          <div className="tile"><b>Every step is recorded</b><span className="dim">A hash-chained record you can check at any time.</span></div>
        </div>
        <div className="row"><button id="empty-add" className="primary" type="button" onClick={() => openProjectDialog()}>Add your first project</button><button id="empty-chat" type="button" onClick={() => newTask(CHAT)}>Or just ask an agent: quick chat</button><button id="empty-setup" type="button" onClick={() => openSetup()}>Go through setup</button></div>
      </div>
      <div id="no-project-here" className="mb-4 max-w-[860px]" hidden={!hasProjects || !here || projects > 0}>
        {here ? <NothingYet icon={FolderGit2} title={noProjectYet(here)} body={`A project is a folder agents work in, on copies of their own.${addedHere(here)}`} label="Add a project" run={openProjectDialog} /> : null}
      </div>
      <div id="no-tasks" className="mb-4 max-w-[860px]" hidden={!projects || tasks.length > 0}>
        <NothingYet icon={ListTodo} title="No tasks yet" body="A task is a prompt plus a project: the agent works on a copy, you decide." label="New task" run={() => newTask()} />
      </div>
      <div id="overview-summary" hidden={!!st && !hasProjects}>
        <div id="needs-section">
          {confirmDialog}
          <h4 className="sec warn">Needs you · <span id="needs-n">{String(all)}</span></h4>
          <CardGrid id="needs-cards" n={all}>{all ? <><ShareAskCards st={st} /><ProposalCards st={st} /><HeldMessages st={st} confirm={confirm} />{needs.map((t) => <NeedCard key={t.id} t={t} st={st} perms={asks[t.id]} />)}</> : <Empty text="Nothing waits on you." />}</CardGrid>
        </div>
        <OtherMoves st={st} id="overview-others" className="mt-[22px]" />
        <GoalRows st={st} here={here} />
        <Waiting st={st} here={here} />
        <Requests st={st} here={here} />
        <div className="split">
          <div className="box">
            <h4 className="sec info">Running now · <span id="running-n">{String(running.length)}</span></h4>
            <div id="running">{running.length ? running.map((t) => (
              <div key={t.id} className="run" data-task={t.id} {...opens(t.id)}>
                <div><div className="t" title={t.title}>{t.title}</div><div className="sub" title={sub(t)}>{sub(t)}</div></div>
                <div className="act">{activityWords(t.activity) || "starting…"}</div>
                <div className="el">{ago(t.state_ts)}</div>
              </div>
            )) : <Empty text="No agent is working." />}</div>
          </div>
          <div className="box">
            <h4 className="sec">What just happened</h4>
            <Happened st={st} here={here} />
          </div>
        </div>
      </div>
      <div id="board-section" hidden={!!st && !hasProjects}>
        <h4 className="sec">All work · board view</h4>
        <div id="board" className="board">{BOARD.map(([key, title, cls]) => (
          <div key={key} className="col" data-col={key}>
            <h5 className={`sec ${cls}`}>{`${title} · ${col[key].length}`}</h5>
            {col[key].length ? col[key].map((t) => (
              <div key={t.id} className="bcard" data-task={t.id} data-stage={stageOf(t)} title={stageOf(t) === "failed" ? plainWhy(failWords(t.last_turn)).head : undefined} {...opens(t.id)}>
                <span className="k">{`${name(t.project_id)}${stageOf(t) === "failed" ? " · turn failed" : ""}${t.line ? ` · ${t.line.words}` : ""}${stageOf(t) === "resting" ? ` · ${restWords(t)}` : ""}${t.finish_line ? ` · ${t.finish_line.words}` : ""}${t.messages_held ? " · message held" : ""}${waits.has(t.id) ? " · waits on a task" : ""}${isClosed(t) ? ` · ${STATE_WORDS[t.state as TaskState][0]}` : ""}`}</span>{t.title}
              </div>
            )) : <div className="col-empty">Nothing here</div>}
          </div>
        ))}</div>
        {mode === "board" ? <OtherMoves st={st} id="board-others" among={tasks} className="mt-[22px]" /> : null}
      </div>
    </>
  );
}

// A group of Needs you, drawn only when it has cards. Groups stand side by side while each has room for a
// column of cards (two for a group of five or more), and share what is left by how many cards they have; else they stack.
const GROWS = ["", "grow", "grow-2", "grow-3"];
function NeedGroup({ name, title, hint, n, children }: { name: string; title: string; hint: string; n: number; children: ReactNode }) {
  if (!n) return null;
  return (
    <section data-group={name} aria-label={title} className={cn("flex min-w-0 flex-col gap-3", n < 5 ? "basis-[min(24rem,100%)]" : "basis-[min(49rem,100%)]", GROWS[n] ?? "grow-4", widest(n))}>
      <div className="flex flex-wrap items-baseline gap-x-2 gap-y-0.5">
        <h2 className="font-display text-base font-semibold tracking-tight">{title}</h2>
        <span className="need-group-n wb-num rounded-full bg-muted px-2 text-xs font-semibold leading-5 text-muted-foreground">{n}</span>
        <span className="text-xs text-muted-foreground">{hint}</span>
      </div>
      <CardGrid n={n}>{children}</CardGrid>
    </section>
  );
}

export function NeedsView() {
  const st = useAppState();
  const here = useHere();
  const needs = useMemo(() => needsOf(st), [st]);
  const asks = useAsks(st, needs);
  const [confirmDialog, confirm] = useConfirm();
  const all = needsCount(st);
  const running: Task[] = (st?.tasks ?? []).filter(goesOn);
  // The server says how much waits on each: work that stops without an answer, a next move, an answer to read.
  const answers = needs.filter((t) => moveOf(t).level === "stops"), reads = needs.filter((t) => moveOf(t).level === "read");
  const turns = needs.filter((t) => !answers.includes(t) && !reads.includes(t));
  const cards = (list: Task[]) => list.map((t) => <NeedCard key={t.id} t={t} st={st} perms={asks[t.id]} />);
  return (
    <Page wide title={<>Needs you <span id="needs-h-n" className="count warn wb-num ml-1 align-middle text-sm" hidden={!all}>{String(all)}</span></>}
      purpose="Answer an agent, pick up where one stopped, or start a task one suggested.">
      {confirmDialog}
      <div className="grid min-w-0 items-start gap-6 @min-[75rem]/main:grid-cols-[minmax(0,1fr)_20rem]">
        <div id="needs-list" className="flex min-w-0 flex-wrap items-start gap-x-6 gap-y-8">
          <NeedGroup name="answer" title="Waiting for your answer" hint="this work stands still until you reply" n={shareAsksOf(st).length + (st?.held_messages?.length ?? 0) + answers.length}>
            <ShareAskCards st={st} /><HeldMessages st={st} confirm={confirm} />{cards(answers)}
          </NeedGroup>
          <NeedGroup name="turn" title="Your turn" hint="you say what comes next" n={turns.length}>{cards(turns)}</NeedGroup>          <NeedGroup name="suggested" title="Suggested tasks" hint="nothing starts until you say so" n={proposalsOf(st).length}><ProposalCards st={st} /></NeedGroup>
          {/* On a line of its own at every width: below what stops work, never beside it. */}
          {reads.length ? <div className="flex w-full min-w-0"><NeedGroup name="read" title="Answers to read" hint="no file changed; nothing stops while they wait" n={reads.length}>{cards(reads)}</NeedGroup></div> : null}
          {all ? null : <div id="needs-none" className="w-full rounded-2xl border border-border bg-card">
            <EmptyState icon={<CheckCheck className="size-5" />} title="Nothing waits on you" body="When an agent asks you something, ends its turn or suggests a task, it shows here." />
          </div>}
          <OtherMoves st={st} id="needs-others" className="w-full" />
        </div>
        <aside aria-label="Running now" className="wb-lift min-w-0 rounded-2xl border border-border bg-card p-4">
          <h2 className="flex items-center gap-2 px-2 font-display text-base font-semibold tracking-tight">Running now
            <span id="needs-running-n" className="wb-num rounded-full bg-muted px-2 text-xs font-semibold leading-5 text-muted-foreground">{String(running.length)}</span></h2>
          <div id="needs-running" className="mt-2 flex flex-col">{running.length ? running.map((t) => (
            <button key={t.id} type="button" data-task={t.id} onClick={() => go(`task-${t.id}`)}
              className="flex min-h-12 min-w-0 items-center gap-3 rounded-lg px-2 py-1.5 text-left hover:bg-muted focus-visible:outline-2 focus-visible:outline-ring">
              <span className="wb-live size-2 flex-none rounded-full bg-wb-bright" aria-hidden />
              <span className="min-w-0 flex-1"><span className="block truncate text-sm font-medium" title={t.title}>{t.title}</span>
                <span className="block truncate text-xs text-muted-foreground">{here?.nameOf(t.project_id) ?? projectNameOf(st, t.project_id)}</span></span>
              <span className="wb-num flex-none text-xs text-muted-foreground">{ago(t.state_ts)}</span>
            </button>
          )) : <p className="px-2 py-2 text-sm text-muted-foreground">No agent is working.</p>}</div>
        </aside>
      </div>
    </Page>
  );
}

// The list in the parts `workroom task list` has too: the person's, somebody else's, and those that wait for nobody.
// `tasks` are the open organization's: what waits in another one is not in this list.
function taskParts(st: any, tasks: Task[]): [string, string, Task[]][] {
  const mine = needsOf(st).filter((t) => tasks.includes(t)), others = othersOf(st).filter((t) => tasks.includes(t));
  const rest = tasks.filter((t) => !mine.includes(t) && !others.includes(t));
  const parts: [string, string, Task[]][] = [["you", "Waiting for you", mine], ["others", "Waiting for someone else", others], ["nobody", "Waiting for nobody", rest]];
  return parts.filter(([, , part]) => part.length);
}
export function TasksView() {
  const st = useAppState();
  const here = useHere();
  const tasks: Task[] = here?.tasks ?? [];
  return (
    <>
      <div className="view-head"><div><h1 className="text-balance">Tasks</h1><p className="dim">{here?.many ? `Every task of ${here.name} whose work was not thrown away, and your quick chats.` : "Every task whose work was not thrown away."}</p></div></div>
      <OtherTasks id="tasks-elsewhere" here={here} />
      <div id="task-table">{!here ? null : !tasks.length ? (here.projects.length ? <NothingYet icon={ListTodo} title="No tasks yet" body="A task is a prompt plus a project: the agent works on a copy, you decide." label="New task" run={() => newTask()} />
        : <NothingYet icon={FolderGit2} title="No tasks yet" body={`A task needs a project first: the folder its agent works in.${addedHere(here)}`} label="Add a project" run={() => openProjectDialog()} />)
        : <table className="tasks">
          <thead><tr>{["task", "project", "state", "model", "check", "since"].map((x) => <th key={x}>{x}</th>)}</tr></thead>
          {taskParts(st, tasks).map(([key, title, part]) => <tbody key={key} data-part={key}>
            <tr className="t-part"><th colSpan={6} scope="rowgroup" className="text-left text-sm font-semibold">{`${title} · ${part.length}`}</th></tr>
            {part.map((t) => (
            <tr key={t.id} className="click" data-task={t.id} {...opens(t.id)}>
              <td className="t-title">{t.title}</td><td className="t-project">{projectNameOf(st, t.project_id)}</td><td className="t-state">{stageOf(t) === "maker" && !turnFailed(t) ? null : <TaskStatePill task={t} base={baseOf(st, t.project_id)} />}<MoveLine task={t} /></td>
              <td className="t-model" data-label="model">{[t.kind ? taskAgentName(st, t) : "", t.model || "default"].filter(Boolean).join(" · ")}</td><td className="t-check"><CheckPill c={t.check} waits={checkWaits(t)} title={t.check?.current ? "on the commit the task is at" : "on an earlier commit"} /></td><td className="dim t-since">{ago(t.state_ts)}</td>
            </tr>
          ))}</tbody>)}
        </table>}</div>
      <h3 className="sec text-balance">Projects</h3>
      <p className="dim small">The check command is what Workroom runs itself on the files of a task's commit after each turn of the agent, in a sandbox with no network: any command that ends with 0 when the work is fine, such as tests, a linter or a build. Set or change it in the project's settings.</p>
      <div id="project-table"><ProjectTable here={here} /></div>
    </>
  );
}
