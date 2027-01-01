// One task: its head and its conversation, and the panel beside them (over them on a narrow window or a phone) with
// the Overview / Changes / Record / Messages tabs. It reads the task from /api/tasks/:id and follows it on the live connection.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useContext, useEffect, useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { logAction } from "@/components/workbench/log";
import { useNarrow } from "@/hooks/use-narrow";
import { api } from "../lib/api";
import { useAppState } from "../lib/appState";
import { attemptOf, isOpenAttempt } from "../lib/attempts";
import { CHAT_WORDS } from "../lib/chats";
import { useHere } from "../lib/here";
import { GoToMark, type Mark } from "../lib/marks";
import { asItStands } from "../lib/move";
import { openPlace, type Tab, type Want } from "../lib/openTask";
import { queryClient } from "../lib/query";
import { InSight, useNav } from "../lib/route";
import { useNow } from "../lib/time";
import { chatView } from "./chatView";
import { Details } from "./Details";
import { countOfWork, filesOfWork } from "./Diff";
import { MessagesPane, useMessages } from "./Messages";
import { offersOf } from "./offers";
import { RecordPane } from "./RecordPane";
import { bridgeOf, stillPending, useBridge, withPendingQueue, type Pending } from "./replyBridge";
import { ReviewPane } from "./Review";
import { agentMenu } from "./RunsAs";
import { SessionPane } from "./SessionPane";
import { FromTask } from "./startFrom";
import { TaskHead, TaskLines } from "./TaskHead";
import { MainButtons, MoreButtons, TabBar } from "./TaskPanel";
import { useConversation } from "./useConversation";
import { useDetails, useDetailsFrame } from "./useDetails";
import { useTask } from "./useTask";
import { actionsOf, useAsking } from "./useTaskActions";

// The diff of the task's branch, read again when the branch moves.
function useDiff(id: number, head: string | undefined, on: boolean) {
  return useQuery({ queryKey: ["diff", id, head ?? ""], queryFn: () => api("GET", `/api/tasks/${id}/diff`), enabled: on });
}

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
  const details = useDetails(frame), { setInfo, detailsShown } = details;
  useEffect(() => { if (want) setTab(want.tab); if (want?.place) setInfo(false); }, [want?.n]);
  // "Before you start" was accepted, or asks again: what the task waits for is another thing, and no event says so.
  useEffect(() => { void queryClient.invalidateQueries({ queryKey: ["task", id] }); }, [id, st?.consent_needed]);
  // A quick chat has no Messages tab: asked for it, the conversation shows.
  useEffect(() => { if (v?.chat && tab === "messages") setTab("session"); }, [v?.chat, tab]);
  const inSight = useContext(InSight);
  const phone = useNarrow(null);
  const [looked, setLooked] = useState<string | null>(null);
  // The lines of a mark that were asked for under Changes, until they are shown.
  const [toLines, setToLines] = useState<Mark | null>(null);
  const task = v?.task;
  const diff = useDiff(id, task?.head_sha, !!task);
  const files = useMemo(() => (diff.data ? filesOfWork(diff.data) : []), [diff.data]);
  const { roles, blocks, asked, early, doing } = useConversation({ id, v, st, events, want, now });
  // Messages between agents: a quick chat's agent is given none. The count shows on the tab, a held one in the head too.
  const box = useMessages(id, !!task && !v?.chat).data;
  const detailsKeys = useDetailsFrame(frame, tab, details);
  const { bridge, latest } = useBridge();
  const asking = useAsking(id, v);

  if (!v) return <div className="task-main"><div className="dim small">{error ? `The task could not be read: ${error.message}` : ""}</div></div>;
  const offers = offersOf({ id, v, st, changed: diff.data ? countOfWork(diff.data) : undefined, detailsShown, tab });
  const { chat, show, line, place } = offers;
  const actions = actionsOf({ id, v, st, offers, looked, roles, events, go }, asking);
  // Where a mark's words stand: in the conversation, or in the file under Changes.
  const goToMark = (mark: Mark) => {
    logAction("mark.go", { kind: mark.at.kind });
    if (mark.at.kind === "answer") return openPlace(id, { entry: mark.at.entry, words: mark.words }, go);
    setToLines(mark);
    setTab("changes");
    details.openDetails();
  };
  // The details say the same place in either line as the head and the line under it, also before this task is read again.
  const seen = { ...v, task: { ...task, line, finish_line: place } };
  const projectName = chat ? CHAT_WORDS : st?.projects?.find((p: any) => p.id === task.project_id)?.name ?? v.project.name;
  latest.current = bridgeOf({ id, v, st, here, events, offers, actions, asking, go, setPending, setPreparing });

  // Marked words and lines can be replied to where a message can be sent.
  const reply = chatView(st, v, textBack, agentMenu(v.chat ? here?.st ?? st : st, v)), takesReply = !reply.disabled && !isOpenAttempt(task);
  const onWay = stillPending(pending, events, v.queued ?? []);
  const panes = (<>
    {tab === "changes" ? <ReviewPane id={id} v={v} diff={diff.data} diffError={diff.error as Error | null} files={files} setLooked={setLooked}
      show={show} words={offers.words} actions={actions} looked={looked} cut={!!offers.cut} replies={takesReply} toLines={toLines} onWent={() => setToLines(null)} /> : <section id="pane-changes" className="review-screen" hidden />}
    {tab === "record" ? <RecordPane id={id} /> : <section id="pane-record" hidden />}
    {tab === "messages" && !chat ? <MessagesPane id={id} /> : <section id="pane-messages" hidden />}
  </>);
  return (
    <GoToMark value={goToMark}><FromTask value={chat || attemptOf(task) || task.also?.length ? null : id}>
      {asking.confirmDialog}
      {asking.finishDialog}
      {asking.keepDialog}
      <div className="task-main">
        <TaskHead v={v} offers={offers} actions={actions} projectName={projectName} heldN={box?.held ?? 0} phone={phone}
          details={{ shown: detailsShown, keys: detailsKeys, toggle: details.toggleDetails }} onHeld={() => setTab("messages")} />
        <TaskLines id={id} v={v} asRead={read.task} st={st} diff={diff.data} offers={offers} actions={actions} projectName={projectName} phone={phone} />
        <SessionPane hidden={false} v={v} st={st} events={events} blocks={blocks} early={early} place={asked} doing={doing} projectName={projectName}
          replies={takesReply} view={withPendingQueue(reply, onWay, events)} bridge={bridge} pending={onWay.filter((p) => !p.queue)} preparing={preparing}
          onStop={() => void actions.stop()} onFinish={show.merge ? () => void actions.merge() : undefined} now={now} />
      </div>
      <Details v={seen} st={st} now={now} files={files} diffPending={diff.isPending} fileCount={countOfWork(diff.data)} onClose={() => setInfo(false)}
        shown={detailsShown && inSight} tabs={<TabBar tab={tab} setTab={setTab} chat={chat} diff={diff.data} box={box} />} pane={tab !== "session" ? panes : undefined}
        onReview={() => { setInfo(false); setTab("changes"); }}
        primary={<MainButtons offers={offers} actions={actions} />}
        more={<MoreButtons task={task} asRead={read.task} offers={offers} actions={actions} />} />
    </FromTask></GoToMark>
  );
}

export { stageOf } from "../lib/words";
