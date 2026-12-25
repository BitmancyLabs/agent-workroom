// Where values come from. Design direction: a calm settings card in the manner of Vercel's and Linear's settings, with
// VS Code's "modified in" marks and GitHub's "set by your organization" lock as references. It answers one question
// first (which agent new work runs as), then lists only what differs from Workroom's defaults as quiet rows, each with
// one small source pill; every level of a setting opens inside its row on demand, the level in use raised. The accent
// is spent once: on the level in use.
//
// `LevelsPicture` is the one order every setting passes through, drawn as a numbered row of steps with the place you
// are on marked; both pages fold it under "How levels work". `WhereFrom` is that card, in a project's Settings tab and
// (without its frame) at the top of the project's settings window. Each level of an opened row is a button to where it
// is changed. An organization's limit only holds a value back, so its level says "at most". The server works out which
// level wins (GET /api/projects/N/settings, `levels`).
import { useState, type ReactNode } from "react";
import { Bot, Building2, ChevronDown, FolderGit2, Info, Layers, Lock, Monitor, Sparkles, Terminal, type LucideIcon } from "lucide-react";
import { StateBadge, type BadgeTone } from "@/components/workbench/state-badge";
import { cn } from "@/lib/utils";
import { heldWords, levelName, valueWords, type Level, type LevelRow, type Levels, type Names } from "../lib/levels";

const STEPS: [Level | "task", string, string][] = [
  ["builtin", "Workroom's default", "When nobody chose"],
  ["computer", "This computer", "Settings, for every project"],
  ["org", "Organization", "Limits: only ever stricter"],
  ["project", "Project", "Its own values"],
  ["task", "Task", "Its agent, model and mode"],
];

const WORKSPACE_STEP: typeof STEPS[number] = ["workspace", "Workspace", "Limits: only ever stricter"];

// The order, as a picture: farthest first, nearest last; the nearest one that sets a value wins. `within`: the project is
// in a workspace, which is then a step of its own.
export function LevelsPicture({ here, id, within }: { here: Level; id: string; within?: boolean }) {
  const steps = within ? [...STEPS.slice(0, 3), WORKSPACE_STEP, ...STEPS.slice(3)] : STEPS;
  return (
    <div id={id} className="levels-picture @container flex flex-col gap-3">
      <ol className={cn("m-0 grid list-none gap-2.5 p-0 @xl:gap-3", within ? "@xl:grid-cols-6" : "@xl:grid-cols-5")} aria-label="The levels a value passes through, farthest first">
        {steps.map(([level, name, what], i) => {
          const on = level === here;
          return (
            <li key={level} data-step={level} aria-current={on ? "step" : undefined}
              className={cn("relative flex min-w-0 items-start gap-2.5 @xl:flex-col @xl:gap-1.5",
                // The line to the next step, beside the numbers on a wide card.
                i < steps.length - 1 && "@xl:after:absolute @xl:after:left-8 @xl:after:-right-2 @xl:after:top-3 @xl:after:h-px @xl:after:bg-border @xl:after:content-['']")}>
              <span className={cn("wb-num flex size-6 shrink-0 items-center justify-center rounded-full font-mono text-xs font-semibold",
                on ? "bg-primary text-primary-foreground" : "bg-muted text-muted-foreground")}>{i + 1}</span>
              <span className="flex min-w-0 flex-col">
                <span className="text-sm font-medium">{name}{on ? <span className="ml-1.5 text-xs font-semibold text-primary">(here)</span> : null}</span>
                <span className="text-xs text-muted-foreground">{what}</span>
              </span>
            </li>
          );
        })}
      </ol>
      <p className="text-pretty text-xs text-muted-foreground">
        Each level can change what the one before it set, and the last one that sets a value wins. An organization never
        loosens a value: its limits only hold one back{within ? ", and so do its workspace's" : ""}. A project's list of places or folders takes the place of this
        computer's list; it does not add to it. A change is used without a restart.
      </p>
    </div>
  );
}

export type LevelOpen = (level: Level, row: LevelRow | null) => void;

