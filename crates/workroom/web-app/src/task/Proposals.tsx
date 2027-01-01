// Follow-up tasks an agent proposed (docs/messages.md, propose_task): each waits in Needs you for Start or Dismiss.
// Nothing is made or started before the person presses Start.
import { useState } from "react";
import { Lightbulb } from "lucide-react";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { act, api } from "../lib/api";
import { isChatProject, placeName } from "../lib/chats";
import { useHere } from "../lib/here";
import { Markdown } from "../lib/Markdown";
import { toast } from "../lib/toast";
import { useOpenTask } from "../lib/openTask";
import { writtenOut } from "../lib/unseen";
import { CardButton, Fold, FromTask, MD_IN_CARD, WaitCard } from "./WaitCard";

export const proposalsOf = (st: any): any[] => st?.proposals ?? [];

// What the project's coordinator chose for the task it proposes: Start makes it that way.
function chosenWords(c: any): string {
  const tasks: number[] = c?.summaries ?? [];
  const after: number[] = c?.after ?? [];
  const parts = [
    c?.agent && `runs as “${c.agent_name || c.agent}”`,
    c?.workflow && `on the workflow “${c.workflow_name || c.workflow}”`,
    c?.goal && `in the goal “${c.goal_name || c.goal}”`,
    tasks.length > 0 && `with the ${tasks.length > 1 ? "summaries of tasks" : "summary of task"} ${tasks.join(", ")}`,
  ].filter(Boolean);
  const how = parts.length ? `Started, it ${c.agent ? "" : "runs "}${parts.join(", ")}.` : "";
  const when = after.length ? `It begins by itself once ${after.length > 1 ? "tasks" : "task"} ${after.join(", ")} ${after.length > 1 ? "are" : "is"} finished.` : "";
  const what = c?.changes?.length ? `It is to change ${c.changes.join(", ")}.` : "";
  return [how, when, what].filter(Boolean).join(" ");
}

export function ProposalCard({ p, st }: { p: any; st: any }) {
  const here = useHere();
  const openTask = useOpenTask();
  const projects: any[] = here?.projects ?? [];
  const nameOf = here?.nameOf ?? ((id: number) => placeName(st, id));
  const [project, setProject] = useState<string>(p.project_id ? String(p.project_id) : "");
  const [busy, setBusy] = useState(false);
  // The project it came from: the menu says where it would start.
  const home = st?.tasks?.find((t: any) => t.id === p.from_task)?.project_id ?? p.project_id;
  const start = async () => {
    if (!project) return toast("Choose the project the task belongs in first.", true);
    setBusy(true);
    const r: any = await act(() => api("POST", `/api/proposals/${p.id}/accept`, { project_id: Number(project) }));
    setBusy(false);
    if (!r) return;
    if (r.started === true) toast("Started: the task is made and its agent is at work.");
    else if (r.started === "after") toast("The task is made. It starts by itself once the tasks it waits for are finished.");
    else toast(`The task is made but did not start: ${r.started}`, true);
    openTask(r.task);
  };
  const dismiss = async () => {
    setBusy(true);
    await act(() => api("POST", `/api/proposals/${p.id}/dismiss`), "Dismissed: no task is made.");
    setBusy(false);
  };
  return (
    <WaitCard className="proposal" data-proposal={p.id} data-task={p.from_task} tone="blue" icon={Lightbulb} kind={p.goal ? "Request to a goal" : "Proposed task"}
      project={nameOf(home)} ts={p.ts} title={p.title}
      from={<><FromTask className="proposal-open" id={p.from_task} title={p.from_title} />{p.project_named && String(p.project_id) !== project ? ` · it named “${writtenOut(p.project_named)}”` : ""}</>}
      actions={<>
        <CardButton main className="proposal-start" disabled={busy} onClick={() => void start()}>Start it</CardButton>
        <CardButton className="proposal-dismiss" disabled={busy} onClick={() => void dismiss()}>Dismiss</CardButton>
        <div className="proposal-in ml-auto flex min-w-0 max-w-fit flex-[1_1_8rem] items-center gap-1.5">
          <span className="flex-none text-xs text-muted-foreground" aria-hidden>in</span>
          <Select value={project} onValueChange={(v: string | null) => setProject(v ?? "")}>
            <SelectTrigger className="proposal-project min-w-0 max-w-full rounded-full border-solid pl-3.5 data-[size=default]:h-10 *:data-[slot=select-value]:block *:data-[slot=select-value]:truncate" aria-label="The project to start it in" title="The project to start it in">
              <SelectValue placeholder="Choose a project">{projects.some((x) => String(x.id) === project) ? nameOf(Number(project)) : "Choose a project"}</SelectValue></SelectTrigger>
            <SelectContent align="end" className="w-auto min-w-(--anchor-width) max-w-(--available-width)">{projects.map((x) => <SelectItem key={x.id} value={String(x.id)}>{nameOf(x.id)}</SelectItem>)}</SelectContent>
          </Select>
        </div>
      </>}>
      {p.goal ? <div className="proposal-goal text-xs text-muted-foreground wrap-anywhere">{`Asks the goal “${p.goal}”${p.wait === "1" ? ", and waits for its answer" : ""}. Started, it is a task of that goal; its answer goes back to the agent that asked.`}</div> : null}
      {chosenWords(p.chosen) ? <div className="proposal-chosen text-xs text-muted-foreground wrap-anywhere">{chosenWords(p.chosen)}</div> : null}
      <Fold><Markdown answered className={MD_IN_CARD} text={p.prompt} /></Fold>
    </WaitCard>
  );
}

export function ProposalCards({ st }: { st: any }) {
  return <>{proposalsOf(st).map((p) => <ProposalCard key={`p${p.id}`} p={p} st={st} />)}</>;
}
