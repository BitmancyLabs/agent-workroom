// Which agent and model a new task runs as: what a project offers, the two menus of a form, and what a form sends for
// them. The New task form (NewTask.tsx), its lines for several agents (SeveralAgents.tsx) and the setup steps share it.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { Bot, Cpu } from "lucide-react";
import type { ReactNode } from "react";
import { Choose, type Option } from "../lib/Choose";
import { CHAT } from "../lib/newTask";
import { modelsOf } from "../task/chatView";

// The model a task's agent uses. The empty value leaves it to the agent program. These are Claude Code's usual ones, for
// before it has said which it offers.
const MODEL_OPTIONS: Option[] = [["", "Agent's default", "Whatever the agent program is set to use"], ["haiku", "Haiku", "Fastest and cheapest"], ["sonnet", "Sonnet", "Balanced, for everyday work"], ["opus", "Opus", "Most capable, slowest"]];
// The agents a task on this project can run: what it runs when nobody chooses first (agent.default, else the project's
// own), then the others agent.kinds adds. An agent's id is its kind's word or an account's id.
export function kindsOf(st: any, projectId: string): { word: string; name: string; default?: boolean; own?: boolean; project?: boolean; server?: boolean; way?: string; model?: string | null; no_sandbox?: boolean }[] {
  if (projectId === CHAT && st?.chat_kinds?.length) return st.chat_kinds;
  const p = st?.projects?.find((x: any) => String(x.id) === projectId);
  if (p?.kinds?.length) return p.kinds;
  const a = p?.agent ?? st?.agent;
  return a ? [{ word: a.id ?? "", name: a.kind ?? "" }] : [];
}
// The agent menu: what runs when nobody chooses first, then the others, each said for what it is. A model server of
// the person's own has no sign-in to speak of, nor has an API key.
const WAY_WORDS: Record<string, string> = { server: ", on your model server, with no sign-in", key: ", with an API key you stored", signin: ", with its own sign-in and network list" };
const kindOptionsFor = (st: any, projectId: string): Option[] => kindsOf(st, projectId).map((k, i): Option =>
  [k.word, k.name || k.word, i === 0 && k.default !== false ? (k.project ? "This project's new tasks run this (its New tasks card)" : k.own === false ? "New work runs this unless you choose another" : "What this project runs")
    : `Instead, for this task only${WAY_WORDS[k.way ?? (k.server ? "server" : "signin")] ?? WAY_WORDS.signin}`]);
// The models a new task can name: those its agent reported last, or Claude Code's usual ones before it has. The first
// choice is the agent's default, named by the model it stands for when the agent said so ("Default (Opus 5.5)"). An
// account that fixes its model (a model server, a key that names one) offers that one alone: another would change
// nothing. A model listed twice is offered once.
// With the project's own model for new tasks (its New tasks card), the first choice is that one: the empty value is
// what the project's agent runs when the task names none, and that is the project's model.
function modelOptionsFor(st: any, projectId: string, kind = ""): Option[] {
  const all = baseModelOptions(st, projectId, kind);
  const kinds = kindsOf(st, projectId);
  const p = st?.projects?.find((x: any) => String(x.id) === projectId);
  const own: string = p?.task_model ?? "";
  if (!own || (kind && kind !== kinds[0]?.word) || kinds[0]?.model) return all;
  const named = all.find(([v]) => v === own);
  return [["", `${named?.[1] ?? own} (this project's)`, "The model this project's new tasks use: its New tasks card sets it"], ...all.filter(([v]) => v && v !== own)];
}
// The models a task of this agent can name, whatever the project sets.
export function baseModelOptions(st: any, projectId: string, kind = ""): Option[] {
  const kinds = kindsOf(st, projectId);
  const k = kinds.find((x) => x.word === kind) ?? kinds[0];
  const report = st?.agent_reports?.[k?.word ?? ""];
  if (k?.model) {
    const said = (report?.models ?? []).find((m: any) => m.value === "default")?.description;
    return [["", k.model, said || "The one model this account runs: no other can be chosen"]];
  }
  const models = modelsOf(report);
  const claude = !k || k.word === "claude" || k.name === "Claude Code";
  const dflt = (report?.models ?? []).find((m: any) => m.value === "default");
  const first: Option = dflt ? ["", dflt.name ?? "Default", dflt.description || "What the agent uses when no model is named"]
    : claude || models.length ? MODEL_OPTIONS[0] : ["", "Agent's default", `${k?.name || "This agent"} says which models it has at its first turn; switch in the task's reply box`];
  if (models.length) return [first, ...models.map((m: any): Option => [m.value, m.name ?? m.value, m.description ?? ""])];
  return claude ? MODEL_OPTIONS : [first];
}

