// Where the arrows of a workflow's graph run and where their words stand, worked out from the boxes alone, so that a
// person can follow each one: an arrow goes around the boxes, no two run along one line, and where two must cross they
// cross straight. Nothing here draws or reads the page (Graph.tsx does), so tests/web-lib.mjs judges it in Node.
//
// The way it works is the usual one for connectors with square corners (Wybrow, Marriott and Stuckey, "Orthogonal
// Connector Routing", 2009): each arrow takes the cheapest path over a grid, where length, corners, crossings and
// running close to a box each cost something. The grid's lines are lanes, LANE apart, and an arrow makes the lanes it
// takes dear for the others, so arrows side by side keep that distance by themselves. The arrows are laid one after the
// other, short ones first, then each once more with all the others in place.
export type Pt = { x: number; y: number };
export type Box = { l: number; t: number; r: number; b: number };
export type ArrowIn = { id: string; from: string; to: string; text: string };
export type ArrowOut = { points: Pt[]; word: Pt };

export const LANE = 16;
// How near a box an arrow may run at no cost, and how far a box's corners are kept free of arrow ends.
const CLEAR = 15, CORNER = 14;
// What a path pays, in lanes of length.
const BEND = 4, CROSS = 7, TOUCH = 30, SHARE = 60, INSIDE = 80, NEAR = 3;
// Up or down right beside another arrow, and one lane further off: the words, which lie across such a pair, need room.
const BESIDE = 0.15, NEXT = 0.08;
// How far the dot at the middle of a box's top and bottom reaches out of it: an arrow that ends there ends at the dot.
const DOT = 6;
// An arrow leaves at the bottom and comes in at the top where that is as good: there are the dots a person draws from
// and to. By the side it uses: up, right, down, left.
const LEAVES = [7, 2, 0, 2], COMES = [0, 2, 7, 2];
const DX = [0, 1, 0, -1], DY = [-1, 0, 1, 0];

const centre = (b: Box): Pt => ({ x: (b.l + b.r) / 2, y: (b.t + b.b) / 2 });

/** The places on a box's edge where an arrow can end: the lane it is on, the first point of the grid outside the box,
 *  and the point on the edge itself. */
type Port = { side: number; gx: number; gy: number; at: Pt; cost: number };
function portsOf(b: Box, sides: number[], x0: number, y0: number): Port[] {
  const out: Port[] = [];
  const c = centre(b);
  const lanes = (lo: number, hi: number, mid: number) => {
    const all: number[] = [];
    for (let g = Math.ceil((lo + CORNER) / LANE); g * LANE <= hi - CORNER; g++) all.push(g);
    return all.length ? all : [Math.round(mid / LANE)];
  };
  for (let side = 0; side < 4; side++) {
    if (side % 2 === 0) {
      const y = side === 0 ? b.t : b.b, gy = side === 0 ? Math.floor((y - 2) / LANE) : Math.ceil((y + 2) / LANE);
      for (const gx of lanes(b.l, b.r, c.x)) out.push({ side, gx: gx - x0, gy: gy - y0, at: { x: gx * LANE, y }, cost: sides[side] + Math.abs(gx * LANE - c.x) / LANE * 0.3 });
    } else {
      const x = side === 3 ? b.l : b.r, gx = side === 3 ? Math.floor((x - 2) / LANE) : Math.ceil((x + 2) / LANE);
      for (const gy of lanes(b.t, b.b, c.y)) out.push({ side, gx: gx - x0, gy: gy - y0, at: { x, y: gy * LANE }, cost: sides[side] + Math.abs(gy * LANE - c.y) / LANE * 0.3 });
    }
  }
  return out;
}

/** A queue that gives the cheapest first. */
class Cheapest {
  private at: number[] = [];
  private cost: number[] = [];
  get size() { return this.at.length; }
  push(v: number, c: number) {
    const { at, cost } = this;
    let i = at.length;
    at.push(v); cost.push(c);
    while (i > 0) {
      const p = (i - 1) >> 1;
      if (cost[p] <= c) break;
      at[i] = at[p]; cost[i] = cost[p]; i = p;
    }
    at[i] = v; cost[i] = c;
  }
  pop(): [number, number] {
    const { at, cost } = this;
    const top: [number, number] = [at[0], cost[0]];
    const v = at.pop()!, c = cost.pop()!;
    const n = at.length;
    if (n) {
      let i = 0;
      for (;;) {
        let k = 2 * i + 1;
        if (k >= n) break;
        if (k + 1 < n && cost[k + 1] < cost[k]) k++;
        if (cost[k] >= c) break;
        at[i] = at[k]; cost[i] = cost[k]; i = k;
      }
      at[i] = v; cost[i] = c;
    }
    return top;
  }
}

