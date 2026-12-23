// Which arrows of a workflow's graph an item went along, worked out from its moves (GET .../workflows/ID/items).
// Nothing here draws (pages/workflows/Flowing.tsx does), so tests/web-lib.mjs judges it in Node.
export type Move = { n: number; from: string; to: string; word?: string | null };
export type Item = { id: number; project: number; title: string; step: string; working: boolean; moves: Move[] };
export type Arrow = { id: string; from: string; to: string; kind: string; text: string };

/** The arrows of one move, in the order the item went along them. None for a move by hand to a step no arrow leads to.
 *  An item that had come to a step as often as it may went on at once along that step's arrow for it: two arrows. */
export function arrowsOf(m: Move, arrows: Arrow[]): string[] {
  const own = arrows.filter((a) => a.from === m.from && a.to === m.to);
  const by = m.word ? arrows.find((a) => a.from === m.from && a.kind === "outcome" && a.text === m.word) : undefined;
  if (by?.to === m.to) return [by.id];
  const on = by && arrows.find((a) => a.from === by.to && a.to === m.to && a.kind === "on_cap");
  if (by && on) return [by.id, on.id];
  // With no word (a person moved it, or an action did), an arrow that has none either, or else the first that leads there.
  const way = own.find((a) => a.kind !== "outcome") ?? own[0];
  return way ? [way.id] : [];
}

/** The arrows that items being worked on now came along to the step they are in. */
export function takenNow(items: Item[], arrows: Arrow[]): string[] {
  return [...new Set(items.flatMap((i) => {
    const last = i.moves[i.moves.length - 1];
    return i.working && last?.to === i.step ? arrowsOf(last, arrows).slice(-1) : [];
  }))];
}

/** How many items each step has, and how many of them something works on now. */
export function itemsIn(items: Item[]): Record<string, { here: number; working: number }> {
  const out: Record<string, { here: number; working: number }> = {};
  for (const i of items) {
    const s = (out[i.step] ??= { here: 0, working: 0 });
    s.here++;
    if (i.working) s.working++;
  }
  return out;
}

/** The ways items went since the last look, each as its arrows in order. `seen`, the last move known of each item, is
 *  brought up to date; at the first look (null) nothing is new. */
export function wentSince(items: Item[], arrows: Arrow[], seen: Map<number, number> | null): { went: { id: string; arrows: string[] }[]; seen: Map<number, number> } {
  const now = new Map<number, number>(), went: { id: string; arrows: string[] }[] = [];
  for (const i of items) {
    const last = i.moves[i.moves.length - 1]?.n ?? 0;
    now.set(i.id, Math.max(last, seen?.get(i.id) ?? 0));
    if (!seen) continue;
    const along = i.moves.filter((m) => m.n > (seen.get(i.id) ?? 0)).flatMap((m) => arrowsOf(m, arrows));
    if (along.length) went.push({ id: `${i.id}-${last}`, arrows: along });
  }
  return { went, seen: now };
}
