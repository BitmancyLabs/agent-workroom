import { useMemo, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { useQuery } from "@tanstack/react-query";
import { ArrowRightLeft, Columns3, FolderPlus, Lock, MoreHorizontal, Play, Plus, Workflow as WorkflowIcon } from "lucide-react";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuGroup, DropdownMenuItem, DropdownMenuLabel, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { AgentAvatar } from "@/components/workbench/agent-avatar";
import { EmptyState } from "@/components/workbench/empty-state";
import { ErrorState } from "@/components/workbench/load-state";
import { Picker } from "@/components/workbench/picker";
import { NothingThere, WorkspaceChoice } from "@/components/app/workspace-choice";
import { cn } from "@/lib/utils";
import { act, api } from "../lib/api";
import { useAppState } from "../lib/appState";
import { placeOfRow } from "../lib/attempts";
import { byWorkspace, isInWorkspace, useLookedAt } from "../lib/here";
import { queryClient } from "../lib/query";
import { place, useNav, useRoute } from "../lib/route";
import { useOrgAgents } from "../lib/queries";
import { ago, useNow } from "../lib/time";
import { isResting, restWhy } from "../lib/words";
import { CATEGORY_DOT, nextMoveWords, useWorkflows, useWorkflowsLive, workflowPlace } from "../lib/workflows";
import { toast } from "../lib/toast";
import { openProjectDialog } from "../views/AddProject";
import { addedHere, noProjectYet } from "../views/Projects";
import { newTask } from "../lib/newTask";
import { CardBadge, CardPanel, stateOf } from "./CardPanel";
import { Page } from "./Page";

type Card = {
  id: number; title: string; state: string; step: string; current: boolean; created_ts: number; step_ts?: number; agent_name: string; named_agent: string;
  agent_on?: { name?: string } | null; step_name?: string;
  // The card of all attempts at one piece of work, and one that was not kept (lib/attempts.ts).
  try?: { words: string; choose: boolean; page: string }; attempt?: { words: string };
  status: {
    step: { id: string; name: string; category?: string; final?: boolean }; waiting: boolean; needs_person: boolean; held: boolean; why: string | null; busy: boolean;
    running: { action: string; since: number } | null; offered: { word: string; to: string }[];
  };
};
type Column = { id: string; name: string; category: string; final: boolean; manual: boolean; agent: string | null; about?: string | null; next_move?: string;
  stall_after?: string; on_stall?: string; max_items?: number; in_step?: number; tasks: Card[] };
type Board = {
  project: number; org: string; default: string; problem: string | null;
  workflow: { id: string; name: string; about: string; builtin: boolean; default: boolean };
  steps: Column[]; strays: Card[]; elsewhere: { org: string; workflow: string; tasks: number }[];
};

const KEY = "workroom.board.project";
const stored = () => { try { return Number(localStorage.getItem(KEY)) || 0; } catch { return 0; } };

const elapsed = (s: number) => {
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), x = s % 60;
  return h ? `${h}:${String(m).padStart(2, "0")}:${String(x).padStart(2, "0")}` : `${m}:${String(x).padStart(2, "0")}`;
};

