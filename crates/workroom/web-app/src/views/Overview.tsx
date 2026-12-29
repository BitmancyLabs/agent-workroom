// The Overview (what runs, what waits on the person, what just happened, a board of all work), Needs you (every agent
// that waits, oldest first) and Tasks (every task, and the projects' table under it, views/Projects.tsx).
/* eslint-disable @typescript-eslint/no-explicit-any */
import { placeName } from "../lib/chats";
import { needsCount, NO_WORKSPACE, taskTitle, useHere, useLookedAt, type Here, type LookedAt } from "../lib/here";
import { useEffect, useMemo, useState, type ComponentType, type ReactNode } from "react";
import { useQueries, useQuery } from "@tanstack/react-query";
import { act, api } from "../lib/api";
import { useAppState } from "../lib/appState";
import { later, reread } from "../lib/soon";
import { place, useNav } from "../lib/route";
import { rollUp, tasksOfGoal, useAllGoals, useGoalsLive } from "../lib/goals";
// A row or card that opens its task: a link to the pointer and to the keyboard (Enter), as the task's own link would be.
const useOpens = () => {
  const { go } = useNav();
  return (t: Task) => ({ role: "link", tabIndex: 0, onClick: () => go(placeOfRow(t)), onKeyDown: (e: { key: string }) => { if (e.key === "Enter") go(placeOfRow(t)); } });
};
import { attemptOf, atWork, canChoose, couldNotStart, hiddenIn, isHidden, isOpenAttempt, placeOfAttempt, placeOfRow, rowsFor, SHOWN_LATER, taskIn, titleIn, tryWords } from "../lib/attempts";
import { capital, checkWaits, choiceWaits, choiceWords, cutWords, failWords, finishBack, finishCombined, finishLabel, finishPlace, finishWaits, finishWords, flowOf, goesOn, goesOnline, isClosed, lineOf, local, notStarted, restWhy, restWords, STATE_WORDS, type TaskState, stageOf, turnCut, turnFailed } from "../lib/words";
import { moveOf, othersOf, yoursOf } from "../lib/move";
import { MoveLine } from "../task/MoveLine";
import { LaterMenu, PutAside } from "../task/Later";
import { backWords } from "../lib/putAside";
import { AnswerCard, OtherMoves } from "./OtherMoves";
import { ago, clockTime } from "../lib/time";
import { plainWhy } from "../lib/plain";
import { actionWords, happenedAt, useRecordActions, whoWords } from "../lib/recordWords";
import { useSettingWords } from "../lib/settingWords";
import { ALWAYS_LATER, askedIn, askExactly, AskNew, askTitle, askWhere, AskWhy, AskWrites, COMMAND_TOOLS, isFileAsk, placeOf, PLAN_TOOL, planOf, useAnswer, webAsk } from "../task/Asks";
import { sentWords, ServiceAsk } from "../task/ServiceAsk";
import { CardButton, CardGrid, Exactly, Fold, MD_IN_CARD, WaitCard, widest } from "../task/WaitCard";
import { Markdown } from "../lib/Markdown";
import { Page } from "../pages/Page";
import { taskAgentName } from "../task/chatView";
import { stepWords } from "../task/conversation";
import { CheckPill, QuickPill } from "../task/pills";
import { TaskStatePill, useFinish } from "../task/finish";
import { toast } from "../lib/toast";
import { useOpenTask } from "../lib/openTask";
import { openProjectDialog } from "./AddProject";
import { useConfirm } from "@/components/workbench/confirm";
import { NothingYet } from "@/components/app/nothing-yet";
import { NothingThere, ShowAllLine, WorkspaceChoice } from "@/components/app/workspace-choice";
import { EmptyState } from "@/components/workbench/empty-state";
import { cn } from "@/lib/utils";
import { CheckCheck, CircleAlert, CircleCheck, CircleStop, FilePen, FileText, FolderGit2, Globe, Hand, Inbox, ListChecks, ListTodo, MessageCircleQuestion, MessageSquareText, Terminal, Wrench } from "lucide-react";
import { CrossingCards, crossingsOf } from "../task/Crossings";
import { HeldCard } from "../task/Messages";
import { ProposalCards, proposalsOf } from "../task/Proposals";
import { ShareAskCards, shareAsksOf } from "../task/Shares";
import { SuggestionCards } from "../task/Suggestions";
import { suggestionsOf } from "../lib/agentNotes";
import { CHAT, newTask } from "../lib/newTask";
import { OtherOrgs, OtherTasks } from "../pages/OtherOrgs";
import { addedHere, noProjectYet, ProjectTable } from "./Projects";
import { openSetup } from "../lib/openSetup";
import { GettingStarted } from "./GettingStarted";

