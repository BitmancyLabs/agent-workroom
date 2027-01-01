/* eslint-disable @typescript-eslint/no-explicit-any */
import { hide } from "../../lib/overlay";
import { Choose, type Option } from "../../lib/Choose";
import { Switch } from "@/components/ui/switch";
import { ForOthers } from "@/components/app/who-can-use";
import { useNamedAgents } from "../NewTask";
import { go } from "../../lib/route";
import { CardFoot, CardRow, useCardSave, useField } from "./cards";

// The project's coordinator, as a Claude project has one: an agent with a conversation of its own that starts this
// project's tasks and steers them. Off until the person turns it on; it wakes on news of the project, never on a timer.
export function ProjectCoordinator({ p, st }: { p: any; st: any }) {
  const { agents, others } = useNamedAgents(String(p.id));
  const card = useCardSave(`/api/projects/${p.id}/coordinator`);
  const [on, setOn] = useField(card, p.lead_on === 1);
  const [agent, setAgent] = useField<string>(card, p.lead_agent ?? "");
  // It only proposes until the person says it may start tasks: starting work, and spending on it, is theirs to choose.
  const savedMay = p.lead_may === "make" ? "make" : "propose";
  const [may, setMay] = useField<string>(card, savedMay);
  const [wakes, setWakes] = useField(card, String(p.lead_wakes ?? 24));
  const { why, save } = card;
  const lead = (st?.tasks ?? []).find((t: any) => t.id === p.lead_task && t.lead_of === p.id);
  const same = on === (p.lead_on === 1) && agent === (p.lead_agent ?? "") && may === savedMay
    && wakes === String(p.lead_wakes ?? 24);
  // Saved, it may start a conversation, and the answer says when that did not work.
  const send = (body: any, done: string, noFields = false) => void save(body, { noFields, said: (r) => typeof r.started === "string" ? { warning: `Saved, but its conversation could not start: ${r.started}` } : done });
  const onSave = () => send({ on, agent, may, wakes: Number(wakes) },
    !on ? "Saved: the coordinator is off. Its conversation stays as a quick chat." : p.lead_on === 1 ? "Saved: the coordinator uses this from its next turn."
      : "Saved: the coordinator is on and looks at where the project stands.");
  const agentOptions: Option[] = [["", "The project's own agent", "What a task of this project runs when nobody chooses"],
    ...agents.map((a: any): Option => [a.id, a.name, a.about || "A named agent from the Agents page"])];
  const mayOptions: Option[] = [["propose", "Proposes them to you", "Each task it would start waits in Needs you for your Start"],
    ["make", "Starts tasks itself", "It makes a task in this project and starts it, at most 3 a turn and 10 open"]];
  return (
    <section className="settings-sec" data-section="coordinator" id="ps-coordinator"><h3 className="text-balance">Coordinator</h3>
      <p className="dim small">An agent with a conversation of its own that keeps this project moving: it reads where each task stands (in short, not whole conversations), proposes tasks (or starts them, when you let it), messages their agents, and tells you what needs you. When you let it start tasks, it can also start one of its own again when it stopped, or send it back with what is wrong when it is ready, at most 3 times a task. Workroom wakes it for a task it started, for the answer of one it messaged, and for news that a task nobody looks after needs you: never on a timer, and not when nothing changed. What happens in tasks that you or a script run waits for its next turn. It cannot answer a permission request, start a task you stopped, merge, finish or discard a task, or change a workflow, a rule or a setting.</p>
      <CardRow name="coordinator.on" label="On" htmlFor="ps-lead-on" help="Turned on, its conversation starts and it looks at the project. Turned off, it stops and its conversation stays as a quick chat.">
        <Switch id="ps-lead-on" checked={on} onCheckedChange={setOn} aria-label="Turn the project's coordinator on" />
      </CardRow>
      <CardRow name="coordinator.agent" label="Runs as" help="A named agent of this project's organization, or the project's own agent. A change applies to a new conversation.">
        <Choose id="ps-lead-agent" name="ps-lead-agent" label="Runs as" variant="field" value={agentOptions.some(([v]) => v === agent) ? agent : ""} onChange={setAgent} options={agentOptions} />
        <ForOthers id="ps-lead-for-others" agents={others} />
      </CardRow>
      <CardRow name="coordinator.may" label="Work it finds" help="Whether it starts tasks itself, inside this project and its budgets, or only proposes them.">
        <Choose id="ps-lead-may" name="ps-lead-may" label="Work it finds" variant="field" value={may} onChange={setMay} options={mayOptions} />
      </CardRow>
      <CardRow name="coordinator.wakes" label="News a day" htmlFor="ps-lead-wakes" help="How often in a day news of the project may start it (1 to 200). Past that, news waits until it may start it again, or for its next turn.">
        <input id="ps-lead-wakes" type="number" min={1} max={200} className="mono" value={wakes} onChange={(e) => setWakes(e.target.value)}
          onKeyDown={(e) => { if (e.key === "Enter" && !same) onSave(); }} />
      </CardRow>
      <CardFoot id="ps-lead-save" words="Save the coordinator" same={same} why={why} onSave={onSave}>
        {lead ? <button id="ps-lead-open" type="button" onClick={() => { hide("project-settings"); go(`task-${lead.id}`); }}>Open its conversation</button> : null}
        {lead && p.lead_on === 1 ? <button id="ps-lead-new" type="button" onClick={() => send({ new: true }, "A new conversation started; the old one stays as a quick chat.", true)}>New conversation</button> : null}
        <span className="grow" />
      </CardFoot>
    </section>
  );
}