export default function BoardPage() {
  const st = useAppState();
  const look = useLookedAt();
  const { whole: here } = look;
  type Project = { id: number; name: string; org?: string };
  // The projects of the workspace looked at, or all of them.
  const projects: Project[] = look.here?.projects ?? [];
  // Where the board is, in the address: #board?project=2&workflow=letters&card=7 opens that project's board on that
  // workflow with that card beside it, so a reload or a kept link comes back to it. Without them: the project of the open
  // organization this browser chose last, else its first, on its own workflow. A project the address names is opened also
  // when it is not in the workspace looked at.
  const route = useRoute();
  const { go, replace } = useNav();
  const pid = Number(route.query.project) || stored();
  const named: Project | undefined = here?.projects.find((p) => p.id === Number(route.query.project));
  const project = named ?? projects.find((p) => p.id === pid) ?? projects[0];
  const offered = !project || projects.includes(project) ? projects : [...projects, project];
  // With no workspace chosen, the menu has the projects under the names of theirs.
  const groups = here && !look.word ? byWorkspace(here, offered) : [];
  const option = (p: Project, group?: string) => ({ value: String(p.id), label: p.name, group });
  const wf = route.query.workflow ?? "";
  const opened = Number(route.query.card) || null;
  const at = (q: { project?: string | null; workflow?: string | null; card?: number | null; workspace?: string }) =>
    replace(place("board", [], { project: q.project === undefined ? route.query.project : q.project, workflow: q.workflow === undefined ? route.query.workflow : q.workflow,
      card: q.card === undefined ? route.query.card : q.card ? String(q.card) : null, workspace: q.workspace ?? route.query.workspace }));
  // The project on show stays while it is in the workspace chosen.
  const chooseWorkspace = (word: string) =>
    at(project && here && isInWorkspace(here, project, word) ? { workspace: word, project: String(project.id) } : { workspace: word, project: null, workflow: null, card: null });
  const setWf = (w: string) => at({ workflow: w || null, card: null });
  const openCard = (id: number | null) => at({ card: id });
  useWorkflowsLive(["board"]);
  const pick = (id: string) => { try { localStorage.setItem(KEY, id); } catch { /* private mode */ } at({ project: id, workflow: null, card: null }); };
  const board = useQuery<Board>({
    queryKey: ["board", project?.id ?? 0, wf],
    enabled: !!project,
    queryFn: () => api("GET", `/api/board?project=${project!.id}${wf ? `&workflow=${encodeURIComponent(wf)}` : ""}`),
  });
  const wfs = useWorkflows(project?.org || "default");
  const b = board.data;

  return (
    <Page
      title="Board"
      purpose="Every work item in the open project, in the steps of its workflow. Drag a card to move it; open one to see it and write to its agent beside the board."
      actions={project ? <Button className="wb-press wb-glow h-10 rounded-full px-4" onClick={() => newTask(project.id)}><Plus />New task</Button> : undefined}
    >
      {!here ? <BoardSkeleton />
        : !project && look.word ? <><WorkspaceChoice look={look} onChoose={chooseWorkspace} /><NothingThere icon={Columns3} look={look} what="project" /></>
        : !project ? (
          <div className="rounded-2xl border bg-card"><EmptyState icon={<Columns3 className="size-5" />} title={noProjectYet(here)} body={`A board shows the work items of a project. Add the folder agents work in first.${addedHere(here)}`}
            action={<Button className="rounded-full" onClick={() => openProjectDialog()}><FolderPlus />Add a project</Button>} /></div>
        ) : (
          <>
            <div className="flex flex-wrap items-center gap-2" id="board-bar">
              <WorkspaceChoice look={look} onChoose={chooseWorkspace} />
              <Picker name="board-project" label="Project" variant="chip" value={String(project.id)} onChange={pick}
                options={groups.length ? groups.flatMap((g) => g.its.map((p) => option(p, g.name))) : offered.map((p) => option(p))} />
              <Picker name="board-workflow" label="Workflow" variant="chip" value={b?.workflow.id ?? wf}
                onChange={(v) => setWf(v === b?.default ? "" : v)}
                options={(wfs.data?.workflows ?? []).filter((w) => w.ok).map((w) => ({
                  value: w.id, label: w.name ?? w.id, description: w.id === b?.default ? "new tasks of this project get this" : w.id,
                }))} />
              {b && (
                <Button id="board-open-workflow" variant="ghost" size="icon" className="size-8 rounded-full" aria-label={`Open the workflow ${b.workflow.name}`}
                  title="Open this workflow" onClick={() => go(workflowPlace(b.org, b.workflow.id))}><WorkflowIcon /></Button>
              )}
              {(b?.elsewhere ?? []).filter((e) => e.org === b?.org).map((e) => (
                <button key={e.workflow} type="button" onClick={() => setWf(e.workflow === b?.default ? "" : e.workflow)}
                  className="wb-press h-8 rounded-full border px-3 text-xs text-muted-foreground hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
                  <span className="wb-num">{e.tasks}</span> on {wfs.data?.workflows.find((w) => w.id === e.workflow)?.name ?? e.workflow}
                </button>
              ))}
            </div>
            {b?.problem && <p role="status" className="rounded-xl bg-wb-s-amber/10 px-4 py-3 text-sm">{b.problem}. The board shows the items still on it.</p>}
            {board.isLoading ? <BoardSkeleton />
              : board.isError ? <div className="rounded-2xl border bg-card"><ErrorState name="board" title="The board didn’t load" body={(board.error as Error).message} onRetry={() => void board.refetch()} /></div>
              : b && <Lanes board={b} queryKey={["board", project.id, wf]} tasks={st.tasks ?? []} projects={st.projects ?? []} projectId={project.id} onShow={(w) => setWf(w === b.default ? "" : w)}
                opened={opened} openCard={openCard} />}
          </>
        )}
    </Page>
  );
}

