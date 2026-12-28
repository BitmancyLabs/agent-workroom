// One task: its head and its conversation, and the panel beside them (over them on a narrow window or a phone) with
// the Overview / Changes / Record / Messages tabs. It reads the task from /api/tasks/:id and follows it on the live connection.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { ChatBox, type Bridge, type View } from "../chat/Composer";
import { AgentOff } from "./AgentOff";
import { AttemptLine, WriteOnceKept } from "./AttemptLine";
import { KEEP_ONE_TITLE, keepThis, useKeep } from "./keepAttempt";
import { attemptOf, isOpenAttempt, isTrial, taskIn } from "../lib/attempts";
import { AccountStop, agentMenu, leaveAsk, moveAsk, moveTask } from "./RunsAs";
import { act, api } from "../lib/api";
import { plainWhy } from "../lib/plain";
import { Said } from "@/components/app/said";
import { isArchived, setArchived } from "../lib/archive";
import { useAppState } from "../lib/appState";
import { useHere } from "../lib/here";
import { CrossingCards } from "./Crossings";
import { ShareAskCards } from "./Shares";
import { OwnWordsCard } from "./OwnWords";
import { live, type LiveEvent } from "../live";
import { queryClient } from "../lib/query";
import { namesTask, readTask, withEvents } from "../lib/queries";
import { later, reread } from "../lib/soon";
import { mayBeCut } from "../lib/restart";
import { restEnds, spentWords, timeSpent, useNow } from "../lib/time";
import { asItStands, isYours, moveOf } from "../lib/move";
import { AsideLine, LaterMenu } from "./Later";
import { CLOSE_TITLE, closeTask } from "./done";
import { agentName, capital, checkWaits, choiceWaits, choiceWords, CLOSE_WORDS, combiner, combinesOf, commandWaits, isClosed, CUT_FINISH, cutWords, failWords, finishClash, finishLabel, finishLeft, finishPlace, finishTitle, finishWaits, finishWords, goesOnline, isResting, lineOf, personMerges, restWhy, short, seconds, stageOf, turnCut, turnFailed } from "../lib/words";
import { CheckPill } from "./pills";
import { hasCheck, TaskStatePill, useFinish } from "./finish";
import { cost } from "../lib/figures";
import { AskCard } from "./Asks";
import { chatView, contextOf, pastTasks, reportOf, steersIn, withChoice } from "./chatView";
import { AttachedChip, BlockView } from "./Conversation";
import { buildConversation, nowDoing, STREAM_KINDS, type Block, type Ev, type TurnAccess } from "./conversation";
import { Details } from "./Details";
import { FlowBar } from "./FlowBar";
import { PlaceInLine } from "./PlaceInLine";
import { FinishLine } from "./FinishLine";
import { letAgentCombine } from "./versions";
import { RoomLine } from "./RoomLine";
import { countOfWork, filesOfWork } from "./Diff";
import { ReviewPane } from "./Review";
import { RecordPane } from "./RecordPane";
import { MessagesPane, useMessages } from "./Messages";
import { carry, progress, settle, toast } from "../lib/toast";
import { openPlace, type Place, type Tab, type Want } from "../lib/openTask";
import { FromTask } from "./startFrom";
import { GoToMark, ONLY_MARKS, wireOfMark, type Mark } from "../lib/marks";
import { useSelected, wordsMarked } from "./marking";
import { ReplyTo } from "./ReplyTo";
import { SaidMarks } from "./SaidMarks";
import { SHOWN_MS, showPlace } from "./showPlace";
import { ownWordsOf, ownWordsUsed } from "../lib/ownWords";
import { InSight, useNav } from "../lib/route";
import { AskAside } from "./Sides";
import { AsideButton } from "../shell/AsideButton";
import { openProjectSettings, openSettings } from "../lib/openSettings";
import { CHAT_WORDS } from "../lib/chats";
import { carryChat } from "./carryChat";
import { ACCESS_WORDS, accessOf, awaited, commandAwaited } from "../lib/workflows";
import { useConfirm } from "@/components/workbench/confirm";
import { logAction } from "@/components/workbench/log";
import { Button } from "@/components/ui/button";
import { useNarrow } from "@/hooks/use-narrow";
import { cn } from "@/lib/utils";
import { PanelRightClose, PanelRightOpen, ShieldOff } from "lucide-react";
import { useKey, useKeyWords, withKeys } from "../lib/keys";
import { lastSent } from "../chat/lastMessage";
import { DETAILS_KEY, useKeptOpen } from "../lib/panels";

// A note that a quick check began or ended: not that one waits, or was dropped or ended by a restart, while another runs.
const quickRan = (e: { kind: string; data?: any }) => e.kind === "note" && !!e.data?.check_quick && !["waiting", "room", "dropped", "cut"].includes(e.data.check_quick);

