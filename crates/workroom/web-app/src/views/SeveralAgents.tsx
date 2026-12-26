// The part of the New task form that gives one task to two or three agents: a line for each attempt, with the same choice
// of agent, account and model the form has for one, and how hard it thinks. The same pick may stand twice: two goes by
// one agent are a fair question too. All else of the form is shared by the attempts.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { Brain, Plus, Users, X } from "lucide-react";
import { Switch } from "@/components/ui/switch";
import { api } from "../lib/api";
import { Choose, type Option } from "../lib/Choose";
import { place } from "../lib/route";
import { useProjectWorkflows } from "../lib/workflows";
import { effortsOf } from "../task/chatView";
import { AgentModel, agentModelBody, kindsOf, namedOptions } from "./agentChoice";

/** What one attempt is given to: a named agent or none, what it runs as, its model, and how hard it thinks. */
export type Pick = { named: string; kind: string; model: string; effort: string };
export const MOST = 3;

const kindOf = (st: any, projectId: string, kind: string) => { const all = kindsOf(st, projectId); return all.find((k) => k.word === kind) ?? all[0]; };
const effortOptions = (st: any, projectId: string, p: Pick): Option[] => [["", "As it is set", "What the agent uses when nobody chooses"],
  ...effortsOf(st?.agent_reports?.[kindOf(st, projectId, p.kind)?.word ?? ""], p.model).map(([v, name]: [string, string]): Option => [v, name])];

/** The two the form begins with: what it stood on, and beside it the next agent the project offers, where it has one. */
export function firstTwo(st: any, projectId: string, one: Pick): Pick[] {
  const mine = kindOf(st, projectId, one.kind)?.word;
  const other = kindsOf(st, projectId).find((k) => k.word !== mine);
  return [one, other ? { named: "", kind: other.word, model: "", effort: "" } : { ...one, named: "" }];
}

/** Why this task can go to one agent only, or "" where it can go to several. */
export function useOnlyOne(org: string | undefined, project: { id: number; name: string } | undefined, open: boolean, chat: boolean, carried: boolean, also: boolean, from: boolean, flow = ""): string {
  const now = useProjectWorkflows(org ?? "", open && project ? [project] : []).data?.[0]?.now;
  return chat ? "A quick chat is with one agent. For a try with several, choose a project."
    : from ? "A task that goes on from an earlier message goes to one agent."
    : carried ? "A task made from a chat goes to one agent."
    : also ? "A task that changes several projects goes to one agent."
    : now && now !== "simple" ? "New tasks of this project follow a workflow of your own, and its steps choose the agent: a task here goes to one."
    : flow && flow !== "simple" ? "The workflow you chose is one of your own, and its steps choose the agent: this task goes to one."
    : "";
}

/** Makes the work, and says the address of its page. `shared`: what every attempt is given. `sayNone`: an attempt with no
 *  named agent says so, where the project's new tasks may get one unasked. */
export async function makeWork(st: any, projectId: string, agents: any[], picks: Pick[], sayNone: boolean, shared: Record<string, unknown>): Promise<{ page: string; path: string }> {
  const attempts = picks.map((p) => {
    const a = agents.find((x) => x.id === p.named);
    const said = { ...agentModelBody(st, projectId, p.kind, p.model), effort: effortOptions(st, projectId, p).some(([v]) => v === p.effort) ? p.effort : "" };
    // What is left as it is set is not said at all.
    return { ...Object.fromEntries(Object.entries(said).filter(([, v]) => v)), ...(a ? { agent: a.id, kind: a.kind } : sayNone ? { no_named_agent: true } : {}) };
  });
  const made: any = await api("POST", `/api/projects/${encodeURIComponent(projectId)}/tries`, { ...shared, attempts });
  return { page: place("attempts", [projectId, String(made.id)]), path: `/api/projects/${encodeURIComponent(projectId)}/tries/${made.id}` };
}

