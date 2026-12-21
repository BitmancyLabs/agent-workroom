// What a person sets for a whole project besides its settings, as a Claude project has it: what its new tasks run as
// (agent, model, thinking level), and pausing or archiving it. The server holds each (engine/project_controls.rs);
// these are its parts of the project's settings and its page.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useState } from "react";
import { AlertTriangle, Archive, ArchiveRestore, Pause, Play } from "lucide-react";
import { Button } from "@/components/ui/button";
import { useConfirm } from "@/components/workbench/confirm";
import { logAction } from "@/components/workbench/log";
import { act, api } from "../lib/api";
import { loadState } from "../lib/appState";
import { Choose, type Option } from "../lib/Choose";
import { effortsOf } from "../task/chatView";
import { toast } from "../shell/toast";
import { baseModelOptions, newTaskAgentOptions, ownKindOf } from "../views/NewTask";

// Whether a project is held, and how: archived comes before paused, as the server says it.
export const heldOf = (p: any): "" | "paused" | "archived" => ((p?.archived_ts ?? 0) > 0 ? "archived" : (p?.paused_ts ?? 0) > 0 ? "paused" : "");

// The thinking levels an agent offers for a model, as it last said; none before it has said.
function effortOptions(st: any, kind: string, model: string): Option[] {
  const levels: [string, string][] = effortsOf(st?.agent_reports?.[kind], model);
  return levels.length ? [["", "Agent's default", "How hard it thinks when no level is named"], ...levels.map(([v, n]): Option => [v, n, ""])] : [];
}

// What a task of this project runs as when it chooses nothing, as a Claude project's Threads setting is: the agent,
// the model and the thinking level. A task that chooses keeps its choice; a named agent's own model comes first.
export function ProjectNewTasks({ p, st }: { p: any; st: any }) {
  const id = String(p.id);
  const [kind, setKind] = useState<string>(p.task_kind ?? "");
  const [model, setModel] = useState<string>(p.task_model ?? "");
  const [effort, setEffort] = useState<string>(p.task_effort ?? "");
  const [why, setWhy] = useState("");
  useEffect(() => { setKind(p.task_kind ?? ""); setModel(p.task_model ?? ""); setEffort(p.task_effort ?? ""); }, [p.task_kind, p.task_model, p.task_effort]);
  const agents = newTaskAgentOptions(st, id);
  const kindNow = agents.some(([v]) => v === kind) ? kind : "";
  const runs = kindNow || ownKindOf(st, id);
  const models = baseModelOptions(st, id, runs);
  // A model saved before the agent said which it offers stays a choice, by its name.
  const modelOpts: Option[] = model && !models.some(([v]) => v === model) ? [...models, [model, model, "Saved earlier"]] : models;
  // Saved earlier, and the agent now says which models it offers without it: said in amber.
  const modelGone = !!model && models.some(([v]) => v !== "") && !models.some(([v]) => v === model);
  const efforts = effortOptions(st, runs, model);
  const effortOpts: Option[] = effort && efforts.length && !efforts.some(([v]) => v === effort) ? [...efforts, [effort, effort, "Saved earlier"]] : efforts;
  const same = kindNow === (p.task_kind ?? "") && model === (p.task_model ?? "") && effort === (p.task_effort ?? "");
  const save = async () => {
    setWhy("");
    try {
      await api("POST", `/api/projects/${p.id}/new-tasks`, { kind: kindNow, model, effort });
      logAction("project.new_tasks", { id: p.id });
      toast("Saved: new tasks of this project run with it. Tasks already made keep theirs.");
      await loadState().catch(() => {});
    } catch (e) { setWhy((e as Error).message); }
  };
  return (
    <section className="settings-sec" data-section="new-tasks" id="ps-new-tasks"><h3 className="text-balance">New tasks</h3>
      <p className="dim small">What a task of this project runs as when it chooses nothing: one you start from the project's page, one its coordinator, a schedule or a hook makes. Choosing in New task still wins for that task, and a named agent brings its own model.</p>
      <div className="setting" data-key="new-tasks.kind">
        <div className="setting-text"><div className="setting-label">Agent</div><div className="setting-help">The agent program, or one of your accounts, that new tasks run.</div></div>
        <div className="setting-control"><Choose id="ps-new-kind" name="ps-new-kind" label="Agent" variant="field" value={kindNow} options={agents} onChange={(v) => { setKind(v); setModel(""); setEffort(""); setWhy(""); }} /></div>
      </div>
      <div className="setting" data-key="new-tasks.model">
        <div className="setting-text"><div className="setting-label">Model</div><div className="setting-help">The model that agent uses. The agent's default leaves it to the agent program.</div></div>
        <div className="setting-control"><Choose id="ps-new-model" name="ps-new-model" label="Model" variant="field" value={modelOpts.some(([v]) => v === model) ? model : ""} options={modelOpts} onChange={(v) => { setModel(v); setWhy(""); }} /></div>
      </div>
      {modelGone ? <p id="ps-new-model-missing" className="flex items-start gap-1.5 text-xs text-wb-s-amber"><AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
        {`${model} is not one of the models this agent offers now, so new tasks may be refused. Pick another, or the agent's default.`}</p> : null}
      {effortOpts.length ? (
        <div className="setting" data-key="new-tasks.effort">
          <div className="setting-text"><div className="setting-label">Thinking</div><div className="setting-help">How hard the model thinks, as the agent offers it.</div></div>
          <div className="setting-control"><Choose id="ps-new-effort" name="ps-new-effort" label="Thinking" variant="field" value={effortOpts.some(([v]) => v === effort) ? effort : ""} options={effortOpts} onChange={(v) => { setEffort(v); setWhy(""); }} /></div>
        </div>
      ) : null}
      <div className="row"><span className="grow" /><button id="ps-new-save" type="button" disabled={same} onClick={() => void save()}>Save for new tasks</button></div>
      {why && <p className="del small" role="alert">{why}</p>}
    </section>
  );
}

