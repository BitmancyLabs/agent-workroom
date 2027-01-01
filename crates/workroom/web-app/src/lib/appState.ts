import { useEffect, useSyncExternalStore } from "react";
import { useQuery } from "@tanstack/react-query";
import { api, at, EVERY, openNow } from "./call";
import { getConsent, loadConsent } from "./consent";
import { newest } from "./newest";
import { queryClient } from "./query";
import { later } from "./soon";

// /api/state: the projects, the tasks, the agent and its rules. Read when the page opens, again soon after each live
// event that changes it, and again after each action the person takes. It is the open organization's: of the others it
// has only what counts (`elsewhere` on a row; the server's api/apart.rs says which fields).
type AppState = any; // eslint-disable-line @typescript-eslint/no-explicit-any
let state: AppState = null;
const fns = new Set<() => void>();
export function setAppState(st: AppState) { state = st; for (const fn of fns) fn(); }
export const getAppState = () => state;
export function useAppState(): AppState {
  return useSyncExternalStore((fn) => { fns.add(fn); return () => fns.delete(fn); }, () => state);
}
// Two reads overlap often (after a restart, the one for the connection that came back and the one for the next event).
const reads = newest();
// Another organization that is being opened: every read is of it from then on, and the first that comes opens it.
let going: { org: string; arrive: () => void; left: () => void } | null = null;
/** Reads the state of another organization. `open` is called as it comes, right before it is shown: the page has the old
 *  organization with its things until then, and never one with the other's. Whether it was opened: not when a third one
 *  was asked for meanwhile, or the person stays. */
export function goToState(org: string, open: () => void): Promise<boolean> {
  return new Promise((done, failed) => {
    leave();
    const mine = going = { org, arrive: () => { going = null; open(); done(true); }, left: () => done(false) };
    loadState().catch((e) => { failed(e); if (going === mine) stay(); });
  });
}
const leave = () => { going?.left(); going = null; };
/** The person stays where they are after all, or the other one could not be read. What was read meanwhile was the other
 *  one's, so this one is read again. */
export const stay = () => { if (going) { leave(); void loadState().catch(() => {}); } };
/** Whether another organization is being opened. */
export const isGoing = () => going !== null;
async function readState(): Promise<AppState> {
  const to = going, org = to?.org ?? openNow();
  const show = (st: AppState) => { if (to && to === going) to.arrive(); if (org === openNow()) setAppState(st); };
  if (!await reads.read(() => api("GET", at(org, "/api/state")), show)) return state;
  const st = state;
  // "Before you start" asks again after a change made anywhere (an account added, a setting, the terminal), or was read
  // in another tab: the banner follows at once, without a reload. The dialog itself opens when an agent is to start.
  const c = getConsent();
  if (c && typeof st?.consent_needed === "boolean" && st.consent_needed === !!c.accepted) loadConsent(false).catch(() => {});
  return st;
}
/** `reloadSoon` is for live events: several in a row ask for the state once, and one read at a time. `loadState` is for
 *  what the person did, and a lost connection: a read begun after the call, whatever is under way. */
export const { soon: reloadSoon, now: loadState } = later(readState, { ms: 120, mode: "debounce" });

const ALL = ["state-of-all"];
/** The state with every organization's things, for a page that shows them all because the person asked for it; read with
 *  each reading of the page's own. Undefined until it is there. */
export function useStateOfAll(on: boolean): AppState {
  const st = useAppState();
  useEffect(() => { if (on) void queryClient.invalidateQueries({ queryKey: ALL }); }, [on, st]);
  return useQuery<AppState>({ queryKey: ALL, queryFn: () => api("GET", at(EVERY, "/api/state")), enabled: on, gcTime: 0 }).data;
}