// Where a value comes from, as one pill: its words, an icon that repeats them, and a tone.
type Source = { words: string; icon: LucideIcon; tone: BadgeTone };
function sourceOf(r: LevelRow, names: Names): Source {
  const { org } = names;
  if (r.from === "workspace") return { words: `Held back by ${levelName("workspace", names)}`, icon: Lock, tone: "caution" };
  if (r.held && r.from !== "org") return { words: "Held back on this computer", icon: Lock, tone: "caution" };
  if (r.held) return { words: `Held back by ${org}`, icon: Lock, tone: "caution" };
  if (r.from === "project") return { words: "This project", icon: FolderGit2, tone: "info" };
  if (r.from === "org") return { words: org, icon: Building2, tone: "caution" };
  if (r.from === "computer") {
    // Given where Workroom is started (a variable or a switch of its command): which one is said on the level itself.
    if (r.computer_by === "environment" || r.computer_by === "flag") return { words: "Set at start", icon: Terminal, tone: "neutral" };
    return { words: "This computer", icon: Monitor, tone: "neutral" };
  }
  return { words: "Workroom's default", icon: Sparkles, tone: "pending" };
}
const LEVEL_ICON: Record<Level, LucideIcon> = { builtin: Sparkles, computer: Monitor, org: Building2, workspace: Layers, project: FolderGit2 };

// One level of a setting, inside its opened row: the level's name over its value; the one in use raised. A level that
// can be changed is a button to where it is changed; Workroom's own default, and a value from the environment, are not.
function Stop({ r, level, names, open }: { r: LevelRow; level: Level; names: Names; open?: LevelOpen }) {
  const v = r.levels[level] ?? null;
  const words = (level === "org" || level === "workspace") && v !== null ? `at most ${valueWords(r, v)}` : valueWords(r, v);
  const on = r.from === level && r.in_use !== null;
  const wouldWin: Level = r.levels.project !== null ? "project" : r.levels.computer !== null ? "computer" : "builtin";
  // A value the organization held back is crossed out where it was set.
  const crossed = r.held && level === wouldWin;
  const env = level === "computer" && v !== null && r.computer_by === "environment";
  // A workspace's limits are changed in its file only: no place on the page has them.
  const can = level !== "builtin" && level !== "workspace" && !env && !!open;
  const Icon = LEVEL_ICON[level];
  const title = env ? `From ${r.variable}: change it where Workroom is started` : can ? `Change it in ${levelName(level, names)}` : words || undefined;
  const body = <>
    <span className="flex min-w-0 items-center gap-1 text-xs text-muted-foreground">
      <Icon className="size-3.5 shrink-0" aria-hidden /><span className="truncate">{levelName(level, names)}</span>
      {on ? <span className="ml-auto shrink-0 font-semibold text-primary">In use</span> : null}
    </span>
    <span className={cn("block max-w-full truncate text-sm", v === null ? "text-muted-foreground" : "font-medium", crossed && "line-through decoration-2")}>
      {v === null ? "Not set" : words}
    </span>
  </>;
  const cls = cn("flex min-w-[8.5rem] flex-1 basis-0 flex-col gap-0.5 rounded-lg px-3 py-2 text-left",
    on ? "wb-lift bg-card ring-1 ring-primary/40" : "");
  return can
    ? <button type="button" data-slot="levels-stop" data-level={level} data-on={on ? "" : undefined} title={title} onClick={() => open!(level, r)}
      className={cn(cls, "wb-press hover:bg-card focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring")}>{body}</button>
    : <div data-level={level} data-on={on ? "" : undefined} title={title} className={cls}>{body}</div>;
}

// Every level of one setting, farthest first, then what a person may need to know about it.
function Chain({ lv, r, names, open }: { lv: Levels; r: LevelRow; names: Names; open?: LevelOpen }) {
  const levels = lv.order.filter((l) => (l !== "org" || r.org_can) && (l !== "workspace" || r.levels.workspace !== undefined) && (l !== "project" || r.project_can));
  const notes: [LucideIcon, string][] = [];
  if (r.not_as_set) notes.push([Lock, r.not_as_set]);
  else if (r.held) notes.push([Lock, `${heldWords(lv, r)} ${r.from !== "workspace" ? "Its limits are changed on Organizations." : "Its limits are in its own file, workspace.md."}`]);
  if (r.for_everyone) notes.push([Info, `${names.org} sets this for everyone: a workspace or a project can only be stricter.`]);
  if (r.list && r.project_can) notes.push([Info, r.levels.project !== null
    ? "This project's list takes the place of this computer's list: it does not add to it."
    : "Uses this computer's list. A list set for this project would take its place, not add to it."]);
  return (
    <div className="levels-chain flex flex-col gap-2 px-3 pb-3">
      <div className="flex flex-wrap gap-1 rounded-xl bg-muted/60 p-1" role="group" aria-label={`Every level of ${r.label}, farthest first`}>
        {levels.map((l) => <Stop key={l} r={r} level={l} names={names} open={open} />)}
      </div>
      {notes.map(([Icon, text]) => (
        <p key={text} className={cn("flex items-start gap-1.5 text-xs text-muted-foreground", Icon === Info && "levels-list-note")}>
          <Icon className="mt-px size-3.5 shrink-0" aria-hidden />{text}
        </p>
      ))}
    </div>
  );
}

