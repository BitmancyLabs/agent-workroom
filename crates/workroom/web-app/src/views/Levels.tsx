// Where values come from. `LevelsPicture` is the one order every setting passes through, drawn as a row of steps with
// the place you are on marked (Settings: this computer; a project's settings: the project), and a few worked examples
// folded under it. `WhereFrom`, in a project's settings, lists each setting with every level left to right and the one
// in use marked; each level's chip opens the place where that level's value is changed. An organization's limit only
// holds a value back, so its chip says "at most". The server works out which level wins (GET /api/projects/N/settings,
// `levels`).
import { ChevronRight, Lock } from "lucide-react";
import { cn } from "@/lib/utils";
import { levelName, valueWords, type Level, type LevelRow, type Levels } from "../lib/levels";

const STEPS: [Level | "task", string, string][] = [
  ["builtin", "Workroom's default", "What happens when nobody chose"],
  ["computer", "This computer", "Settings, for every project"],
  ["org", "Organization", "Limits: only ever stricter"],
  ["project", "Project", "Its own values"],
  ["task", "Task", "Its agent, model and mode"],
];

// The order, as a picture: farthest first, nearest last; the nearest one that sets a value wins.
export function LevelsPicture({ here, id }: { here: Level; id: string }) {
  return (
    <div id={id} className="levels-picture flex flex-col gap-2">
      <ol className="flex min-w-0 flex-wrap items-stretch gap-1" aria-label="The levels a value passes through, farthest first">
        {STEPS.map(([level, name, what], i) => (
          <li key={level} data-step={level} aria-current={level === here ? "step" : undefined} className="flex min-w-0 items-center gap-1">
            {i ? <ChevronRight className="size-3 shrink-0 text-muted-foreground" aria-hidden /> : null}
            <span className={cn("flex min-w-0 flex-col rounded-lg border px-2 py-1", level === here ? "border-primary/50 bg-primary/10" : "bg-card")}>
              <span className="text-xs font-semibold">{name}{level === here ? " (here)" : ""}</span>
              <span className="text-xs text-muted-foreground">{what}</span>
            </span>
          </li>
        ))}
      </ol>
      <p className="dim small">The nearest level that sets a value wins. An organization never loosens a value: its limits only hold one back, and a project in it cannot go past them. A change is used without a restart.</p>
      <details className="small">
        <summary className="cursor-pointer">Examples</summary>
        <ul className="mt-1 list-disc space-y-1 pl-5">
          <li>Nothing is set anywhere: agents ask before running a command. That is Workroom's default.</li>
          <li>This computer says "Allow" for running commands, and a project says "Ask": that project's agents ask; every other project's go ahead.</li>
          <li>A project says "Allow", but its organization's limit is "Ask": its agents ask. The project's "Allow" is shown crossed out until the limit goes.</li>
          <li>A project lists its own places agents may reach: that list takes the place of this computer's list. It does not add to it.</li>
          <li>A task was started as another agent or model: that choice is the task's own, on its page, and wins for that task only.</li>
        </ul>
      </details>
    </div>
  );
}

function Chip({ level, org, words, on, crossed, title, open }: {
  level: Level; org: string; words: string; on: boolean; crossed?: boolean; title?: string; open?: () => void;
}) {
  const body = <>
    <span className="shrink-0">{levelName(level, org)}</span>
    <span className={cn("truncate font-medium", crossed && "line-through")}>{words || "not set"}</span>
  </>;
  const cls = cn("inline-flex min-w-0 max-w-full items-baseline gap-1 rounded-full border px-2 py-0.5 text-xs",
    on ? "border-primary/50 bg-primary/10 text-foreground" : "text-muted-foreground", !words && "border-dashed");
  // A level that can be changed opens where it is changed; Workroom's own default has no place.
  return open
    ? <button type="button" data-level={level} data-on={on ? "" : undefined} title={title ?? `Change it in ${levelName(level, org)}`} className={cn(cls, !on && "bg-transparent", "font-normal hover:border-primary/60")} onClick={open}>{body}</button>
    : <span data-level={level} data-on={on ? "" : undefined} title={title} className={cls}>{body}</span>;
}

export type LevelOpen = (level: Level, row: LevelRow | null) => void;