type Task = any;
const LEVEL: Record<string, number> = { stops: 0, turn: 1, read: 2 };
const ORDER: Record<string, number> = { asks: 0, held: 1, failed: 2, yours: 3, finish: 4 };
const baseOf = (st: any, projectId: number): string => st?.projects?.find((p: any) => p.id === projectId)?.base_branch ?? "";
const projectNameOf = placeName;
// A task is called by its title, an attempt by its number too; a discarded one is not in the list any more.
const taskTitleOf = titleIn;

// What waits on the person, as the server says (lib/move.ts): what stops work first, then their turn, then answers to
// read; oldest wait first in each.
function needsOf(st: any): Task[] {
  const at = (t: Task) => ORDER[stageOf(t)] ?? 5;
  // One that is back after it was put aside stands before the others of its group.
  const back = (t: Task) => (moveOf(t).put_aside ? 0 : 1), level = (t: Task) => LEVEL[moveOf(t).level] ?? 1;
  return yoursOf(st).sort((a: Task, b: Task) => level(a) - level(b) || back(a) - back(b) || at(a) - at(b) || (a.state_ts ?? 0) - (b.state_ts ?? 0));
}

// What each waiting task asks, read once per set of open requests: the Overview shows the command or the question
// itself and where it runs, so it can be answered without opening the task. The set is known by the requests' ids, not by how many there
// are: an agent that asks again right after an answer still has one request open, but a new one, and a card that kept
// the old one would offer an Allow that answers nothing.
function useAsks(st: any, needs: Task[]) {
  const ids: Record<number, number[]> = {};
  for (const w of st?.waiting ?? []) (ids[w.task_id] ??= []).push(w.permission_id);
  const asking = needs.filter((t) => t.pending > 0);
  const qs = useQueries({
    queries: asking.map((t) => ({ queryKey: ["asks", t.id, (ids[t.id] ?? []).join(",") || `n${t.pending}`], queryFn: () => api("GET", `/api/tasks/${t.id}`) })),
  });
  const out: Record<number, any> = {};
  asking.forEach((t, i) => (out[t.id] = qs[i].data));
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
  const icon = COMMAND_TOOLS.includes(p.tool) ? Terminal : isFileAsk(p) ? (p.tool === "Read" ? FileText : FilePen) : webAsk(p) || sentWords(p) ? Globe : Wrench;
  return [icon, kind, <><Exactly text={askExactly(p)} /><ServiceAsk s={p.service} /></>];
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
// `v` is the view of a task that asks, once it is read.
function NeedCard({ t, st, v }: { t: Task; st: any; v?: any }) {
  const stage = stageOf(t);
  const here = useHere();
  const openTask = useOpenTask();
  const { go } = useNav();
  // What every card of this task says: the task, its project and since when.
  const project = here?.nameOf(t.project_id) ?? projectNameOf(st, t.project_id);
  // One of several attempts at the same work says which it is.
  const at = { "data-task": t.id, project: attemptOf(t) ? `${project} · ${attemptOf(t)!.words}` : project, ts: t.state_ts, title: t.title, from: backWords(t) || undefined, later: <LaterMenu task={t} /> };
  const open = (label: string, main = false, tab?: "changes") => <CardButton main={main} className="need-open" onClick={() => (isHidden(t) ? go(placeOfAttempt(t)) : openTask(t.id, tab))}>{label}</CardButton>;
  // The card's heading says that the person can choose, which the server's words end with: the line says how they stand.
  if (canChoose(t)) return <WaitCard {...at} data-choose tone="amber" icon={ListChecks} kind="You can choose now" actions={<CardButton main className="need-open" onClick={() => go(placeOfRow(t))}>Compare and choose</CardButton>}><What>{`${tryWords(t).split(";")[0]}.`}</What></WaitCard>;
  if (couldNotStart(t)) return <WaitCard {...at} tone="red" icon={CircleAlert} kind="Could not start" actions={open("Open")}><What>{capital(t.note)}</What></WaitCard>;
  if (stage === "asks") {
    const p = v?.permissions?.[0];
    if (!p) return <WaitCard {...at} tone="amber" icon={Hand} kind="Asks you" actions={open("Answer", true)} />;
    return <AskCard key={p.id} t={t} p={p} v={v} at={at} open={open} />;
  }
  if (stage === "held") {
    return (
      <WaitCard {...at} tone="amber" icon={Inbox} kind="Waits to be let in" actions={open("Read it", true)}>
        <What>{plainWhy(flowOf(t).why).head || "It came from outside. Nothing of it runs until you have read it and let it in."}</What>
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
  if (stage === "finish") return <FinishCard t={t} st={st} at={at} open={open} />;
  if (stage === "failed") {
    return (
      <WaitCard {...at} tone="red" icon={CircleAlert} kind="Turn failed"
        actions={<>{isOpenAttempt(t) ? null : <CardButton main className="need-retry" onClick={() => void retryTurn(t.id)}>Retry the turn</CardButton>}{open("Open")}</>}>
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
      <WaitCard {...at} data-finish-line={place.state} tone="amber" icon={Hand} kind={finishCombined(t) ? "Combined, ready for you" : place.state === "left" || finishBack(t) ? "Did not go in" : place.state === "online" ? "Waits for you online" : "Finished work waits"} actions={open("Open", true)}>
        <What>{`${place.state === "left" ? place.words : place.state === "online" ? `${place.words}. ${place.why}` : place.why}.`}</What>
        <MoveLine task={t} />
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
type At = { "data-task": number; project: string; ts: number; title: string; from?: string; later: ReactNode };
type Open = (label: string, main?: boolean, tab?: "changes") => ReactNode;
// An item whose own workflow ended in a final step, its work not merged: Finish is left, and it is offered here, asked
// first as everywhere.
function FinishCard({ t, st, at, open }: { t: Task; st: any; at: At; open: Open }) {
  const [dialog, finish] = useFinish();
  const base = baseOf(st, t.project_id), online = goesOnline(st?.projects?.find((p: any) => p.id === t.project_id), t);
  return (
    <WaitCard {...at} data-finish-left="" tone="green" icon={CircleCheck} kind="Ready to finish"
      actions={<><CardButton main className="need-finish" onClick={() => void finish(t.id, base)}>{finishLabel(base, online, t.several)}</CardButton>{open("Review", false, "changes")}</>}>
      {dialog}
      <What>{finishWords(t, base)}</What>
      <MoveLine task={t} />
    </WaitCard>
  );
}
function AskCard({ t, p, v, at, open }: { t: Task; p: any; v: any; at: At; open: Open }) {
  const [busy, ans] = useAnswer(p.id);
  const [icon, kind, what] = askWhat(p);
  // Offered here only when it lets the whole line through from now on; the task's page has the rest.
  const always: string[] = p.still_asks?.length ? [] : p.prefixes ?? [];
  // Whether Finish was pressed is the live state's to say: this view was read when the request came.
  // `tries`: the turn that asks only tries things in a copy.
  const tries = askedIn(v, p) === "try";
  const where = askWhere(p, { ...placeOf({ ...v, task: { ...v.task, finish_line: t.finish_line } }), tries, unnamed: isHidden(t) });
  const card = { ...at, "data-perm": p.id, tone: "amber" as const, icon, kind };
  const offersAlways = !COMMAND_TOOLS.includes(p.tool) || always.length > 0;
  const more = t.pending > 1 ? <div className="text-xs text-muted-foreground">{`and ${t.pending - 1} more`}</div> : null;
  if (p.tool === "AskUserQuestion") return <WaitCard {...card} actions={open("Answer", true)}>{what}{more}</WaitCard>;
  // A plan is read whole, on the task's page, before work starts on it: no answer from here.
  if (p.tool === PLAN_TOOL) return <WaitCard {...card} actions={open("Read the plan", true)}>{what}{more}</WaitCard>;
  return (
    <WaitCard {...card} actions={<>
      <CardButton main className="need-allow" disabled={busy} onClick={() => ans({ decision: "allow" })}>Allow</CardButton>
      {!offersAlways ? null
        : <CardButton className="need-always" disabled={busy} title={always.length ? `Allow commands that start with ${always.map((w) => `"${w}"`).join(" or ")} for the rest of this task` : `Allow ${p.tool} for the rest of this task`}
          onClick={() => ans({ decision: "allow_always", ...(always.length > 1 ? { prefixes: always } : always.length ? { prefix: always[0] } : {}) })}>{always.length > 1 ? "Always allow these" : always.length ? `Always "${always[0]}" here` : "Always in this task"}</CardButton>}
      {open("Deny…")}
    </>}><AskNew p={p} /><AskWhy p={p} />{where ? <What>{where}</What> : null}{what}<AskWrites p={p} busy={busy} ans={ans} />
      {always.length > 1 ? <div className="need-words text-xs text-muted-foreground wrap-anywhere">{`“Always allow these” lets every command go ahead in this task that starts with ${always.map((w) => `“${w}”`).join(" or ")}.`}</div> : null}
      {tries && offersAlways ? <div className="need-later text-xs text-muted-foreground">{ALWAYS_LATER}</div> : null}{more}</WaitCard>
  );
}
const Empty = ({ text }: { text: string }) => <div className="empty-note">{text}</div>;
// Messages between agents held for the person (docs/messages.md), oldest first, each waiting for Release or Drop, and
// the tasks agents proposed, each waiting for Start or Dismiss, the folders agents asked to read, and what agents
// suggested for an agent's notes and skills.
function HeldMessages({ st, confirm }: { st: any; confirm: ReturnType<typeof useConfirm>[1] }) {
  const openTask = useOpenTask();
  return <>{(st?.held_messages ?? []).map((m: any) => <HeldCard key={`m${m.id}`} m={m} st={st} confirm={confirm} onOpen={() => openTask(m.to_task, "messages")} />)}</>;
}
const startOfToday = () => { const d = new Date(); d.setHours(0, 0, 0, 0); return d.getTime() / 1000; };

// The last few entries of the record that are the open organization's or this computer's own, in words, read again at
// most once every few seconds while the state changes. The server leaves the other organizations' out.
// The record knows no workspaces: for one, more of it is read, and the last few about a task or project of it are shown.
// `all`: that was the whole record, and each thing in it is one the page can place (a discarded task is not), so what is
// not shown did not happen.
const HAPPENED = 8, LOOKED_THROUGH = 200;
const isAbout = (here: Here | null, e: any) => !!taskIn(here?.st, taskSubject(e)) || !!here?.projects.some((p) => e.subject === `project/${p.id}`);
function useHappened(st: any, { word, here, whole }: LookedAt): { entries?: any[]; all: boolean } {
  const org = here?.id, limit = word ? LOOKED_THROUGH : HAPPENED;
  const q = useQuery({ queryKey: ["happened", org, limit], enabled: org !== undefined, queryFn: () => api("GET", `/api/record?limit=${limit}&org=${encodeURIComponent(org!)}`) });
  const [again] = useState(() => later(reread([["happened"]]), { ms: 3000, min: 300, mode: "throttle" }));
  useEffect(() => { if (st) again.soon(); }, [st, again]);
  useEffect(() => again.cancel, [again]);
  const entries = q.data?.entries as any[] | undefined;
  if (!word || !entries) return { entries, all: true };
  const chats = `project/${st?.chats_project}`;
  const all = q.data.total === entries.length && entries.every((e) => !/^(task|project)\//.test(e.subject ?? "") || e.subject === chats || isAbout(whole, e));
  return { entries: entries.filter((e) => isAbout(here, e)).slice(-HAPPENED), all };
}
const taskSubject = (e: any) => Number(/^task\/(\d+)$/.exec(e.subject ?? "")?.[1] ?? 0);
// An entry about an attempt whose doer is hidden, without what names it. The Record page has the whole of it.
const NAMES = ["account", "agent", "named_agent", "model", "effort", "kind", "runs_as", "program", "name", "from", "to", "why", "error"];
const unnamed = (e: any) => ({ ...e, actor: String(e.actor ?? "").startsWith("agent:") ? "agent" : e.actor,
  detail: Object.fromEntries(Object.entries(e.detail ?? {}).filter(([k]) => !NAMES.includes(k))) });
function Happened({ st, look }: { st: any; look: LookedAt }) {
  useSettingWords();
  useRecordActions();
  const { entries, all } = useHappened(st, look);
  return (
    <div id="happened" className="happened">
      {!entries ? null : entries.length ? [...entries].reverse().map((entry) => {
        const task = taskSubject(entry), hidden = !!hiddenIn(look.whole?.st ?? st, task), e = hidden ? unnamed(entry) : entry;
        // It says how much of a budget this one attempt has used.
        if (hidden && e.action === "budget.warn" && e.detail.scope === "item") return null;
        const you = e.actor === "person" && whoWords(e) === "You";
        const title = task ? taskTitleOf(st, task) : "";
        const who = you ? "you" : whoWords(e);
        const words = local(actionWords(e));
        return [<span key={`t${e.seq}`} className="ts">{clockTime(happenedAt(e))}</span>,
          <span key={`w${e.seq}`} className={`who ${you ? "you" : task ? "task" : ""} ${/problem|refus|deny/.test(e.action) ? "bad" : ""}`}>{who}</span>,
          <span key={`x${e.seq}`} className="what" title={words}>{task && title ? `${words} · ${title}` : words}</span>];
      }) : <span className="empty-note">{!look.word ? "Nothing yet." : all ? `Nothing ${look.at} yet.` : `Nothing ${look.at} among the latest things that happened.`}</span>}
    </div>
  );
}

// Each active goal of the open organization, with where its work stands across projects: what waits on the person, what
// runs, what is open and finished, in how many projects. A row opens the Goals page. None is shown until a goal is made.
// Of one workspace: the goals its projects have a task for, and only those tasks.
function GoalRows({ st: all, look: { word, here } }: { st: any; look: LookedAt }) {
  const { go } = useNav();
  const goals = useAllGoals().data?.goals;
  useGoalsLive();
  const st = word ? here?.st : all;
  const active = (goals ?? []).filter((g) => g.ok && g.status === "active" && g.org === here?.id && (!word || tasksOfGoal(st, g.org, g.id).length));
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
  const { go } = useNav();
  const waits = new Map([...waitsOn(st)].filter(([id]) => !here || here.tasks.some((t) => t.id === id)));
  if (!waits.size) return null;
  const title = (id: number) => taskTitle(here, st, id) || `task ${id}`;
  const away = (id: number) => !!here && !here.holdsTask(id);
  const projectOf = (id: number) => st?.tasks?.find((t: any) => t.id === id)?.project_id;
  const nameOf = (id: number) => here?.nameOf(projectOf(id)) ?? projectNameOf(st, projectOf(id));
  return (
    <div id="overview-waiting" className="box mt-[22px]">
      <h4 className="sec warn">Waiting on other tasks · <span id="waiting-n">{String(waits.size)}</span></h4>
      <div className="mini-list max-w-none">{[...waits].map(([id, on]) => (
        <button key={id} type="button" className="mini" data-task={id} onClick={() => go(`task-${id}`)}>
          <span className="dot warn"></span>
          <span className="t">{title(id)}<span className="dim">{` · ${nameOf(id)}`}</span></span>
          <span className="dim waits-on">{`waits on ${on.map((b) => away(b) ? title(b) : `“${title(b)}”${projectOf(b) !== projectOf(id) ? ` (${nameOf(b)})` : ""}`).join(", ")}`}</span>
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
  const { go } = useNav();
  const list: any[] = here?.st.requests ?? [];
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
  const opens = useOpens();
  const [mode, setMode] = useState<"summary" | "board">("summary");
  useEffect(() => { el.classList.toggle("board-only", mode === "board"); }, [el, mode]);
  // The open organization's own work, or one workspace's of it, and what waits on the person in it.
  const look = useLookedAt();
  const here = look.here;
  const tasks: Task[] = here?.tasks ?? [];
  const own = here?.st;
  const needs = useMemo(() => needsOf(own), [own]);
  const asks = useAsks(own, needs);
  const [confirmDialog, confirm] = useConfirm();
  const waiting = needsCount(here);
  const waitingElsewhere = here?.waitingElsewhere ?? 0;
  const running = tasks.filter(goesOn);
  // Every project of it, with tasks or not: one just added counts.
  const projects = here?.projects.length ?? 0;
  const hasProjects = (st?.projects ?? []).length > 0;
  const today = startOfToday();
  const col: Record<string, Task[]> = {
    // One that waits in line for room, or whose first turn waits for something else, has not started its turn either,
    // and its card says so.
    new: tasks.filter((t) => notStarted(t) || stageOf(t) === "line"),
    // One card for all attempts at the same work, also where two of them ask.
    needs: rowsFor(own, needs),
    // Finished, with its work on its way into the project by itself: it is under way too, and its card says so.
    running: tasks.filter((t) => ["running", "finishing", "online"].includes(stageOf(t))),
    finished: tasks.filter((t) => isClosed(t) && (t.state_ts ?? 0) >= today),
  };
  const name = (id: number) => projectNameOf(st, id);
  const waits = waitsOn(st);
  // Where a running item runs and as what: its project, its agent and its model, on one line.
  const sub = (t: Task) => [name(t.project_id), ...(t.try ? [tryWords(t)] : [t.kind ? taskAgentName(st, t) : "", t.model])].filter(Boolean).join(" · ");
  return (
    <>
      <div className="view-head">
        <div><h1 className="text-balance">Overview</h1><p id="overview-sum" className="dim">{here ? `${tasks.length} task${tasks.length === 1 ? "" : "s"} across ${projects} project${projects === 1 ? "" : "s"}${look.word ? ` ${look.at}` : ""} · ${running.length} running · ${waiting} need${waiting === 1 ? "s" : ""} you${waitingElsewhere ? ` · ${waitingElsewhere} more in other organizations` : ""}` : ""}</p></div>
        <div className="seg" id="overview-mode" role="tablist">
          <button data-mode="summary" className={mode === "summary" ? "on" : ""} type="button" onClick={() => setMode("summary")}>Summary</button>
          <button data-mode="board" className={mode === "board" ? "on" : ""} type="button" onClick={() => setMode("board")}>Board</button>
        </div>
      </div>
      <WorkspaceChoice look={look} className="mb-4" />
      {look.waitsInRest ? <ShowAllLine id="overview-rest" look={look} className="mb-4">{`${look.waitsInRest} more ${look.waitsInRest === 1 ? "waits" : "wait"} for you ${look.rest}.`}</ShowAllLine> : null}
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
        {look.word ? <NothingThere icon={FolderGit2} look={look} what="project" /> : here ? <NothingYet icon={FolderGit2} title={noProjectYet(here)} body={`A project is a folder agents work in, on copies of their own.${addedHere(here)}`} label="Add a project" run={openProjectDialog} /> : null}
      </div>
      <div id="no-tasks" className="mb-4 max-w-[860px]" hidden={!projects || tasks.length > 0}>
        {look.word ? <NothingThere icon={ListTodo} look={look} what="tasks" />
          : <NothingYet icon={ListTodo} title="No tasks yet" body="A task is a prompt plus a project: the agent works on a copy, you decide." label="New task" run={() => newTask()} />}
      </div>
      <div id="overview-summary" hidden={!!st && !hasProjects}>
        <div id="needs-section">
          {confirmDialog}
          <h4 className="sec warn">Needs you · <span id="needs-n">{String(waiting)}</span></h4>
          <CardGrid id="needs-cards" n={waiting}>{waiting ? <><ShareAskCards st={own} /><ProposalCards st={own} /><SuggestionCards st={own} /><HeldMessages st={own} confirm={confirm} /><CrossingCards st={own} />{needs.map((t) => <NeedCard key={t.id} t={t} st={st} v={asks[t.id]} />)}</> : <Empty text={look.word ? `Nothing ${look.at} waits on you.` : "Nothing waits on you."} />}</CardGrid>
        </div>
        <OtherMoves st={own} id="overview-others" className="mt-[22px]" />
        <GoalRows st={st} look={look} />
        <Waiting st={st} here={here} />
        <Requests st={st} here={here} />
        <div className="split">
          <div className="box">
            <h4 className="sec info">Running now · <span id="running-n">{String(running.length)}</span></h4>
            <div id="running">{running.length ? running.map((t) => (
              <div key={t.id} className="run" data-task={t.id} {...opens(t)}>
                <div><div className="t" title={t.title}>{t.title}</div><div className="sub" title={sub(t)}>{sub(t)}</div></div>
                <div className="act">{activityWords(atWork(own, t).activity) || "starting…"}</div>
                <div className="el">{ago(atWork(own, t).state_ts)}</div>
              </div>
            )) : <Empty text={look.word ? `No agent is working ${look.at}.` : "No agent is working."} />}</div>
          </div>
          <div className="box">
            <h4 className="sec">What just happened</h4>
            <Happened st={st} look={look} />
          </div>
        </div>
      </div>
      <div id="board-section" hidden={!!st && !hasProjects}>
        <h4 className="sec">All work · board view</h4>
        <div id="board" className="board">{BOARD.map(([key, title, cls]) => (
          <div key={key} className="col" data-col={key}>
            <h5 className={`sec ${cls}`}>{`${title} · ${col[key].length}`}</h5>
            {col[key].length ? col[key].map((t) => (
              <div key={t.id} className="bcard" data-task={t.id} data-stage={stageOf(t)} title={stageOf(t) === "failed" ? plainWhy(failWords(t.last_turn)).head : undefined} {...opens(t)}>
                <span className="k">{t.try ? `${name(t.project_id)} · ${tryWords(t)}` : `${name(t.project_id)}${stageOf(t) === "failed" ? " · turn failed" : ""}${t.line ? ` · ${t.line.words}` : ""}${stageOf(t) === "resting" ? ` · ${restWords(t)}` : ""}${t.finish_line ? ` · ${t.finish_line.words}` : ""}${t.messages_held ? " · message held" : ""}${waits.has(t.id) ? " · waits on a task" : ""}${isClosed(t) ? ` · ${STATE_WORDS[t.state as TaskState][0]}` : ""}`}</span>{t.title}
              </div>
            )) : <div className="col-empty">Nothing here</div>}
          </div>
        ))}</div>
        {mode === "board" ? <OtherMoves st={own} id="board-others" className="mt-[22px]" /> : null}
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
  const { go } = useNav();
  const st = useAppState();
  const here = useHere();
  // The open organization's alone; of what waits in the others the page says how many, and no more.
  const own = here?.st;
  const needs = useMemo(() => needsOf(own), [own]);
  const asks = useAsks(own, needs);
  const [confirmDialog, confirm] = useConfirm();
  const all = needsCount(here);
  const running: Task[] = (own?.tasks ?? []).filter(goesOn);
  // The server says how much waits on each: work that stops without an answer, a next move, an answer to read.
  const answers = needs.filter((t) => moveOf(t).level === "stops"), reads = needs.filter((t) => moveOf(t).level === "read");
  const turns = needs.filter((t) => !answers.includes(t) && !reads.includes(t));
  const cards = (list: Task[]) => list.map((t) => <NeedCard key={t.id} t={t} st={st} v={asks[t.id]} />);
  return (
    <Page wide title={<>Needs you <span id="needs-h-n" className="count warn wb-num ml-1 align-middle text-sm" hidden={!all}>{String(all)}</span></>}
      purpose="Answer an agent, pick up where one stopped, or decide on what one suggested.">
      {confirmDialog}
      {here ? <OtherOrgs id="needs-elsewhere" org={here.id} orgs={here.orgs} count={(o) => here.others.find((x) => x.org.id === o.id)?.waiting} more={(n) => (n === 1 ? "waits" : "wait")} /> : null}
      <div className="grid min-w-0 items-start gap-6 @min-[75rem]/main:grid-cols-[minmax(0,1fr)_20rem]">
        <div id="needs-list" className="flex min-w-0 flex-wrap items-start gap-x-6 gap-y-8">
          <NeedGroup name="answer" title="Waiting for your answer" hint="this work stands still until you reply" n={shareAsksOf(own).length + (own?.held_messages?.length ?? 0) + crossingsOf(own).length + answers.length}>
            <ShareAskCards st={own} /><HeldMessages st={own} confirm={confirm} /><CrossingCards st={own} />{cards(answers)}
          </NeedGroup>
          <NeedGroup name="turn" title="Your turn" hint="you say what comes next" n={turns.length}>{cards(turns)}</NeedGroup>
          <NeedGroup name="suggested" title="Suggested tasks" hint="nothing starts until you say so" n={proposalsOf(own).length}><ProposalCards st={own} /></NeedGroup>
          <NeedGroup name="notes" title="Suggested for your agents" hint="nothing about an agent changes until you say so" n={suggestionsOf(own).length}><SuggestionCards st={own} /></NeedGroup>
          {/* On a line of its own at every width: below what stops work, never beside it. */}
          {reads.length ? <div className="flex w-full min-w-0"><NeedGroup name="read" title="Answers to read" hint="no file changed; nothing stops while they wait" n={reads.length}>{cards(reads)}</NeedGroup></div> : null}
          {all ? null : <div id="needs-none" className="w-full rounded-2xl border border-border bg-card">
            <EmptyState icon={<CheckCheck className="size-5" />} title="Nothing waits on you" body="When an agent asks you something, ends its turn or suggests something, it shows here." />
          </div>}
          <OtherMoves st={own} id="needs-others" className="w-full" />
          <PutAside st={own} />
        </div>
        <aside aria-label="Running now" className="wb-lift min-w-0 rounded-2xl border border-border bg-card p-4">
          <h2 className="flex items-center gap-2 px-2 font-display text-base font-semibold tracking-tight">Running now
            <span id="needs-running-n" className="wb-num rounded-full bg-muted px-2 text-xs font-semibold leading-5 text-muted-foreground">{String(running.length)}</span></h2>
          <div id="needs-running" className="mt-2 flex flex-col">{running.length ? running.map((t) => (
            <button key={t.id} type="button" data-task={t.id} onClick={() => go(placeOfRow(t))}
              className="flex min-h-12 min-w-0 items-center gap-3 rounded-lg px-2 py-1.5 text-left hover:bg-muted focus-visible:outline-2 focus-visible:outline-ring">
              <span className="wb-live size-2 flex-none rounded-full bg-wb-bright" aria-hidden />
              <span className="min-w-0 flex-1"><span className="block truncate text-sm font-medium" title={t.title}>{t.title}</span>
                <span className={cn("block text-xs text-muted-foreground", !t.try && "truncate")}>{[here?.nameOf(t.project_id) ?? projectNameOf(st, t.project_id), tryWords(t)].filter(Boolean).join(" · ")}</span></span>
              <span className="wb-num flex-none text-xs text-muted-foreground">{ago(atWork(own, t).state_ts)}</span>
            </button>
          )) : <p className="px-2 py-2 text-sm text-muted-foreground">No agent is working.</p>}</div>
        </aside>
      </div>
    </Page>
  );
}

// The list in the parts `workroom task list` has too: the person's, somebody else's, and those that wait for nobody.
// `own` is the open organization's part of the state: what waits in another one is not in this list.
function taskParts(own: any): [string, string, Task[]][] {
  const tasks: Task[] = own?.tasks ?? [], mine = rowsFor(own, needsOf(own)), others = othersOf(own);
  const rest = tasks.filter((t) => !mine.includes(t) && !others.includes(t));
  const parts: [string, string, Task[]][] = [["you", "Waiting for you", mine], ["others", "Waiting for someone else", others], ["nobody", "Waiting for nobody", rest]];
  return parts.filter(([, , part]) => part.length);
}
export function TasksView() {
  const opens = useOpens();
  const st = useAppState();
  const look = useLookedAt();
  const here = look.here;
  const tasks: Task[] = here?.tasks ?? [];
  return (
    <>
      <div className="view-head"><div><h1 className="text-balance">Tasks</h1><p className="dim">{look.word ? `Every task ${look.at} that is not discarded${look.word === NO_WORKSPACE ? ", and your quick chats" : ""}.` : here?.many ? `Every task of ${here.name} that is not discarded, and your quick chats.` : "Every task that is not discarded."}</p></div></div>
      <WorkspaceChoice look={look} className="mb-4" />
      <OtherTasks id="tasks-elsewhere" here={here} />
      {/* Each table scrolls sideways in a box of its own where the page is narrower than it. */}
      <div id="task-table" className="overflow-x-auto">{!here ? null : !tasks.length ? (look.word ? <NothingThere icon={ListTodo} look={look} what="tasks" /> : here.projects.length ? <NothingYet icon={ListTodo} title="No tasks yet" body="A task is a prompt plus a project: the agent works on a copy, you decide." label="New task" run={() => newTask()} />
        : <NothingYet icon={FolderGit2} title="No tasks yet" body={`A task needs a project first: the folder its agent works in.${addedHere(here)}`} label="Add a project" run={() => openProjectDialog()} />)
        : <table className="tasks">
          <thead><tr>{["task", "project", "state", "model", "check", "since"].map((x) => <th key={x}>{x}</th>)}</tr></thead>
          {taskParts(here.st).map(([key, title, part]) => <tbody key={key} data-part={key}>
            <tr className="t-part"><th colSpan={6} scope="rowgroup" className="text-left text-sm font-semibold">{`${title} · ${part.length}`}</th></tr>
            {part.map((t) => (
            <tr key={t.id} className="click" data-task={t.id} {...opens(t)}>
              <td className="t-title">{t.title}</td><td className="t-project">{projectNameOf(st, t.project_id)}</td><td className="t-state">{stageOf(t) === "maker" && !turnFailed(t) ? null : <TaskStatePill task={t} base={baseOf(st, t.project_id)} />}<MoveLine task={t} /></td>
              <td className="t-model" data-label="model">{isHidden(t) ? SHOWN_LATER : [t.kind ? taskAgentName(st, t) : "", t.model || "default"].filter(Boolean).join(" · ")}</td><td className="t-check">{t.quick_check ? <QuickPill q={t.quick_check} /> : <CheckPill c={t.check} finished={t.state === "merged"} waits={checkWaits(t)} />}</td><td className="dim t-since">{ago(t.state_ts)}</td>
            </tr>
          ))}</tbody>)}
        </table>}</div>
      <h3 className="sec text-balance">Projects</h3>
      <p className="dim small">The check command is what Workroom runs itself on the files of a task's commit, in a sandbox with no network: any command that ends with 0 when the work is fine, such as tests, a linter or a build. It runs after each turn of the agent, unless the project's settings say another time. Set or change it there.</p>
      <div id="project-table" className="overflow-x-auto"><ProjectTable look={look} /></div>
    </>
  );
}
