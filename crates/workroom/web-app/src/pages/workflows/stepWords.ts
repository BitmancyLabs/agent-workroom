// What a step's form says of a step, worked out from the step, the steps beside it and the agents' names, with nothing
// drawn: StepPanel.tsx and StepAgent.tsx draw it, and tests/web-lib.mjs holds it without a browser.
// The two actions that make a step's agent work (start it when an item comes in; follow the word it reports) are
// switches in the form while each is all its list holds: nothing else starts an agent (docs/workflows.md).
import { ACCESS_WORDS, accessOf } from "../../lib/workflows";
import { final, FOLLOWS, has, idleSteps, plain, readsItsOwn, STARTS, startsAgent, type Step } from "../../lib/workflowText";

export const TRIGGERS: Record<string, string> = {
  enter: "When an item comes in", turn_end: "When its agent's turn ends", comment: "When you write to the item",
  children_done: "When the items it made have all ended", unblocked: "When every task that blocks it has ended",
};

export function actionWords(a: unknown, nameOf: (id: string) => string): string {
  if (typeof a === "string") {
    return ({ start_agent: "start the step's agent", use_outcome: "follow the outcome that was reported", wait_for_person: "wait for you", run_check: "wait for the project's check, and follow what it says", run_quick_check: "wait for the project's quick check, and follow what it says" } as Record<string, string>)[a] ?? a;
  }
  if (a && typeof a === "object") {
    const o = a as { move_to?: unknown; run_command?: { run?: unknown; timeout?: unknown }; create_items?: unknown };
    if (typeof o.move_to === "string") return `move to ${nameOf(o.move_to)}`;
    if (o.run_command) {
      const run = Array.isArray(o.run_command.run) ? o.run_command.run.join(" ") : "";
      return `run “${run}”${o.run_command.timeout ? ` (at most ${o.run_command.timeout} s)` : ""}`;
    }
    if (Array.isArray(o.create_items)) {
      const titles = o.create_items.map((i: { title?: string }) => i?.title).filter(Boolean);
      return `make ${o.create_items.length} item${o.create_items.length === 1 ? "" : "s"}${titles.length ? `: ${titles.join(", ")}` : ""}`;
    }
  }
  return JSON.stringify(a);
}

export const nameIn = (steps: Step[]) => (id: string) => steps.find((s) => s.id === id)?.name || id;
/** What the step's agent is called; nothing where the step names none. */
export const agentNameOf = (step: Step, agents: { value: string; label: string }[]) =>
  (step.agent ? agents.find((a) => a.value === step.agent)?.label ?? step.agent : "");

/** A switch for each of the two actions where it is the whole of its list. */
export const switchesOf = (step: Step) => (final(step) ? [] : [STARTS, FOLLOWS].filter((a) => plain(step, a)));
/** Any other list, which is shown in words. */
export const listsOf = (step: Step) => Object.entries(step.on ?? {}).filter(([t]) => !switchesOf(step).some((a) => a.trigger === t));
/** What its agent may do, and the check beside it, are asked where an agent is started. */
export const agentWorks = (step: Step) => !final(step) && startsAgent(step);
export const besideOf = (step: Step) => {
  const on = !!step.beside?.length, quick = !!step.beside?.includes("run_quick_check");
  return { on, quick, full: on && !quick, offered: on || (accessOf(step.access) === "read" && has(step, FOLLOWS)) };
};
export const startsAnew = (step: Step) => step.conversation === "new";

const SHOWN: Record<string, string> = { diff: "the change", last_message: "the last agent's message", command_output: "the last command's output", check: "how the project's check stands", notes: "each earlier step's note", since_last: "what changed since this step last looked" };
/** What else the step does, each a name and its words; `figures` where the words have a number in them. */
export type Fact = [name: string, words: string, figures?: "figures"];
export function factsOf(step: Step, steps: Step[]): Fact[] {
  const facts: Fact[] = [], nameOf = nameIn(steps);
  if (step.access && !agentWorks(step)) facts.push(["Its agent", ACCESS_WORDS[accessOf(step.access)].pick]);
  if (step.show?.length) facts.push(["Its agent is also shown", step.show.map((s) => SHOWN[s] ?? s).join(", ")]);
  if (step.independent_of?.length) facts.push(["Done by another agent and model than", step.independent_of.map(nameOf).join(", ")]);
  if (step.max_visits !== undefined) facts.push(["At most", `${step.max_visits} ${step.max_visits === 1 ? "try" : "tries"}, counted from your last decision`, "figures"]);
  if (step.on_cap) facts.push(["Then it goes to", nameOf(step.on_cap)]);
  if (step.on_stall) facts.push([`After ${step.stall_after} with nothing running`, `it goes to ${nameOf(step.on_stall)}`]);
  return facts;
}

// ------------------------------------------------------------------------------------------------------------
// The hint under each choice.

/** That the agent reads its own work here; nothing where it does not. */
export function ownWorkNote(step: Step, steps: Step[]): string {
  const own = readsItsOwn(steps, step).map((s) => `“${s.name || s.id}”`).join(" and ");
  return own && `The same agent works in ${own}, so here it reads its own work${startsAnew(step) ? "" : ", in the same conversation"}. Pick another agent for a fresh look.`;
}

/** `idle`: the step names an agent or a prompt that nothing starts, which is a warning and no hint. */
export function startsHint(step: Step, agentName: string): { idle: boolean; words: string } {
  if (idleSteps([step]).length > 0) return { idle: true, words: `Off, so nothing starts ${agentName || "an agent"} here: an item that comes in waits until you write to it.` };
  if (!has(step, STARTS)) return { idle: false, words: "Off: an item here waits for you." };
  return { idle: false, words: agentName ? "It is given the step's prompt and the item." : "With no agent picked, the item's own agent starts, with the step's prompt." };
}

export const followsHint = (step: Step) => (has(step, FOLLOWS)
  ? "The agent is told the outcome words below and ends with one; the item goes where it leads. No word, and the item waits for you."
  : "Off: when its turn ends the item stays here, and you choose an outcome.");

export const anewHint = (step: Step) => (startsAnew(step) ? "It is told the item again and remembers nothing of its earlier turns."
  : accessOf(step.access) !== "write" ? "Off: after another agent's turn it starts a new one by itself."
  : "Off: when an item comes back within an hour, the agent that wrote the work still knows it.");

export function besideHint(step: Step): string {
  const { on, quick } = besideOf(step);
  if (!on) return "Off: only its agent works here.";
  return `The item goes on once both have ended${step.stop_rest_on?.length ? ", or at a word picked below" : ""}. ${quick
    ? "If the quick check found something, it goes where the outcome “found” leads; if it found nothing, where the agent's outcome leads. It does not stand for the project's check, which runs when the project's settings say."
    : "If the check failed, it goes where the outcome “failed” leads; if it passed, where the agent's outcome leads."}`;
}

export const settlesHint = (step: Step) => (step.stop_rest_on?.length
  ? "As soon as the check or the agent says one of these, the item goes on. The other one is stopped, and what it would have said is not known."
  : `None picked: both always run to their end. Pick a word that decides alone, such as “${besideOf(step).quick ? "found" : "failed"}”, to save the rest of the time and its cost.`);
/** The words that stop the other one once `word` was pressed; none is no list at all. */
export function settlesAfter(step: Step, word: string): string[] | undefined {
  const now = step.stop_rest_on ?? [], next = now.includes(word) ? now.filter((w) => w !== word) : [...now, word];
  return next.length ? next : undefined;
}
