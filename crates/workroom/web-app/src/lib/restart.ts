// A restart of Workroom asked for on the page (`/api/restart`). It waits for running work to end, so most of the time
// the answer is only that it is planned, and the line under the top bar (shell/Restarting.tsx) says for what. Where it
// happens right after the answer, the page waits here for the new start and loads again.
import { api } from "./api";
import { openNow } from "./call";

// `cuts`: how often in a row a restart cut its turn before. `longer`: the restart waits longer for it, for that reason.
export type AtWork = { task: number; title: string; what: "turn" | "check" | "workflow"; since: number; asks: boolean; cuts: number; longer: boolean };
// `closing`: no new turn starts any more. Before that part new turns start as usual, until `closes` at the latest.
export type Waiting = { since: number; until: number; closing: boolean; closes: number; update: boolean; port: number; at_work: AtWork[] };
export type Restart = { run: string; waiting: Waiting | null; failed: string };

export const timesWords = (n: number) => (n === 1 ? "once" : n === 2 ? "twice" : `${n} times`);

/** What holds the restart up in one task, beside its title. */
export const workWords = (w: AtWork) => (w.what === "check" ? "its check runs" : w.what === "workflow" ? "its workflow runs"
  : w.asks ? "waits for your answer" : "its agent works") + (w.cuts ? `; cut ${timesWords(w.cuts)} before` : "");

/** The tasks the line under the top bar names: before the closing part, those that make the restart wait longer. */
export const waitedFor = (w: Waiting) => (w.closing ? w.at_work : w.at_work.filter((x) => x.longer));

/** What a restart that waits means for one task that it would cut; "" for any other. `at` writes a time. */
export function mayBeCut(w: Waiting | null | undefined, task: number, at: (ts: number) => string): string {
  const own = w?.at_work.find((x) => x.task === task);
  if (!w || !own) return "";
  const cut = own.cuts ? ` It was cut ${timesWords(own.cuts)} before${own.longer ? ", so Workroom waits longer for it" : ""}.` : "";
  return `Workroom is about to restart. If this still runs at ${at(w.until)} it is cut, and goes on by itself after the restart.${cut}`;
}

/** The page's address after the restart, when it is not this one. */
export function movedTo(port: number | undefined, here: { href: string; port: string; protocol: string } = location): string | null {
  if (!port || String(port) === (here.port || (here.protocol === "https:" ? "443" : "80"))) return null;
  const next = new URL(here.href);
  next.port = String(port);
  return next.href;
}

/** Asks for a restart: `now` does not wait for running work. "planned": it waits. Otherwise this ends with the page
 *  loading again, or "gone" when the new start did not answer. */
export async function restartWorkroom(now = false): Promise<"planned" | "gone" | "loading"> {
  const r = await api<{ restarting: boolean; port: number; restart: Restart }>("POST", "/api/restart", now ? { now: true } : {});
  if (!r.restarting) return "planned";
  const next = movedTo(r.port);
  if (next) { setTimeout(() => (location.href = next), 4000); return "loading"; }
  for (let i = 0; i < 120; i++) {
    await new Promise((ok) => setTimeout(ok, 500));
    // The run before may still answer: only another one is the new start. One that asks for the page password is it too.
    const up = await fetch("/api/restart", { headers: { "workroom-org": openNow() } }).then(async (x) => x.status === 401 || (x.ok && (await x.json()).run !== r.restart.run)).catch(() => false);
    if (up) { location.reload(); return "loading"; }
  }
  return "gone";
}
export const GONE_WORDS = "Workroom did not come back. Look where it runs (its terminal or its service).";
