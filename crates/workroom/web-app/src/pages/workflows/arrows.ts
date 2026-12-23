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

/** Where an arrow can end on a box's edge: the side, the lanes of the first point of the grid outside the box, and the
 *  point on the edge itself. */
type Port = { side: number; gx: number; gy: number; at: Pt; cost: number };
function portsOf(b: Box, sides: number[]): Port[] {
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
      for (const gx of lanes(b.l, b.r, c.x)) out.push({ side, gx, gy, at: { x: gx * LANE, y }, cost: sides[side] + Math.abs(gx * LANE - c.x) / LANE * 0.3 });
    } else {
      const x = side === 3 ? b.l : b.r, gx = side === 3 ? Math.floor((x - 2) / LANE) : Math.ceil((x + 2) / LANE);
      for (const gy of lanes(b.t, b.b, c.y)) out.push({ side, gx, gy, at: { x, y: gy * LANE }, cost: sides[side] + Math.abs(gy * LANE - c.y) / LANE * 0.3 });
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

/** An arrow's way over the lanes: the port it leaves by, each of its corners, and the port it comes in by. */
type Way = { from: Port; to: Port; turns: [number, number][] };
type End = { id: string; from: string; to: string };
/** A drawing as it stands. */
export type Drawing = { boxes: Record<string, Box>; ways: Map<string, Way>; ends: Map<string, ArrowIn>; arrows: Record<string, ArrowOut> };

// The most points the grid may have. Boxes far apart leave out the lanes nobody needs between them, so this is only
// come near to by many boxes, each far from all others; there are then fewer lanes around each.
const MOST = 160_000;
/** The lanes the arrows may use along one side of the drawing: those over the boxes and some around each of them. */
function lanesOver(spans: [number, number][], around: number, outside: number, also: number[]): number[] {
  const lo = Math.min(...spans.map((s) => s[0])), hi = Math.max(...spans.map((s) => s[1]));
  const all = new Set<number>(also);
  for (const [a, b] of spans) {
    const from = Math.floor(a / LANE) - (a === lo ? outside : around), to = Math.ceil(b / LANE) + (b === hi ? outside : around);
    for (let g = from; g <= to; g++) all.add(g);
  }
  return [...all].sort((a, b) => a - b);
}

/** The way of each arrow. From `was`, the arrows that are not in `again` keep the way they have. */
function layArrows(boxes: Record<string, Box>, drawn: ArrowIn[], was?: Drawing, again?: Set<string>): Map<string, Way> {
  const laid = new Map<string, Way>();
  if (!drawn.length) return laid;
  const all = Object.values(boxes);
  if (was) for (const a of drawn) {
    const w = was.ways.get(a.id);
    if (w && !again?.has(a.id)) laid.set(a.id, w);
  }
  // Room around all the boxes for every arrow that may have to go around them.
  const outside = 3 + Math.min(drawn.length, 24);
  const kept = [...laid.values()].flatMap((w) => w.turns);
  let xs: number[] = [], ys: number[] = [];
  for (let around = 10; around >= 2; around -= 2) {
    xs = lanesOver(all.map((b) => [b.l, b.r]), around, Math.max(2, Math.min(outside, around * 3)), kept.map((t) => t[0]));
    ys = lanesOver(all.map((b) => [b.t, b.b]), around, Math.max(2, Math.min(outside, around * 3)), kept.map((t) => t[1]));
    if (xs.length * ys.length <= MOST) break;
  }
  const w = xs.length, h = ys.length, n = w * h;
  const atX = new Map(xs.map((g, i) => [g, i])), atY = new Map(ys.map((g, i) => [g, i]));
  const cellOf = (gx: number, gy: number) => atY.get(gy)! * w + atX.get(gx)!;
  // What it costs to stand on a point, by the boxes; and what the arrows laid so far do there: how many run along the
  // way to the right and the way down from it, how many pass it sideways, up or down, or turn on it.
  const ground = new Uint16Array(n), right = new Uint16Array(n), down = new Uint16Array(n);
  const flat = new Uint16Array(n), steep = new Uint16Array(n), turns = new Uint16Array(n);
  for (const b of all) {
    const cols = xs.flatMap((g, i) => (g * LANE >= b.l - CLEAR && g * LANE <= b.r + CLEAR ? [i] : []));
    ys.forEach((g, j) => {
      const y = g * LANE;
      if (y < b.t - CLEAR || y > b.b + CLEAR) return;
      for (const i of cols) {
        const x = xs[i] * LANE;
        const inside = x > b.l - 2 && x < b.r + 2 && y > b.t - 2 && y < b.b + 2;
        ground[j * w + i] = Math.min(6 * INSIDE, ground[j * w + i] + (inside ? INSIDE : NEAR));
      }
    });
  }
  const taken = new Map<string, number>();
  const portKey = (box: string, p: Port) => `${box} ${p.side} ${p.side % 2 ? p.gy : p.gx}`;
  const step = [-w, 1, w, -1];
  const along = (cell: number, d: number) => (d === 1 ? right[cell] : d === 3 ? right[cell - 1] : d === 2 ? down[cell] : down[cell - w]);
  // Whether the lane one or two further on is really next to this one: lanes between boxes far apart are left out.
  const next = Uint8Array.from(xs, (g, i) => (xs[i + 1] === g + 1 ? 1 : 0)), second = Uint8Array.from(xs, (g, i) => (xs[i + 2] === g + 2 ? 1 : 0));
  const beside = (cell: number, x: number, d: number) => {
    if (d % 2) return 0;
    const c = d === 2 ? cell : cell - w;
    return (next[x] && down[c + 1] ? BESIDE : 0) + (second[x] && down[c + 2] ? NEXT : 0) + (x > 0 && next[x - 1] && down[c - 1] ? BESIDE : 0) + (x > 1 && second[x - 2] && down[c - 2] ? NEXT : 0);
  };
  // Coming to a point one way and leaving it another: straight over what others do there, or a turn on it.
  const at = (cell: number, d: number, e: number) => (d === e
    ? CROSS * (d % 2 ? steep[cell] : flat[cell]) + TOUCH * turns[cell]
    : BEND + TOUCH * (flat[cell] + steep[cell] + turns[cell]));

  const best = new Float64Array(n * 4), seen = new Int32Array(n * 4), before = new Int32Array(n * 4);
  let round = 0;
  /** The cheapest way for an arrow, the sides named in `not` being dear: `out` 0 to 3 to leave by, 4 to 7 to come in by. */
  const find = (a: End, not: number[] = []): Way | null => {
    round++;
    const self = a.from === a.to;
    const dear = (box: string, p: Port, k: number) => p.cost + SHARE * (taken.get(portKey(box, p)) ?? 0) + (not.includes(p.side + k) ? SHARE : 0);
    // An arrow from a step to itself is a loop at its upper right corner: out at the side, in at the top.
    const starts = portsOf(boxes[a.from], LEAVES).filter((p) => !self || p.side === 1);
    const ends = portsOf(boxes[a.to], COMES).filter((p) => !self || p.side === 0);
    const byCell = new Map<number, { p: Port; cost: number; dir: number }[]>();
    for (const p of ends) {
      const c = cellOf(p.gx, p.gy);
      byCell.set(c, [...(byCell.get(c) ?? []), { p, cost: dear(a.to, p, 4), dir: (p.side + 2) % 4 }]);
    }
    const tl = Math.min(...ends.map((p) => p.gx)), tr = Math.max(...ends.map((p) => p.gx)), tt = Math.min(...ends.map((p) => p.gy)), tb = Math.max(...ends.map((p) => p.gy));
    // The least that is still to pay from a point, going `d`: the way to the other box's ports, and a turn if one is
    // needed. The way counts for a little more than it is, so that between boxes very far apart the search goes there
    // and not over the thousands of points between them that are as good; it costs a path 2% of its length at most.
    const left = (x: number, y: number, d: number) => {
      const gx = xs[x], gy = ys[y];
      const side = gx < tl ? tl - gx : gx > tr ? gx - tr : 0, high = gy < tt ? tt - gy : gy > tb ? gy - tb : 0;
      return (side + high) * 1.02 + ((side && high) || (side && d % 2 === 0) || (high && d % 2) ? BEND : 0);
    };
    const queue = new Cheapest();
    const startOf = new Map<number, Port>();
    const reach = (state: number, cost: number, from: number, x: number, y: number) => {
      if (seen[state] === round && best[state] <= cost) return false;
      seen[state] = round; best[state] = cost; before[state] = from;
      queue.push(state, cost + left(x, y, state & 3));
      return true;
    };
    for (const p of starts) {
      const cell = cellOf(p.gx, p.gy), state = cell * 4 + p.side;
      if (reach(state, dear(a.from, p, 0) + ground[cell], -1, cell % w, (cell / w) | 0)) startOf.set(state, p);
    }
    let end: { state: number; cost: number; p: Port } | null = null;
    while (queue.size) {
      const [state, guess] = queue.pop();
      if (end && guess >= end.cost) break;
      const cell = state >> 2, d = state & 3, cost = best[state];
      const x = cell % w, y = (cell / w) | 0;
      const still = left(x, y, d);
      if (guess > cost + still + 1e-9) continue;
      const near = still <= BEND ? byCell.get(cell) : undefined;
      if (near) for (const g of near) {
        if ((g.dir + 2) % 4 === d) continue;
        // The head needs a straight piece to stand on: a turn right at the box costs more.
        const total = cost + at(cell, d, g.dir) + g.cost + (d === g.dir ? 0 : ground[cell]);
        if (!end || total < end.cost) end = { state, cost: total, p: g.p };
      }
      for (let e = 0; e < 4; e++) {
        if (e === (d + 2) % 4) continue;
        const nx = x + DX[e], ny = y + DY[e];
        if (nx < 0 || ny < 0 || nx >= w || ny >= h) continue;
        const to = cell + step[e], long = Math.abs(xs[nx] - xs[x] + ys[ny] - ys[y]);
        reach(to * 4 + e, cost + long + at(cell, d, e) + SHARE * along(cell, e) + beside(cell, x, e) + ground[to], state, nx, ny);
      }
    }
    if (!end) return null;
    const cells: number[] = [];
    let s = end.state;
    for (;;) { cells.push(s >> 2); if (before[s] < 0) break; s = before[s]; }
    const pts = corners(cells.reverse().map((c) => ({ x: xs[c % w], y: ys[(c / w) | 0] })));
    return { from: startOf.get(s)!, to: end.p, turns: pts.map((p) => [p.x, p.y]) };
  };
  // Puts an arrow's way on the grid (by 1) or takes it off again (by -1).
  const mark = (a: End, way: Way, by: 1 | -1) => {
    const cells = [cellOf(...way.turns[0])];
    for (const t of way.turns.slice(1)) {
      const to = cellOf(...t);
      let c = cells[cells.length - 1];
      const by1 = Math.abs(to - c) < w && ((to / w) | 0) === ((c / w) | 0) ? Math.sign(to - c) : Math.sign(to - c) * w;
      while (c !== to) { c += by1; cells.push(c); }
    }
    const dirs = cells.slice(1).map((c, i) => (c - cells[i] === 1 ? 1 : c - cells[i] === -1 ? 3 : c > cells[i] ? 2 : 0));
    cells.forEach((c, i) => {
      const came = i ? dirs[i - 1] : way.from.side, goes = i < dirs.length ? dirs[i] : (way.to.side + 2) % 4;
      if (came !== goes) turns[c] += by; else if (goes % 2) flat[c] += by; else steep[c] += by;
      if (i < dirs.length) {
        if (goes === 1) right[c] += by; else if (goes === 3) right[c - 1] += by; else if (goes === 2) down[c] += by; else down[c - w] += by;
      }
    });
    for (const k of [portKey(a.from, way.from), portKey(a.to, way.to)]) taken.set(k, (taken.get(k) ?? 0) + by);
  };
  const far = (a: End) => { const p = centre(boxes[a.from]), q = centre(boxes[a.to]); return Math.abs(p.x - q.x) + Math.abs(p.y - q.y); };
  for (const a of drawn) { const way = laid.get(a.id); if (way) mark(a, way, 1); }
  const order = drawn.filter((a) => !laid.has(a.id)).sort((a, b) => far(a) - far(b));
  for (let pass = was ? 1 : 0; pass < 2; pass++) {
    for (const a of order) {
      const old = laid.get(a.id);
      if (old) mark(a, old, -1);
      let way = find(a);
      // Between boxes close together an arrow can be too short for its word: one that leaves or comes in at another side
      // is taken instead when that has room for it.
      if (way && pass === 1 && a.from !== a.to && !roomFor(pointsOf(way), a.text, all)) {
        for (const not of [[way.from.side], [way.to.side + 4], [way.from.side, way.to.side + 4]]) {
          const other = find(a, not);
          if (other && roomFor(pointsOf(other), a.text, all) && !all.some((b) => through(pointsOf(other), b))) { way = other; break; }
        }
      }
      if (way) { laid.set(a.id, way); mark(a, way, 1); }
    }
  }
  return laid;
}

// Points of its own each time: `settle` moves them, and the way may be drawn again.
const pointsOf = (w: Way): Pt[] => corners([{ ...w.from.at }, ...w.turns.map(([x, y]) => ({ x: x * LANE, y: y * LANE })), { ...w.to.at }]);
export const through = (pts: Pt[], b: Box) => lines(pts).some((l) => l.l < b.r - 2 && l.r > b.l + 2 && l.t < b.b - 2 && l.b > b.t + 2);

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
    // The piece before it gets longer or shorter by that: never so short that it turns back into its own box.
    const n = pts[2 * j - i], was = n ? pts[j][k] - n[k] : 0;
    if (n && ((was + off) * was <= 0 || Math.abs(was + off) < Math.min(Math.abs(was), LANE / 2))) return;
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

/** How long a path is, along its corners. */
export const lengthOf = (pts: Pt[]) => pts.slice(1).reduce((s, p, i) => s + Math.abs(p.x - pts[i].x) + Math.abs(p.y - pts[i].y), 0);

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

// The places a word can have along its arrow: on the line where the line can still be seen before and after it, with its
// head, or else beside it.
type Place = { p: Pt; box: Box; gone: number; aside: boolean };
const HEAD = 15, TAIL = 5, ASIDE = 5;
function placesFor(pts: Pt[], text: string): Place[] {
  const out: Place[] = [];
  let gone = 0;
  for (let i = 1; i < pts.length; i++) {
    const [p, q] = [pts[i - 1], pts[i]];
    const long = Math.abs(q.x - p.x) + Math.abs(q.y - p.y), up = p.x === q.x;
    const size = wordBox(p, text), half = (up ? size.b - size.t : size.r - size.l) / 2, off = (up ? size.r - size.l : size.b - size.t) / 2 + ASIDE;
    const lo = half + (i === 1 ? TAIL : 10), hi = long - half - (i === pts.length - 1 ? HEAD : 10);
    // Close together near the step it leaves, further apart along a very long arrow.
    for (let t = 0; t <= long; t += Math.max(8, (gone + t) / 60)) {
      const at = { x: p.x + (q.x - p.x) * t / long, y: p.y + (q.y - p.y) * t / long };
      if (t >= lo && t <= hi) out.push({ p: at, box: wordBox(at, text), gone: gone + t, aside: false });
      for (const s of [1, -1]) {
        const by = { x: at.x + (up ? s * off : 0), y: at.y + (up ? 0 : s * off) };
        out.push({ p: by, box: wordBox(by, text), gone: gone + t, aside: true });
      }
    }
    gone += long;
  }
  return out;
}
/** Whether an arrow has a place for its word that no box covers. */
function roomFor(pts: Pt[], text: string, boxes: Box[]): boolean {
  return !text || placesFor(pts, text).some((x) => boxes.every((b) => overlap(x.box, b) === 0));
}

/** Where each arrow's word goes: on its own arrow, or right beside it, near where it leaves its step, at the first place
 *  that lies over no other word, no box and no other arrow; failing that, where it lies over the least. The words in
 *  `stay` have their place already. */
export function placeWords(paths: Record<string, Pt[]>, arrows: { id: string; text: string }[], boxes: Box[], stay: Record<string, Pt> = {}): Record<string, Pt> {
  const others = Object.entries(paths).flatMap(([id, pts]) => lines(pts).map((box) => ({ id, box })));
  const placed: Box[] = arrows.flatMap((a) => (stay[a.id] ? [wordBox(stay[a.id], a.text)] : []));
  const out: Record<string, Pt> = { ...stay };
  const all = arrows.filter((a) => a.text && !stay[a.id] && (paths[a.id]?.length ?? 0) > 1).map((a) => ({ ...a, pts: paths[a.id], long: lengthOf(paths[a.id]) })).sort((a, b) => a.long - b.long);
  for (const a of all) {
    const want = Math.min(a.long / 2, 72 + a.text.length * 3.3);
    let best: { p: Pt; box: Box; cost: number } | null = null;
    // The places nearest to the wanted one first, so that the search can end where no other can be better.
    const places = placesFor(a.pts, a.text).map((x) => ({ ...x, cost: Math.abs(x.gone - want) * 0.5 + (x.aside ? 40 : 0) })).sort((x, y) => x.cost - y.cost);
    for (const { p, box, cost: first } of places) {
      if (best && first >= best.cost) break;
      let cost = first;
      for (const o of placed) cost += 40 * overlap(box, o);
      for (const o of boxes) cost += 40 * overlap(box, o);
      for (const o of others) if (o.box.l < box.r && o.box.r > box.l && o.box.t < box.b && o.box.b > box.t && o.id !== a.id) cost += 8 * overlap(box, o.box);
      if (!best || cost < best.cost) best = { p, box, cost };
    }
    if (best) { out[a.id] = best.p; placed.push(best.box); }
  }
  return out;
}

/** Every arrow's path and the place of its word. */
export function drawArrows(boxes: Record<string, Box>, arrows: ArrowIn[]): Drawing {
  const drawn = arrows.filter((a) => boxes[a.from] && boxes[a.to]);
  const ways = layArrows(boxes, drawn);
  const paths = settle(Object.fromEntries(drawn.flatMap((a) => { const way = ways.get(a.id); return way ? [[a.id, pointsOf(way)]] : []; })), boxes, drawn);
  const words = placeWords(paths, drawn, Object.values(boxes));
  return { boxes, ways, ends: new Map(drawn.map((a) => [a.id, a])),
    arrows: Object.fromEntries(Object.entries(paths).map(([id, points]) => [id, { points, word: words[id] ?? points[0] }])) };
}

/** The same drawing with only the arrows in `again` laid once more, among the others as they are drawn now. */
export function drawAgain(was: Drawing, again: Set<string>): Drawing {
  const { boxes, ends } = was, drawn = [...ends.values()], theirs = drawn.filter((a) => again.has(a.id));
  const ways = layArrows(boxes, drawn, was, again);
  const paths = Object.fromEntries(Object.entries(was.arrows).map(([id, a]) => { const way = again.has(id) && ways.get(id); return [id, way ? pointsOf(way) : a.points]; }));
  settle(paths, boxes, theirs);
  const words = placeWords(paths, drawn, Object.values(boxes), Object.fromEntries(Object.entries(was.arrows).flatMap(([id, a]) => (again.has(id) ? [] : [[id, a.word]]))));
  return { boxes, ways, ends, arrows: Object.fromEntries(Object.entries(was.arrows).map(([id, a]) => [id, again.has(id) ? { points: paths[id], word: words[id] ?? paths[id][0] } : a])) };
}
