// A restart of Workroom asked for on the page (`/api/restart`). It waits for running checks and other long commands to
// end, not for turns. While it waits the answer is only that it is planned, and the line under the top bar
// (shell/Restarting.tsx) says for what. Where it happens right after the answer, the page waits here for the new start
// and loads again.
import { api } from "./api";
import { openNow } from "./call";

// `cuts`: how often in a row a restart cut its turn before. `runs`: the command of its that takes long and runs now, in
// words ("The project's check"), or "". `waited`: the restart waits for it. It does for such a command and for
// Workroom's own work between two things, not for a turn. `again`: false for a workflow's command that its
// step does not let run again after a restart that cut it. `cut_before`: an earlier restart cut a command of this kind of the
// task, so this one waits for it past its usual time (`until` of the restart says until when).
export type AtWork = { task: number; title: string; what: "turn" | "check" | "quick" | "workflow"; since: number; asks: boolean; cuts: number; runs: string; waited: boolean; again?: boolean; cut_before?: boolean };
// `usual`: when it restarts unless it waits longer for a command with `cut_before`; `until` is then the later time.
// `turns_unread`: Workroom could not read which turns run, so `at_work` may lack some and no number of them is said.
export type Waiting = { since: number; until: number; usual?: number; update: boolean; port: number; at_work: AtWork[]; turns_unread?: boolean };
export type Restart = { run: string; waiting: Waiting | null; failed: string };

/** Why the restart waits longer than usual for a command. */
export const CUT_BEFORE = "an earlier restart ended one like it, so this one waits longer for it";

export const timesWords = (n: number) => (n === 1 ? "once" : n === 2 ? "twice" : `${n} times`);

/** What goes on in one task that a restart would cut, beside its title. */
export const workWords = (w: AtWork) => (w.runs ? `${w.runs.charAt(0).toLowerCase()}${w.runs.slice(1)} runs`
  : w.what === "check" ? (w.waited ? "its check runs" : "its check stands in line") : w.what === "quick" ? (w.waited ? "its quick check runs" : "its quick check stands in line") : w.what === "workflow" ? "its workflow runs"
  : w.asks ? "waits for your answer" : w.waited ? "Workroom is at work on it" : "its agent works") + (w.waited && w.cut_before ? `: ${CUT_BEFORE}` : "") + (w.cuts ? `; cut ${timesWords(w.cuts)} before` : "");

/** What becomes of a workflow's command that the restart cuts, where its step does not let it run again. */
export const NOT_AGAIN = "A workflow's command that still runs when Workroom restarts is cut and is not run again by itself: its task says so, and waits for you.";
/** The same, of several tasks at once. */
export const NOT_ALL_AGAIN = "A workflow's command that its step does not call safe to run again is not run again by itself: its task says so, and waits for you.";

/** The tasks the restart waits for, which the line under the top bar names. */
export const waitedFor = (w: Waiting) => w.at_work.filter((x) => x.waited);

/** What a restart that waits means for one task that it would cut; "" for any other. `at` writes a time. */
export function mayBeCut(w: Waiting | null | undefined, task: number, at: (ts: number) => string): string {
  const own = w?.at_work.find((x) => x.task === task);
  if (!w || !own) return "";
  const cut = own.cuts ? ` It was cut ${timesWords(own.cuts)} before.` : "";
  if (own.waited && own.again === false) return `Workroom is about to restart, and waits until ${at(!own.cut_before && w.usual && w.usual < w.until ? w.usual : w.until)} at the latest for the workflow's command here. ${NOT_AGAIN}${cut}`;
  if (own.waited && own.cut_before) return `Workroom is about to restart. An earlier restart ended a command like the one that runs here now, so this one waits longer for it: until ${at(w.until)} at the latest. What still runs then is cut, and the task goes on by itself after the restart.${cut}`;
  // It waits longer, but not for this command, which is waited for until the usual time (true past that time too).
  if (own.waited && own.again !== false && w.usual && w.usual < w.until) return `Workroom is about to restart. It waits for what runs here now until ${at(w.usual)}. Past that time it waits only for a command like one that an earlier restart ended, or for what follows that command's end: it restarts at ${at(w.until)} at the latest. What still runs here then is cut, and the task goes on by itself after the restart.${cut}`;
  if (own.waited) return `Workroom is about to restart, and waits until ${at(w.until)} at the latest for what runs here now. What still runs then is cut, and the task goes on by itself after the restart.${cut}`;
  return `Workroom is about to restart, at ${at(w.until)} at the latest. It waits for commands that run, not for turns: what still runs here then is cut, and goes on by itself after the restart.${cut}`;
}

/** The page's address after the restart, when it is not this one. */
export function movedTo(port: number | undefined, here: { href: string; port: string; protocol: string } = location): string | null {
  if (!port || String(port) === (here.port || (here.protocol === "https:" ? "443" : "80"))) return null;
  const next = new URL(here.href);
  next.port = String(port);
  return next.href;
}

/** Asks for a restart: `now` does not wait for anything that runs. "planned": it waits. Otherwise this ends with the page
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
