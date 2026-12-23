import { memo, useCallback, useEffect, useMemo, useRef, useState, type RefObject } from "react";
import {
  Background, BackgroundVariant, BaseEdge, Controls, EdgeLabelRenderer, Handle, MarkerType, NodeChangeset, Position, ReactFlow,
  useNodesInitialized, useReactFlow, useViewportStore, type Connection, type Edge as FlowEdge, type EdgeProps, type Node, type NodeProps,
} from "@xyflow/react";
import { Flag, Lock } from "lucide-react";
import { AgentAvatar } from "@/components/workbench/agent-avatar";
import { cn } from "@/lib/utils";
import { CATEGORY_DOT } from "../../lib/workflows";
import type { Edge, Step } from "../../lib/workflowText";
import { drawArrows, pathOf, wordBox, type Drawing, type Pt } from "./arrows";
import { placeMissing, type Positions } from "./layout";

type StepData = { step: Step; start: boolean; agentName: string };
type StepNode = Node<StepData, "step">;

// A box's width, and its height until it has been measured.
const W = 200, H = 86;

const StepBox = memo(function StepBox({ data, selected }: NodeProps<StepNode>) {
  const { step, start, agentName } = data;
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

type Word = { id: string; from: string; text: string; at: Pt; look: string };

/** The arrows' words, in a layer of their own over all the arrows, so no arrow is drawn through a word. */
function Words({ words, onPick, onOver }: { words: Word[]; onPick: (from: string) => void; onOver: (id: string | null) => void }) {
  return (
    <EdgeLabelRenderer>
      <svg className="wf-words" aria-hidden>
        {words.map((w) => {
          const b = wordBox(w.at, w.text);
          return (
            <g key={w.id} data-arrow={w.id} className={cn("wf-word", w.look)} onClick={() => onPick(w.from)} onMouseEnter={() => onOver(w.id)} onMouseLeave={() => onOver(null)}>
              <rect x={b.l} y={b.t} width={b.r - b.l} height={b.b - b.t} rx={4} />
              <text x={w.at.x} y={w.at.y} textAnchor="middle" dominantBaseline="central">{w.text}</text>
            </g>
          );
        })}
      </svg>
    </EdgeLabelRenderer>
  );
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

export function Graph({ steps, edges, start, positions, agents, selected, readOnly, onSelect, onMoved, onConnect, onEdgeClick }: {
  steps: Step[]; edges: Edge[]; start: string; positions: Positions; agents: Record<string, string>; selected: string | null;
  readOnly: boolean; onSelect: (id: string | null) => void; onMoved: (p: Positions) => void;
  onConnect: (from: string, to: string) => void; onEdgeClick: (from: string) => void;
}) {
  const [nodes, setNodes] = useState<StepNode[]>([]);
  const placed = useMemo(() => placeMissing(steps, edges, start, positions), [steps, edges, start, positions]);
  // The boxes follow the text; a box the person is dragging keeps where the drag has it.
  useEffect(() => {
    setNodes((was) => steps.map((s) => {
      const old = was.find((n) => n.id === s.id);
      return {
        id: s.id, type: "step", position: old?.dragging ? old.position : placed[s.id], selected: s.id === selected,
        data: { step: s, start: s.id === start, agentName: s.agent ? agents[s.agent] ?? s.agent : "" }, dragging: old?.dragging,
        // Its size as last measured is kept: React Flow hides a box with none until it has measured it again, so without
        // this every box went away for a moment, and took no press, at each change of the text.
        measured: old?.measured,
      };
    }));
  }, [steps, placed, start, selected, agents]);
  const nodesRef = useRef(nodes);
  nodesRef.current = nodes;
  const arrows = useMemo(() => edges.filter((e) => steps.some((s) => s.id === e.to)).map((e, i) => ({
    id: `${e.from}-${e.kind}-${e.word}-${i}`, from: e.from, to: e.to, kind: e.kind,
    text: e.kind === "outcome" ? e.word : e.kind === "on_cap" ? "too many visits" : e.kind === "on_stall" ? "too long here" : "moves on",
  })), [edges, steps]);
  // Where each arrow runs: worked out again when a box moves or changes its size, and not when one is only picked. While
  // a box is dragged only the arrows it has to do with are, for each move of the hand; all of them once it is let go.
  const dragging = nodes.some((n) => n.dragging);
  const places = JSON.stringify(nodes.map((n) => [n.id, Math.round(n.position.x), Math.round(n.position.y), Math.round(n.measured?.width ?? W), Math.round(n.measured?.height ?? H)]));
  const drawing = useRef<Drawing>(null!);
  const ways = useMemo(() => {
    const boxes = Object.fromEntries((JSON.parse(places) as [string, number, number, number, number][]).map(([id, x, y, w, h]) => [id, { l: x, t: y, r: x + w, b: y + h }]));
    drawing.current = drawArrows(boxes, arrows, dragging ? drawing.current : undefined);
    return drawing.current.arrows;
  }, [places, arrows, dragging]);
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
  // The ones that stand out are drawn last, over the others.
  const flowEdges = useMemo<FlowEdge<ArrowData>[]>(() => [...arrows].sort((a, b) => Number(look(a) === "wf-lit") - Number(look(b) === "wf-lit")).map((a) => {
    const lit = look(a);
    return {
      id: a.id, source: a.from, target: a.to, type: "arrow",
      ariaLabel: `${nameOf(a.from)}, ${a.text}: to ${nameOf(a.to)}`,
      className: cn("wf-edge", a.kind !== "outcome" && "wf-edge-auto", lit),
      markerEnd: { type: MarkerType.ArrowClosed, color: lit === "wf-lit" ? "var(--primary)" : "var(--muted-foreground)", width: 16, height: 16 },
      data: { from: a.from, d: pathOf(ways[a.id]?.points ?? []) },
    };
  }), [arrows, ways, look, nameOf]);
  const words = useMemo<Word[]>(() => arrows.flatMap((a) => (ways[a.id]
    ? [{ id: a.id, from: a.from, text: a.text, at: ways[a.id].word, look: cn(a.kind !== "outcome" && "wf-word-auto", look(a)) }] : [])), [arrows, ways, look]);
  const pointAt = useCallback((id: string | null) => setOver(id ? { arrow: id } : null), [setOver]);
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
      <Words words={words} onPick={onEdgeClick} onOver={pointAt} />
      <FollowSteps ids={steps.map((s) => s.id).join(" ")} box={box} drawing={drawing} selected={selected} />
    </ReactFlow>
  );
}
