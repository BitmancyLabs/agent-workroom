// The next one that needs the person: what waits on them in the open organization, the oldest first, in any project. It
// is what Needs you counts (`needsCount` in here.ts), each opened where it can be answered.
/* eslint-disable @typescript-eslint/no-explicit-any */
import type { Here } from "./here";
import { openTask, type Tab } from "./openTask";
import { go } from "./route";
import { toast, whereNow } from "./toast";
import { waitsOnYou } from "./words";

type Waits = { where: string; since: number; task?: number; tab?: Tab };
/** What waits, the oldest first; a place that two things wait in is there once. */
export function whatWaits(st: any): Waits[] {
  const at = (task: number, since: number, tab?: Tab): Waits => ({ where: `task-${task}`, since: since ?? 0, task, tab });
  const all = [
    ...(st.tasks ?? []).filter(waitsOnYou).map((t: any) => at(t.id, t.state_ts)),
    ...(st.held_messages ?? []).map((m: any) => at(m.to_task, m.created_ts, "messages")),
    ...(st.shares ?? []).map((s: any) => at(s.task_id, s.ts)),
  // The times are whole seconds: of two in one second, the older task first.
  ].sort((a, b) => a.since - b.since || a.task! - b.task!);
  // Nobody is held up by a suggested task or note, so these come last. They are answered on Needs you, and only there.
  if (st.proposals?.length || st.suggestions?.length) all.push({ where: "needs", since: 0 });
  return all.filter((x, i) => all.findIndex((y) => y.where === x.where) === i);
}

/** Opens the one after the place that is open now, or the oldest; in the conversation's place, never beside it. */
export function openNext(here: Here | null) {
  if (!here) return;
  const all = whatWaits(here.st), now = all.findIndex((x) => x.where === whereNow());
  const next = all[(now + 1) % all.length];
  if (!next || next === all[now]) {
    const others = here.waitingElsewhere ? ` ${here.waitingElsewhere} in other organizations.` : "";
    toast(`${next ? "Nothing else waits on you." : "Nothing waits on you."}${others}`);
  } else if (next.task === undefined) go(next.where);
  else openTask(next.task, next.tab);
}