function Chain({ r, org, open }: { r: LevelRow; org: string; open?: LevelOpen }) {
  const levels: Level[] = ["builtin", "computer", "org", "project"];
  const wouldWin: Level = r.levels.project !== null ? "project" : r.levels.computer !== null ? "computer" : "builtin";
  return (
    <li className="levels-row flex min-w-0 flex-col gap-1 py-2" data-level-key={r.key} data-from={r.from} data-in-use={r.in_use ?? ""}>
      <div className="flex min-w-0 flex-wrap items-baseline justify-between gap-x-3">
        <span className="text-sm font-medium">{r.label}</span>
        <span className="text-sm">{r.in_use === null ? "not set" : <>In use: <b>{valueWords(r, r.in_use)}</b></>}</span>
      </div>
      <div className="flex min-w-0 flex-wrap items-center gap-1">
        {levels.filter((l) => (l !== "org" || r.org_can) && (l !== "project" || r.project_can)).map((l, i) => {
          const v = r.levels[l];
          const words = l === "org" && v !== null ? `at most ${valueWords(r, v)}` : valueWords(r, v);
          const on = r.from === l && r.in_use !== null;
          // A value the organization held back is crossed out where it was set.
          const crossed = r.held && l === wouldWin;
          const env = l === "computer" && v !== null && r.computer_by === "environment";
          const title = env ? `From ${r.variable}: change it where Workroom is started` : undefined;
          const can = l !== "builtin" && !env;
          return <span key={l} className="inline-flex items-center gap-1">{i ? <ChevronRight className="size-3 text-muted-foreground" aria-hidden /> : null}
            <Chip level={l} org={org} words={words} on={on} crossed={crossed} title={title} open={can && open ? () => open(l, r) : undefined} /></span>;
        })}
      </div>
      {r.held ? <div className="flex items-center gap-1 text-xs text-muted-foreground"><Lock className="size-3" aria-hidden />{`${org} holds this to ${valueWords(r, r.in_use)} for every project in it. Its limits are changed on Organizations.`}</div> : null}
      {r.list && r.project_can ? <div className="levels-list-note text-xs text-muted-foreground">{r.levels.project !== null
        ? "This project's list takes the place of this computer's list: it does not add to it."
        : "Uses this computer's list. A list set for this project would take its place, not add to it."}</div> : null}
    </li>
  );
}

// `prefix` keeps its ids apart where it is shown twice at once (the project's Settings tab, and its window over it).
export function WhereFrom({ lv, open, prefix = "ps" }: { lv: Levels | undefined; open?: LevelOpen; prefix?: string }) {
  if (!lv) return null;
  const org = lv.org.name;
  const nw = lv.new_work;
  return (
    <section className="settings-sec" data-section="levels" id={`${prefix}-levels`}><h3 className="text-balance">Where each value comes from</h3>
      <LevelsPicture here="project" id={`${prefix}-levels-picture`} />
      <p className="dim small">{`Below, each of this project's values at each level, left to right: Workroom's default, this computer, its organization (${org}), this project. Tap a level to change it there.`}</p>
      <ul id={`${prefix}-levels-list`} className="divide-y">
        <li className="levels-row flex min-w-0 flex-col gap-1 py-2" data-level-key="new_work" data-from={nw.from}>
          <div className="flex min-w-0 flex-wrap items-baseline justify-between gap-x-3">
            <span className="text-sm font-medium">New work runs as</span>
            <span className="text-sm">{nw.in_use ? <>In use: <b>{nw.in_use}</b></> : "nothing set up yet: add an agent on Accounts"}</span>
          </div>
          <div className="flex min-w-0 flex-wrap items-center gap-1">
            {(["builtin", "computer", "project"] as Level[]).map((l, i) => {
              const words = l === "builtin" ? (nw.levels.builtin ? `${nw.levels.builtin} (the default login)` : "") : nw.levels[l] ?? "";
              return <span key={l} className="inline-flex items-center gap-1">{i ? <ChevronRight className="size-3 text-muted-foreground" aria-hidden /> : null}
                <Chip level={l} org={org} words={words} on={nw.from === l} open={l !== "builtin" && open ? () => open(l, null) : undefined} /></span>;
            })}
          </div>
        </li>
        {lv.rows.map((r) => <Chain key={r.key} r={r} org={org} open={open} />)}
      </ul>
    </section>
  );
}