// One setting: its name, its value (in mono: a path or a list may be long, so it is cut short, all of it on hover),
// and where it comes from. The whole row opens every level of it.
function Row({ lv, r, open, quiet }: { lv: Levels; r: LevelRow; open?: LevelOpen; quiet?: boolean }) {
  const [shown, setShown] = useState(false);
  const names: Names = { org: lv.org.name, workspace: lv.workspace?.name };
  const s = sourceOf(r, names);
  const value = valueWords(r, r.in_use);
  return (
    <li className="levels-row min-w-0" data-level-key={r.key} data-from={r.from} data-in-use={r.in_use ?? ""}>
      <button type="button" data-slot="levels-row" data-levels-toggle aria-expanded={shown} onClick={() => setShown((x) => !x)}
        className="wb-press group grid w-full min-w-0 grid-cols-[minmax(0,1fr)_auto_auto] items-center gap-x-3 gap-y-1 rounded-xl px-3 py-2.5 text-left hover:bg-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring @xl:grid-cols-[minmax(0,14rem)_minmax(0,1fr)_auto_auto]">
        {/* Narrow: the name and the arrow, then the value and where it comes from. Wide: one line. */}
        <span className={cn("col-span-2 col-start-1 row-start-1 truncate text-sm @xl:col-span-1", quiet ? "text-muted-foreground" : "font-medium")}>{r.label}</span>
        <span className="col-start-1 row-start-2 min-w-0 truncate font-mono text-xs text-muted-foreground @xl:col-start-2 @xl:row-start-1"
          title={value}>{value}</span>
        <span className="col-start-2 row-start-2 min-w-0 justify-self-end @xl:col-start-3 @xl:row-start-1" data-badge={r.from} title={s.words}>
          <StateBadge tone={quiet ? "pending" : s.tone} label={<span className="truncate">{s.words}</span>} icon={s.icon} className="max-w-[14rem] [&>svg]:shrink-0" />
        </span>
        <ChevronDown className="col-start-3 row-start-1 size-4 text-muted-foreground transition-transform duration-200 group-aria-expanded:rotate-180 @xl:col-start-4" aria-hidden />
      </button>
      {shown ? <Chain lv={lv} r={r} names={names} open={open} /> : null}
    </li>
  );
}

// A quiet fold: its summary a row like the others.
function Fold({ id, summary, icon: Icon, children }: { id: string; summary: string; icon: LucideIcon; children: ReactNode }) {
  return (
    <details id={id} className="group/fold">
      <summary className="wb-press flex cursor-pointer list-none items-center gap-2 rounded-xl px-3 py-2.5 text-sm text-muted-foreground hover:bg-accent hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring [&::-webkit-details-marker]:hidden">
        <Icon className="size-4 shrink-0" aria-hidden /><span className="min-w-0 flex-1">{summary}</span>
        <ChevronDown className="size-4 shrink-0 transition-transform duration-200 group-open/fold:rotate-180" aria-hidden />
      </summary>
      <div className="pt-1">{children}</div>
    </details>
  );
}