// The task, and every event of it the page has seen: what /api/tasks/:id said, and what came live since.
function useTask(id: number) {
  // The workflow lets go of an item without an event (its claim just ends), so while it says it is acting the page
  // asks again each second, or it would keep showing the item as busy and offer no outcome until something else moved.
  const q = useQuery({
    queryKey: ["task", id], queryFn: () => readTask(id),
    // A wait for the project's check can last long and ends with an event: it is not asked for each second.
    refetchInterval: (query) => { const flow = (query.state.data as any)?.workflow; return flow?.busy ? (awaited(flow) ? 10_000 : 1000) : false; }, // eslint-disable-line @typescript-eslint/no-explicit-any -- the task's shape is untyped here
  });
  const [extra, setExtra] = useState<Ev[]>([]);
  const [textBack, setTextBack] = useState<View["textBack"]>(null);
  // What Workroom says is under way before a turn starts (a sandbox being made), while it lasts: shown under the message
  // the person just sent. Not kept by the server; the turn's own prompt ends it.
  const [preparing, setPreparing] = useState("");
  // What the quick check that runs has printed so far. Not kept by the server either: its end holds the output.
  const [quickSaid, setQuickSaid] = useState("");
  useEffect(() => {
    const again = later(reread([["task", id]]), { ms: 100, mode: "debounce" });
    const soon = again.soon;
    const off = live.listen({
      event: (e: LiveEvent) => {
        if (e.kind === "agent_offer") return; // the state's reports change; the page's state comes again
        if (e.kind === "state" && (e.data?.line || e.data?.restart)) { soon(); return; } // a line for room moved, a restart was asked for: neither names a task
        if (e.kind === "state" && e.data?.move === id) { soon(); return; } // what followed its turn is over: whose move it is, said of no task
        if (e.kind === "state" && e.data?.project) { soon(); return; } // what the project's settings show of a task
        // Another task that changed the same files: it is named no more once it has ended.
        if (e.task_id !== id) { if (e.kind === "state" && namesTask(queryClient.getQueryData(["task", id]), e.task_id ?? 0)) soon(); return; }
        if (e.kind === "preparing") { setPreparing(String(e.data?.text ?? "")); return; }
        if (e.kind === "quick_check") { setQuickSaid(String(e.data?.output ?? "")); return; }
        if (quickRan(e)) setQuickSaid("");
        if (e.kind === "prompt") setPreparing("");
        const cached: any = queryClient.getQueryData(["task", id]);
        if (cached) {
          // The event holds what changed in the agent's report (a turn changes how full the conversation is, not
          // the list of commands): it goes over the report the page has.
          if (e.kind === "agent_report") {
            let had: any = {};
            try { had = cached.task.agent_report ? JSON.parse(cached.task.agent_report) : {}; } catch { /* an old row */ }
            queryClient.setQueryData(["task", id], { ...cached, task: { ...cached.task, agent_report: JSON.stringify({ ...had, ...e.data }) } });
          }
          if (e.kind === "queue") queryClient.setQueryData(["task", id], { ...cached, queued: e.data?.queued ?? [] });
          const roles = new Set((cached.sessions ?? []).map((s: any) => s.id));
          if (e.session_id && !roles.has(e.session_id)) soon();
        }
        if (e.kind === "note" && e.data?.text_back) setTextBack({ n: e.id, text: e.data.text_back, marks: e.data.marks_back });
        if (STREAM_KINDS.has(e.kind)) setExtra((xs) => [...xs, e as Ev]);
        if (["ask", "answer", "state", "result", "note", "check", "workflow"].includes(e.kind)) soon();
      },
      gap: again.now,
    });
    return () => { off(); again.cancel(); };
  }, [id]);
  const v: any = q.data;
  const events = useMemo(() => {
    const all = new Map<number, Ev>();
    for (const e of v?.events ?? []) all.set(e.id, e);
    for (const e of extra) all.set(e.id, e);
    const sorted = [...all.values()].sort((a, b) => a.id - b.id);
    const quick = quickSaid ? sorted.filter(quickRan).pop() : undefined;
    return quick?.data.check_quick === "running" ? sorted.map((e) => (e === quick ? { ...e, data: { ...e.data, output: quickSaid } } : e)) : sorted;
  }, [v?.events, extra, quickSaid]);
  return { v, events, error: q.error as Error | null, textBack, preparing, setPreparing };
}

// A message the person sent that Workroom has not answered for yet: shown at once, where it will be (the conversation,
// or the line of waiting messages while a turn runs), marked as being sent. It goes when the answer comes: the message
// is then the server's own, from its event, in the same place; a refused one goes back into the box.
export type Pending = { key: string; text: string; attachments: any[]; marks: Mark[]; after: number; ts: number; queue: boolean };
let pendingN = 0;

/** The pending messages still to show: one goes as soon as the server's own copy of it is there (its prompt event in
 *  the conversation, or the line of waiting messages), even before the answer to the send arrives. */
export function stillPending(pending: Pending[], events: Ev[], queued: any[]): Pending[] {
  return pending.filter((p) => {
    const text = p.text.trim();
    if (p.queue) return !queued.some((x) => String(x.text ?? "").trim() === text);
    return !events.some((e) => e.kind === "prompt" && e.id > p.after && e.data?.by === "person" && String(e.data?.text ?? "").trim() === text);
  });
}

// A long conversation is read from its last events only. A place asked for that lies before them (`first`: the first event
// there is) is read with what was said around it, and shown above the rest.
type EarlyPart = { events: Ev[]; earlier: boolean; speaker: string };
function useEarlyPart(id: number, place: (Place & { n: number }) | undefined, first: number | undefined): EarlyPart | undefined {
  const [part, setPart] = useState<EarlyPart>();
  const missing = !!place?.entry && first !== undefined && place.entry < first;
  useEffect(() => {
    if (!missing) return;
    let on = true;
    api<EarlyPart>("GET", `/api/tasks/${id}/around?entry=${place.entry}`)
      .then((r) => { if (on) setPart(r); }, (e: Error) => { if (on) toast(`That part of the conversation could not be read: ${e.message}`, true); });
    return () => { on = false; };
  }, [id, place, missing]);
  return useMemo(() => {
    const events = part?.events.filter((e) => first !== undefined && e.id < first);
    return part && events?.length ? { ...part, events } : undefined;
  }, [part, first]);
}

// The diff of the task's branch, read again when the branch moves.
function useDiff(id: number, head: string | undefined, on: boolean) {
  return useQuery({ queryKey: ["diff", id, head ?? ""], queryFn: () => api("GET", `/api/tasks/${id}/diff`), enabled: on });
}

// Two tasks may show, the second beside the first (shell/Beside.tsx): the details' keys are for the one the person is in,
// or else for the open one; none lies under the other then.
function forThisTask(frame: HTMLElement): boolean {
  const at = document.activeElement?.closest(".task-frame") ?? [...document.querySelectorAll(".task-frame")].find((f) => !f.closest("[inert]"));
  return at === frame;
}

// What a button does, said where it stands in the details and where it stands in the head.
const KEEP_TITLE = "Puts the agent's work into your folder. Files you changed meanwhile stay as you left them; you are asked first.";
const RETRY_TITLE = "Send the failed turn's prompt again: the agent resumes its conversation";
const CARRY_TITLE = "Start a task on one of your projects with what was said in this chat";