/** A path laid on the grid: its points there, the first and last being the ports' own. */
type Laid = { cells: number[]; from: Port; to: Port };

/** The path of each arrow, corner by corner, from the edge of one box to the edge of the other. */
export function routeArrows(boxes: Record<string, Box>, arrows: { id: string; from: string; to: string }[], passes = 2): Record<string, Pt[]> {
  const all = Object.values(boxes);
  const out: Record<string, Pt[]> = {};
  const drawn = arrows.filter((a) => boxes[a.from] && boxes[a.to]);
  if (!drawn.length) return out;
  // Room around the boxes for every arrow that may have to go around them all.
  const around = 3 + Math.min(drawn.length, 24);
  const x0 = Math.floor(Math.min(...all.map((b) => b.l)) / LANE) - around, y0 = Math.floor(Math.min(...all.map((b) => b.t)) / LANE) - around;
  const w = Math.ceil(Math.max(...all.map((b) => b.r)) / LANE) + around - x0 + 1, h = Math.ceil(Math.max(...all.map((b) => b.b)) / LANE) + around - y0 + 1;
  const n = w * h;
  // What it costs to stand on a point, by the boxes; and what the arrows laid so far do there: how many run along the
  // way to the right and the way down from it, how many pass it sideways, up or down, or turn on it.
  const ground = new Uint16Array(n), right = new Uint8Array(n), down = new Uint8Array(n);
  const flat = new Uint8Array(n), steep = new Uint8Array(n), turns = new Uint8Array(n);
  for (const b of all) {
    for (let gy = Math.ceil((b.t - CLEAR) / LANE) - y0; (gy + y0) * LANE <= b.b + CLEAR; gy++) {
      for (let gx = Math.ceil((b.l - CLEAR) / LANE) - x0; (gx + x0) * LANE <= b.r + CLEAR; gx++) {
        const x = (gx + x0) * LANE, y = (gy + y0) * LANE;
        const inside = x > b.l - 2 && x < b.r + 2 && y > b.t - 2 && y < b.b + 2;
        ground[gy * w + gx] += inside ? INSIDE : NEAR;
      }
    }
  }
  const taken = new Map<string, number>();
  const portKey = (box: string, p: Port) => `${box} ${p.side} ${p.side % 2 ? p.gy : p.gx}`;
  const step = [-w, 1, w, -1];
  const along = (cell: number, d: number) => (d === 1 ? right[cell] : d === 3 ? right[cell - 1] : d === 2 ? down[cell] : down[cell - w]);
  const beside = (cell: number, d: number) => {
    if (d % 2) return 0;
    const c = d === 2 ? cell : cell - w;
    return BESIDE * ((down[c - 1] ? 1 : 0) + (down[c + 1] ? 1 : 0)) + NEXT * ((down[c - 2] ? 1 : 0) + (down[c + 2] ? 1 : 0));
  };
  // Coming to a point one way and leaving it another: straight over what others do there, or a turn on it.
  const at = (cell: number, d: number, e: number) => (d === e
    ? CROSS * (d % 2 ? steep[cell] : flat[cell]) + TOUCH * turns[cell]
    : BEND + TOUCH * (flat[cell] + steep[cell] + turns[cell]));

  const best = new Float64Array(n * 4), seen = new Int32Array(n * 4), before = new Int32Array(n * 4);
  let round = 0;
  const find = (a: { from: string; to: string }): Laid | null => {
    round++;
    const self = a.from === a.to;
    // An arrow from a step to itself is a loop at its upper right corner: out at the side, in at the top.
    const starts = portsOf(boxes[a.from], LEAVES, x0, y0).filter((p) => !self || p.side === 1);
    const ends = portsOf(boxes[a.to], COMES, x0, y0).filter((p) => !self || p.side === 0);
    const price = (box: string, p: Port) => p.cost + SHARE * (taken.get(portKey(box, p)) ?? 0);
    const byCell = new Map<number, { p: Port; cost: number; dir: number }[]>();
    for (const p of ends) {
      const c = p.gy * w + p.gx;
      byCell.set(c, [...(byCell.get(c) ?? []), { p, cost: price(a.to, p), dir: (p.side + 2) % 4 }]);
    }
    const tl = Math.min(...ends.map((p) => p.gx)), tr = Math.max(...ends.map((p) => p.gx)), tt = Math.min(...ends.map((p) => p.gy)), tb = Math.max(...ends.map((p) => p.gy));
    // The least that is still to pay from a point, going `d`: the way to the other box's ports, and a turn if one is needed.
    const left = (cell: number, d: number) => {
      const x = cell % w, y = (cell - x) / w;
      const side = x < tl ? tl - x : x > tr ? x - tr : 0, high = y < tt ? tt - y : y > tb ? y - tb : 0;
      return side + high + ((side && high) || (side && d % 2 === 0) || (high && d % 2) ? BEND : 0);
    };
    const queue = new Cheapest();
    const startOf = new Map<number, Port>();
    const reach = (state: number, cost: number, from: number) => {
      if (seen[state] === round && best[state] <= cost) return false;
      seen[state] = round; best[state] = cost; before[state] = from;
      queue.push(state, cost + left(state >> 2, state & 3));
      return true;
    };
    for (const p of starts) {
      const cell = p.gy * w + p.gx, state = cell * 4 + p.side;
      if (reach(state, price(a.from, p) + ground[cell], -1)) startOf.set(state, p);
    }
    let end: { state: number; cost: number; p: Port } | null = null;
    while (queue.size) {
      const [state, guess] = queue.pop();
      if (end && guess >= end.cost) break;
      const cell = state >> 2, d = state & 3, cost = best[state];
      const still = left(cell, d);
      if (guess > cost + still + 1e-9) continue;
      const near = still <= BEND ? byCell.get(cell) : undefined;
      if (near) for (const g of near) {
        if ((g.dir + 2) % 4 === d) continue;
        // The head needs a straight piece to stand on: a turn right at the box costs more.
        const total = cost + at(cell, d, g.dir) + g.cost + (d === g.dir ? 0 : ground[cell]);
        if (!end || total < end.cost) end = { state, cost: total, p: g.p };
      }
      const x = cell % w, y = (cell - x) / w;
      for (let e = 0; e < 4; e++) {
        if (e === (d + 2) % 4) continue;
        const nx = x + DX[e], ny = y + DY[e];
        if (nx < 0 || ny < 0 || nx >= w || ny >= h) continue;
        const to = cell + step[e];
        reach(to * 4 + e, cost + 1 + at(cell, d, e) + SHARE * along(cell, e) + beside(cell, e) + ground[to], state);
      }
    }
    if (!end) return null;
    const cells: number[] = [];
    let s = end.state;
    for (;;) { cells.push(s >> 2); if (before[s] < 0) break; s = before[s]; }
    return { cells: cells.reverse(), from: startOf.get(s)!, to: end.p };
  };
  // Puts an arrow's way on the grid (by 1) or takes it off again (by -1).
  const mark = (a: { from: string; to: string }, way: Laid, by: 1 | -1) => {
    const dirs = way.cells.slice(1).map((c, i) => step.indexOf(c - way.cells[i]));
    way.cells.forEach((c, i) => {
      const came = i ? dirs[i - 1] : way.from.side, goes = i < dirs.length ? dirs[i] : (way.to.side + 2) % 4;
      if (came !== goes) turns[c] += by; else if (goes % 2) flat[c] += by; else steep[c] += by;
      if (i < dirs.length) {
        if (goes === 1) right[c] += by; else if (goes === 3) right[c - 1] += by; else if (goes === 2) down[c] += by; else down[c - w] += by;
      }
    });
    for (const k of [portKey(a.from, way.from), portKey(a.to, way.to)]) taken.set(k, (taken.get(k) ?? 0) + by);
  };
  const far = (a: { from: string; to: string }) => { const p = centre(boxes[a.from]), q = centre(boxes[a.to]); return Math.abs(p.x - q.x) + Math.abs(p.y - q.y); };
  const order = [...drawn].sort((a, b) => far(a) - far(b));
  const laid = new Map<string, Laid>();
  for (let pass = 0; pass < passes; pass++) {
    for (const a of order) {
      const was = laid.get(a.id);
      if (was) mark(a, was, -1);
      const way = find(a);
      if (way) { laid.set(a.id, way); mark(a, way, 1); }
    }
  }
  for (const a of drawn) {
    const way = laid.get(a.id);
    if (!way) continue;
    const pts = [way.from.at, ...way.cells.map((c) => ({ x: (c % w + x0) * LANE, y: (Math.floor(c / w) + y0) * LANE })), way.to.at];
    out[a.id] = corners(pts);
  }
  return settle(out, boxes, drawn);
}