export function SeveralAgents({ st, projectId, agents, picks, onPicks, hide, onHide }: {
  st: any; projectId: string; agents: any[]; picks: Pick[]; onPicks: (now: Pick[]) => void; hide: boolean; onHide: (hide: boolean) => void;
}) {
  const set = (i: number, now: Partial<Pick>) => onPicks(picks.map((p, at) => (at === i ? { ...p, ...now } : p)));
  const open = [...new Set(picks.map((p) => kindOf(st, projectId, p.kind)).filter((k) => k?.no_sandbox).map((k) => k!.name))];
  return (
    <div id="task-attempts" className="kit flex flex-col gap-3 rounded-2xl bg-muted/50 p-3">
      <ol className="m-0 flex list-none flex-col gap-3 p-0">
        {picks.map((p, i) => {
          const a = agents.find((x) => x.id === p.named), efforts = effortOptions(st, projectId, p);
          const lead = <span className="sr-only">{`Attempt ${i + 1}: `}</span>;
          return (
            <li key={i} data-line={i + 1} role="group" aria-label={`Attempt ${i + 1}`} className="flex min-w-0 items-start gap-2">
              <span className="flex min-h-8 flex-none items-center text-sm font-semibold wb-num" aria-hidden>{i + 1}</span>
              <div className="flex min-w-0 flex-1 flex-wrap items-center gap-2">
                {agents.length ? <Choose id={`try-${i + 1}-named`} name={`try-${i + 1}-named`} label={<>{lead}As</>} icon={Users} value={a ? p.named : ""} options={namedOptions(agents)}
                  onChange={(id) => { const n = agents.find((x) => x.id === id); set(i, n ? { named: id, kind: n.account || n.kind, model: n.model ?? "", effort: "" } : { named: "" }); }} /> : null}
                <AgentModel idPrefix={`try-${i + 1}`} lead={lead} st={st} projectId={projectId} kind={p.kind} model={p.model}
                  onKind={(kind) => set(i, { kind, effort: "", ...(a && kind !== (a.account || a.kind) ? { named: "" } : {}) })} onModel={(model) => set(i, { model })} />
                {efforts.length > 1 ? <Choose id={`try-${i + 1}-effort`} name={`try-${i + 1}-effort`} label={<>{lead}Thinking</>} icon={Brain} value={efforts.some(([v]) => v === p.effort) ? p.effort : ""}
                  options={efforts} onChange={(effort) => set(i, { effort })} /> : null}
              </div>
              <button type="button" data-slot="less" data-less={i + 1} aria-label={`Take attempt ${i + 1} away`} title="Take it away" onClick={() => onPicks(picks.filter((_, at) => at !== i))}
                className="wb-press grid size-8 flex-none place-items-center rounded-full text-muted-foreground hover:bg-muted hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring max-sm:size-10"><X className="size-4" aria-hidden /></button>
            </li>
          );
        })}
      </ol>
      <div className="flex flex-wrap items-center gap-x-4">
        {picks.length < MOST ? <button id="task-third" type="button" data-slot="more" onClick={() => onPicks([...picks, { ...picks[picks.length - 1] }])}
          className="wb-press inline-flex min-h-10 items-center gap-1.5 rounded-full text-sm font-medium focus-visible:outline-2 focus-visible:outline-ring"><Plus className="size-4" aria-hidden />Add a third</button> : null}
        <button id="task-one" type="button" data-slot="one" onClick={() => onPicks(picks.slice(0, 1))}
          className="wb-press inline-flex min-h-10 items-center rounded-full text-sm text-muted-foreground hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring">Back to one agent</button>
      </div>
      <div className="flex min-w-0 items-start gap-3">
        <Switch id="task-hide" className="mt-0.5 flex-none" checked={hide} onCheckedChange={onHide} aria-labelledby="task-hide-label" aria-describedby="task-hide-help" />
        <div className="min-w-0">
          <label id="task-hide-label" htmlFor="task-hide" className="m-0 block text-sm font-medium">Hide who did what until I choose</label>
          <p id="task-hide-help" className="m-0 text-sm text-muted-foreground">The page mixes their order and names them once you have chosen.</p>
        </div>
      </div>
      <p id="task-attempts-help" className={open.length ? "m-0 text-sm text-wb-s-amber" : "m-0 text-sm text-muted-foreground"}>{open.length
        ? `${open.join(" and ")} ${open.length === 1 ? "runs" : "run"} with no sandbox and can read whatever you can, also what the other attempts write. Each one uses its own plan or budget.`
        : "Each one does the whole task and uses its own plan or budget. You choose which to keep."}</p>
    </div>
  );
}