export function TaskView({ id, frame, want }: { id: number; frame: HTMLElement; want?: Want }) {
  const st = useAppState();
  const { go } = useNav();
  const here = useHere();
  const { v: read, events, error, textBack, preparing, setPreparing } = useTask(id);
  // Put aside until later, it stands here where it stands; a line of its own says that it is.
  const v = useMemo(() => read && { ...read, task: asItStands(read.task) }, [read]);
  const [pending, setPending] = useState<Pending[]>([]);
  // One clock for the time worked, read again each second while the agent works: the working line and the details'
  // Runtime both count from it.
  const now = useNow(1000, v?.task?.state === "working") / 1000;
  const [tab, setTab] = useState<Tab>(want?.tab ?? "session");
  useEffect(() => { if (want) setTab(want.tab); if (want?.place) setInfo(false); }, [want?.n]);
  // "Before you start" was accepted, or asks again: what the task waits for is another thing, and no event says so.
  useEffect(() => { void queryClient.invalidateQueries({ queryKey: ["task", id] }); }, [id, st?.consent_needed]);
  // A quick chat has no Messages tab: asked for it, the conversation shows.
  useEffect(() => { if (v?.chat && tab === "messages") setTab("session"); }, [v?.chat, tab]);
  // The details beside the conversation, as Claude's app has its side panel: where the page is wide enough for both,
  // they sit beside it, shown or hidden by the button in the task's head or Ctrl Alt B, and this browser remembers which.
  // Where it is not (under 760 px beside the side column, or a phone), they open over the conversation from the same
  // button and close again, and never push the conversation up or go under it.
  const [docked, setDocked] = useKeptOpen(DETAILS_KEY);
  const [info, setInfo] = useState(false);
  const narrow = useNarrow(useMemo(() => frame.closest<HTMLElement>("[data-place]") ?? frame, [frame]));
  const detailsShown = narrow ? info : docked;
  const inSight = useContext(InSight);
  const phone = useNarrow(null);
  // The panel holds the task's other views as tabs, as Claude Code's panes do, beside the conversation or over it on a
  // narrow page or a phone: the conversation stays where it is while the changes, the record or the messages are read
  // in the panel. Every size has the same parts in the same places; only where the panel sits changes.
  const toggleDetails = useCallback(() => {
    logAction("task.details", { open: !detailsShown, over: narrow });
    if (narrow) setInfo((x) => !x); else setDocked((x) => !x);
  }, [narrow, detailsShown, setDocked]);
  const [looked, setLooked] = useState<string | null>(null);
  // The lines of a mark that were asked for under Changes, until they are shown.
  const [toLines, setToLines] = useState<Mark | null>(null);
  const task = v?.task;
  const diff = useDiff(id, task?.head_sha, !!task);
  const files = useMemo(() => (diff.data ? filesOfWork(diff.data) : []), [diff.data]);
  const roles = useMemo(() => Object.fromEntries((v?.sessions ?? []).map((s: any) => [s.id, s.role])), [v?.sessions]);
  // An older note that the base is behind gets its button from the task's project (a quick chat has none).
  const whereProject = v?.task && !v.chat ? Number(v.task.project_id) : 0;
  // On a workflow of the person's own, each turn says what its agent may do with the work.
  const ownFlow = !!v?.workflow && !v.workflow.builtin;
  const access = useMemo<TurnAccess>(() => (ownFlow ? Object.fromEntries((v?.turns ?? []).map((t: any) => [t.id, ACCESS_WORDS[accessOf(t.access)].turn])) : {}), [ownFlow, v?.turns]);
  const blocks = useMemo(() => buildConversation(events, roles, v?.task?.speaker, whereProject ? { project: whereProject, task: id } : undefined, access),
    [events, roles, v?.task?.speaker, whereProject, id, access]);
  const asked = useMemo(() => (want?.place ? { ...want.place, n: want.n } : undefined), [want?.n]);
  const early = useEarlyPart(id, asked, v?.events_cut ? events[0]?.id : undefined);
  const earlyBlocks = useMemo(() => (early ? buildConversation(early.events, roles, early.speaker, undefined, access) : []), [early, roles, access]);
  // How long the conversation was after the agent's last answer: a long one is what a wait for its first word is.
  const held = contextOf(task ? reportOf(st, task) : null)?.used ?? null;
  // A long wait is said once it has gone on a while: looked at every ten seconds, not with every tick of the clock.
  const tens = Math.floor(now / 10) * 10;
  const doing = useMemo(() => nowDoing(events, held, tens), [events, held, tens]);
  // Messages between agents: a quick chat's agent is given none. The count shows on the tab, a held one in the head too.
  const box = useMessages(id, !!task && !v?.chat).data;
  const heldN = box?.held ?? 0;

  // The frame around the task (#task) says whether the panel is widened for a tab and whether it is open over the page.
  useEffect(() => { frame.classList.toggle("side-wide", tab !== "session"); }, [frame, tab]);
  // Asked for a tab other than Overview (Review changes, a slash command, a link), a hidden panel opens on it.
  useEffect(() => {
    if (tab === "session") return;
    if (narrow) setInfo(true); else setDocked(true);
  }, [tab]);
  // Both before the effects of what stands in the panel: a mark's lines are brought into view there, which takes one that shows.
  useLayoutEffect(() => { frame.classList.toggle("info-open", info && narrow); }, [frame, info, narrow]);
  useLayoutEffect(() => { frame.classList.toggle("details-shut", !docked); }, [frame, docked]);
  // Opened over a narrow page, the details close when the page grows wide enough for them to sit beside it.
  useEffect(() => { if (!narrow) setInfo(false); }, [narrow]);
  useEffect(() => {
    const close = (e: MouseEvent) => { if (e.target === frame) setInfo(false); };
    frame.addEventListener("click", close);
    return () => { frame.removeEventListener("click", close); frame.classList.remove("side-wide", "info-open", "details-shut"); };
  }, [frame]);
  // Their keys show or hide them; Escape closes them where they are open over the conversation, unless a menu or a dialog
  // is open and takes its own Escape.
  useKey("details", () => { if (forThisTask(frame)) toggleDetails(); });
  const detailsKeys = useKeyWords("details");
  useEffect(() => {
    const keys = (e: KeyboardEvent) => {
      if (e.key === "Escape" && info && narrow && !frame.closest("[inert]") && !document.querySelector(".overlay:not([hidden]), [data-slot$=-content][data-open]")) setInfo(false);
    };
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  }, [info, narrow, frame]);

  // The reply box keeps one bridge for its life; each call goes to what this render knows.
  const latest = useRef<Bridge | null>(null);
  const bridge = useMemo<Bridge>(() => ({
    send: (t, a) => latest.current!.send(t, a), stop: () => latest.current!.stop(), queue: (q, a, b) => latest.current!.queue(q, a, b),
    config: (b, w) => latest.current!.config(b, w), agent: (w, n) => latest.current!.agent(w, n), accounts: () => latest.current!.accounts(), files: (q) => latest.current!.files(q), ours: (n) => latest.current!.ours(n),
    tasks: (q) => latest.current!.tasks(q), summary: (n) => latest.current!.summary(n),
    usable: (n) => latest.current!.usable(n), toast: (t, b) => latest.current!.toast(t, b),
  }), []);
  // Discarding asks first, in the page's own dialog: the safe choice first, the one that removes in red.
  const [confirmDialog, confirm] = useConfirm();
  // Finish asks first too, naming the branch, the commit, the base branch and what it brings.
  const [finishDialog, finish] = useFinish();
  const [keepDialog, keepOne] = useKeep();
  const taskAct = useCallback((path: string, body?: unknown, ok?: string | null) => act(() => api("POST", `/api/tasks/${id}/${path}`, body ?? {}), ok), [id]);
  // A note that says something is under way (a start, a check) goes once the task shows it began and ended: its work
  // was seen busy, and is not any more. It goes after its 4 seconds anyway, and when the person goes to another page.
  const under = useRef<{ id: number; busy: (v: any) => boolean; seen: boolean } | null>(null);
  useEffect(() => {
    const u = under.current;
    if (!u || !v) return;
    if (u.busy(v)) u.seen = true;
    else if (u.seen) { settle(u.id); under.current = null; }
  });
  const begin = async (r: Promise<unknown>, words: string, busy: (v: any) => boolean) => {
    const done = await r;
    // No room now: the page says where it stands in line, and nothing is under way yet.
    const line = lineOf((done as any)?.task);
    if (line) toast(`${line.words}. It starts by itself.`);
    else if (done) under.current = { id: progress(words), busy, seen: false };
    return done;
  };
  const turnBusy = (x: any) => x.task?.state === "working";

  if (!v) return <div className="task-main"><div className="dim small">{error ? `The task could not be read: ${error.message}` : ""}</div></div>;
  const { project, sessions, permissions } = v;
  const running = task.state === "working";
  const ready = task.state === "idle";
  // Nothing to finish while the branch holds no change. Until the diff is read, the buttons stay as they were.
  // It changes other projects too, and goes into all of them with one Finish.
  const several = !!task.also?.length;
  const unchanged = !!diff.data && countOfWork(diff.data) === 0;
  const failed = turnFailed(task);
  // Its place in the line for room moves with the other tasks', which the app's state follows and this task's view does
  // not: the view says whether it waits, the state how many are ahead now.
  const line = lineOf(task) && (lineOf(taskIn(st, id)) ?? lineOf(task));
  // Its place in the line of finished work moves with the other tasks' too.
  const place = finishPlace(task) && (finishPlace(taskIn(st, id)) ?? finishPlace(task));
  // A heavy command of its own that waits for the machine: the same, and nothing the person has to do.
  const heavy = commandWaits(task) && (commandWaits(taskIn(st, id)) ?? commandWaits(task));
  // The last turn was cut by a restart or a Stop: a follow-up goes on, and Finish, still offered, is not the first thing.
  const cut = turnCut(task);
  const check = v.check;
  // A quick chat: no project of the person's, so nothing to check, update or finish; it can become a task.
  const chat = !!v.chat;
  // An item on a workflow of the person's own starts by moving it to a step (the bar above says how): its plain start
  // runs the agent on the item's text where it is, outside the workflow's steps, so it is offered as that and no more.
  // A held item starts nothing until it is let in.
  const own = !!v.workflow && !v.workflow.builtin;
  // Who combines its work with newer work, where the item goes through several agents.
  const combines = combinesOf(v);
  const show = {
    start: task.state === "new" && !own && !line, here: task.state === "new" && own && !v.workflow.held && !line && !isResting(task) && !commandAwaited(v.workflow), stop: running, retry: failed,
    // It changed no file: ending it is offered in Finish's place.
    done: !chat && ready && !line && ["answer", "ended"].includes(moveOf(task).why),
    // One that waits in the line of finished work is finished already.
    merge: !chat && ready && !unchanged && !finishWaits({ finish_line: place }),
    // It left that line because newer work changed the same: this is what to do next, and Finish would meet it again.
    combine: !chat && finishClash({ ...task, line, finish_line: place }),
    check: !chat && hasCheck(v) && !!task.worktree && !isClosed(task) && check?.state !== "running",
    // While a turn runs, Update waits for it to end and happens then: no need to stop the agent or start a new task.
    update: !chat && !!task.worktree && (ready || running), discard: !running && !isClosed(task),
    carry: chat && task.state !== "new",
    // Archive only takes the task out of the side column's list: offered whatever it is doing, a turn running too.
    archive: !chat && task.state !== "discarded",
    // A plain folder's kept work can be taken back out again.
    unkeep: !!project.history && !several && task.state === "merged" && !!task.merge_sha,
    // One of several attempts: the choice stands in Finish's place.
    keep: isOpenAttempt(task) && !isTrial(task) && !["new", "discarded"].includes(task.state),
  };
  // What only a task of its own can do is not offered for one of several attempts before it is kept, nor for one that
  // was not (the server's `not_an_attempt`).
  if (task.attempt) for (const key of ["retry", "done", "merge", "combine", "update"] as const) show[key] = false;
  const archived = isArchived(task);
  // A plain folder Workroom keeps the history of: its buttons say what they do without git words.
  const kept = !!project.history;
  const updateWords = several ? "Bring in what is new" : kept ? "Bring in my newest files" : `Update from ${project.base_branch}`;
  const words = {
    merge: kept && !several ? "Keep the work" : finishLabel(project.base_branch, goesOnline(project, task), several),
    update: !running ? updateWords
      : task.update_after ? `${updateWords} waits for this turn` : `${updateWords} after this turn`,
    carry: "Make it a task",
    keep: "Keep this one",
  };
  // The commit the person read in Review & finish goes along, or the one this page knows of when they did not look: a merge of
  // anything else is refused.
  const merge = () => finish(id, project.base_branch, looked || task.head_sha || undefined);
  const readAgain = () => void queryClient.invalidateQueries({ queryKey: ["task", id] });
  // Where a mark's words stand: in the conversation, or in the file under Changes.
  const goToMark = (mark: Mark) => {
    logAction("mark.go", { kind: mark.at.kind });
    if (mark.at.kind === "answer") return openPlace(id, { entry: mark.at.entry, words: mark.words }, go);
    setToLines(mark);
    setTab("changes");
    if (narrow) setInfo(true); else setDocked(true);
  };
  const retry = async () => {
    const last = [...(v.turns ?? [])].reverse().find((t: any) => roles[t.session_id] === "author");
    if (!last) return toast("There is no turn to try again. Send a follow-up instead.", true);
    const marks: Mark[] = events.find((e) => e.kind === "prompt" && e.data?.turn === last.id && e.data.by === "person")?.data.marks ?? [];
    return begin(act(() => api("POST", `/api/tasks/${id}/prompt`, { text: last.prompt, attachments: marks.map(wireOfMark) })), "The turn is tried again.", turnBusy);
  };
  const actions = {
    start: () => begin(taskAct("start", {}, null), v.no_sandbox ? "The agent is starting." : "The agent is starting in its sandbox.", turnBusy),
    here: () => begin(taskAct("start", { here: true }, null), v.no_sandbox ? "The agent is starting, outside the workflow's steps." : "The agent is starting in its sandbox, outside the workflow's steps.", turnBusy),
    stop: () => taskAct("stop", {}, "Stopped."),
    keep: () => keepThis(keepOne, st, task),
    retry, merge, done: () => closeTask(id),
    combine: () => letAgentCombine(id, combines?.name).then(readAgain),
    check: () => begin(taskAct("check", {}, null), "The check runs.", (x) => x.check?.state === "running"),
    // An update is done when its answer comes: the conversation says what it brought, or that the agent resolves what
    // clashed.
    update: () => taskAct("update", {}, running ? `${updateWords} happens when this turn ends.`
      : several ? "Checked its projects: see the conversation for what changed."
      : kept ? "Your folder's newest files went to the task: see the conversation for what changed."
      : `Checked ${project.base_branch}: see the conversation for what changed.`),
    discard: async () => {
      const yes = await confirm({ name: chat ? "chat-discard" : "task-discard", danger: true, yes: chat ? "Discard chat" : "Discard task", no: "Keep it",
        title: chat ? "Discard this chat?" : "Discard this task?",
        body: chat ? "Its scratch folder is removed." : kept ? "Its copy of your folder is removed. Nothing in your folder changes."
          : "Its work copy is removed. Its work stays in the project, on the task's branch (in git words), so it can still be found there." });
      if (!yes) return;
      if (await taskAct("discard", {}, chat ? "Chat discarded." : "Task discarded.")) { carry("overview"); go("overview"); }
    },
    carry: () => carryChat(id),
    archive: () => setArchived(id, !archived),
    unkeep: async () => {
      if (!(await confirm({ name: "task-unkeep", yes: "Undo", no: "Leave it", title: "Take the agent's work back out of your folder?",
        body: "The files it brought or changed go back to how they were. What you changed since stays. The task keeps its work, to keep again later." }))) return;
      await taskAct("unkeep", {}, "Your folder is back as it was.");
    },
  };
  const button = (key: keyof typeof show, cls: string, label: string, title?: string) =>
    <button id={`act-${key}`} className={cls || undefined} type="button" hidden={!show[key]} title={title} onClick={() => void actions[key]()}>{label}</button>;

  // Its own workflow ended in a final step with the work not merged: Finish is what is left, and the page says so.
  const ended = { ...task, chat, line, finish_line: place };
  // Not while the person has two versions of a file to choose from, for which the conversation asks.
  const toChoose = choiceWaits(task);
  const toFinish = finishLeft(ended) && !failed && !place && !toChoose;
  // The details say the same place in either line as the head and the line under it, also before this task is read again.
  const seen = { ...v, task: { ...task, line, finish_line: place } };
  // The button that takes the task further is in the details, and Finish and Make it a task under Changes too. Out of
  // sight (a narrow page, a page beside, hidden by the person, another tab), it stands in the head, or on a phone on the
  // line under it, with its words. Not while the task goes on by itself, nor where the page says already what comes next.
  const step = (["start", "keep", "retry", "merge", "carry"] as const).find((k) => show[k]);
  const inPanel = detailsShown && (tab === "session" || (tab === "changes" && (step === "merge" || step === "carry")));
  const goesOn = running || !!line || !!place || isResting(task) || !!v.account_stop;
  // The bar of a workflow of the person's own says it, but for a turn that failed after the workflow's end.
  const inBar = own && !(step === "retry" && v.workflow.step?.final);
  // The card of an agent that is off says how it takes a turn again; the one of the quick check it made has its Finish.
  const inProject = st?.projects?.find((p: any) => p.id === task.project_id), ownWords = ownWordsOf(inProject);
  const inCard = step === "merge" ? ownWords?.task === id && !ownWordsUsed(inProject, ownWords, true) : step !== "carry" && !!v.agent_off;
  // Whether there is anything to finish is known once the change is read.
  const next = inPanel || goesOn || toChoose || inBar || inCard || (step === "merge" && !diff.data) ? undefined : step;
  const NEXT = {
    start: ["Start the agent", "Start the agent on this task's text"],
    retry: ["Retry the turn", RETRY_TITLE],
    keep: [words.keep, KEEP_ONE_TITLE],
    merge: [words.merge, cut ? CUT_FINISH : kept && !several ? KEEP_TITLE : finishTitle(project.base_branch, goesOnline(project, task), several)],
    carry: [words.carry, CARRY_TITLE],
  };
  const nextStep = next ? <Button id="t-next" data-next={next} size="sm" variant={next === "carry" || next === "keep" || (next === "merge" && (cut || show.combine)) ? "outline" : "default"}
    className="wb-press ml-auto h-8 max-w-64 flex-none rounded-full" title={NEXT[next][1]} onClick={() => void actions[next]()}><span className="truncate">{NEXT[next][0]}</span></Button> : null;
  const usd = sessions.reduce((n: number, s: any) => n + (s.cost_usd || 0), 0);
  const note = toChoose ? choiceWords(task) : isResting(task) ? restWhy(task)
    : turnFailed(task) ? failWords(task.last_turn) : cut ? cutWords(task) : toFinish ? finishWords(ended, project.base_branch) : task.note && !["finished", "merged"].includes(task.note) ? task.note : "";
  // A restart that waits may cut it; else, for a turn that goes on with one a restart cut, how often that was.
  const restart = mayBeCut(st?.restart?.waiting, id, restEnds)
    || (running && task.last_turn?.state === "interrupted" && task.last_turn.outcome ? `${task.last_turn.outcome}.` : "");
  const projectName = chat ? CHAT_WORDS : st?.projects?.find((p: any) => p.id === task.project_id)?.name ?? project.name;

  // The reply box: the page's own commands are the task's buttons.
  const SLASH: Record<string, keyof typeof show> = { finish: "merge", update: "update", stop: "stop", start: "start" };
  const ours = (name: string) => {
    const key = SLASH[name];
    if (!key || !show[key]) { toast(`/${name} cannot be used now.`, true); return false; }
    void actions[key](); return true;
  };
  const impl: Bridge = {
    async send(text, attachments) {
      if (!text.trim() && !attachments.length) return false;
      const slash = /^\/([\w:.-]+)\s*$/.exec(text.trim());
      if (slash && SLASH[slash[1]] && !attachments.length) return ours(slash[1]);
      const report = reportOf(st, task);
      const word = /^\/([\w:.-]+)/.exec(text.trim())?.[1];
      if (word && report?.commands && !report.commands.some((c: any) => c.name === word)) {
        toast(`There is no /${word}. Type / to see Workroom's commands and the agent's.`, true); return false;
      }
      // Shown now, before the server answers: starting a turn can take seconds (a sandbox made after a restart).
      const key = `p${++pendingN}`;
      const after = events.length ? events[events.length - 1].id : 0;
      const marks = attachments.flatMap((a: any) => a?.mark ?? []), files = attachments.filter((a: any) => !a?.mark);
      setPending((ps) => [...ps, { key, text: text.trim() || files.length ? text : ONLY_MARKS, after, ts: Date.now() / 1000, queue: running, marks,
        attachments: files.map((a: any) => ({ name: a?.name ?? "attachment", type: a?.type ?? a?.contentType ?? "", size: a?.size ?? 0 })) }]);
      let r: any = null;
      try {
        r = await taskAct("prompt", { text, attachments: attachments.length ? attachments : undefined }, null);
        // The answer holds the task as the server has it now, the message included: it shows in place of the pending one.
        if (r) queryClient.setQueryData(["task", id], (old: any) => withEvents(old, r));
      } finally {
        setPending((ps) => ps.filter((p) => p.key !== key));
        setPreparing("");
      }
      if (!r) return false;
      if (r.task?.line) toast(`${r.task.line.words}. Your message goes by itself.`);
      else if (r.queued_now) toast(steersIn(st, task) ? "It goes in when the agent's current step ends." : "Queued: it goes when this turn ends.");
      return true;
    },
    stop: () => void actions.stop(),
    async queue(qid, action, body) {
      const w = { now: steersIn(st, task) ? "It goes in as soon as the agent's current step ends." : running ? "Stopping this turn; your message goes next." : "Sent.", drop: "Removed.", edit: "Changed.", move: null }[action];
      return !!(await taskAct(`queued/${qid}/${action}`, body ?? {}, w));
    },
    // The model, thinking or mode picked shows at once on its button; a refusal puts the one before back and says why.
    config: async (body, w) => {
      const before: any = queryClient.getQueryData(["task", id]);
      if (before) queryClient.setQueryData(["task", id], { ...before, task: withChoice(before.task, body) });
      const r: any = await act(() => api("POST", `/api/tasks/${id}/config`, body), w);
      if (r) queryClient.setQueryData(["task", id], (old: any) => (old ? { ...old, ...r } : old));
      else if (before) queryClient.setQueryData(["task", id], (old: any) => (old ? { ...old, task: { ...old.task, ...Object.fromEntries([...Object.keys(body), "own_agent"].map((k) => [k, before.task[k]])) } } : old));
    },
    // Another agent or account, asked first: its conversation is a new one. A task its account's limit stopped goes on.
    agent: async (word, name) => { if (await confirm(v.agent_paused ? leaveAsk(name, v.agent_paused.name) : moveAsk(name, !!v.account_stop))) await moveTask(id, word, !!v.account_stop); },
    accounts: () => go("accounts"),
    files: (q) => api("GET", `/api/tasks/${id}/files?q=${encodeURIComponent(q)}`).catch(() => null),
    tasks: (q) => pastTasks(here?.st, id, q, here?.nameOf),
    // Built by the server from the task; a refusal says why in a toast.
    summary: (n) => api("GET", `/api/tasks/${n}/summary`).catch((e: Error) => { toast(e.message, true); return null; }),
    ours: (name) => { ours(name); },
    usable: (name) => !!SLASH[name] && show[SLASH[name]],
    toast: (text, bad) => toast(text, bad),
  };
  latest.current = impl;

  // Marked words and lines can be replied to where a message can be sent.
  const reply = chatView(st, v, textBack, agentMenu(v.chat ? here?.st ?? st : st, v)), takesReply = !reply.disabled && !isOpenAttempt(task);
  const tabBar = (
        <div className="tabs" id="tabs">
          <button data-tab="session" className={tab === "session" ? "on" : undefined} type="button" onClick={() => setTab("session")}>Overview</button>
          <button data-tab="changes" className={tab === "changes" ? "on" : undefined} type="button" onClick={() => setTab("changes")}>{chat ? "Files" : "Changes"} <span id="tab-changes-n" className="dim">{countOfWork(diff.data) || ""}</span></button>
          <button data-tab="record" className={tab === "record" ? "on" : undefined} type="button" onClick={() => setTab("record")}>Record</button>
          {chat ? null : <button data-tab="messages" className={tab === "messages" ? "on" : undefined} type="button" onClick={() => setTab("messages")}>Messages <span id="tab-messages-n" className={heldN ? "count warn" : "dim"}>{heldN ? String(heldN) : box?.messages.length ? String(box.messages.length) : ""}</span></button>}
        </div>
  );
  const panes = (<>
        {tab === "changes" ? <ReviewPane id={id} v={v} diff={diff.data} diffError={diff.error as Error | null} files={files} setLooked={setLooked}
          show={show} words={words} actions={actions} looked={looked} cut={!!cut} replies={takesReply} toLines={toLines} onWent={() => setToLines(null)} /> : <section id="pane-changes" className="review-screen" hidden />}
        {tab === "record" ? <RecordPane id={id} /> : <section id="pane-record" hidden />}
        {tab === "messages" && !chat ? <MessagesPane id={id} /> : <section id="pane-messages" hidden />}
  </>);
  return (
    <GoToMark value={goToMark}><FromTask value={chat || attemptOf(task) || task.also?.length ? null : id}>
      {confirmDialog}
      {finishDialog}
      {keepDialog}
      <div className="task-main">
        <div className="task-head">
          <div className="crumbs"><button className="link" data-view="overview" type="button" aria-label="Overview" onClick={() => go("overview")}><span className="l-wide">Overview</span><span className="l-phone" aria-hidden="true">‹</span></button><span className="l-wide"> / </span><span id="t-key" data-id={task.id}>{projectName}</span></div>
          <h2 className="text-balance max-sm:text-nowrap" id="t-title">{task.title}</h2>
          <TaskStatePill id="t-state" task={{ ...ended, pending: permissions.length }} base={project.base_branch} />
          {v.no_sandbox ? <button id="t-open" className="pill warn flex-none before:hidden" type="button" aria-label="No sandbox" title="The sandbox is off for this project: this agent runs as you, and can reach whatever you can on this computer" onClick={() => void (v.chat ? openSettings("rules") : openProjectSettings(project.id, undefined, "agent.sandbox"))}><ShieldOff className="size-3.5" aria-hidden /><span className="max-sm:hidden">no sandbox</span></button> : null}
          {heldN ? <button id="t-held" className="pill warn" type="button" title="A message between agents waits for you: release or drop it" onClick={() => setTab("messages")}>{heldN === 1 ? "message held" : `${heldN} messages held`}</button> : null}
          {/* One group, at the right end of whichever line it is on. */}
          <div className="head-end ml-auto flex flex-none items-center gap-2">
            {chat || ["new", "discarded"].includes(task.state) ? null : <AskAside task={id} />}
            {phone ? null : nextStep}
            <Button id="t-panel" variant="ghost" size="icon" className="text-muted-foreground" aria-controls="details" aria-expanded={detailsShown}
              aria-label={withKeys(`${detailsShown ? "Hide" : "Show"} the details`, detailsKeys)} title={withKeys(`${detailsShown ? "Hide" : "Show"} the details`, detailsKeys)}
              onClick={(e) => { e.stopPropagation(); toggleDetails(); }}>
              {detailsShown ? <PanelRightClose /> : <PanelRightOpen />}
            </Button>
          </div>
        </div>
        <div id="t-under" className="flex items-center justify-between gap-2">
          <div id="t-meta" className="dim small min-w-0">{[projectName, usd ? `${cost(usd)} so far` : ""].filter(Boolean).join("  ·  ")}</div>
          {phone ? nextStep : null}
        </div>
        <AttemptLine task={task} st={st} />
        {line ? <RoomLine id={id} line={line} onDone={() => void queryClient.invalidateQueries({ queryKey: ["task", id] })} /> : null}
        {/* While what goes in waits for a command, the line below says for what: that is the one to read. */}
        {place && !(heavy && place.state === "going") ? <FinishLine id={id} place={place} combines={combines} onFinish={ready ? () => void merge() : undefined} onDone={readAgain} /> : null}
        {heavy ? <PlaceInLine words={heavy.words} why={`${heavy.why}. It starts by itself.`} /> : null}
        <div id="t-note" className={`dim small${failed ? " bad" : ""}`}><Said text={line ? "" : note} /></div>
        {show.merge && personMerges(diff.data) ? <div id="t-person-merges" className="dim small wrap-anywhere">{personMerges(diff.data)}</div> : null}
        <AsideLine task={read.task} />
        {restart ? <div id="t-restart" className="dim small">{restart}</div> : null}
        <div id="t-check" className="dim small">{!check ? null : <>
          <CheckPill c={check} finished={task.state === "merged"} waits={checkWaits({ command_waits: heavy })} title={`${check.command} on ${short(check.head).slice(0, 7)}`} />{check.state === "running" ? "" : ` · ${seconds(check.duration_ms)}`}{check.why ? `: ${plainWhy(check.why).head}` : ""}</>}</div>
        {/* Which of the project's two checks the work has had, in words and with no pill: it is not the check. */}
        {!chat && v.quick_check ? <div id="t-quick" className="dim small">{capital(v.quick_check.words)}</div> : null}
        {chat ? null : <FlowBar id={id} task={task} flow={v.workflow} finish={toFinish && show.merge ? { words: words.merge, run: () => void actions.merge() } : undefined} />}
        <SessionPane hidden={false} v={v} st={st} events={events} blocks={blocks} early={early && { blocks: earlyBlocks, more: early.earlier }} place={asked} doing={doing} projectName={projectName}
          replies={takesReply} view={withPendingQueue(reply, stillPending(pending, events, v.queued ?? []), events)} bridge={bridge}
          pending={stillPending(pending, events, v.queued ?? []).filter((p) => !p.queue)} preparing={preparing} onStop={() => void actions.stop()} onFinish={show.merge ? () => void actions.merge() : undefined} now={now} />
      </div>
      <Details v={seen} st={st} now={now} files={files} diffPending={diff.isPending} fileCount={countOfWork(diff.data)} onClose={() => setInfo(false)}
        shown={detailsShown && inSight} tabs={tabBar} pane={tab !== "session" ? panes : undefined}
        onReview={() => { setInfo(false); setTab("changes"); }}
        primary={<>
          {button("start", "primary", "Start the agent")}
          {button("here", "", "Run the agent here", "Run the agent of the step the item is in on the item's own text, where it is: the step's prompt is not given. To start the workflow's work, move the item to a step that starts its agent.")}
          {button("done", "", CLOSE_WORDS, CLOSE_TITLE)}
          {button("combine", "primary", `Let ${combiner(combines?.name)} combine them`, `Brings the newer work into the task, and ${combines?.name ?? "its agent"} brings the two together. Finish it again after that.`)}
          {button("keep", "", words.keep, KEEP_ONE_TITLE)}
          {button("merge", cut || toChoose || show.combine ? "" : "primary", words.merge, cut ? CUT_FINISH : kept && !several ? KEEP_TITLE : finishTitle(project.base_branch, goesOnline(project, task), several))}
          {button("retry", "primary", "Retry the turn", RETRY_TITLE)}
          {button("stop", "", "Stop")}
          {button("carry", "", words.carry, CARRY_TITLE)}
        </>}
        more={<>
          {button("check", "", "Run the check", v.no_sandbox ? "Run the project's check command on this task's work now, as you: the sandbox is off" : "Run the project's check command on this task's work now, in a sandbox of its own")}
          {button("update", "", words.update, several ? `Gives the task what is new in each project it changes. Where both changed the same part of a file, ${combiner(combines?.name)} brings the two together.` : kept ? `Gives the task your folder's newest files. Where you both changed the same part of a file, ${combiner(combines?.name)} brings the two together.` : running ? `When this turn ends, brings what changed in this project's local ${project.base_branch} branch since the task started into its work copy, before anything else goes to the agent. The turn is not stopped.` : `Brings what changed in this project's local ${project.base_branch} branch since the task started into its work copy (in git words: merges ${project.base_branch} into the task's branch), and checks if ${project.base_branch} is behind its remote. Where both changed the same lines, ${combiner(combines?.name)} is asked to resolve it.`)}
          {isYours(task) ? <LaterMenu task={read.task} trigger={<button id="act-later" type="button" title="Put this aside: it leaves Needs you and comes back by itself. Nothing else about it changes." />} /> : null}
          {button("archive", "", archived ? "Unarchive" : "Archive", archived ? "Put this task back in its project's list in the side column" : "Take this task out of its project's list and out of Needs you. Nothing else changes: its work, branch and conversation stay, and a message to it brings it back.")}
          {button("unkeep", "", "Undo keeping", "Take this task's work back out of your folder")}
          {button("discard", "danger", "Discard", "Give this task up: its work copy is removed; its work stays in the project, on its branch.")}
        </>} />
    </FromTask></GoToMark>
  );
}


