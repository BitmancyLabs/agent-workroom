import { memo, useCallback, useEffect, useMemo, useReducer, useRef, useState, type RefObject } from "react";
import {
  Background, BackgroundVariant, BaseEdge, Controls, EdgeLabelRenderer, Handle, MarkerType, NodeChangeset, Position, ReactFlow,
  useNodesInitialized, useReactFlow, useViewportStore, type Connection, type Edge as FlowEdge, type EdgeProps, type Node, type NodeProps,
} from "@xyflow/react";
import { Flag, Lock } from "lucide-react";
import { AgentAvatar } from "@/components/workbench/agent-avatar";
import { cn } from "@/lib/utils";
import { CATEGORY_DOT, useWorkflowItems } from "../../lib/workflows";
import { final, moveTarget } from "../../lib/workflowModel";
import type { Edge, Step } from "../../lib/workflowText";
import { drawArrows, lengthOf, pathOf, wordBox, type ArrowIn, type ArrowOut, type Box, type Drawing } from "./arrows";
import { Flowing, still } from "./Flowing";
import { itemsIn, takenNow } from "../../lib/workflowItems";
import { placeMissing, type Positions } from "./layout";
import { follow, glided, hold, offFrom, type Moving, type Off } from "./moving";

export const builtFrom = PAGE_SOURCE;

type StepData = { step: Step; start: boolean; agentName: string; here: number; working: number };
type StepNode = Node<StepData, "step">;

// A box's width, and its height until it has been measured.
const W = 200, H = 86;

const StepBox = memo(function StepBox({ data, selected }: NodeProps<StepNode>) {
  const { step, start, agentName, here, working } = data;
  const items = `${here} item${here === 1 ? "" : "s"} here${working ? `, ${working === here ? "" : `${working} `}being worked on` : ""}`;
  return (
    <div
      data-step={step.id}
      className={cn(
        "wf-step group relative rounded-xl border bg-card px-3 py-2.5 text-card-foreground wb-lift",
        "motion-safe:transition-[box-shadow,border-color] motion-safe:duration-[var(--wb-dur-micro)]",
        selected ? "border-primary ring-2 ring-primary/40" : "border-border hover:border-primary/40",
      )}
      style={{ width: W }}
    >
      <Handle type="target" position={Position.Top} aria-label={`Into ${step.name}`} />
      <div className="flex items-center gap-2">
        <span aria-hidden className={cn("size-2 shrink-0 rounded-full", CATEGORY_DOT[step.category] ?? "bg-muted-foreground")} />
        <span className="min-w-0 flex-1 truncate text-sm font-semibold" title={step.about ? `${step.name}: ${step.about}` : step.name}>{step.name || step.id}</span>
        {here > 0 && (
          <span className={cn("wf-here inline-flex h-4 shrink-0 items-center gap-1.5 rounded-full px-1.5 text-[10px] font-semibold wb-num", working ? "bg-primary/10 text-primary" : "bg-muted text-muted-foreground")} title={items}>
            {working > 0 && <span className="size-1.5 rounded-full bg-primary wb-live" aria-hidden />}<span aria-hidden>{here}</span><span className="sr-only">{items}</span>
          </span>
        )}
        {step.manual === false && <Lock className="size-3.5 shrink-0 text-muted-foreground" aria-label="Only the workflow moves items here" />}
      </div>
      {step.about && <p className="wf-step-about mt-1 line-clamp-2 text-[11px] leading-snug text-muted-foreground">{step.about}</p>}
      <div className="mt-1.5 flex items-center gap-2">
        <span className="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">{step.id}</span>
        {start && <span className="inline-flex items-center gap-1 rounded-full bg-primary/10 px-1.5 py-0.5 text-[10px] font-semibold text-primary"><Flag className="size-3" />Start</span>}
        {agentName && <AgentAvatar name={agentName} className="size-5 text-[9px]" />}
      </div>
      <Handle type="source" position={Position.Bottom} aria-label={`Out of ${step.name}: drag to another step to add an outcome`} />
    </div>
  );
});
const nodeTypes = { step: StepBox };

