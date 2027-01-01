// "Why it works this way", folded on a task's panel: each of the task's choices and rules, the value in use and the
// level it comes from (the task itself, its project, its organization, this computer or Workroom's default), read
// when the person opens it (GET /api/tasks/N/levels). The project's settings say the same for every task of it.
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { heldWords, levelName, valueWords, type Level, type LevelRow, type Levels, type Names } from "../lib/levels";

type Own = { in_use: string | null; from: Level | "task" | "none" };
type TaskLevels = Levels & { problem: string | null; task: { org_name: string; agent: Own; model: Own; effort: Own; mode: Own; network: string[] | null; no_sandbox?: boolean; workspace_notes_of?: string } };

const fromWords = (from: string, names: Names) => from === "task" ? "this task's own" : from === "none" ? "" : levelName(from as Level, names);

export function WhyThis({ taskId }: { taskId: number }) {
  const [open, setOpen] = useState(false);
  const q = useQuery({ queryKey: ["task-levels", taskId], queryFn: () => api("GET", `/api/tasks/${taskId}/levels`) as Promise<TaskLevels>, enabled: open });
  const v = q.data;
  const org = v?.task.org_name || v?.org.name || "";
  const row = (key: string, label: string, value: string | null, from: string, title?: string, holder?: string) => (
    <div key={key} className="d-why-row flex min-w-0 flex-wrap items-baseline justify-between gap-x-2 py-1" data-why={key} data-from={from}>
      <span className="text-sm">{label}</span>
      <span className="min-w-0 text-sm" title={title}><b className="break-words">{value ?? "not set"}</b>{from && from !== "none" ? <span className="text-xs text-muted-foreground">{` · ${fromWords(from, { org: holder ?? org, workspace: holder ?? v?.workspace?.name })}`}</span> : null}</span>
    </div>
  );
  const rules = (v?.rows ?? []).filter((r: LevelRow) => r.key.startsWith("rules.") || r.key.endsWith(".reach") || r.key === "agent.sandbox");
  return (
    <details id="d-why" className="d-card" onToggle={(e) => setOpen((e.target as HTMLDetailsElement).open)}>
      <summary className="d-card-h cursor-pointer">Why it works this way</summary>
      {!open ? null : q.isError ? <p className="small bad">{(q.error as Error).message}</p> : !v ? <p className="small dim">Reading…</p> : (
        <div className="flex flex-col divide-y">
          {row("agent", "Runs as", v.task.agent.in_use, v.task.agent.from)}
          {row("model", "Model", v.task.model.in_use, v.task.model.from)}
          {row("effort", "Thinking", v.task.effort.in_use, v.task.effort.from)}
          {row("mode", "Mode", v.task.mode.in_use, v.task.mode.from)}
          {rules.map((r) => row(r.key, r.label, valueWords(r, r.in_use), r.from, r.not_as_set ?? (r.from === "workspace" ? heldWords(v, r) : r.held ? `${r.held_by?.name ?? org} holds this back` : undefined), r.held_by?.name))}
          {row("network", "Internet", v.task.no_sandbox ? "open: there is no sandbox" : v.task.network === null ? "not known" : v.task.network.length ? v.task.network.map((x) => x.replace(/:443$/, "")).join(", ") : "none",
            v.rows.find((r) => r.key === (v.task.no_sandbox ? "agent.sandbox" : "agent.egress"))?.from ?? "none")}
          {v.task.workspace_notes_of ? <p data-why="workspace-notes" className="small dim break-words pt-1">{`Its agent is told the notes of the workspace ${v.task.workspace_notes_of}, as they were when the task was made.`}</p> : null}
          {v.workspace?.problem ? <p data-why="workspace-problem" className="small bad break-words pt-1">{`The workspace ${v.workspace.name} cannot be used, so what it could hold back is held back: ${v.workspace.problem}.`}</p> : null}
          {v.problem ? <p className="small bad pt-1">{v.problem}</p> : null}
          <p className="small dim pt-1">The nearest level wins: this task, its project, {v.workspace ? "its workspace and its organization (only ever stricter)" : "its organization (only ever stricter)"}, this computer, Workroom's default. Change them in the project's settings.</p>
        </div>
      )}
    </details>
  );
}
