// What a new task gets where nobody says it, in the New task form: the agent and the workflow that its workspace gives, by
// name and with where they come from, each of which the person can change for this task. The server works out what it is
// (`new_tasks` of a project's settings) and which others may be used there; nothing of that is decided here. In an
// organization without workspaces only the workflow is shown, and only where there is more than one to choose from. The same
// is said in a project's settings and on its page.
import type { ReactNode } from "react";
import { Workflow as WorkflowIcon } from "lucide-react";
import { ChangeThere } from "@/components/app/change-there";
import { ForOthers } from "@/components/app/who-can-use";
import { Choose, type Option } from "../lib/Choose";
import { hasWorkspaces, useHere, type Here } from "../lib/here";
import { useNewTasksGet, useWorkflowsFor, type Gets } from "../lib/workflows";

type Project = { id: number; org?: string; workspace?: string };
export type TaskGets = {
  /** Whether the organization has workspaces, so the agent and workspace lines are spoken of too. */
  on: boolean;
  /** Whether the form offers the workflow. */
  choice: boolean;
  /** Whether it is read for the first time: a task made now would get what the form does not show. */
  reading: boolean;
  /** It could not be read, so what the task gets is not known; `again` asks once more. */
  failed: boolean; again: () => void;
  agent: Gets | null; workflow: Gets | null;
  /** The name of the project's workspace. */
  from: string;
  /** The workflows this project may use, and how many are for other workspaces. */
  flows: { id: string; name: string; about: string }[]; others: number;
};

/** `project`: the one the task is for; none while the form is closed, for a quick chat, and until one is chosen. */
export function useTaskGets(here: Here | null | undefined, project: Project | undefined): TaskGets {
  const p = here && hasWorkspaces(here) ? project : undefined;
  const flows = useWorkflowsFor(here ? project : undefined);
  const list = flows.data?.workflows ?? [];
  const choice = !!p || list.length > 1;
  const gets = useNewTasksGet(p ?? (here && choice ? project : undefined));
  return {
    on: !!p, choice, reading: !!p && (gets.isPending || flows.isPending),
    failed: !!p && gets.isError && !gets.data,
    again: () => { void gets.refetch(); if (flows.isError) void flows.refetch(); },
    agent: p ? gets.data?.agent ?? null : null, workflow: choice ? gets.data?.workflow ?? null : null,
    from: here?.workspaceOf(p)?.name ?? "",
    flows: list.map((w) => ({ id: w.id, name: w.name ?? w.id, about: w.about ?? "" })), others: p ? flows.data?.for_others ?? 0 : 0,
  };
}

/** A choice and where it is from, kept together: in a narrow form the words go under their own choice, and the next choice
 *  begins below them. */
export const WithFrom = ({ children }: { children: ReactNode }) => <span className="inline-flex min-w-0 max-w-full flex-wrap items-center gap-x-2 gap-y-0.5">{children}</span>;

/** Beside a choice that stands on what the workspace gives. */
export const From = ({ id, gets, now, from }: { id: string; gets: Gets | null; now: string; from: string }) =>
  (gets?.from === "workspace" && !gets.problem && gets.id === now && now && from ? <span id={id} className="self-center text-xs text-muted-foreground">from {from}</span> : null);

/** In a project's settings, under New tasks: what a task gets that says nothing itself, from where, and what comes first.
 *  A project's own workflow is chosen on the Workflows page, so the way there is here. Without workspaces only the workflow,
 *  and only where there is more than one to choose from (or the project names one, or it cannot be used). */