// ------------------------------------------------------------------ the arrows
type ArrowData = { from: string; d: string };

/** An arrow along the way arrows.ts found for it. A band in the card's colour under it cuts the arrows it crosses, so
 *  a crossing reads as one passing over the other. */
function Arrow({ id, data, markerEnd, interactionWidth }: EdgeProps<FlowEdge<ArrowData>>) {
  if (!data?.d) return null;
  return (
    <>
      <path d={data.d} className="wf-edge-gap" />
      <BaseEdge id={id} path={data.d} markerEnd={markerEnd} interactionWidth={interactionWidth} />
    </>
  );
}
const edgeTypes = { arrow: Arrow };

type Said = { id: string; from: string; text: string; at: { x: number; y: number }; look: string };

/** One arrow's word. Drawn again only when its own place or look changes, not for each word at each move of a box. */
const Word = memo(function Word({ id, from, text, x, y, look, onPick, onOver }: Omit<Said, "at"> & { x: number; y: number; onPick: (from: string) => void; onOver: (id: string | null) => void }) {
  const b = wordBox({ x: 0, y: 0 }, text);
  return (
    <g data-arrow={id} className={cn("wf-word", look)} transform={`translate(${x},${y})`} onClick={() => onPick(from)} onMouseEnter={() => onOver(id)} onMouseLeave={() => onOver(null)}>
      <rect x={b.l} y={b.t} width={b.r - b.l} height={b.b - b.t} rx={4} />
      <text textAnchor="middle" dominantBaseline="central">{text}</text>
    </g>
  );
});

/** The arrows' words, in a layer of their own over all the arrows, so no arrow is drawn through a word. */
function Words({ words, onPick, onOver }: { words: Said[]; onPick: (from: string) => void; onOver: (id: string | null) => void }) {
  return (
    <EdgeLabelRenderer>
      <svg className="wf-words" aria-hidden>
        {words.map(({ at, ...w }) => <Word key={w.id} {...w} x={at.x} y={at.y} onPick={onPick} onOver={onOver} />)}
      </svg>
    </EdgeLabelRenderer>
  );
}

// How long an arrow glides to a new way, and how often at most one is laid anew while a box is dragged.
const GLIDE = 240, LAY = 100;
// How long the hand holds a dragged box still before an arrow that was left as it was, though not good, is laid anew.
const HELD = 200;

/** Where the arrows run and their words stand, as drawn at this moment. All are laid when a box is let go, changes its
 *  size, or the steps change. While a box is dragged its arrows stretch along with it instead (moving.ts); from one way
 *  to another an arrow glides. */
function useWays(boxes: Record<string, Box>, arrows: ArrowIn[], dragging: boolean) {
  const drawing = useRef<Drawing>(null!);
  const moving = useRef<Moving | null>(null);
  const shown = useRef<Record<string, ArrowOut>>({});
  const glides = useRef(new Map<string, { off: Off; from: number }>());
  const laidAt = useRef(0);
  // Counts the times the hand came to rest during a drag.
  const [rests, atRest] = useReducer((n: number) => n + 1, 0);
  const rested = useRef(rests);
  useEffect(() => {
    if (!dragging) return;
    const t = setTimeout(atRest, HELD);
    return () => clearTimeout(t);
  }, [boxes, dragging]);
  const target = useMemo(() => {
    const now = performance.now(), was = moving.current, rest = rests !== rested.current;
    rested.current = rests;
    let laid: string[] = [];
    if (dragging && drawing.current && (was ? was.drawing.ends : drawing.current.ends).size === arrows.length && arrows.every((a) => drawing.current.ends.get(a.id) === a)) {
      const next = follow(was ?? hold(drawing.current), boxes, rest || now - laidAt.current > LAY, rest);
      moving.current = next;
      drawing.current = next.drawing;
      laid = next.laid;
      if (laid.length) laidAt.current = now;
    } else {
      moving.current = null;
      drawing.current = drawArrows(boxes, arrows);
      // Let go: from where the drag left them. Otherwise there is nothing a person would follow with the eye.
      if (was && !dragging) laid = Object.keys(drawing.current.arrows); else glides.current.clear();
    }
    if (still()) glides.current.clear();
    else for (const id of laid) {
      const off = shown.current[id] && offFrom(shown.current[id], drawing.current.arrows[id]);
      if (off) glides.current.set(id, { off, from: now }); else glides.current.delete(id);
    }
    return drawing.current.arrows;
  }, [boxes, arrows, dragging, rests]);
  // One more drawing for each frame of the screen while an arrow glides.
  const [frame, next] = useReducer((n: number) => n + 1, 0);
  const ways = useMemo(() => {
    const now = performance.now();
    if (!glides.current.size) return target;
    const out = { ...target };
    for (const [id, g] of glides.current) {
      const gone = (now - g.from) / GLIDE, left = (1 + Math.cos(Math.PI * gone)) / 2;
      if (gone >= 1 || !target[id]) glides.current.delete(id); else out[id] = glided(target[id], g.off, left);
    }
    return out;
  }, [target, frame]);
  shown.current = ways;
  useEffect(() => {
    if (!glides.current.size) return;
    const f = requestAnimationFrame(next);
    return () => cancelAnimationFrame(f);
  }, [ways]);
  return { ways, drawing };
}

