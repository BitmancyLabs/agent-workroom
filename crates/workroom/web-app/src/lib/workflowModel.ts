// The model of a workflow the page draws its picture from, and what each kind of change does to it. What the same change
// does to the file's text is in workflowEdits.ts, under the same name; workflowText.ts puts the two side by side.

export type Step = {
  id: string; name: string; about?: string; category: string; next_move?: string; agent?: string; prompt?: string; access?: string; conversation?: string; show?: string[]; beside?: string[]; stop_rest_on?: string[]; independent_of?: string[];
  max_visits?: number; on_cap?: string; stall_after?: string; on_stall?: string; max_items?: number; manual?: boolean; on?: Record<string, unknown[]>; outcomes?: Record<string, string>;
};
export type Model = { name: string; about: string; workspace?: string; start: string; stop_new_when_waiting?: number; steps: Step[] };

export type Op =
  | { op: "top"; key: "name" | "about" | "workspace" | "start" | "id" | "stop_new_when_waiting"; value: string | number }
  | { op: "key"; step: string; key: string; value: string | number | boolean | string[] | undefined }
  | { op: "add"; step: string; name: string; category: string }
  | { op: "remove"; step: string }
  | { op: "outcome"; step: string; word: string; to: string }
  | { op: "drop-outcome"; step: string; word: string }
  | { op: "rename-outcome"; step: string; word: string; to: string }
  | { op: "rename-step"; step: string; to: string }
  | { op: "action"; step: string; trigger: "enter" | "turn_end"; action: "start_agent" | "use_outcome"; on: boolean }
  | { op: "again"; step: string; trigger: string; at: number; on: boolean };
// The change of one kind: OpOf<"remove"> is what a step's removal says.
export type OpOf<K extends Op["op"]> = Extract<Op, { op: K }>;

// The actions a step has on a trigger, none when its list is not one.
export const actionsOn = (s: Step, trigger: string): unknown[] => (Array.isArray(s.on?.[trigger]) ? s.on![trigger] : []);
// Where a `move_to` action moves an item; undefined for any other action.
export const moveTarget = (action: unknown): unknown => (action && typeof action === "object" ? (action as Record<string, unknown>).move_to : undefined);
// A step that ends the workflow.
export const final = (s: Step) => s.category === "done" || s.category === "stopped";

// The command of a `run_command` action, and the word that lets it run again after a restart that cut it.
export const RUN_AGAIN = "run_again_after_restart";
export const commandOf = (action: unknown): Record<string, unknown> | undefined => {
  const command = action && typeof action === "object" ? (action as Record<string, unknown>).run_command : undefined;
  return command && typeof command === "object" ? (command as Record<string, unknown>) : undefined;
};

// ------------------------------------------------------------------------------------------------------------
// What the changes share. The model given is never changed: each change works on copies of the steps.

const copyOfSteps = (m: Model): Step[] => m.steps.map((s) => ({ ...s, outcomes: s.outcomes ? { ...s.outcomes } : undefined }));

function changeStep(m: Model, id: string, change: (s: Step) => void): Model {
  const steps = copyOfSteps(m);
  const step = steps.find((s) => s.id === id);
  if (step) change(step);
  return { ...m, steps };
}

// The entries of a map (outcomes, triggers), each made another.
const mapEntries = <V>(map: Record<string, V>, to: (key: string, value: V) => [string, V]): Record<string, V> =>
  Object.fromEntries(Object.entries(map).map(([key, value]) => to(key, value)));

// A step with no trigger left has no `on` at all.
const orNone = (on: Record<string, unknown[]>) => (Object.keys(on).length ? on : undefined);

// ------------------------------------------------------------------------------------------------------------
// One function for each kind of change.

// The id is the file's, not the model's. A limit that is emptied is none.
export const setTopKey = (m: Model, o: OpOf<"top">): Model =>
  (o.key === "id" ? m : { ...m, [o.key]: o.key === "stop_new_when_waiting" && o.value === "" ? undefined : o.value });

export const setStepKey = (m: Model, o: OpOf<"key">): Model =>
  changeStep(m, o.step, (s) => { (s as Record<string, unknown>)[o.key] = o.value === "" ? undefined : o.value; });

export const addStep = (m: Model, o: OpOf<"add">): Model =>
  ({ ...m, steps: [...copyOfSteps(m), { id: o.step, name: o.name, category: o.category }], start: m.start || o.step });