export function GetsNow({ gets, here, project }: { gets: { agent: Gets; workflow: Gets } | undefined; here: Here | null; project: Project }) {
  const small = !!here && !hasWorkspaces(here);
  const list = useWorkflowsFor(small ? project : undefined).data?.workflows ?? [];
  if (!gets || !here) return null;
  const { agent, workflow } = gets, its = here.workspaceOf(project)?.name ?? "its workspace";
  if (small && workflow.from !== "project" && !workflow.problem && list.length <= 1) return null;
  const from: Record<string, string> = { project: "this project’s own choice", workspace: `from ${its}`, organization: "the organization’s usual one", "built in": "the built-in one" };
  const wrong = agent.problem ? agent : workflow.problem ? workflow : null;
  const refused = (what: string, g: Gets) => <span className="text-destructive">{`${what} cannot be used, so a new task that names no other is refused: ${g.problem}.`}</span>;
  return (
    <div id="ps-gets" className="kit mb-2 flex flex-col gap-1.5 text-sm">
      {small ? null : <p id="ps-gets-agent" className="m-0">{agent.problem ? refused("The agent new tasks get", agent)
        : agent.id ? <>New tasks get the agent <b>{agent.name}</b>, {from[agent.from]}.</>
        : agent.from === "project" ? "New tasks get no named agent: they run what this project chooses below." : "New tasks get no named agent: they run the project’s usual one."}</p>}
      <p id="ps-gets-workflow" className="m-0">{workflow.problem ? refused("The workflow new tasks get", workflow) : <>New tasks get the workflow <b>{workflow.name}</b>, {from[workflow.from]}.</>}</p>
      {small && list.length <= 1 ? null : <p className="m-0 text-xs text-muted-foreground">{small ? "A task can name another in New task." : "What you choose for this project comes first, before what its workspace says. A task can still name another."}</p>}
      <div className="flex flex-wrap gap-2">
        <ChangeThere change={{ what: "workflow", id: workflow.from === "project" ? workflow.id : "" }} project={project.id} org={here.id} />
        {/* With no id it is the workspace itself that cannot be used: it has no form to choose another in. */}
        {wrong?.from === "workspace" && wrong.id && project.workspace ? <ChangeThere change={{ what: "workspace", id: project.workspace }} project={project.id} org={here.id} /> : null}
      </div>
    </div>
  );
}

/** On a project's page, where the project chooses nothing for its new tasks: the agent its workspace gives them, else `children`. */
export function AgentGiven({ project, children }: { project: Project; children: ReactNode }) {
  const here = useHere();
  const agent = useNewTasksGet(hasWorkspaces(here) ? project : undefined).data?.agent;
  if (agent?.from !== "workspace") return children;
  if (agent.problem) return <p id="pp-new-tasks-problem" role="note" className="break-words text-xs text-destructive">{`The agent new tasks get cannot be used, so one that names no other is refused: ${agent.problem}. What you choose here for this project comes first.`}</p>;
  return <p id="pp-new-tasks-given" className="text-xs text-muted-foreground">{`The agent ${agent.name}, from ${here?.workspaceOf(project)?.name ?? "its workspace"}. What you choose here for this project comes first.`}</p>;
}

/** The workflow of this task: what it gets, or another one that the project may use. */
export function FlowChoice({ gets, value, onChange }: { gets: TaskGets; value: string; onChange: (id: string) => void }) {
  const g = gets.workflow;
  if (!gets.choice || !g) return null;
  const now = value || (g.problem ? "" : g.id);
  const options: Option[] = [...(g.problem ? [["", "Choose one", g.problem] as Option] : []), ...gets.flows.map((w): Option => [w.id, w.name, w.about || undefined])];
  return <WithFrom>
    <Choose id="task-workflow" name="task-workflow" label="Workflow" icon={WorkflowIcon} value={now} options={options} onChange={(id) => onChange(!g.problem && id === g.id ? "" : id)}
      title="The steps this task goes through" />
    <From id="task-workflow-from" gets={g} now={now} from={gets.from} />
  </WithFrom>;
}

/** Why what it would get cannot be used or is not known, until the person says another; and what the lists leave out.
 *  `agentSaid`: the person chose the agent, or none. */
export function GetsLines({ gets, agentSaid, agentProblem, flow, agentsOfOthers }: { gets: TaskGets; agentSaid: boolean; agentProblem: string; flow: string; agentsOfOthers: number }) {
  if (!gets.choice) return null;
  const flowProblem = flow ? "" : gets.workflow?.problem ?? "";
  return <>
    {gets.failed ? <p id="task-gets-unread" role="alert" className="m-0 text-xs text-destructive">{agentSaid
      ? "Which workflow new tasks here get could not be read. This task gets that one, whichever it is. "
      : "Which agent and workflow new tasks here get could not be read. This task gets those, whichever they are, unless you choose an agent, or none. "}
      <button id="task-gets-again" type="button" className="link" onClick={gets.again}>Try again</button></p> : null}
    {agentProblem ? <p id="task-agent-problem" role="alert" className="m-0 text-xs text-destructive">{`The agent new tasks here get cannot be used: ${agentProblem}. Choose another, or none.`}</p> : null}
    {flowProblem ? <p id="task-workflow-problem" role="alert" className="m-0 text-xs text-destructive">{`The workflow new tasks here get cannot be used: ${flowProblem}. Choose another.`}</p> : null}
    {gets.on ? <ForOthers id="task-for-others" agents={agentsOfOthers} workflows={gets.others} /> : null}
  </>;
}
