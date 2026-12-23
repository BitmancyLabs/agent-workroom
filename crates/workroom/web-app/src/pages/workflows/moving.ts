// How the arrows of a workflow's graph move while a person drags a box, so that they move as smoothly as the box does.
// arrows.ts lays each arrow on lanes 16 px apart, by the cheapest way: laid anew for each move of the hand, an arrow's
// end would stand still beside the moving box and then leap a lane, or go around another side. So while a box is
// dragged its arrows keep the way they have and only stretch: the end stays at its place on the box, and the piece next
// to it goes along. An arrow is laid anew only when stretching no longer does (it would run through a box or turn back
// into its own), and then, as when the box is let go and all are laid once more, it glides to its new way.
import { drawAgain, LANE, through, type ArrowIn, type ArrowOut, type Box, type Drawing, type Pt } from "./arrows";

/** An arrow as it was last laid, and where its two boxes were then. `anew`: that was in the middle of this drag. */
type Held = { out: ArrowOut; from: Box; to: Box; anew: boolean };
export type Moving = { drawing: Drawing; held: Map<string, Held> };

const same = (a: Box, b: Box) => a.l === b.l && a.t === b.t;
// The least an arrow runs straight out of a box, and into one, where its head stands.
const OUT = LANE;
// How far a box is dragged on before one of its arrows is laid anew once more.
const REST = 4 * LANE;
const touch = (a: Box, b: Box) => a !== b && a.l < b.r + OUT && a.r > b.l - OUT && a.t < b.b + OUT && a.b > b.t - OUT;
const shift = (p: Pt, a: Box, b: Box): Pt => ({ x: p.x + b.l - a.l, y: p.y + b.t - a.t });

/** An arrow's points with its ends moved along with their boxes: the same corners, the pieces between them longer or
 *  shorter. A piece across that a box comes too near to is pushed along before it. */
export function stretch(points: Pt[], start: Pt, end: Pt): Pt[] {
  const n = points.length;
  const [d, e] = [{ x: start.x - points[0].x, y: start.y - points[0].y }, { x: end.x - points[n - 1].x, y: end.y - points[n - 1].y }];
  if (Math.abs(d.x - e.x) + Math.abs(d.y - e.y) < 1e-6) return points.map((p) => ({ x: p.x + d.x, y: p.y + d.y }));
  // The way out of the first box and into the last, as signs along x or y.
  const upright = (p: Pt, q: Pt) => p.x === q.x;
  if (n === 2) {
    // Straight: a step in its middle once the two ends are not in line any more.
    const up = upright(points[0], points[1]), m = up ? (start.y + end.y) / 2 : (start.x + end.x) / 2;
    return up ? [start, { x: start.x, y: m }, { x: end.x, y: m }, end] : [start, { x: m, y: start.y }, { x: m, y: end.y }, end];
  }
  const pts = points.map((p) => ({ ...p }));
  pts[0] = start; pts[n - 1] = end;
  if (n === 3) {
    pts[1] = upright(points[0], points[1]) ? { x: start.x, y: end.y } : { x: end.x, y: start.y };
    return pts;
  }
  for (const [i, j, k] of [[0, 1, 2], [n - 1, n - 2, n - 3]]) {
    const up = upright(points[i], points[j]), [along, across] = up ? ["y", "x"] as const : ["x", "y"] as const;
    pts[j][across] = pts[i][across];
    // Pushed so far that the arrow still runs straight out of its box, or as straight as it was laid.
    const way = Math.sign(points[j][along] - points[i][along]), least = Math.min(OUT, Math.abs(points[j][along] - points[i][along]));
    if ((pts[j][along] - pts[i][along]) * way < least) pts[j][along] = pts[k][along] = pts[i][along] + way * least;
  }
  return pts;
}

/** Whether an arrow is drawn as it should: straight out of its box and into the other, and through none. */
function good(points: Pt[], laid: Pt[], boxes: Box[]): boolean {
  const n = points.length, m = laid.length;
  const holds = (p: Pt, q: Pt, a: Pt, b: Pt) => {
    const k = a.x === b.x ? "y" : "x", way = Math.sign(b[k] - a[k]);
    return (q[k] - p[k]) * way >= Math.min(OUT, Math.abs(b[k] - a[k])) / 2;
  };
  return holds(points[0], points[1], laid[0], laid[1]) && holds(points[n - 1], points[n - 2], laid[m - 1], laid[m - 2]) && !boxes.some((b) => through(points, b));
}

const long = (p: Pt, q: Pt) => Math.hypot(q.x - p.x, q.y - p.y);
/** How far along the path each of its points is, from 0 to 1. */
function parts(points: Pt[]): number[] {
  const at = [0];
  for (let i = 1; i < points.length; i++) at.push(at[i - 1] + long(points[i - 1], points[i]));
  const all = at[at.length - 1] || 1;
  return at.map((x) => x / all);
}
/** What `values` are at `f`, given at the places `at`, in between in proportion. */
function between(at: number[], values: Pt[], f: number): Pt {
  let i = 1;
  while (i < at.length - 1 && at[i] < f) i++;
  const [a, b] = [at[i - 1], at[i]], [p, q] = [values[i - 1], values[i]], t = b > a ? Math.min(1, Math.max(0, (f - a) / (b - a))) : 1;
  return { x: p.x + (q.x - p.x) * t, y: p.y + (q.y - p.y) * t };
}