export function removeStep(m: Model, o: OpOf<"remove">): Model {
  const steps = copyOfSteps(m), at = steps.findIndex((s) => s.id === o.step);
  if (at >= 0) steps.splice(at, 1); // the first, as in the text, should a file name two the same
  for (const s of steps) dropArrowsInto(s, o.step);
  return { ...m, steps, start: m.start === o.step ? steps[0]?.id ?? "" : m.start };
}

function dropArrowsInto(s: Step, id: string) {
  for (const [word, to] of Object.entries(s.outcomes ?? {})) if (to === id) delete s.outcomes![word];
  if (s.on_cap === id) s.on_cap = undefined;
  // A time limit goes with the step it led to: the two keys go together.
  if (s.on_stall === id) { s.on_stall = undefined; s.stall_after = undefined; }
  if (s.on) s.on = orNone(withoutMovesTo(s.on, id));
}

// The move_to actions into a step go as the text's do, and with them a trigger they leave with none. A trigger that had
// no action before stays.
function withoutMovesTo(on: Record<string, unknown[]>, id: string): Record<string, unknown[]> {
  const left: [string, unknown[]][] = [];
  for (const [trigger, list] of Object.entries(on)) {
    const kept = Array.isArray(list) ? list.filter((a) => moveTarget(a) !== id) : list;
    if (!Array.isArray(list) || kept.length > 0 || list.length === 0) left.push([trigger, kept]);
  }
  return Object.fromEntries(left);
}

export function renameStep(m: Model, o: OpOf<"rename-step">): Model {
  const renamed = (id: string) => (id === o.step ? o.to : id);
  const steps = copyOfSteps(m), step = steps.find((s) => s.id === o.step);
  if (step) step.id = o.to;
  for (const s of steps) {
    if (s.outcomes) s.outcomes = mapEntries(s.outcomes, (word, to) => [word, renamed(String(to))]);
    if (s.on_cap) s.on_cap = renamed(s.on_cap);
    if (s.on_stall) s.on_stall = renamed(s.on_stall);
    if (s.on) s.on = mapEntries(s.on, (trigger, list) => [trigger, Array.isArray(list) ? list.map((a) => renamedMove(a, renamed)) : list]);
  }
  return { ...m, steps, start: renamed(m.start) };
}

function renamedMove(action: unknown, renamed: (id: string) => string): unknown {
  const to = moveTarget(action);
  return typeof to === "string" ? { ...(action as object), move_to: renamed(to) } : action;
}

export const setOutcome = (m: Model, o: OpOf<"outcome">): Model =>
  changeStep(m, o.step, (s) => { s.outcomes = { ...s.outcomes, [o.word]: o.to }; });

export const dropOutcome = (m: Model, o: OpOf<"drop-outcome">): Model =>
  changeStep(m, o.step, (s) => { if (s.outcomes) delete s.outcomes[o.word]; });

export const renameOutcome = (m: Model, o: OpOf<"rename-outcome">): Model =>
  changeStep(m, o.step, (s) => { if (s.outcomes) s.outcomes = mapEntries(s.outcomes, (word, to) => [word === o.word ? o.to : word, to]); });

export const setAction = (m: Model, o: OpOf<"action">): Model =>
  changeStep(m, o.step, (s) => {
    let list = actionsOn(s, o.trigger);
    if (!o.on) list = list.filter((a) => a !== o.action);
    else if (!list.includes(o.action)) list = [...list, o.action]; // one that is there keeps its place, as in the text
    const on: Record<string, unknown[]> = { ...s.on };
    if (list.length) on[o.trigger] = list; else delete on[o.trigger];
    s.on = orNone(on);
  });

// The command at place `at` of a trigger's list may run again, or no more.
export const setAgain = (m: Model, o: OpOf<"again">): Model =>
  changeStep(m, o.step, (s) => {
    const list = actionsOn(s, o.trigger).map((a, n) => {
      const command = n === o.at ? commandOf(a) : undefined;
      if (!command) return a;
      const { [RUN_AGAIN]: _was, ...rest } = command;
      return { ...(a as object), run_command: o.on ? { ...rest, [RUN_AGAIN]: true } : rest };
    });
    s.on = { ...s.on, [o.trigger]: list };
  });
