// "Where each value comes from", in a project's settings: for each setting, every level from Workroom's own default to
// the project, left to right, with the one in use marked. An organization's limit only holds a value back, so its chip
// says "at most". The server works out which level wins (GET /api/projects/N/settings, `levels`).
import { ChevronRight } from "lucide-react";
import { cn } from "@/lib/utils";
import { levelName, valueWords, type Level, type LevelRow, type Levels } from "../lib/levels";

function Chip({ level, org, words, on, crossed, title }: { level: Level; org: string; words: string; on: boolean; crossed?: boolean; title?: string }) {
  return (
    <span data-level={level} data-on={on ? "" : undefined} title={title}
      className={cn("inline-flex min-w-0 max-w-full items-baseline gap-1 rounded-full border px-2 py-0.5 text-xs",
        on ? "border-primary/50 bg-primary/10 text-foreground" : "text-muted-foreground", !words && "border-dashed")}>
      <span className="shrink-0">{levelName(level, org)}</span>
      <span className={cn("truncate font-medium", crossed && "line-through")}>{words || "not set"}</span>
    </span>
  );
}

function Chain({ r, org }: { r: LevelRow; org: string }) {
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
          const title = l === "computer" && v !== null && r.computer_by === "environment" ? `From ${r.variable}` : undefined;
          return <span key={l} className="inline-flex items-center gap-1">{i ? <ChevronRight className="size-3 text-muted-foreground" aria-hidden /> : null}
            <Chip level={l} org={org} words={words} on={on} crossed={crossed} title={title} /></span>;
        })}
      </div>
      {r.held ? <div className="text-xs text-muted-foreground">{`${org} holds this to ${valueWords(r, r.in_use)} for every project in it. Change its limits on Organizations.`}</div> : null}
    </li>
  );
}

export function WhereFrom({ lv }: { lv: Levels | undefined }) {
  if (!lv) return null;
  const org = lv.org.name;
  const nw = lv.new_work;
  return (
    <section className="settings-sec" data-section="levels" id="ps-levels"><h3 className="text-balance">Where each value comes from</h3>
      <p className="dim small">{`Each value passes through the same levels, left to right: Workroom's default, this computer's settings, the organization (${org}), this project. The nearest one that sets it wins. An organization only holds values back, never loosens them. Change a value in its own place: this computer's in Settings, the organization's on Organizations, this project's below.`}</p>
      <ul id="ps-levels-list" className="divide-y">
        <li className="levels-row flex min-w-0 flex-col gap-1 py-2" data-level-key="new_work" data-from={nw.from}>
          <div className="flex min-w-0 flex-wrap items-baseline justify-between gap-x-3">
            <span className="text-sm font-medium">New work runs as</span>
            <span className="text-sm">{nw.in_use ? <>In use: <b>{nw.in_use}</b></> : "nothing set up yet: add an agent on Accounts"}</span>
          </div>
          <div className="flex min-w-0 flex-wrap items-center gap-1">
            {(["builtin", "computer", "project"] as Level[]).map((l, i) => {
              const words = l === "builtin" ? (nw.levels.builtin ? `${nw.levels.builtin} (the default login)` : "") : nw.levels[l] ?? "";
              return <span key={l} className="inline-flex items-center gap-1">{i ? <ChevronRight className="size-3 text-muted-foreground" aria-hidden /> : null}
                <Chip level={l} org={org} words={words} on={nw.from === l} /></span>;
            })}
          </div>
        </li>
        {lv.rows.map((r) => <Chain key={r.key} r={r} org={org} />)}
      </ul>
    </section>
  );
}