// `prefix` keeps its ids apart where it is shown twice at once (the project's Settings tab, and its window over it).
// `bare`: no card of its own, inside the project's settings window, which is a card already.
// Only what something other than Workroom's default decides is listed; the rest is counted, and folded.
export function WhereFrom({ lv, open, prefix = "ps", bare }: { lv: Levels | undefined; open?: LevelOpen; prefix?: string; bare?: boolean }) {
  if (!lv) return null;
  const nw = lv.new_work;
  const decided = lv.rows.filter((r) => r.held || (r.from !== "builtin" && r.from !== "none" && r.in_use !== null));
  // The default login's program is what "New work runs as" already answers; its built-in word would only contradict an
  // account chosen as the default.
  const defaults = lv.rows.filter((r) => !decided.includes(r) && r.in_use !== null && !(r.key === "agent.kind" && nw.in_use));
  const nwWhy = nw.from === "project" ? "Chosen for this project, in New tasks." : nw.from === "computer" ? "Chosen on this computer: New work runs as, in Settings."
    : nw.from === "builtin" ? "The one agent program found on this computer." : "";
  const nwFrom: Level = nw.from === "none" ? "builtin" : nw.from;
  const NwIcon = LEVEL_ICON[nwFrom];
  const body = (
    <div className="flex min-w-0 flex-col gap-4">
      <div className="flex min-w-0 items-center gap-3 rounded-xl bg-muted/60 px-3 py-2.5" data-level-key="new_work" data-from={nw.from}>
        <span className="flex size-9 shrink-0 items-center justify-center rounded-full bg-primary/10 text-primary"><Bot className="size-4" aria-hidden /></span>
        <span className="flex min-w-0 flex-col">
          <span className="text-sm">{nw.in_use ? <>New work runs as <b className="font-semibold">{nw.in_use}</b>.</> : "No agent is set up yet: add one on Accounts."}</span>
          {nw.in_use && nwWhy ? <span className="flex items-center gap-1 text-xs text-muted-foreground"><NwIcon className="size-3.5 shrink-0" aria-hidden />{nwWhy}</span> : null}
        </span>
      </div>
      {lv.workspace?.problem ? (
        <p id={`${prefix}-levels-workspace`} className="m-0 flex items-start gap-1.5 break-words px-3 text-sm">
          <Lock className="mt-0.5 size-4 shrink-0" aria-hidden />
          <span className="min-w-0">{`The workspace ${lv.workspace.name} cannot be used, so everything it could hold back is held back: ${lv.workspace.problem}.`}</span>
        </p>
      ) : null}
      <div className="flex min-w-0 flex-col gap-1">
        <h4 id={`${prefix}-levels-summary`} className="m-0 flex items-baseline gap-2 px-3 font-mono text-xs font-normal text-muted-foreground">
          <span>Changed from Workroom's defaults</span><span className="wb-num rounded-full bg-muted px-1.5 font-semibold text-foreground">{decided.length}</span>
        </h4>
        {decided.length
          ? <ul id={`${prefix}-levels-list`} className="m-0 flex list-none flex-col p-0">{decided.map((r) => <Row key={r.key} lv={lv} r={r} open={open} />)}</ul>
          : <><ul id={`${prefix}-levels-list`} hidden /><p className="flex items-center gap-2 px-3 py-2.5 text-sm text-muted-foreground">
            <Sparkles className="size-4 shrink-0" aria-hidden />Nothing yet: every setting uses Workroom's default. Change one below, in Settings, or on Organizations.</p></>}
      </div>
      <div className="flex min-w-0 flex-col border-t border-border pt-2">
        {defaults.length ? (
          <Fold id={`${prefix}-levels-defaults`} icon={Sparkles} summary={`${defaults.length} more use Workroom's default`}>
            <ul className="m-0 flex list-none flex-col p-0">{defaults.map((r) => <Row key={r.key} lv={lv} r={r} open={open} quiet />)}</ul>
          </Fold>
        ) : null}
        <Fold id={`${prefix}-levels-how`} icon={Info} summary="How levels work">
          <div className="px-3 pb-2 pt-1"><LevelsPicture here="project" id={`${prefix}-levels-picture`} within={!!lv.workspace} /></div>
        </Fold>
      </div>
    </div>
  );
  const head = <>
    <h3 className="m-0 text-balance font-display text-lg font-bold tracking-tight">Where these settings come from</h3>
    <p className="mb-0 mt-1 text-pretty text-sm text-muted-foreground">Most settings use Workroom's default. These are the ones changed, and who changed them. Open one to see every level.</p>
  </>;
  return bare ? (
    <section className="levels-card kit @container flex min-w-0 flex-col gap-4 pb-2" data-section="levels" id={`${prefix}-levels`}>
      <div>{head}</div>{body}
    </section>
  ) : (
    <section className="levels-card kit wb-enter wb-lift @container flex min-w-0 flex-col gap-4 rounded-2xl bg-card p-5"
      data-section="levels" id={`${prefix}-levels`}>
      <div>{head}</div>{body}
    </section>
  );
}