function BoardSkeleton() {
  return (
    <div role="status" aria-busy="true" className="flex gap-3 overflow-hidden">
      <span className="sr-only">Reading the board…</span>
      {[3, 2, 1].map((n, i) => (
        <div key={i} className="w-72 shrink-0 rounded-2xl bg-muted/50 p-3" aria-hidden>
          <span className="mb-3 block h-3 w-24 animate-pulse rounded bg-muted" />
          {Array.from({ length: n }, (_, j) => <span key={j} className="mb-2 block h-20 animate-pulse rounded-xl bg-muted" />)}
        </div>
      ))}
    </div>
  );
}

type Drag = { id: number; from: string; title: string; x: number; y: number; dx: number; dy: number; w: number; over: string | null };

const plainCard = (projects: { id: number; history?: unknown }[], app: any) => !!projects.find((p) => p.id === app?.project_id)?.history && !app?.several; // eslint-disable-line @typescript-eslint/no-explicit-any

function Lanes({ board, queryKey, tasks, projects, projectId, onShow, opened, openCard }: {
  board: Board; queryKey: unknown[]; tasks: any[]; projects: { id: number; history?: unknown }[]; projectId: number; onShow: (wf: string) => void; // eslint-disable-line @typescript-eslint/no-explicit-any
  opened: number | null; openCard: (id: number | null) => void;
}) {
  const [drag, setDrag] = useState<Drag | null>(null);
  const [open, setOpen] = useState<Record<string, boolean>>({});
  const [hover, setHover] = useState<string | null>(null);
  const dragged = useRef(false);
  const byId = useMemo(() => new Map(tasks.map((t) => [t.id, t])), [tasks]);
  const all = board.steps.flatMap((s) => s.tasks).concat(board.strays);
  const running = all.some((c) => c.status.busy || byId.get(c.id)?.state === "working");
  // Ticks once a second while something on the board runs, so the elapsed times move; otherwise twice a minute, for
  // how long each card has been in its step.
  const now = useNow(running ? 1000 : 30000);
  const total = all.length;
  const elsewhere = board.elsewhere.find((e) => e.org === board.org);
  const agents = useOrgAgents(board.org).data?.agents ?? [];
  const agentName = (id: string) => agents.find((a) => a.id === id)?.name || id;
  const openedCard = opened ? all.find((c) => c.id === opened) ?? null : null;

  const move = async (card: Card, to: string) => {
    if (card.step === to) return;
    const prev = queryClient.getQueryData<Board>(queryKey);
    if (prev) {
      queryClient.setQueryData<Board>(queryKey, {
        ...prev,
        steps: prev.steps.map((s) => ({
          ...s,
          tasks: s.id === to ? [...s.tasks.filter((t) => t.id !== card.id), { ...card, step: to }].sort((a, z) => a.id - z.id) : s.tasks.filter((t) => t.id !== card.id),
        })),
      });
    }
    try {
      await api("POST", `/api/tasks/${card.id}/move`, { step: to });
    } catch (e) {
      if (prev) queryClient.setQueryData(queryKey, prev);
      toast((e as Error).message, true);
    } finally {
      void queryClient.invalidateQueries({ queryKey: ["board"] });
    }
  };

  // A card is picked up by a pointer: a mouse once it moves a little, a finger after it rests on the card a moment,
  // so a swipe still scrolls the board. Where it is let go is the lane under the pointer.
  const down = (e: ReactPointerEvent<HTMLElement>, card: Card, from: string) => {
    // Attempts stay in their step until one is kept.
    if (card.try || e.button !== 0 || (e.target as HTMLElement).closest("[data-no-drag]")) return;
    const el = e.currentTarget as HTMLElement;
    const r = el.getBoundingClientRect();
    const sx = e.clientX, sy = e.clientY, touch = e.pointerType !== "mouse";
    let live: Drag | null = null;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const laneAt = (x: number, y: number) => (document.elementFromPoint(x, y)?.closest("[data-lane]") as HTMLElement | null)?.dataset.lane ?? null;
    const begin = (x: number, y: number) => {
      live = { id: card.id, from, title: card.title, x, y, dx: sx - r.left, dy: sy - r.top, w: r.width, over: laneAt(x, y) };
      dragged.current = true;
      setDrag(live);
      if (touch) navigator.vibrate?.(10);
    };
    const stopScroll = (ev: TouchEvent) => { if (live) ev.preventDefault(); };
    const moveFn = (ev: PointerEvent) => {
      if (!live) {
        const far = Math.hypot(ev.clientX - sx, ev.clientY - sy);
        if (touch) { if (far > 8) end(); return; }
        if (far > 5) begin(ev.clientX, ev.clientY);
        return;
      }
      ev.preventDefault();
      live = { ...live, x: ev.clientX, y: ev.clientY, over: laneAt(ev.clientX, ev.clientY) };
      setDrag(live);
    };
    const upFn = () => {
      const d = live;
      end();
      if (d) {
        setDrag(null);
        if (d.over && d.over !== d.from && d.over !== "strays") void move(card, d.over);
        setTimeout(() => { dragged.current = false; }, 0);
      }
    };
    const end = () => {
      clearTimeout(timer);
      window.removeEventListener("pointermove", moveFn);
      window.removeEventListener("pointerup", upFn);
      window.removeEventListener("pointercancel", cancel);
      window.removeEventListener("touchmove", stopScroll);
    };
    const cancel = () => { end(); live = null; setDrag(null); dragged.current = false; };
    window.addEventListener("pointermove", moveFn);
    window.addEventListener("pointerup", upFn);
    window.addEventListener("pointercancel", cancel);
    window.addEventListener("touchmove", stopScroll, { passive: false });
    if (touch) timer = setTimeout(() => begin(sx, sy), 350);
  };

  const lanes = board.steps.concat(board.strays.length
    ? [{ id: "strays", name: "Not in this version", category: "stopped", final: false, manual: false, agent: null, tasks: board.strays }]
    : []);
  return (
    <>
      {total === 0 && (
        <div className="rounded-2xl border bg-card">
          <EmptyState icon={<Columns3 className="size-5" />} title={`Nothing on ${board.workflow.name} yet`}
            body={`${board.workflow.default ? "A new task of this project starts in its first step and shows here." : "Tasks made on this workflow show here."}${
              elsewhere ? ` ${elsewhere.tasks} of the project’s items are on another workflow.` : ""}`}
            action={elsewhere
              ? <Button variant="outline" className="rounded-full" onClick={() => onShow(elsewhere.workflow)}>Show them</Button>
              : board.workflow.default ? <Button className="rounded-full" onClick={() => newTask(projectId)}><Plus />New task</Button> : undefined} />
        </div>
      )}
      <div id="board-lanes" className={cn("-mx-1 flex snap-x snap-mandatory gap-3 overflow-x-auto px-1 pb-4 @min-[40rem]/main:snap-none", total > 0 && "min-h-[50dvh]")} aria-label={`Board of ${board.workflow.name}`}>
        {lanes.map((lane) => {
          const folded = lane.tasks.length === 0 && !open[lane.id] && hover !== lane.id && drag?.over !== lane.id;
          const target = drag && drag.over === lane.id && drag.from !== lane.id;
          return (
            <section
              key={lane.id}
              data-lane={lane.id}
              aria-label={lane.name}
              onMouseEnter={() => lane.tasks.length === 0 && setHover(lane.id)}
              onMouseLeave={() => setHover((h) => (h === lane.id ? null : h))}
              className={cn(
                "flex shrink-0 snap-start flex-col rounded-2xl bg-muted/50 motion-safe:transition-[width,background-color] motion-safe:duration-[var(--wb-dur)]",
                folded ? "w-11 items-stretch" : "w-[min(19rem,82vw)] p-2.5",
                target && "bg-primary/10 ring-2 ring-primary/40",
              )}
            >
              {folded ? (
                <button type="button" className="flex flex-1 flex-col items-center gap-2 rounded-2xl py-3 hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" aria-label={`${lane.name}: empty, open`}
                  onClick={() => setOpen((o) => ({ ...o, [lane.id]: true }))}>
                  <span aria-hidden className={cn("size-2 rounded-full", CATEGORY_DOT[lane.category])} />
                  <span className="text-xs font-semibold uppercase tracking-wide text-muted-foreground [writing-mode:vertical-rl]">{lane.name}</span>
                </button>
              ) : (
                <>
                  <header className="flex items-center gap-2 px-1.5 pb-2.5 pt-1">
                    <span aria-hidden className={cn("size-2 shrink-0 rounded-full", CATEGORY_DOT[lane.category])} />
                    <h2 className="min-w-0 truncate text-balance text-xs font-semibold uppercase tracking-wide">
                      {lane.id === "strays" ? lane.name : (
                        <a href={`#${workflowPlace(board.org, board.workflow.id, { step: lane.id })}`} data-step-link={lane.id} title="Open this step in its workflow"
                          className="rounded hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">{lane.name}</a>
                      )}
                    </h2>
                    {lane.max_items
                      ? <span data-lane-room className="wb-num shrink-0 whitespace-nowrap text-xs text-muted-foreground" title={`At most ${lane.max_items} ${lane.max_items === 1 ? "item" : "items"} at once, for the workflow's own moves. Items that have not begun are not counted.`}>{`${lane.in_step ?? 0} of ${lane.max_items}`}</span>
                      : <span className="wb-num text-xs text-muted-foreground">{lane.tasks.length}</span>}
                    {!lane.manual && lane.id !== "strays" && <Lock className="size-3.5 shrink-0 text-muted-foreground" aria-label="Only the workflow moves items here" />}
                    {lane.agent && <span className="ml-auto" title={`This step's agent: ${agentName(lane.agent)}`}><AgentAvatar name={agentName(lane.agent)} className="size-5 text-[9px]" /></span>}
                    {lane.tasks.length === 0 && open[lane.id] && (
                      <button type="button" className={cn("rounded px-1 text-xs text-muted-foreground hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring", !lane.agent && "ml-auto")}
                        onClick={() => setOpen((o) => ({ ...o, [lane.id]: false }))}>Fold</button>
                    )}
                  </header>
                  {(() => {
                    // A column says what it is for, and who moves its cards on where that is not you: an agent or
                    // Workroom itself. Every card already says when it waits for you.
                    const auto = lane.next_move === "agent" || lane.next_move === "workroom";
                    const words = [lane.about ?? "", auto ? nextMoveWords(lane.next_move, lane.agent ? agentName(lane.agent) : undefined) : ""].filter(Boolean);
                    return words.length > 0 && lane.id !== "strays" && (
                      <p className="lane-about -mt-1.5 px-1.5 pb-2.5 text-xs text-muted-foreground" data-next-move={lane.next_move}>{words.join(" · ")}</p>
                    );
                  })()}
                  <ol className="flex min-h-16 flex-1 flex-col gap-2">
                    {lane.tasks.map((card) => (
                      <CardView key={card.id} card={card} app={byId.get(card.id)} plain={plainCard(projects, byId.get(card.id))} now={now} lanes={board.steps} dragging={drag?.id === card.id} open={opened === card.id}
                        onDown={(e) => down(e, card, lane.id)} onOpen={() => { if (!dragged.current) openCard(card.id); }} onMove={(to) => void move(card, to)} />
                    ))}
                    {lane.tasks.length === 0 && <li className="grid flex-1 place-items-center rounded-xl border border-dashed px-3 py-6 text-center text-xs text-muted-foreground">Drop a card here</li>}
                  </ol>
                </>
              )}
            </section>
          );
        })}
      </div>
      <CardPanel card={openedCard} state={openedCard ? stateOf(openedCard, byId.get(openedCard.id)) : null}
        agent={openedCard ? openedCard.agent_on?.name || openedCard.agent_name || byId.get(openedCard.id)?.agent_name || "" : ""}
        steps={board.steps.map((s) => ({ id: s.id, name: s.name, category: s.category, manual: s.manual, final: s.final }))}
        builtin={board.workflow.builtin} onClose={() => openCard(null)} />
      {drag && (
        <div aria-hidden className="pointer-events-none fixed left-0 top-0 z-50 rounded-xl border border-primary/40 bg-card p-3 text-sm font-medium wb-float"
          style={{ width: drag.w, transform: `translate(${drag.x - drag.dx}px, ${drag.y - drag.dy}px) rotate(1.5deg)` }}>
          <span className="line-clamp-2">{drag.title}</span>
        </div>
      )}
    </>
  );
}

