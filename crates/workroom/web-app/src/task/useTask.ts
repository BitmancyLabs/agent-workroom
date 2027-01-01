// What a task's page reads of its task: the task as the server has it, and its events as they come.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import type { View } from "../chat/Composer";
import { live, type LiveEvent } from "../live";
import { namesTask, readTask } from "../lib/queries";
import { queryClient } from "../lib/query";
import { later, reread } from "../lib/soon";
import { awaited } from "../lib/workflows";
import { STREAM_KINDS, type Ev } from "./conversation";

// A note that a quick check began or ended: not that one waits, or was dropped or ended by a restart, while another runs.
const quickRan = (e: { kind: string; data?: any }) => e.kind === "note" && !!e.data?.check_quick && !["waiting", "room", "dropped", "cut"].includes(e.data.check_quick);

/** The task is asked for again: something was done whose end no event says. */
export const readAgain = (id: number) => void queryClient.invalidateQueries({ queryKey: ["task", id] });

// The task, and every event of it the page has seen: what /api/tasks/:id said, and what came live since.
export function useTask(id: number) {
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
