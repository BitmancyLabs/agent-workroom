// Where the workflow graph's boxes go, apart from the graph itself (Graph.tsx), which the page loads only when the
// Graph tab is shown: the Workflows page places a new step with these without loading React Flow.
import type { Edge, Step } from "../../lib/workflowText";

export type Positions = Record<string, { x: number; y: number }>;

// From one box to the next: a box and room beside or under it for arrows and their words.
export const GAP_X = 296, GAP_Y = 176;

// Where a box goes that the person has not placed yet: in rows by the arrows that go forward in the file (each step
// one row below the furthest step that leads to it), the start on top; a row's boxes in the file's order. Boxes
// placed by hand stay; new ones go below them.
export function placeMissing(steps: Step[], edges: Edge[], start: string, placed: Positions): Positions {
  const out: Positions = { ...placed };
  const missing = steps.filter((s) => !out[s.id]);
  if (!missing.length) return out;
  const order = new Map(steps.map((s, i) => [s.id, i]));
  const col = new Map<string, number>();
  for (const s of steps) {
    const into = edges.filter((e) => e.to === s.id && (order.get(e.from) ?? Infinity) < order.get(s.id)!);
    const from = into.map((e) => (col.get(e.from) ?? 0) + 1);
    col.set(s.id, from.length ? Math.max(...from) : s.id === start || !order.has(start) ? 0 : 1);
  }
  if (order.has(start)) for (const s of steps) if (s.id !== start && col.get(s.id) === 0) col.set(s.id, 1);
  const rows = new Map<number, number>();
  // Below the boxes that are drawn: a place kept for a step the text no longer has (renamed or removed in the Text
  // tab) is not one, or the new boxes would start under an empty space.
  const here = steps.filter((s) => placed[s.id]).map((s) => placed[s.id].y);
  const below = here.length ? Math.max(...here) + GAP_Y * 1.5 : 0;
  // The first row of new boxes right below the others, whichever row of the arrows it is.
  const top = here.length ? Math.min(...missing.map((s) => col.get(s.id) ?? 0)) : 0;
  for (const s of missing) {
    const c = (col.get(s.id) ?? 0) - top;
    const row = rows.get(c) ?? 0;
    rows.set(c, row + 1);
    out[s.id] = { x: row * GAP_X, y: below + c * GAP_Y };
  }
  return out;
}
