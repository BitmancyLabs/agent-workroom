// A workflow is its YAML file: the page changes the text, never a copy of its own. Each change here touches only the
// lines it is about, so the person's comments, blank lines and the spacing they lined up stay as they wrote them.
// What the text means is the program's to say (POST /api/orgs/ORG/workflows with "check"); the page keeps a model of
// the steps that each change here updates at once (`apply`), and the program's reading replaces it.
//
// The changes read the block form the docs write (`steps:` then `- id: ...`, `outcomes:` then `word: step`). A step
// or a list written in flow form (`{id: a}`, `outcomes: {a: b}`) is changed in the Text tab: `edit` says so.
//
// The parts: workflowEdits.ts has what each change does to the text, workflowModel.ts what it does to the model, and
// workflowLines.ts how lines are read. The page's other files import from here. Only
// the graph takes `final` from workflowModel.ts: its file has a copy of what it uses (COPIED in vite.config.ts).

import * as inText from "./workflowEdits";
import { FlowForm, indentOf, isQuiet, readFile, scalar, withoutQuietEnd, withoutQuotes, writeFile } from "./workflowLines";
import * as inModel from "./workflowModel";
import { actionsOn, final, moveTarget, type Model, type Op, type OpOf, type Step } from "./workflowModel";

export { FlowForm } from "./workflowLines";
export { commandOf, final, RUN_AGAIN } from "./workflowModel";
export type { Model, Op, Step } from "./workflowModel";

// ------------------------------------------------------------------------------------------------------------
// Every kind of change: what happens to the text, and what happens to the model.

type Change<K extends Op["op"]> = { text: (lines: string[], o: OpOf<K>) => void; model: (m: Model, o: OpOf<K>) => Model };

const CHANGES: { [K in Op["op"]]: Change<K> } = {
  "top": { text: inText.setTopKey, model: inModel.setTopKey },
  "key": { text: inText.setStepKey, model: inModel.setStepKey },
  "add": { text: inText.addStep, model: inModel.addStep },
  "remove": { text: inText.removeStep, model: inModel.removeStep },
  "rename-step": { text: inText.renameStep, model: inModel.renameStep },
  "outcome": { text: inText.setOutcome, model: inModel.setOutcome },
  "drop-outcome": { text: inText.dropOutcome, model: inModel.dropOutcome },
  "rename-outcome": { text: inText.renameOutcome, model: inModel.renameOutcome },
  "action": { text: inText.setAction, model: inModel.setAction },
  "again": { text: inText.setAgain, model: inModel.setAgain },
};
// TypeScript does not follow that the change found for `o.op` is the one that takes `o`.
const changeOf = (o: Op) => CHANGES[o.op] as Change<Op["op"]>;