// The conversation, always in the main column: what the agent does now, what it waits on, and the reply box.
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

// A message sent while a turn runs waits in the line under the box: until the server has it there, it shows at the
// line's end, marked as being sent.
function withPendingQueue(view: View, pending: Pending[], events: Ev[]): View {
  const mine = pending.filter((p) => p.queue), last = lastSent(events, pending);
  if (!mine.length) return { ...view, last };
  return { ...view, last, queue: { ...view.queue, items: [...view.queue.items,
    ...mine.map((p, i) => ({ id: -1 - i, text: p.text, when: "sending…", label: `“${p.text}”`, sending: true }))] } };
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

function SessionPane({ hidden, v, st, events, blocks, early, place, doing, projectName, view, bridge, onStop, onFinish, now, pending, preparing, replies }: {
  hidden: boolean; v: any; st: any; events: Ev[]; blocks: Block[]; early?: { blocks: Block[]; more: boolean }; place?: Place & { n: number }; doing: ReturnType<typeof nowDoing>; projectName: string;
  view: View; bridge: Bridge; onStop: () => void; onFinish?: () => void; now: number; pending: Pending[]; preparing: string; replies: boolean;
}) {
  const { beside: inBeside } = useNav();
  const box = useRef<HTMLDivElement>(null);
  const asks = useRef<HTMLDivElement>(null);
  const atEnd = useRef(true);
  // Words of an answer that the person marks, to reply to them. Meanwhile nothing moves the conversation under them.
  const marked = useSelected(box, replies, (range) => wordsMarked(box.current!, range));
  const still = useRef(false);
  const toEnd = () => { const el = box.current; if (el && atEnd.current && !still.current) el.scrollTop = el.scrollHeight; };
  const task = v.task;
  const perms: any[] = v.permissions ?? [];
  const working = task.state === "working" && !perms.length;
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
  useLayoutEffect(() => { const el = box.current; if (el && pending.length) { el.scrollTop = el.scrollHeight; atEnd.current = true; } }, [pending.length]);
  useLayoutEffect(() => { if (!hidden && box.current) { box.current.scrollTop = box.current.scrollHeight; atEnd.current = true; } }, [hidden]);
  // A new request is brought into view: where the conversation has no scroll of its own (a phone), the cards are.
  const askKey = perms.map((p) => p.id).join(",");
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
  }, [place, blocks, early?.blocks]);
  // The task's own text, which is in no message yet, or in none of the person's (a workflow started the agent).
  const unstarted = !events.some((e) => STREAM_KINDS.has(e.kind)) || task.state === "new";
  const ownText = <div className="say prompt-preview" data-entry="0">{task.prompt ?? ""}</div>;
  const s = timeSpent(v, now).current;
  const who = agentName("author", task.speaker);
  const what = doing?.words === "check" ? "Workroom is running the project's check" : `${who} is ${doing?.words ?? "working"}`;
  // A tool call still running that began well after the turn did: its own time beside the turn's, so a long turn is
  // not read as the time one step took.
  const stepRun = doing?.since != null ? Math.max(0, Math.floor(now - doing.since)) : null;
  const stepS = stepRun !== null && s - stepRun >= 5 ? stepRun : null;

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
        {place?.entry === 0 && !unstarted ? <div className="chat-empty"><p>The task’s own text:</p>{ownText}</div> : null}
        </div>
        {unstarted ? <div className="chat-empty"><p>{v.chat && v.no_sandbox ? "The chat has not started. Start the agent, and it gets a scratch folder of its own. The sandbox is off, so it runs as you. It will be asked:"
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
          {ownText}</div> : null}
        {blocks.map((b) => <BlockView key={b.key} b={b} />)}
        {pending.map((p, i) => <PendingMsg key={p.key} p={p} preparing={i === pending.length - 1 ? preparing : ""} />)}
      </div>
      <ReplyTo task={task.id} found={marked} root={box} held={(on) => { still.current = on; }} />
      <div id="working" className="working" role="status" hidden={!working}>
        <span className="spin" aria-hidden="true" /><span className="w-what" title={what}>{what}</span>
        {stepS !== null && <span className="w-step mono" title="time on this step">{`this step ${spentWords(stepS)} ·`}</span>}
        <span className="w-time mono" title={stepS !== null ? "time worked this turn" : undefined}>{spentWords(s)}</span>
        <button id="working-stop" type="button" onClick={onStop}>Stop</button>
      </div>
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

export { stageOf };