/** A path with only its ends and its corners. */
function corners(pts: Pt[]): Pt[] {
  const out: Pt[] = [];
  for (const p of pts) {
    const a = out[out.length - 2], b = out[out.length - 1];
    if (b && b.x === p.x && b.y === p.y) continue;
    if (a && ((a.x === b.x && b.x === p.x) || (a.y === b.y && b.y === p.y))) out.pop();
    out.push(p);
  }
  return out;
}

// The lanes do not know where a box's middle is, so an arrow that ends nearest to it is moved the last few pixels, to
// end right at the dot there: its first or last piece as a whole, which only makes the next piece longer or shorter.
function settle(paths: Record<string, Pt[]>, boxes: Record<string, Box>, arrows: { id: string; from: string; to: string }[]): Record<string, Pt[]> {
  // Not where that brings it nearer to another arrow than a lane.
  const free = (own: Pt[], up: boolean, at: number, p: Pt, q: Pt) => {
    const [k, m] = up ? ["x", "y"] as const : ["y", "x"] as const;
    const lo = Math.min(p[m], q[m]), hi = Math.max(p[m], q[m]);
    return Object.values(paths).every((o) => o === own || o.every((b, i) => {
      const a = o[i - 1];
      return !a || a[k] !== b[k] || Math.abs(b[k] - at) >= LANE - 1 || Math.max(a[m], b[m]) <= lo || Math.min(a[m], b[m]) >= hi;
    }));
  };
  const middles = new Set<string>();
  const move = (pts: Pt[], i: number, j: number, box: string) => {
    const b = boxes[box], c = centre(b), up = pts[i].x === pts[j].x, k = up ? "x" : "y";
    const off = c[k] - pts[i][k];
    const side = `${box} ${up ? (pts[i].y === b.t ? 0 : 2) : pts[i].x === b.l ? 3 : 1}`;
    if (Math.abs(off) > LANE / 2 || middles.has(side) || !free(pts, up, c[k], pts[i], pts[j])) return;
    middles.add(side);
    pts[i][k] += off; pts[j][k] += off;
  };
  for (const a of arrows) {
    const pts = paths[a.id];
    if (!pts || pts.length < 2) continue;
    if (pts.length === 2) { move(pts, 1, 0, a.to); continue; }
    if (pts.length === 3) {
      move(pts, 0, 1, a.from);
      move(pts, 2, 1, a.to);
      continue;
    }
    move(pts, 0, 1, a.from);
    move(pts, pts.length - 1, pts.length - 2, a.to);
  }
  const clearDot = (p: Pt, next: Pt, box: string) => {
    const b = boxes[box], out = p.y === b.t ? -1 : p.y === b.b ? 1 : 0;
    if (out && p.x === next.x && Math.abs(p.x - centre(b).x) < DOT + 4 && (next.y - p.y) * out > DOT + 8) p.y += out * DOT;
  };
  for (const a of arrows) {
    const pts = paths[a.id];
    if (!pts || pts.length < 2) continue;
    clearDot(pts[0], pts[1], a.from);
    clearDot(pts[pts.length - 1], pts[pts.length - 2], a.to);
  }
  return paths;
}