// The view takes in every box when the graph is drawn and when a step comes or goes, so a new one is never drawn out of
// sight. A graph too tall or wide for that at a size whose words can still be read is shown from its top and left, or
// further on if the start is not there: never with the start out of sight.
// Afterwards the view is moved only to keep the step that is picked in sight: its panel opens over or beside the graph.
const FIT = { padding: 0.08, maxZoom: 1, minZoom: 0.75 };
const EDGE = 24;
function FollowSteps({ ids, box, drawing, selected }: { ids: string; box: RefObject<HTMLDivElement | null>; drawing: RefObject<Drawing>; selected: string | null }) {
  const rf = useReactFlow<StepNode>();
  const ready = useNodesInitialized();
  const width = useViewportStore((s) => s.width), height = useViewportStore((s) => s.height);
  // With the boxes this small a finger on one lands on a dot at its edge, and draws an arrow instead of moving the box:
  // the dots take a finger again once the view is nearer (ui.css).
  const far = useViewportStore((s) => s.transform[2] < 0.7);
  useEffect(() => { box.current?.classList.toggle("wf-far", far); }, [box, far]);
  // The steps the view was fitted to: it is fitted again only when they change, not each time the boxes are measured.
  const fitted = useRef<string | null>(null);
  useEffect(() => {
    if (!ready || fitted.current === ids) return;
    const initial = fitted.current === null;
    const duration = initial ? 0 : 200;
    // Marked fitted only when the fit is made: a timer cleared first (the new box was not measured yet, so `ready`
    // went false and back) leaves the steps unfitted, and the next run fits them.
    const t = setTimeout(() => {
      const el = box.current, nodes = rf.getNodes();
      if (!el || !nodes.length) return;
      fitted.current = ids;
      // The boxes, and the arrows that go around them with their words.
      const r = rf.getNodesBounds(nodes.map((n) => n.id));
      const pts = Object.entries(drawing.current.arrows).flatMap(([id, a]) => {
        const word = wordBox(a.word, drawing.current.ends.get(id)?.text ?? "");
        return [...a.points, { x: word.l, y: word.t }, { x: word.r, y: word.b }];
      });
      const x = Math.min(r.x, ...pts.map((p) => p.x)), y = Math.min(r.y, ...pts.map((p) => p.y));
      const b = { x, y, width: Math.max(r.x + r.width, ...pts.map((p) => p.x)) - x, height: Math.max(r.y + r.height, ...pts.map((p) => p.y)) - y };
      const [w, h] = [el.clientWidth, el.clientHeight];
      const zoom = Math.min(FIT.maxZoom, Math.max(FIT.minZoom, Math.min(w / (b.width * (1 + 2 * FIT.padding)), h / (b.height * (1 + 2 * FIT.padding)))));
      const wide = b.width * zoom > w * (1 - FIT.padding), tall = b.height * zoom > h * (1 - FIT.padding);
      let left = wide ? EDGE - b.x * zoom : (w - b.width * zoom) / 2 - b.x * zoom, top = tall ? EDGE - b.y * zoom : (h - b.height * zoom) / 2 - b.y * zoom;
      const first = nodes.find((n) => n.data.start);
      if (first) {
        left -= Math.max(0, (first.position.x + (first.measured?.width ?? W)) * zoom + left - (w - EDGE));
        top -= Math.max(0, (first.position.y + (first.measured?.height ?? H)) * zoom + top - (h - EDGE));
      }
      void rf.setViewport({ zoom, x: left, y: top }, { duration });
    }, initial ? 0 : 60);
    return () => clearTimeout(t);
  }, [ids, ready, rf, box, drawing]);
  useEffect(() => {
    if (!selected || !ready) return;
    // After the fit above, and once the panel that a pick opens is there.
    const t = setTimeout(() => {
      const el = box.current, n = rf.getInternalNode(selected);
      if (!el || !n || n.dragging) return;
      const { x, y, zoom } = rf.getViewport(), all = el.getBoundingClientRect();
      const over = document.getElementById("wf-panel")?.getBoundingClientRect();
      const right = over && over.left < all.right && over.right > all.left ? over.left - all.left : all.width;
      const [l, t2] = [n.position.x * zoom + x, n.position.y * zoom + y];
      const [r, b] = [l + (n.measured.width ?? W) * zoom, t2 + (n.measured.height ?? H) * zoom];
      // A box larger than the room it has shows its start.
      const by = (lo: number, hi: number, room: number) => (lo < EDGE || hi - lo > room - 2 * EDGE ? EDGE - lo : hi > room - EDGE ? room - EDGE - hi : 0);
      const [dx, dy] = [by(l, r, right), by(t2, b, all.height)];
      if (dx || dy) void rf.setViewport({ zoom, x: x + dx, y: y + dy }, { duration: 200 });
    }, 320);
    return () => clearTimeout(t);
  }, [selected, ready, width, height, rf, box]);
  return null;
}