// The agent and model chips of a task form. The agent menu is there even with one agent, to say which one runs; with
// one it cannot be opened, and its title says where more come from.
// `borrowed`: the project is only looked at for its agents, none being chosen yet, so nothing is said of what it runs.
// `lead`: before both labels, for a form with several such pairs.
export function AgentModel({ idPrefix, lead, st, projectId, borrowed = false, kind, model, onKind, onModel }: { idPrefix: string; lead?: ReactNode; st: any; projectId: string; borrowed?: boolean; kind: string; model: string; onKind: (k: string) => void; onModel: (m: string) => void }) {
  // Where what new work runs as is not offered, nobody is chosen until the person picks, also when there is one to pick.
  const unsaid = kindsOf(st, projectId)[0]?.default === false;
  const kinds: Option[] = [...(unsaid ? [["", "Choose who runs it", "What new work runs as can't be used here"] as Option] : []), ...kindOptionsFor(st, projectId).map((o): Option => (borrowed ? [o[0], o[1]] : o))];
  const kindNow = kinds.some(([v]) => v === kind) ? kind : kinds[0]?.[0] ?? "";
  const models = (borrowed ? baseModelOptions : modelOptionsFor)(st, projectId, kindNow);
  const modelNow = models.some(([v]) => v === model) ? model : "";
  const one = kinds.length < 2;
  return <>
    <Choose id={`${idPrefix}-kind`} name={`${idPrefix}-kind`} label={<>{lead}Agent</>} icon={Bot} value={kindNow} disabled={one} onChange={onKind} options={kinds}
      title={one ? `${borrowed ? "The agent a task runs" : "The agent this project runs"}. Settings, Agent, More agents to choose adds Antigravity or Copilot.` : "The agent program that does this task"} />
    <Choose id={`${idPrefix}-model`} name={`${idPrefix}-model`} label={<>{lead}Model</>} icon={Cpu} value={modelNow} onChange={onModel} options={models}
      title="The model the agent uses; it can be changed later in the task's reply box" />
  </>;
}
// The agents a project's New tasks card can choose: none (what new work runs as when nobody chooses), then each one
// a task of the project may run.
export const newTaskAgentOptions = (st: any, projectId: string): Option[] => [["", "Workroom's default", "What new work runs as when nobody chooses (Settings, Agent)"],
  ...kindsOf(st, projectId).map((k): Option => [k.word, k.name || k.word, WAY_WORDS[k.way ?? (k.server ? "server" : "signin")]?.replace(/^, /, "") ?? ""])];
// The agent a project's tasks run when nobody chooses and the project names none: its own, as Settings has it.
export const ownKindOf = (st: any, projectId: string) => (kindsOf(st, projectId).find((k) => k.own) ?? kindsOf(st, projectId)[0])?.word ?? "";
// What a task form sends for its agent and model: the empty kind is what new work runs as. Where that is not
// offered, the first of the list is sent by its name once the person picked it, and nothing is run unasked.
export function agentModelBody(st: any, projectId: string, kind: string, model: string) {
  const kinds = kindsOf(st, projectId);
  const k = kinds.some((x) => x.word === kind) ? kind : kinds[0]?.word ?? "";
  const models = modelOptionsFor(st, projectId, k);
  return { kind: k === kinds[0]?.word && (kind !== k || kinds[0].default !== false) ? "" : k, model: models.some(([v]) => v === model) ? model : "" };
}
// The named-agent menu's choices: none first, then each by its name, with what it is for.
export const namedOptions = (agents: any[]): Option[] => [["", "None", "Choose the agent and model yourself"],
  ...agents.map((a): Option => [a.id, a.name, a.about || "A named agent from the Agents page"])];
