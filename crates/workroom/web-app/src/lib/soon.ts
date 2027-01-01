// "Read it again soon": what the page does after a live event, an action or a change of the state, written once. Many
// calls in a row run the read once: `debounce` waits until they stop for `ms`, but no longer than LONGEST_WAIT;
// `throttle` runs it at most once every `ms`, the first after `min` (default `ms`) once things were quiet.
// For events one read is under way at a time: what happens meanwhile is read once, after its answer and a rest about as
// long as the read took, so a busy server is not asked faster than it answers. What a person did, and a lost connection,
// read at once (`now`), whatever is under way.
import { useEffect, useMemo, useRef } from "react";
import type { Query, QueryKey } from "@tanstack/react-query";
import { live, type LiveEvent } from "../live";
import { queryClient } from "./query";

type Pace = { ms: number; mode: "debounce" | "throttle"; min?: number };
export type Later<T = unknown> = { soon: () => void; now: () => Promise<T>; cancel: () => void };

const LONGEST_WAIT = 1000; // events that never stop put a read off for no longer
const LONGEST_REST = 5000; // after a slow read
const NO_ANSWER = 30_000; // a read with no answer for this long holds up no later one

/** `others`: the reads of the same thing under way that were not begun here (a view that opened, an action), if any. */
export function later<T>(run: () => T | Promise<T>, { ms, mode, min = ms }: Pace, others: () => Promise<unknown> | null = () => null): Later<T> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let next: Promise<T> | undefined;
  const underWay = new Set<Promise<unknown>>();
  let wanted = false, hung = false; // something happened during a read; the last one was given up
  let begun = -Infinity, restUntil = -Infinity, since: number | undefined; // since: the first event no read was begun for
  const follow = (read: Promise<unknown>) => {
    const from = performance.now();
    const over = (noAnswer: boolean) => {
      clearTimeout(limit);
      if (!underWay.delete(read)) return;
      hung = noAnswer;
      const now = performance.now();
      restUntil = Math.max(restUntil, now + Math.min(now - from, LONGEST_REST));
      if (wanted && !underWay.size) { wanted = false; plan(); }
    };
    const limit = setTimeout(() => over(true), NO_ANSWER);
    underWay.add(read);
    read.then(() => over(false), () => over(false));
  };
  // What happened during a read stays wanted: a view opened before the answer joins that read, and would show it as new.
  const cancel = () => { clearTimeout(timer); timer = since = undefined; };
  const read = () => {
    cancel();
    wanted = hung = false; begun = performance.now();
    const answer = (async () => run())();
    follow(answer);
    return answer;
  };
  /** Whether a read is under way; then what just happened is read after it. */
  const waits = () => {
    const other = underWay.size || hung ? null : others();
    if (other) follow(other);
    return underWay.size > 0 && (wanted = true);
  };
  const plan = () => {
    if (timer && mode === "throttle") return;
    clearTimeout(timer);
    const now = performance.now();
    since ??= now;
    const at = mode === "debounce" ? Math.min(now + ms, since + LONGEST_WAIT) : Math.max(now + min, begun + ms);
    timer = setTimeout(() => { timer = undefined; if (!waits()) read().catch(() => {}); }, Math.max(at, restUntil) - now);
  };
  return {
    soon() { if (!waits()) plan(); },
    // Begun in a moment, not in this one: whoever else asks until then shares it, and it began after both.
    now() { return next ??= new Promise((done) => setTimeout(() => { next = undefined; done(read()); }, 0)); },
    cancel,
  };
}

/** The reads of these parts of the page that are under way, whoever began them; null when there are none. */
export const readsOf = (keys: QueryKey[]) => () => {
  const reads = keys.flatMap((queryKey) => queryClient.getQueryCache().findAll({ queryKey, fetchStatus: "fetching" }));
  return reads.length ? Promise.allSettled(reads.map((q) => q.promise)) : null;
};
export const laterReread = (keys: QueryKey[], pace: Pace) => later(reread(keys), pace, readsOf(keys));

/** The parts whose first read is under way and that are read once more after it, however often they change meanwhile. */
const readAfter = new WeakSet<Query>();

/** Marks these parts of the page out of date, so each is read again where it is shown. A part that is being read for the
 *  first time is not asked for anew by that: the answer under way may be from before the change, and nothing would ever
 *  say so. It is read once more when that answer is there. */
export const reread = (keys: QueryKey[]) => () => Promise.all(keys.map(async (queryKey) => {
  const first = queryClient.getQueryCache().findAll({ queryKey, predicate: (q) => q.state.data === undefined && q.state.fetchStatus !== "idle" && !readAfter.has(q) });
  for (const q of first) readAfter.add(q);
  await queryClient.invalidateQueries({ queryKey });
  if (!first.length) return;
  for (const q of first) readAfter.delete(q);
  await queryClient.invalidateQueries({ queryKey, predicate: (q) => first.includes(q) });
}));

/** A live event that `match`es reads `keys` again at the pace given; a lost connection reads them at once. Returns the
 *  way to stop. */
export function listenReread(keys: QueryKey[], match: (e: LiveEvent) => boolean, pace: Pace): () => void {
  const r = laterReread(keys, pace);
  const off = live.listen({ event: (e) => { if (match(e)) r.soon(); }, gap: () => r.now() });
  return () => { off(); r.cancel(); };
}

/** Reads again what the page has kept of `keys` from before: nothing listened while no part of the page showed it, and
 *  the page keeps what it read for as long as nobody says it is out of date. What is being read for the first time now is left alone. */
export const rereadKept = (keys: QueryKey[]) => {
  for (const queryKey of keys) {
    void queryClient.invalidateQueries({ queryKey, predicate: (q) => q.state.data !== undefined && q.state.fetchStatus === "idle" });
  }
};

/** As this part of the page opens, an answer under way for `key` was asked for by another part and may be from before the
 *  last change: joining it is not enough, so it is read once more. To be called after the hook that reads `key`: only
 *  what a part of the page already watches is read again. */
export function useReadAnew(key: QueryKey) {
  const k = JSON.stringify(key);
  const underWay = useMemo(() => queryClient.getQueryState(JSON.parse(k) as QueryKey)?.fetchStatus === "fetching", [k]);
  useEffect(() => { if (underWay) void reread([JSON.parse(k) as QueryKey])(); }, [k, underWay]);
}

/** listenReread for as long as the part of the page that calls it is shown (and `on`), and once as it is shown, for what
 *  changed while it was not. */
export function useLiveReread(keys: QueryKey[], match: (e: LiveEvent) => boolean, pace: Pace, on = true) {
  const matching = useRef(match);
  matching.current = match;
  const k = JSON.stringify(keys);
  const { ms, mode, min } = pace;
  useEffect(() => {
    if (!on) return;
    rereadKept(JSON.parse(k) as QueryKey[]);
    return listenReread(JSON.parse(k) as QueryKey[], (e) => matching.current(e), { ms, mode, min });
  }, [k, on, ms, mode, min]);
}
