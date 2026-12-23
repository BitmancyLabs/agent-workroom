import { useEffect, useRef, useState } from "react";
import { EdgeLabelRenderer } from "@xyflow/react";
import { takenNow, wentSince, type Arrow, type Item, type Seen } from "../../lib/workflowItems";

export const still = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;

// The speed of a dot in pixels a second, and the shortest and longest time it takes along one arrow.
const SPEED = 170, SHORT = 0.9, LONG = 4;
const secondsFor = (long: number, haste = 1) => Math.min(LONG, Math.max(SHORT, long / SPEED)) / haste;
// The most ways of items drawn at one time: more would be read by nobody.
const MOST = 12;

/** A dot that goes along a path, once or again and again. Its time is set when it starts: changed on the way, as while a
 *  box is dragged, it would leap. */
function Dot({ d, long, once, onEnd }: { d: string; long: number; once?: boolean; onEnd?: () => void }) {
  const [seconds] = useState(() => secondsFor(long, once ? 1.6 : 1));
  return <span aria-hidden className={once ? "wf-dot wf-dot-item" : "wf-dot"} style={{ offsetPath: `path("${d}")`, animationDuration: `${seconds}s` }} onAnimationEnd={onEnd} />;
}

/** Work going along the arrows: a dot for each item as it moves from step to step; on the arrow by which an item that
 *  is being worked on came, for as long as it is; and on the arrows of the box or arrow a person points at or has picked
 *  (`lit`), to show which way they lead. `fresh`: the items were asked for since the graph was opened. The ones kept from an
 *  earlier visit are not what moves are counted from, or all that went on meanwhile would be shown now. Nothing moves for a person who asked their device for less motion. */
export function Flowing({ items, last, fresh, arrows, lit, paths }: { items: Item[] | undefined; last: number; fresh: boolean; arrows: Arrow[]; lit: string[]; paths: Record<string, { d: string; long: number }> }) {
  const [went, setWent] = useState<{ id: string; arrows: string[] }[]>([]);
  const seen = useRef<Seen | null>(null);
  const known = useRef(arrows);
  known.current = arrows;
  useEffect(() => {
    if (!items || !fresh) return;
    const next = wentSince(items, known.current, last, seen.current);
    seen.current = next.seen;
    if (next.went.length && !still() && document.visibilityState === "visible") setWent((was) => [...was, ...next.went].slice(-MOST));
  }, [items, last, fresh]);
  // Asked for less motion while one is on its way: it is hidden, and would never come to its end.
  useEffect(() => {
    const asked = window.matchMedia("(prefers-reduced-motion: reduce)"), clear = () => { if (asked.matches) setWent([]); };
    asked.addEventListener("change", clear);
    return () => asked.removeEventListener("change", clear);
  }, []);
  // Not where an item is still shown on its way: there its own dot goes first.
  const on = [...new Set([...lit, ...takenNow(items ?? [], arrows)])].filter((id) => !went.some((w) => w.arrows.includes(id)));
  // One arrow of an item's way done: the next, or the item is there.
  const step = (id: string) => setWent((was) => was.flatMap((w) => (w.id !== id ? [w] : w.arrows.length > 1 ? [{ ...w, arrows: w.arrows.slice(1) }] : [])));
  return (
    <EdgeLabelRenderer>
      <div className="wf-dots">
        {on.map((id) => paths[id]?.d && <Dot key={id} {...paths[id]} />)}
        {went.map((w) => (paths[w.arrows[0]]?.d
          ? <Dot key={`${w.id} ${w.arrows.length}`} {...paths[w.arrows[0]]} once onEnd={() => step(w.id)} />
          : <Gone key={`${w.id} ${w.arrows.length}`} onGone={() => step(w.id)} />))}
      </div>
    </EdgeLabelRenderer>
  );
}

/** An arrow taken out of the workflow while an item was still to be shown going along it: passed over. */
function Gone({ onGone }: { onGone: () => void }) {
  useEffect(onGone, []); // eslint-disable-line react-hooks/exhaustive-deps
  return null;
}