/** Where a word goes when its arrow stretches: on the same piece, as far along it as it was and as far beside it. */
function wordOn(points: Pt[], laid: ArrowOut): Pt {
  const { points: was, word } = laid;
  let best = { i: 1, t: 0, off: Infinity, dx: 0, dy: 0 };
  for (let i = 1; i < was.length; i++) {
    const [p, q] = [was[i - 1], was[i]], l = long(p, q);
    const t = l ? Math.min(1, Math.max(0, ((word.x - p.x) * (q.x - p.x) + (word.y - p.y) * (q.y - p.y)) / (l * l))) : 0;
    const dx = word.x - p.x - (q.x - p.x) * t, dy = word.y - p.y - (q.y - p.y) * t, off = Math.hypot(dx, dy);
    if (off < best.off) best = { i, t, off, dx, dy };
  }
  const at = points.length === was.length
    ? { x: points[best.i - 1].x + (points[best.i].x - points[best.i - 1].x) * best.t, y: points[best.i - 1].y + (points[best.i].y - points[best.i - 1].y) * best.t }
    : between(parts(points), points, best.t); // a straight one with a step in it now
  return { x: at.x + best.dx, y: at.y + best.dy };
}

/** A drawing taken in hand: what the arrows are stretched from. */
export function hold(drawing: Drawing): Moving {
  const held = new Map<string, Held>();
  for (const [id, a] of drawing.ends) if (drawing.arrows[id]) held.set(id, { out: drawing.arrows[id], from: drawing.boxes[a.from], to: drawing.boxes[a.to], anew: false });
  return { drawing, held };
}

/** The drawing once boxes were dragged on. The arrows of the boxes that did not move stay as they are, also where a box
 *  is carried over them. With `lay` false an arrow that should be laid anew waits for the next call; `laid` says which
 *  ones were. With `rest` the hand has come to rest: none waits. */
export function follow(was: Moving, boxes: Record<string, Box>, lay: boolean, rest = false): Moving & { laid: string[] } {
  const all = Object.values(boxes), again = new Set<string>();
  const arrows: Record<string, ArrowOut> = {};
  for (const [id, h] of was.held) {
    const a = was.drawing.ends.get(id) as ArrowIn, from = boxes[a.from], to = boxes[a.to];
    if (same(h.from, from) && same(h.to, to)) { arrows[id] = h.out; continue; }
    const laid = h.out.points, points = stretch(laid, shift(laid[0], h.from, from), shift(laid[laid.length - 1], h.to, to));
    arrows[id] = { points, word: wordOn(points, h.out) };
    // One laid anew just now is left as it is until its box has gone on a little, also where that is not good: it would
    // go from one way to another and back. So is one between two boxes that touch, for which there is no way.
    const far = Math.max(...[[h.from, from], [h.to, to]].map(([p, q]) => Math.abs(p.l - q.l) + Math.abs(p.t - q.t)));
    if (lay && (rest || !h.anew || far > REST) && !touch(from, to) && !good(points, laid, all)) again.add(id);
  }
  let drawing: Drawing = { ...was.drawing, boxes, arrows };
  if (!again.size) return { drawing, held: was.held, laid: [] };
  drawing = drawAgain(drawing, again);
  const held = new Map(was.held);
  for (const id of again) {
    const a = drawing.ends.get(id) as ArrowIn, out = drawing.arrows[id];
    held.set(id, { out, from: boxes[a.from], to: boxes[a.to], anew: true });
  }
  return { drawing, held, laid: [...again] };
}

/** How far each place of an arrow as it was shown is from the way it has now: what it still has to glide. */
export type Off = { at: number[]; by: Pt[]; word: Pt };
export function offFrom(shown: ArrowOut, now: ArrowOut): Off | null {
  if (JSON.stringify(shown) === JSON.stringify(now)) return null;
  const [a, b] = [parts(shown.points), parts(now.points)], at = [...new Set([...a, ...b])].sort((x, y) => x - y);
  return {
    at, word: { x: shown.word.x - now.word.x, y: shown.word.y - now.word.y },
    by: at.map((f) => { const p = between(a, shown.points, f), q = between(b, now.points, f); return { x: p.x - q.x, y: p.y - q.y }; }),
  };
}
/** An arrow on its glide: `left` of the distance is still to go, 1 at the start and 0 at the end. */
export function glided(now: ArrowOut, off: Off, left: number): ArrowOut {
  const own = parts(now.points);
  return {
    points: [...new Set([...own, ...off.at])].sort((x, y) => x - y).map((f) => {
      const p = between(own, now.points, f), d = between(off.at, off.by, f);
      return { x: p.x + d.x * left, y: p.y + d.y * left };
    }),
    word: { x: now.word.x + off.word.x * left, y: now.word.y + off.word.y * left },
  };
}
