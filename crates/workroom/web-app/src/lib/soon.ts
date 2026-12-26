// "Read it again soon": what the page does after a live event, an action or a change of the state, written once. Many
// calls in a row run the read once: `debounce` waits until they stop for `ms`; `throttle` runs it at most once every
// `ms`, the first after `min` (default `ms`) once things were quiet. A lost connection reads again at once (`now`).
import { useEffect, useMemo, useRef } from "react";
import type { Query, QueryKey } from "@tanstack/react-query";
import { live, type LiveEvent } from "../live";
import { queryClient } from "./query";

type Pace = { ms: number; mode: "debounce" | "throttle"; min?: number };
export type Later = { soon: () => void; now: () => Promise<void>; cancel: () => void };

export function later(run: () => unknown, { ms, mode, min = ms }: Pace): Later {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let last = 0;
  const fire = () => { timer = undefined; last = Date.now(); void run(); };
  return {
    soon() {
      if (mode === "debounce") { clearTimeout(timer); timer = setTimeout(fire, ms); return; }
      if (timer) return;
      timer = setTimeout(fire, Math.max(min, ms - (Date.now() - last)));
    },
    async now() { clearTimeout(timer); timer = undefined; last = Date.now(); await run(); },
    cancel() { clearTimeout(timer); timer = undefined; },
  };
}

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
  const r = later(reread(keys), pace);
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
