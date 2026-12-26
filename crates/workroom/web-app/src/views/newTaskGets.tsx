// What a new task gets where nobody says it, in the New task form: the agent and the workflow that its workspace gives, by
// name and with where they come from, each of which the person can change for this task. The server works out what it is
// (`new_tasks` of a project's settings) and which others may be used there; nothing of that is decided here. An organization
// without workspaces has none of this in its form.
import { Workflow as WorkflowIcon } from "lucide-react";
import { ForOthers } from "@/components/app/who-can-use";
import { Choose, type Option } from "../lib/Choose";
import { hasWorkspaces, type Here } from "../lib/here";
import { useNewTasksGet, useWorkflowsFor, type Gets } from "../lib/workflows";

type Project = { id: number; org?: string; workspace?: string };
export type TaskGets = {
  /** Whether the form speaks of it at all. */
  on: boolean;
  /** Whether it is read for the first time: a task made now would get what the form does not show. */
  reading: boolean;
  agent: Gets | null; workflow: Gets | null;
  /** The name of the project's workspace. */
  from: string;
  /** The workflows this project may use, and how many are for other workspaces. */
  flows: { id: string; name: string; about: string }[]; others: number;
};

/** `project`: the one the task is for; none while the form is closed, for a quick chat, and until one is chosen. */
export function useTaskGets(here: Here | null | undefined, project: Project | undefined): TaskGets {
  const p = here && hasWorkspaces(here) ? project : undefined;
  const gets = useNewTasksGet(p), flows = useWorkflowsFor(p);
  return {
    on: !!p, reading: !!p && (gets.isPending || flows.isPending),
    agent: p ? gets.data?.agent ?? null : null, workflow: p ? gets.data?.workflow ?? null : null,
    from: here?.workspaceOf(p)?.name ?? "",
    flows: (p ? flows.data?.workflows ?? [] : []).map((w) => ({ id: w.id, name: w.name ?? w.id, about: w.about ?? "" })), others: p ? flows.data?.for_others ?? 0 : 0,
  };
}

/** Beside a choice that stands on what the workspace gives. */
export const From = ({ id, gets, now, from }: { id: string; gets: Gets | null; now: string; from: string }) =>
  (gets?.from === "workspace" && !gets.problem && gets.id === now && now && from ? <span id={id} className="self-center text-xs text-muted-foreground">from {from}</span> : null);

/** The workflow of this task: what it gets, or another one that the project may use. */
export function FlowChoice({ gets, value, onChange }: { gets: TaskGets; value: string; onChange: (id: string) => void }) {
  const g = gets.workflow;
  if (!gets.on || !g) return null;
  const now = value || (g.problem ? "" : g.id);
  const options: Option[] = [...(g.problem ? [["", "Choose one", g.problem] as Option] : []), ...gets.flows.map((w): Option => [w.id, w.name, w.about || undefined])];
  return <>
    <Choose id="task-workflow" name="task-workflow" label="Workflow" icon={WorkflowIcon} value={now} options={options} onChange={(id) => onChange(!g.problem && id === g.id ? "" : id)}
      title="The steps this task goes through" />
    <From id="task-workflow-from" gets={g} now={now} from={gets.from} />
  </>;
}

/** Why what it would get cannot be used, until the person says another; and what the lists leave out. */
export function GetsLines({ gets, agentProblem, flow, agentsOfOthers }: { gets: TaskGets; agentProblem: string; flow: string; agentsOfOthers: number }) {
  if (!gets.on) return null;
  const flowProblem = flow ? "" : gets.workflow?.problem ?? "";
  return <>
    {agentProblem ? <p id="task-agent-problem" role="alert" className="m-0 text-xs text-destructive">{`The agent new tasks here get cannot be used: ${agentProblem}. Choose another, or none.`}</p> : null}
    {flowProblem ? <p id="task-workflow-problem" role="alert" className="m-0 text-xs text-destructive">{`The workflow new tasks here get cannot be used: ${flowProblem}. Choose another.`}</p> : null}
    <ForOthers id="task-for-others" agents={agentsOfOthers} workflows={gets.others} />
  </>;
}