// Pause the project or archive it, and bring it back, as a Claude project's Pause and Archive do.
export async function setProjectHeld(p: any, what: "pause" | "archive", on: boolean): Promise<boolean> {
  logAction(`project.${what}`, { id: p.id, on });
  const r: any = await act(() => api("POST", `/api/projects/${p.id}/${what}`, what === "pause" ? { paused: on } : { archived: on }), null);
  if (!r) return false;
  const stopped = r.stopped?.length ? ` ${r.stopped.length === 1 ? "One turn was" : `${r.stopped.length} turns were`} stopped.` : "";
  toast(what === "pause" ? (on ? `Paused: nothing starts in ${p.name} until you resume it.${stopped}` : `Resumed: write to a task to go on with it.`)
    : on ? `Archived: ${p.name} left the side column, with its tasks.${stopped}` : `${p.name} is back. Its tasks stay archived until you open one.`);
  await loadState().catch(() => {});
  return true;
}

export function ProjectPauseArchive({ p }: { p: any }) {
  const [confirmDialog, confirm] = useConfirm();
  const paused = (p.paused_ts ?? 0) > 0;
  const archived = (p.archived_ts ?? 0) > 0;
  const pause = async () => {
    if (!paused && !(await confirm({ name: "project-pause", title: `Pause ${p.name}?`, body: "Every turn running in it stops, its coordinator's too. No task starts or is made in it, by you, its coordinator, a schedule or a hook, until you resume it. Messages wait in their task's box.", yes: "Pause" }))) return;
    await setProjectHeld(p, "pause", !paused);
  };
  const archive = async () => {
    if (!archived && !(await confirm({ name: "project-archive", title: `Archive ${p.name}?`, body: "It leaves the side column and its tasks are archived. Running turns stop and nothing starts in it until you unarchive it from the Tasks list or the search. Its folder, branches and conversations stay.", yes: "Archive", danger: true }))) return;
    await setProjectHeld(p, "archive", !archived);
  };
  return (
    <section className="settings-sec" data-section="pause" id="ps-pause"><h3 className="text-balance">Pause or archive</h3>
      <p className="dim small">Paused, nothing runs in this project until you resume it. Archived, it also leaves the side column with its tasks; unarchive brings the project back, and you pick which task to go on with.</p>
      <div className="row">
        <Button id="ps-pause-toggle" type="button" variant="outline" className="rounded-full" onClick={() => void pause()}>{paused ? <><Play />Resume</> : <><Pause />Pause</>}</Button>
        <Button id="ps-archive-toggle" type="button" variant="outline" className="rounded-full" onClick={() => void archive()}>{archived ? <><ArchiveRestore />Unarchive</> : <><Archive />Archive</>}</Button>
      </div>
      {confirmDialog}
    </section>
  );
}
