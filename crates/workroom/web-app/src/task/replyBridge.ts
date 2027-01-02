// What the reply box of a task does when something is sent, queued or picked in it, and the messages on their way.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useMemo, useRef, type Dispatch, type SetStateAction } from "react";
import type { Bridge, View } from "../chat/Composer";
import { addBelow } from "../chat/drafts";
import { lastSent } from "../chat/lastMessage";
import { act, api } from "../lib/api";
import { openBeside } from "../lib/beside";
import type { useHere } from "../lib/here";
import { ONLY_MARKS, type Mark } from "../lib/marks";
import { withEvents } from "../lib/queries";
import { queryClient } from "../lib/query";
import { toast } from "../lib/toast";
import { pastTasks, reportOf, steersIn, withChoice } from "./chatView";
import type { Ev } from "./conversation";
import type { Action, Actions, Offers } from "./offers";
import { leaveAsk, moveAsk, moveTask } from "./RunsAs";
import type { Asking } from "./useTaskActions";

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

// A message sent while a turn runs waits in the line under the box: until the server has it there, it shows at the
// line's end, marked as being sent.
export function withPendingQueue(view: View, pending: Pending[], events: Ev[]): View {
  const mine = pending.filter((p) => p.queue), last = lastSent(events, pending);
  if (!mine.length) return { ...view, last };
  return { ...view, last, queue: { ...view.queue, items: [...view.queue.items,
    ...mine.map((p, i) => ({ id: -1 - i, text: p.text, when: "sending…", label: `“${p.text}”`, sending: true }))] } };
}

// The reply box keeps one bridge for its life; each call goes to what this render knows.
export function useBridge() {
  const latest = useRef<Bridge | null>(null);
  const bridge = useMemo<Bridge>(() => ({
    send: (t, a) => latest.current!.send(t, a), stop: () => latest.current!.stop(), queue: (q, a, b) => latest.current!.queue(q, a, b),
    config: (b, w) => latest.current!.config(b, w), agent: (w, n) => latest.current!.agent(w, n), accounts: () => latest.current!.accounts(), files: (q) => latest.current!.files(q), ours: (n) => latest.current!.ours(n),
    tasks: (q) => latest.current!.tasks(q), summary: (n) => latest.current!.summary(n),
    usable: (n) => latest.current!.usable(n), toast: (t, b) => latest.current!.toast(t, b), aside: (t) => latest.current!.aside(t),
  }), []);
  return { bridge, latest };
}

// The reply box: the page's own commands are the task's buttons.
const SLASH: Record<string, Action> = { finish: "merge", update: "update", stop: "stop", start: "start" };

type Sending = { id: number; v: any; st: any; here: ReturnType<typeof useHere>; events: Ev[]; offers: Offers; actions: Actions; asking: Asking; go: (where: string) => void;
  setPending: Dispatch<SetStateAction<Pending[]>>; setPreparing: (words: string) => void };
export function bridgeOf({ id, v, st, here, events, offers: { show, running }, actions, asking: { taskAct, confirm }, go, setPending, setPreparing }: Sending): Bridge {
  const { task } = v;
  const ours = (name: string) => {
    const key = SLASH[name];
    if (!key || !show[key]) { toast(`/${name} cannot be used now.`, true); return false; }
    void actions[key](); return true;
  };
  return {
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
    async aside(text) {
      const r: any = await api("GET", `/api/tasks/${id}/sides`).catch(() => null);
      openBeside(`side/${id}`);
      if (!r || r.why_not) return false;
      if (text.trim()) addBelow(-id, text);
      return true;
    },
  };
}