/** A path as SVG draws it, its corners rounded. */
export function pathOf(pts: Pt[], round = 8): string {
  if (!pts.length) return "";
  let d = `M${pts[0].x},${pts[0].y}`;
  for (let i = 1; i < pts.length - 1; i++) {
    const [a, b, c] = [pts[i - 1], pts[i], pts[i + 1]];
    const one = Math.hypot(b.x - a.x, b.y - a.y), two = Math.hypot(c.x - b.x, c.y - b.y);
    const r = Math.min(round, one / 2, two / 2);
    if (!r) { d += `L${b.x},${b.y}`; continue; }
    d += `L${b.x - (b.x - a.x) / one * r},${b.y - (b.y - a.y) / one * r}Q${b.x},${b.y} ${b.x + (c.x - b.x) / two * r},${b.y + (c.y - b.y) / two * r}`;
  }
  const last = pts[pts.length - 1];
  return pts.length > 1 ? `${d}L${last.x},${last.y}` : d;
}

// ------------------------------------------------------------------ the words on the arrows
// The words are in the 11px monospace face (ui.css): a character is 0.6em wide; the box has a little room around them,
// and is less high than a lane, so words on two arrows side by side can stand one above the other.
export const wordBox = (p: Pt, text: string): Box => {
  const w = text.length * 6.6 + 10, h = LANE - 1;
  return { l: p.x - w / 2, t: p.y - h / 2, r: p.x + w / 2, b: p.y + h / 2 };
};
const overlap = (a: Box, b: Box) => Math.max(0, Math.min(a.r, b.r) - Math.max(a.l, b.l)) * Math.max(0, Math.min(a.b, b.b) - Math.max(a.t, b.t));
const lines = (pts: Pt[]): Box[] => pts.slice(1).map((q, i) => ({ l: Math.min(pts[i].x, q.x) - 1, r: Math.max(pts[i].x, q.x) + 1, t: Math.min(pts[i].y, q.y) - 1, b: Math.max(pts[i].y, q.y) + 1 }));

