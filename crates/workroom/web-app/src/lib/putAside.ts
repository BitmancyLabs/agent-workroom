// Putting aside until later what a task waits for (engine/later.rs): the times that are offered, and the two calls. The
// moment is worked out here, by this browser's calendar and clock; the server keeps the moment, so "tomorrow at 8:00" stays
// what was shown, also over a change between summer and winter time and on another device.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { logAction } from "@/components/workbench/log";
import { act, api } from "./api";
import { moveOf } from "./move";
import { dayWords, restEnds } from "./time";
import { toast } from "./toast";

/** One time that is offered: its words, and the moment in seconds. */
export type Later = { id: string; words: string; at: number };
/** The hour a morning begins. */
const MORNING = 8;
/** A day so many days from now, at that hour, by this browser's calendar. */
function morning(now: Date, days: number): number {
  return new Date(now.getFullYear(), now.getMonth(), now.getDate() + days, MORNING).getTime() / 1000;
}
/** The times to choose from, each once and none that is over; none after `goesOn`, when the task goes on by itself. */
export function laterTimes(now = new Date(), goesOn?: number): Later[] {
  const all: Later[] = [
    { id: "hours", words: "In 3 hours", at: Math.floor(now.getTime() / 1000) + 3 * 3600 },
    { id: "tomorrow", words: "Tomorrow morning", at: morning(now, 1) },
    { id: "week", words: "Next week", at: morning(now, ((8 - now.getDay()) % 7) || 7) },
  ];
  return all.filter((t, i) => t.at * 1000 > now.getTime() && (!goesOn || t.at < goesOn) && all.findIndex((x) => x.at === t.at) === i);
}
/** The moment a date field and a time field name ("2026-12-29", "08:00"), by this browser's clock; none while they name no day. */
export function momentOf(day: string, time: string): number | null {
  const at = new Date(`${day}T${time}`).getTime();
  return Number.isNaN(at) ? null : at / 1000;
}
const two = (n: number) => String(n).padStart(2, "0");
/** A moment as those two fields write it. */
export function fieldsOf(at: number): { day: string; time: string } {
  const d = new Date(at * 1000);
  return { day: `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`, time: `${two(d.getHours())}:${two(d.getMinutes())}` };
}

/** Until when a task is put aside, to follow "Put aside"; `until` 0 is no time. */
export const untilWords = (until: number) => (until ? `until ${restEnds(until)}` : "until something happens");
export const asideWords = (t: any) => `put aside ${untilWords(moveOf(t).later?.until ?? 0)}`;
/** What a card says that is back at its time; nothing for any other. */
export function backWords(t: any): string {
  const at = moveOf(t).put_aside;
  if (!at) return "";
  const days = dayWords(at);
  const day = !/ago$/.test(days) ? days : parseInt(days) < 7 ? `on ${new Date(at * 1000).toLocaleDateString([], { weekday: "long" })}`
    : `on ${new Date(at * 1000).toLocaleDateString([], { month: "short", day: "numeric" })}`;
  return `You put this aside ${day === "today" ? "earlier today" : day}`;
}

/** Put it aside until `at` (seconds), or with none until something happens. `shown`: what waited on it when the person
 *  looked; with something newer the server refuses. Undo is offered. */
export async function putAside(id: number, shown: string[] | undefined, at?: number): Promise<void> {
  logAction("task.later", { id });
  const done: any = await act(() => api("POST", `/api/tasks/${id}/later`, { waits_for: shown, ...(at ? { until: at } : {}) }));
  if (done) toast(`Put aside ${untilWords(done.later.until)}. Nothing else about it changes.`, false, { label: "Undo", run: () => void bringBack(id) });
}
export async function bringBack(id: number): Promise<void> {
  logAction("task.later_over", { id });
  await act(() => api("POST", `/api/tasks/${id}/later`, { later: false }), "It is back in Needs you.");
}