// The text with one change made. Throws FlowForm when the lines it is about are written in a form it does not change.
export function edit(text: string, o: Op): string {
  const file = readFile(text), first = file.lines.find((l) => !isQuiet(l) && !/^(---|%)/.test(l)) ?? "";
  if (/^[\s{]/.test(first)) throw new FlowForm("a file that is indented as a whole, or written in {}, is changed in the Text tab");
  changeOf(o).text(file.lines, o);
  return writeFile(file);
}

// The same change on the model, so the graph follows at once.
export const apply = (m: Model, o: Op): Model => changeOf(o).model(m, o);

// ------------------------------------------------------------------------------------------------------------
// What the page asks of the steps.

export const CATEGORIES = ["backlog", "active", "waiting", "done", "stopped"] as const;

export type Edge = { from: string; to: string; word: string; kind: "outcome" | "move_to" | "on_cap" | "on_stall" };

// The arrows of a model: outcomes, move_to actions, on_cap and on_stall, as the program works them out.
export function edgesOf(steps: Step[]): Edge[] {
  const edges: Edge[] = [];
  for (const s of steps) {
    for (const [word, to] of Object.entries(s.outcomes ?? {})) edges.push({ from: s.id, to: String(to), word, kind: "outcome" });
    for (const list of Object.values(s.on ?? {})) {
      for (const a of Array.isArray(list) ? list : []) {
        const to = moveTarget(a);
        if (typeof to === "string") edges.push({ from: s.id, to, word: "", kind: "move_to" });
      }
    }
    if (s.on_cap) edges.push({ from: s.id, to: s.on_cap, word: "", kind: "on_cap" });
    if (s.on_stall) edges.push({ from: s.id, to: s.on_stall, word: "", kind: "on_stall" });
  }
  return edges;
}

// What makes a step's agent work, as the program runs a workflow (docs/workflows.md, How a workflow runs): only a
// `start_agent` starts it, and only a `use_outcome` after its turn follows the word it reports. A step with an agent and
// neither does nothing when an item comes in. The panel turns these two on and off; any other list is the Text tab's.
export const STARTS = { trigger: "enter", action: "start_agent" } as const;
export const FOLLOWS = { trigger: "turn_end", action: "use_outcome" } as const;
export const has = (s: Step, a: { trigger: string; action: string }) => actionsOn(s, a.trigger).includes(a.action);
// The list is the one action or nothing, so a switch says all there is of it.
export const plain = (s: Step, a: { trigger: string; action: string }) => actionsOn(s, a.trigger).every((x) => x === a.action);
// The changes that keep `stop_rest_on` true after others: it names outcomes of its step, where two things run at once.
export const wordsGone = (m: Model): Op[] => m.steps.flatMap((s) => {
  const words = s.stop_rest_on ?? [], kept = s.beside?.length ? words.filter((w) => s.outcomes && w in s.outcomes) : [];
  return kept.length === words.length ? [] : [{ op: "key", step: s.id, key: "stop_rest_on", value: kept.length ? kept : undefined } as Op];
});

/** An item waits in this step for the project's own check or its quick check, alone or beside its agent, and goes on by
 *  what it says. */
export const runsCheck = (s: Step): boolean => !!s.beside?.length || Object.values(s.on ?? {}).some((l) => Array.isArray(l) && (l.includes("run_check") || l.includes("run_quick_check")));
/** One of the step's lists starts its agent. */
export const startsAgent = (s: Step): boolean => Object.values(s.on ?? {}).some((l) => Array.isArray(l) && l.includes("start_agent"));
// A step whose agent leaves the item's work as it is: it only reads it, or tries things in a copy.
const leavesWork = (s: Step): boolean => s.access === "read" || s.access === "try";
/** The steps whose work an agent that only reads (or tries things) goes over as its own: each one before `step` that lets
 *  the same agent change the work, with no other agent's turn in between. Its turn here goes on in the conversation it
 *  wrote that in. */
export function readsItsOwn(steps: Step[], step: Step): Step[] {
  if (!leavesWork(step) || !startsAgent(step)) return [];
  const edges = edgesOf(steps), seen = new Set([step.id]), found: Step[] = [], next = [step.id];
  while (next.length) {
    const to = next.shift();
    for (const e of edges.filter((x) => x.to === to && !seen.has(x.from))) {
      seen.add(e.from);
      const before = steps.find((s) => s.id === e.from);
      if (!before) continue;
      const works = startsAgent(before), same = (before.agent ?? "") === (step.agent ?? "");
      if (works && same && !leavesWork(before)) found.push(before);
      else if (!works || same) next.push(before.id);
    }
  }
  return found;
}
// The steps that name an agent or a prompt that nothing starts: an item that comes in waits there (the program's
// warning on the file says the same).
export function idleSteps(steps: Step[]): Step[] {
  return steps.filter((s) => !final(s) && (!!s.agent || !!s.prompt) && !startsAgent(s));
}

// ------------------------------------------------------------------------------------------------------------
// Ids.

// A step's id follows its name while the file has not been saved with it and the id is still the one its old name
// gave (`new-step`, `new-step-2`): Add step names a box "New step", and the person names it after. Once saved, an id
// stays: tasks, the record, the layout and the address name a step by it.
export function renamable(step: Step, oldName: string, saved: string[]): boolean {
  if (saved.includes(step.id)) return false;
  const base = newId(oldName, []);
  const n = /-(\d+)$/.exec(step.id)?.[1];
  return step.id === base || (n !== undefined && Number(n) >= 2 && step.id === numbered(base, Number(n)));
}

// The longest word the workflow format takes for an id (MAX_WORD in workflows.rs).
export const MAX_WORD = 40;
// `base` with a number after it, cut first so the whole stays a word the format takes: as the program numbers a named
// agent's id (36 characters of the name, then `-2`, `-3`...).
export function numbered(base: string, n: number): string {
  const end = `-${n}`;
  return `${base.slice(0, MAX_WORD - end.length).replace(/-+$/, "")}${end}`;
}

// An id for a new step from its name: lower-case letters, digits and dashes, starting with a letter, not taken.
export function newId(name: string, taken: string[]): string {
  const base = name.toLowerCase().normalize("NFKD").replace(/[^a-z0-9]+/g, "-").replace(/^[^a-z]+|-+$/g, "").slice(0, MAX_WORD).replace(/-+$/, "") || "step";
  return freeWord(taken, base);
}

export function freeWord(taken: string[], base = "next"): string {
  let w = base;
  for (let n = 2; taken.includes(w); n++) w = numbered(base, n);
  return w;
}

// A workflow id from a name, as the format takes it. `default` is never given: default.yaml is what every new task of
// the organization gets, in each project that names no workflow, so a workflow named Default made here would change
// what all of them get without a word. It becomes default-2; the default is made by naming the file so.
export const DEFAULT_ID = "default";
export function workflowId(name: string, taken: string[]): string {
  return newId(name, [...taken, "simple", DEFAULT_ID]);
}

// ------------------------------------------------------------------------------------------------------------
// Whole texts, and the field of the example's dialog.

// A new workflow's text: one step to start from, nothing else imposed.
export function blankText(id: string, name: string): string {
  return `schema: 1\nid: ${id}\nname: ${scalar(name)}\nstart: todo\n\nsteps:\n  - id: todo\n    name: To do\n    category: backlog\n`;
}

// Another workflow's text under a new id and name, with its comments. Its schedules are kept as comments: the program
// fires the schedules of every workflow file, so a copy that kept them would make each item twice. Whose the copy is
// is said for it (`workspace`), whosever the one it was made from is: "" is everybody's.
const SCHEDULES_OFF = "# Copied from another workflow: its schedules are off here, so each fires once. To fire them from this one instead, take the # off here and remove them there.";
export function copyText(text: string, id: string, name: string, workspace = ""): string {
  const ops: Op[] = [{ op: "top", key: "id", value: id }, { op: "top", key: "name", value: name }, { op: "top", key: "workspace", value: workspace }];
  const lines = ops.reduce((t, o) => edit(t, o), text).split("\n");
  const at = lines.findIndex((l) => /^schedules:/.test(l));
  if (at >= 0) {
    const end = topBlockEnd(lines, at);
    for (let i = at; i < end; i++) if (lines[i] !== "") lines[i] = `# ${lines[i]}`;
    lines.splice(at, 0, SCHEDULES_OFF);
  }
  return lines.join("\n");
}

// Where the value of a key at the top of the file ends: the lines indented under it, a list written at the key's own
// column (`schedules:` then `- id: ...`, as readSteps reads `steps:`), and a flow list or map (`schedules: [`) through
// its closing bracket, wherever that is.
function topBlockEnd(lines: string[], at: number): number {
  let e = at + 1;
  let depth = flowDepth(lines[at].slice(lines[at].indexOf(":") + 1));
  while (e < lines.length && depth > 0) depth += flowDepth(lines[e++]);
  while (e < lines.length && (isQuiet(lines[e]) || indentOf(lines[e]) > 0 || /^-(\s|$)/.test(lines[e]))) e++;
  return withoutQuietEnd(lines, e, at);
}

// How many flow brackets (`[`, `{`) a line opens and leaves open, less those it closes: outside quotes and a comment.
function flowDepth(line: string): number {
  let depth = 0;
  for (const c of withoutQuotes(line, true)) {
    if (c === "[" || c === "{") depth++;
    else if (c === "]" || c === "}") depth--;
  }
  return depth;
}

// The check command the example's dialog starts from: a project's own, when it is one line. The example's step runs
// it as one line (POST .../examples/ID refuses a line break), and a text field shows a command of several lines as
// one, so such a command starts the field empty rather than as a line the program then refuses. A tab stays: the
// program takes it, as the shell does.
export function checkPrefill(command: string | undefined): string {
  const c = (command ?? "").trim();
  return /[\r\n]/.test(c) ? "" : c;
}