/** Where each arrow's word goes: on its own path, near where it leaves its step, at the first place that lies over no
 *  other word, no box and no other arrow; failing that, where it lies over the least. The arrows with the fewest places
 *  to choose from come first. */
export function placeWords(paths: Record<string, Pt[]>, arrows: { id: string; text: string }[], boxes: Box[]): Record<string, Pt> {
  const others = Object.entries(paths).map(([id, pts]) => ({ id, lines: lines(pts) }));
  const placed: Box[] = [];
  const out: Record<string, Pt> = {};
  const long = (pts: Pt[]) => pts.slice(1).reduce((s, p, i) => s + Math.abs(p.x - pts[i].x) + Math.abs(p.y - pts[i].y), 0);
  const all = arrows.filter((a) => a.text && (paths[a.id]?.length ?? 0) > 1).map((a) => ({ ...a, pts: paths[a.id], long: long(paths[a.id]) })).sort((a, b) => a.long - b.long);
  for (const a of all) {
    const want = Math.min(a.long / 2, 72 + a.text.length * 3.3);
    let best: { p: Pt; box: Box; cost: number } | null = null;
    let gone = 0;
    for (let i = 1; i < a.pts.length; i++) {
      const [p, q] = [a.pts[i - 1], a.pts[i]];
      const piece = Math.abs(q.x - p.x) + Math.abs(q.y - p.y);
      const count = Math.max(1, Math.round(piece / 8));
      for (let k = 0; k <= count; k++) {
        const at = { x: p.x + (q.x - p.x) * k / count, y: p.y + (q.y - p.y) * k / count };
        const box = wordBox(at, a.text);
        let cost = Math.abs(gone + piece * k / count - want) * 0.5;
        for (const o of placed) cost += 40 * overlap(box, o);
        for (const o of boxes) cost += 10 * overlap(box, o);
        for (const o of others) if (o.id !== a.id) for (const l of o.lines) cost += 8 * overlap(box, l);
        // A word that hides a corner of its own arrow hides which way it turns.
        for (let c = 1; c < a.pts.length - 1; c++) { const v = a.pts[c]; if (v.x > box.l - 2 && v.x < box.r + 2 && v.y > box.t - 2 && v.y < box.b + 2) cost += 150; }
        if (!best || cost < best.cost) best = { p: at, box, cost };
      }
      gone += piece;
    }
    if (best) { out[a.id] = best.p; placed.push(best.box); }
  }
  return out;
}

/** Every arrow's path and the place of its word. In a `hurry` (a box is being dragged) each arrow is laid once only. */
export function drawArrows(boxes: Record<string, Box>, arrows: ArrowIn[], hurry = false): Record<string, ArrowOut> {
  const paths = routeArrows(boxes, arrows, hurry ? 1 : 2);
  const words = placeWords(paths, arrows, Object.values(boxes));
  return Object.fromEntries(Object.entries(paths).map(([id, points]) => [id, { points, word: words[id] ?? points[0] }]));
}