function CardView({ card, app, plain, now, lanes, dragging, open, onDown, onOpen, onMove }: {
  card: Card; app: any; plain?: boolean; now: number; lanes: Column[]; dragging: boolean; open: boolean; // eslint-disable-line @typescript-eslint/no-explicit-any
  onDown: (e: ReactPointerEvent<HTMLElement>) => void; onOpen: () => void; onMove: (to: string) => void;
}) {
  const s = stateOf(card, app);
  const since = card.status.running?.since ?? (app?.state === "working" ? app?.state_ts : null);
  const agent = card.agent_on?.name || card.agent_name || app?.agent_name || "";
  const targets = lanes.filter((l) => l.id !== card.step && l.manual);
  // How long it has been in its step, where it is not running and not done: what waits longest is seen first. Where
  // the step has a time limit, the words over it say where it goes after that.
  const lane = lanes.find((l) => l.id === card.step);
  const limit = lane?.stall_after && lane.on_stall
    ? `; after ${lane.stall_after} with nothing running it goes to ${lanes.find((l) => l.id === lane.on_stall)?.name ?? lane.on_stall}` : "";
  const inStep = s !== "running" && s !== "discarded" && s !== "done" && !(lane?.final ?? card.status.step.final) && card.step_ts ? ago(card.step_ts, now / 1000) : "";
  return (
    <li
      data-card={card.id}
      onPointerDown={onDown}
      // The card follows the pointer itself: the browser's own drag of its links (or of a selection) would take the
      // press away from it with a pointercancel.
      onDragStart={(e) => e.preventDefault()}
      className={cn(
        "group relative touch-pan-x touch-pan-y select-none rounded-xl border bg-card p-3 wb-lift [-webkit-touch-callout:none]",
        "motion-safe:transition-[box-shadow,opacity,transform] motion-safe:duration-[var(--wb-dur-micro)] hover:border-primary/30",
        s === "running" && "border-l-2 border-l-primary",
        dragging && "opacity-40",
        open && "ring-2 ring-primary/50",
      )}
    >
      {/* A link to the item, opened beside the board; with Ctrl, Cmd or the middle button, the whole item as usual. */}
      {/* The card of several attempts opens their page: the panel's message and moves are for one task. */}
      <a href={`#${placeOfRow(card)}`} aria-haspopup={card.try ? undefined : "dialog"} aria-expanded={card.try ? undefined : open} draggable={false}
        onClick={(e) => { if (card.try || e.metaKey || e.ctrlKey || e.shiftKey || e.button !== 0) return; e.preventDefault(); onOpen(); }}
        className="block w-full rounded-md text-left text-sm font-medium leading-snug text-foreground no-underline [-webkit-touch-callout:none] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
        <span className="line-clamp-3 break-words pr-7">{card.title}</span>
      </a>
      {card.try || card.attempt ? <p data-attempts className="mt-1.5 text-xs text-muted-foreground">{(card.try ?? card.attempt)!.words}</p> : null}
      {(card.status.needs_person || card.status.held) && card.status.why && (
        <p className="mt-1.5 line-clamp-2 text-xs text-muted-foreground">{card.status.why}</p>
      )}
      {app?.line && <p data-in-line className="mt-1.5 line-clamp-3 text-xs text-muted-foreground">{`${app.line.words} · ${app.line.why}`}</p>}
      {app && isResting(app) && app.line?.for !== "refused" && <p data-waits className="mt-1.5 line-clamp-3 text-xs text-muted-foreground">{restWhy(app)}</p>}
      {app?.finish_line && <p data-finish-line className="mt-1.5 line-clamp-3 text-xs text-muted-foreground">{app.finish_line.words}</p>}
      <div className="mt-2.5 flex items-center gap-2">
        {agent && <AgentAvatar name={agent} className="size-6 text-[10px]" />}
        <CardBadge state={s} task={app} plain={plain} />
        {app?.messages_held ? <a href={`#task-${card.id}`} data-no-drag data-held-messages={app.messages_held} title="Messages between agents held for you: open the item's Messages"
          className="wb-num rounded-full bg-wb-s-amber-bg px-2 py-0.5 text-[11px] font-semibold whitespace-nowrap text-wb-s-amber focus-visible:outline-2 focus-visible:outline-ring">{app.messages_held === 1 ? "message held" : `${app.messages_held} messages held`}</a> : null}
        {s === "running" && since && <span className="wb-num font-mono text-xs text-primary tabular-nums" title="How long it has been running">{elapsed(Math.max(0, Math.floor(now / 1000 - since)))}</span>}
        {inStep && <span data-in-step className="wb-num text-[11px] text-muted-foreground tabular-nums" title={`In ${lane?.name ?? card.status.step.name} for ${inStep}${limit}`}>{inStep} in step</span>}
        <span className="ml-auto font-mono text-[11px] text-muted-foreground">#{card.id}</span>
      </div>
      {!card.current && <p className="mt-1.5 text-[11px] text-muted-foreground">On an earlier version of this workflow</p>}
      {card.status.held && (
        <Button data-no-drag size="sm" variant="outline" className="mt-2 h-8 rounded-full" onClick={() => void act(() => api("POST", `/api/tasks/${card.id}/release`), "Let go: its first step runs now.")}>
          <Play />Let go
        </Button>
      )}
      {card.try ? null : <DropdownMenu>
        <DropdownMenuTrigger data-no-drag render={<Button variant="ghost" size="icon-sm" className="absolute right-1.5 top-1.5 opacity-60 hover:opacity-100 focus-visible:opacity-100" aria-label={`Move ${card.title}`} />}>
          <MoreHorizontal />
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="w-56">
          <DropdownMenuGroup>
            <DropdownMenuLabel>Move to</DropdownMenuLabel>
            {targets.length === 0 && <DropdownMenuItem disabled>No step takes it by hand</DropdownMenuItem>}
            {targets.map((l) => (
              <DropdownMenuItem key={l.id} onClick={() => onMove(l.id)}>
                <ArrowRightLeft /><span className="truncate">{l.name}</span>
              </DropdownMenuItem>
            ))}
          </DropdownMenuGroup>
        </DropdownMenuContent>
      </DropdownMenu>}
    </li>
  );
}
