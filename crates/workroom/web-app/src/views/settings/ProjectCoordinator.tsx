/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { api } from "../../lib/api";
import { loadState } from "../../lib/appState";
import { hide } from "../../lib/overlay";
import { Choose, type Option } from "../../lib/Choose";
import { toast } from "../../lib/toast";
import { Switch } from "@/components/ui/switch";
import { useNamedAgents } from "../NewTask";
import { go } from "../../lib/route";

// The project's coordinator, as a Claude project has one: an agent with a conversation of its own that starts this
// project's tasks and steers them. Off until the person turns it on; it wakes on news of the project, never on a timer.
export function ProjectCoordinator({ p, st }: { p: any; st: any }) {
  const agents = useNamedAgents(String(p.id));
  const [on, setOn] = useState(p.lead_on === 1);
  const [agent, setAgent] = useState<string>(p.lead_agent ?? "");
  // It only proposes until the person says it may start tasks: starting work, and spending on it, is theirs to choose.
  const savedMay = p.lead_may === "make" ? "make" : "propose";
  const [may, setMay] = useState<string>(savedMay);
  const [wakes, setWakes] = useState(String(p.lead_wakes ?? 24));
  const [why, setWhy] = useState("");
  const lead = (st?.tasks ?? []).find((t: any) => t.id === p.lead_task && t.lead_of === p.id);
  const same = on === (p.lead_on === 1) && agent === (p.lead_agent ?? "") && may === savedMay
    && wakes === String(p.lead_wakes ?? 24);
  const send = async (body: any, done: string) => {
    setWhy("");
    try {
      const r = await api("POST", `/api/projects/${p.id}/coordinator`, body);
      toast(typeof r.started === "string" ? `Saved, but its conversation could not start: ${r.started}` : done);
      await loadState().catch(() => {});
    } catch (e) { setWhy((e as Error).message); }
  };
  const save = () => void send({ on, agent, may, wakes: Number(wakes) },
    !on ? "Saved: the coordinator is off. Its conversation stays as a quick chat." : p.lead_on === 1 ? "Saved: the coordinator uses this from its next turn."
      : "Saved: the coordinator is on and looks at where the project stands.");
  const agentOptions: Option[] = [["", "The project's own agent", "What a task of this project runs when nobody chooses"],
    ...agents.map((a: any): Option => [a.id, a.name, a.about || "A named agent from the Agents page"])];
  const mayOptions: Option[] = [["propose", "Proposes them to you", "Each task it would start waits in Needs you for your Start"],
    ["make", "Starts tasks itself", "It makes a task in this project and starts it, at most 3 a turn and 10 open"]];
  return (
    <section className="settings-sec" data-section="coordinator" id="ps-coordinator"><h3 className="text-balance">Coordinator</h3>
      <p className="dim small">An agent with a conversation of its own that keeps this project moving: it reads where each task stands (in short, not whole conversations), proposes tasks (or starts them, when you let it), messages their agents, and tells you what needs you. Workroom wakes it when a task it started ends a turn, fails or waits for you, and when any task ends: never on a timer, and not when nothing changed. It cannot answer a permission request, merge, finish or discard a task, or change a workflow, a rule or a setting.</p>
      <div className="setting" data-key="coordinator.on">
        <div className="setting-text"><label className="setting-label" htmlFor="ps-lead-on">On</label><div className="setting-help">Turned on, its conversation starts and it looks at the project. Turned off, it stops and its conversation stays as a quick chat.</div></div>
        <div className="setting-control"><Switch id="ps-lead-on" checked={on} onCheckedChange={(v) => { setOn(v); setWhy(""); }} aria-label="Turn the project's coordinator on" /></div>
      </div>
      <div className="setting" data-key="coordinator.agent">
        <div className="setting-text"><div className="setting-label">Runs as</div><div className="setting-help">A named agent of this project's organization, or the project's own agent. A change applies to a new conversation.</div></div>
        <div className="setting-control"><Choose id="ps-lead-agent" name="ps-lead-agent" label="Runs as" variant="field" value={agentOptions.some(([v]) => v === agent) ? agent : ""} onChange={(v) => { setAgent(v); setWhy(""); }} options={agentOptions} /></div>
      </div>
      <div className="setting" data-key="coordinator.may">
        <div className="setting-text"><div className="setting-label">Work it finds</div><div className="setting-help">Whether it starts tasks itself, inside this project and its budgets, or only proposes them.</div></div>
        <div className="setting-control"><Choose id="ps-lead-may" name="ps-lead-may" label="Work it finds" variant="field" value={may} onChange={(v) => { setMay(v); setWhy(""); }} options={mayOptions} /></div>
      </div>
      <div className="setting" data-key="coordinator.wakes">
        <div className="setting-text"><label className="setting-label" htmlFor="ps-lead-wakes">News a day</label><div className="setting-help">How often in a day news of the project may start it (1 to 200). Past that, news waits for its next turn.</div></div>
        <div className="setting-control"><input id="ps-lead-wakes" type="number" min={1} max={200} className="mono" value={wakes} onChange={(e) => { setWakes(e.target.value); setWhy(""); }} /></div>
      </div>
      <div className="row">
        {lead ? <button id="ps-lead-open" type="button" onClick={() => { hide("project-settings"); go(`task-${lead.id}`); }}>Open its conversation</button> : null}
        {lead && p.lead_on === 1 ? <button id="ps-lead-new" type="button" onClick={() => void send({ new: true }, "A new conversation started; the old one stays as a quick chat.")}>New conversation</button> : null}
        <span className="grow" /><button id="ps-lead-save" type="button" disabled={same} onClick={save}>Save the coordinator</button>
      </div>
      {why && <p className="del small" role="alert">{why}</p>}
    </section>
  );
}