const NONE: string[] = [];
// Whether what the person writes is the only thing that takes an item along this arrow.
const byMessage = (steps: Step[], e: Edge) => {
  const on = Object.entries((steps.find((s) => s.id === e.from)?.on ?? {}) as Record<string, unknown>);
  const by = on.filter(([, does]) => Array.isArray(does) && does.some((a) => moveTarget(a) === e.to)).map(([when]) => when);
  return by.length === 1 && by[0] === "comment";
};
export function Graph({ org, id, steps, edges, start, positions, agents, selected, readOnly, onSelect, onMoved, onConnect, onEdgeClick }: {
  org: string; id: string; steps: Step[]; edges: Edge[]; start: string; positions: Positions; agents: Record<string, string>; selected: string | null;
  readOnly: boolean; onSelect: (id: string | null) => void; onMoved: (p: Positions) => void;
  onConnect: (from: string, to: string) => void; onEdgeClick: (from: string) => void;
}) {
  const asked = useWorkflowItems(org, id), items = asked.data?.items;
  const [nodes, setNodes] = useState<StepNode[]>([]);
  const placed = useMemo(() => placeMissing(steps, edges, start, positions), [steps, edges, start, positions]);
  // The items in each step, the same until one of the numbers changes.
  const inSteps = JSON.stringify(itemsIn(items ?? []));
  // The boxes follow the text; a box the person is dragging keeps where the drag has it.
  useEffect(() => {
    const has = JSON.parse(inSteps) as ReturnType<typeof itemsIn>;
    setNodes((was) => steps.map((s) => {
      const old = was.find((n) => n.id === s.id);
      return {
        id: s.id, type: "step", position: old?.dragging ? old.position : placed[s.id], selected: s.id === selected,
        data: { step: s, start: s.id === start, agentName: s.agent ? agents[s.agent] ?? s.agent : "",
          // An item in a final step has ended its way.
          ...((!final(s) && has[s.id]) || { here: 0, working: 0 }) }, dragging: old?.dragging,
        // Its size as last measured is kept: React Flow hides a box with none until it has measured it again, so without
        // this every box went away for a moment, and took no press, at each change of the text.
        measured: old?.measured,
      };
    }));
  }, [steps, placed, start, selected, agents, inSteps]);
  const nodesRef = useRef(nodes);
  nodesRef.current = nodes;
  const arrows = useMemo(() => edges.filter((e) => steps.some((s) => s.id === e.to)).map((e, i) => ({
    id: `${e.from}-${e.kind}-${e.word}-${i}`, from: e.from, to: e.to, kind: e.kind,
    text: e.kind === "outcome" ? e.word : e.kind === "on_cap" ? "too many visits" : e.kind === "on_stall" ? "too long here" : byMessage(steps, e) ? "your message" : "moves on",
  })), [edges, steps]);
  // The same boxes until one moves or changes its size, and not new ones when one is only picked. In whole pixels but for
  // a box that is being dragged: its arrows keep to it exactly.
  const dragging = nodes.some((n) => n.dragging);
  const places = JSON.stringify(nodes.map((n) => [n.id, ...(n.dragging ? [n.position.x, n.position.y] : [Math.round(n.position.x), Math.round(n.position.y)]), Math.round(n.measured?.width ?? W), Math.round(n.measured?.height ?? H)]));
  const boxes = useMemo<Record<string, Box>>(() => Object.fromEntries((JSON.parse(places) as [string, number, number, number, number][]).map(([id, x, y, w, h]) => [id, { l: x, t: y, r: x + w, b: y + h }])), [places]);
  const { ways, drawing } = useWays(boxes, arrows, dragging);
  // The arrow, or the box with all its arrows, that the person points at or has picked stands out; the others step back.
  // Only a mouse points: after a tap the browser says that a mouse came there too, and never that it left.
  const [pointed, setPointed] = useState<{ arrow?: string; step?: string } | null>(null);
  const byMouse = useRef(true);
  const setOver = useCallback((to: { arrow?: string; step?: string } | null) => setPointed(byMouse.current ? to : null), []);
  // What was pointed at and has gone since (a step removed under the mouse) is pointed at no more, also when another
  // of the same id comes later.
  const over = pointed && (pointed.arrow ? arrows.some((a) => a.id === pointed.arrow) : steps.some((s) => s.id === pointed.step)) ? pointed : null;
  useEffect(() => { if (pointed && !over) setPointed(null); }, [pointed, over]);
  const look = useCallback((a: { id: string; from: string; to: string }) => {
    const lit = over?.arrow ? a.id === over.arrow : over?.step || selected ? [a.from, a.to].includes(over?.step ?? selected!) : null;
    return lit === null ? "" : lit ? "wf-lit" : "wf-dim";
  }, [over, selected]);
  const nameOf = useCallback((id: string) => steps.find((s) => s.id === id)?.name || id, [steps]);
  // The arrows by which the items being worked on now came.
  const takenKey = takenNow(items ?? [], arrows).join("\n");
  const taken = useMemo(() => new Set(takenKey.split("\n")), [takenKey]);
  // The ones that stand out are drawn last, over the others. An arrow whose way and look are as before is given as it was,
  // so that only the ones that move are drawn again.
  const drawn = useRef(new Map<string, { by: unknown[]; edge: FlowEdge<ArrowData> }>());
  const flowEdges = useMemo<FlowEdge<ArrowData>[]>(() => [...arrows].sort((a, b) => Number(look(a) === "wf-lit") - Number(look(b) === "wf-lit")).map((a) => {
    const lit = look(a), by = [a, ways[a.id], lit, nameOf, taken.has(a.id)], had = drawn.current.get(a.id);
    if (had?.by.every((x, i) => x === by[i])) return had.edge;
    const edge: FlowEdge<ArrowData> = {
      id: a.id, source: a.from, target: a.to, type: "arrow",
      ariaLabel: `${nameOf(a.from)}, ${a.text}: to ${nameOf(a.to)}`,
      className: cn("wf-edge", a.kind !== "outcome" && "wf-edge-auto", taken.has(a.id) && "wf-taken", lit),
      markerEnd: { type: MarkerType.ArrowClosed, color: lit === "wf-lit" || taken.has(a.id) ? "var(--primary)" : "var(--muted-foreground)", width: 16, height: 16 },
      data: { from: a.from, d: pathOf(ways[a.id]?.points ?? []) },
    };
    drawn.current.set(a.id, { by, edge });
    return edge;
  }), [arrows, ways, look, nameOf, taken]);
  const words = useMemo<Said[]>(() => arrows.flatMap((a) => (ways[a.id]
    ? [{ id: a.id, from: a.from, text: a.text, at: ways[a.id].word, look: cn(a.kind !== "outcome" && "wf-word-auto", look(a)) }] : [])), [arrows, ways, look]);
  const pointAt = useCallback((id: string | null) => setOver(id ? { arrow: id } : null), [setOver]);
  const paths = useMemo(() => Object.fromEntries(flowEdges.map((e) => [e.id, { d: e.data!.d, long: lengthOf(ways[e.id]?.points ?? []) }])), [flowEdges, ways]);
  const lit = useMemo(() => arrows.filter((a) => look(a) === "wf-lit").map((a) => a.id), [arrows, look]);
  const box = useRef<HTMLDivElement>(null);
  return (
    <ReactFlow<StepNode>
      ref={box}
      nodes={nodes}
      edges={flowEdges}
      nodeTypes={nodeTypes}
      edgeTypes={edgeTypes}
      onPointerOverCapture={(e) => { byMouse.current = e.pointerType !== "touch"; }}
      onKeyDown={(e) => {
        // Enter or space on a box or an arrow reached with the Tab key opens its step, as a click does.
        const at = e.target as Element;
        if (e.key !== "Enter" && e.key !== " ") return;
        const step = at.matches(".react-flow__node") ? at.getAttribute("data-id") : at.matches(".react-flow__edge") ? arrows.find((a) => a.id === at.getAttribute("data-id"))?.from : null;
        if (step) { e.preventDefault(); onSelect(step); }
      }}
      onNodesChange={(c: NodeChangeset<StepNode>) => setNodes((n) => new NodeChangeset<StepNode>(c.toArray().filter((x) => x.type !== "remove" && x.type !== "select")).applyTo(n))}
      onNodeDragStop={() => onMoved(Object.fromEntries(nodesRef.current.map((n) => [n.id, { x: Math.round(n.position.x), y: Math.round(n.position.y) }])))}
      onNodeClick={(_, n) => onSelect(n.id)}
      onPaneClick={() => onSelect(null)}
      onEdgeClick={(_, e) => onEdgeClick(e.source)}
      onEdgeMouseEnter={(_, e) => pointAt(e.id)}
      onEdgeMouseLeave={() => pointAt(null)}
      onNodeMouseEnter={(_, n) => setOver({ step: n.id })}
      onNodeMouseLeave={() => setOver(null)}
      onConnect={(c: Connection) => { if (!readOnly && c.source && c.target) onConnect(c.source, c.target); }}
      nodesConnectable={!readOnly}
      elevateEdgesOnSelect={false} // or a picked step's arrows would lie over the words
      deleteKeyCode={null}
      minZoom={0.2}
      maxZoom={1.75}
      proOptions={{ hideAttribution: false }}
      className="wf-graph"
    >
      <Background variant={BackgroundVariant.Dots} gap={20} size={1} />
      <Controls showInteractive={false} position="bottom-left" />
      <Flowing items={items} last={asked.data?.last ?? 0} fresh={asked.isFetchedAfterMount && asked.isSuccess} arrows={arrows} lit={dragging ? NONE : lit} paths={paths} />
      <Words words={words} onPick={onEdgeClick} onOver={pointAt} />
      <FollowSteps ids={steps.map((s) => s.id).join(" ")} box={box} drawing={drawing} selected={selected} />
    </ReactFlow>
  );
}
