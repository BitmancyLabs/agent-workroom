// What each kind of change does to the lines of a workflow's file. Each function changes the list of lines it is given,
// and only the lines it is about. What the same change does to the page's model is in workflowModel.ts, under the same
// name; how lines are read is in workflowLines.ts.

import {
  entriesUnder, endUnder, FlowForm, indentOf, insertLines, isEmptyForm, isListItem, isQuiet, isText, keyColumn, openEmpty, readSteps, refuseValueBelow,
  removeEntry, removeLines, replaceValue, scalar, spaces, splitKey, stepLines, stepsOnOneLine, topLine, unquote, withDeeperNotes, withoutQuietEnd,
  withoutQuotes, type Entries, type Entry, type StepLines,
} from "./workflowLines";
import { RUN_AGAIN, type OpOf } from "./workflowModel";

// ------------------------------------------------------------------------------------------------------------
// The keys at the top of the file.

export const setTopKey = (lines: string[], o: OpOf<"top">) => setTop(lines, o.key, o.value);

// The keys a file may leave out: emptied, they go.
const MAY_GO = ["about", "workspace", "start", "stop_new_when_waiting"];

function setTop(lines: string[], key: string, value: string | number) {
  const line = topLine(lines, key);
  if (line < 0) { if (value !== "") addTop(lines, key, value); return; }
  const kv = splitKey(lines[line], 0);
  if (!kv) return;
  const entry = { key, line, end: endUnder(lines, line, 0, lines.length), kv };
  if (value === "" && MAY_GO.includes(key)) removeEntry(lines, entry);
  else replaceValue(lines, entry, scalar(value));
}

// A new key goes under `name`, or the first of the others that is there.
function addTop(lines: string[], key: string, value: string | number) {
  const above = ["name", "id", "schema"].map((k) => topLine(lines, k)).find((line) => line >= 0);
  insertLines(lines, above === undefined ? 0 : endUnder(lines, above, 0, lines.length), `${key}: ${scalar(value)}`);
}

function startOf(lines: string[]): string {
  const line = topLine(lines, "start");
  if (line < 0) return "";
  const kv = splitKey(lines[line], 0)!;
  refuseValueBelow(lines, { key: "start", line, end: endUnder(lines, line, 0, lines.length), kv });
  return unquote(kv.value);
}

// ------------------------------------------------------------------------------------------------------------
// A step and its keys.

export function setStepKey(lines: string[], o: OpOf<"key">) {
  const step = stepLines(lines, o.step);
  const entry = step.keys.get(o.key);
  const written = Array.isArray(o.value) ? `[${o.value.map(scalar).join(", ")}]` : scalar(o.value ?? "");
  if (o.value === undefined || o.value === "") {
    if (entry) removeEntry(lines, entry);
  } else if (entry) {
    replaceValue(lines, entry, written);
  } else {
    const above = step.keys.get("category") ?? step.keys.get("name") ?? step.keys.get("id");
    insertLines(lines, above ? above.end : step.start + 1, `${spaces(step.keyIndent)}${o.key}: ${written}`);
  }
}

export function addStep(lines: string[], o: OpOf<"add">) {
  openSteps(lines);
  const steps = readSteps(lines);
  const written = (indent: number) => [`- id: ${scalar(o.step)}`, `  name: ${scalar(o.name)}`, `  category: ${o.category}`].map((l) => spaces(indent) + l);
  if (steps) {
    const blank = steps.items.length ? [""] : [];
    insertLines(lines, withoutQuietEnd(lines, steps.end, steps.line), ...blank, ...written(steps.seqIndent));
  } else {
    while (lines.length && lines[lines.length - 1] === "") lines.pop();
    lines.push("", "steps:", ...written(2), "");
  }
  if (!startOf(lines)) setTop(lines, "start", o.step);
}

// `steps: []` made `steps:`, so that a step can be written under it.
function openSteps(lines: string[]) {
  const line = topLine(lines, "steps");
  const kv = line < 0 ? null : splitKey(lines[line], 0);
  if (!kv?.value) return;
  if (!isEmptyForm(kv.value)) throw stepsOnOneLine();
  openEmpty(lines, { key: kv.key, line, end: line + 1, kv });
}

// A step taken away, the arrows into it with it. A file that started there starts at its first step, if one is left.
export function removeStep(lines: string[], o: OpOf<"remove">) {
  const step = stepLines(lines, o.step), { start } = step;
  const end = withDeeperNotes(lines, step.end, step.keyIndent);
  const atGap = end >= lines.length || lines[end] === "" || indentOf(lines[end]) === 0;
  const from = start > 0 && lines[start - 1] === "" && atGap ? start - 1 : start; // one blank line of the two around it
  lines.splice(from, end - from);
  refuseArrowsOnOneLine(lines, o.step);
  dropArrowsInto(lines, o.step);
  if (startOf(lines) !== o.step) return;
  const first = readSteps(lines)?.items[0];
  if (first && !first.id) throw stepsOnOneLine();
  setTop(lines, "start", first?.id ?? "");
}

// A step's id changed, and every place the file names it: `start`, outcomes, `on_cap`, `on_stall` and `move_to`. Only for
// a step the file has not been saved with (the editor asks `renamable`): a saved id is what tasks, the record and the
// layout name.
export function renameStep(lines: string[], o: OpOf<"rename-step">) {
  const to = scalar(o.to);
  refuseArrowsOnOneLine(lines, o.step);
  replaceValue(lines, stepLines(lines, o.step).keys.get("id")!, to);
  for (const step of readSteps(lines)?.items ?? []) {
    for (const key of ["on_cap", "on_stall"]) {
      const entry = step.keys.get(key);
      if (entry && leadsTo(entry, o.step)) replaceValue(lines, entry, to);
    }
    renameOutcomeTargets(lines, step, o.step, to);
    renameMoves(lines, step, o.step, to);
  }
  if (startOf(lines) === o.step) setTop(lines, "start", o.to);
}

function renameOutcomeTargets(lines: string[], step: StepLines, id: string, to: string) {
  const outcomes = step.keys.get("outcomes");
  if (!outcomes || outcomes.kv.value) return;
  for (const entry of entriesUnder(lines, outcomes).list) if (leadsTo(entry, id)) replaceValue(lines, entry, to);
}

function renameMoves(lines: string[], step: StepLines, id: string, to: string) {
  for (const line of actionLines(lines, step)) {
    for (const move of movesOn(lines[line]).filter((m) => m.to === id).reverse()) lines[line] = lines[line].slice(0, move.toAt) + to + lines[line].slice(move.toEnd);
  }
}

// ------------------------------------------------------------------------------------------------------------
// The arrows into a step: outcomes, `on_cap`, `on_stall` and `move_to`.

const leadsTo = (e: Entry, id: string) => unquote(e.kv.value) === id;
const escaped = (s: string) => s.replace(/[.*+?^${}()|[\]\\-]/g, "\\$&");
// A word in a line, in quotes or not.
const idPattern = (id: string) => `(?:${[id, JSON.stringify(id), `'${id.replace(/'/g, "''")}'`].map(escaped).join("|")})`;

// The lines of a step's `on:`, but for comments and the lines of a text.
function actionLines(lines: string[], step: StepLines): number[] {
  const on = step.keys.get("on"), found: number[] = [];
  for (let i = on?.line ?? 0; i < (on?.end ?? 0); i++) if (!isQuiet(lines[i]) && !isText(lines[i])) found.push(i);
  return found;
}

// The moves a line of actions writes, `- move_to: b` or one or more `{move_to: b}`: where each stands (from `at` up to
// `end`), and in it the step it leads to. What a text in quotes says (`run_command: "echo {move_to: b}"`) is none.
type Move = { at: number; end: number; toAt: number; toEnd: number; to: string };

function movesOn(line: string): Move[] {
  const move = (at: number, end: number, toAt: number, toEnd: number) => ({ at, end, toAt, toEnd, to: unquote(line.slice(toAt, toEnd)) });
  const kv = isListItem(line) ? splitKey(line, keyColumn(line)) : null;
  if (kv?.key === "move_to" && kv.value) return [move(kv.keyAt, line.length, kv.valueAt, kv.valueAt + kv.value.length)];
  return [...withoutQuotes(line, true).matchAll(/(\{\s*)([^{}[\],:\s]+)(\s*:\s*)([^{}[\],]*?)\s*\}/g)].flatMap((m) => {
    const keyAt = m.index + m[1].length, keyEnd = keyAt + m[2].length, toAt = keyEnd + m[3].length;
    return unquote(line.slice(keyAt, keyEnd)) === "move_to" ? [move(m.index, m.index + m[0].length, toAt, toAt + m[4].length)] : [];
  });
}

// An arrow into the step that is written on one line (`outcomes: {ok: b}`, a whole step in `{...}`) is not one these
// changes reach: the file would go on naming the step. So it is with a `move_to` over several lines, wherever it leads.
function refuseArrowsOnOneLine(lines: string[], id: string) {
  const arrow = new RegExp(`:\\s*${idPattern(id)}\\s*[,}]`);
  const hasArrow = (from: number, end: number) => arrow.test(lines.slice(from, end).filter((l) => !isText(l)).join(" "));
  for (const step of readSteps(lines)?.items ?? []) {
    const outcomes = step.keys.get("outcomes");
    if (outcomes?.kv.value && hasArrow(outcomes.line, outcomes.end)) throw outcomesOnOneLine();
    if (!step.keys.size && hasArrow(step.start, step.end)) throw stepsOnOneLine();
    for (const line of actionLines(lines, step)) {
      const named = withoutQuotes(lines[line], true).match(/\bmove_to\s*:/g)?.length ?? 0;
      if (named > movesOn(lines[line]).length) throw new FlowForm("a move_to written over several lines is changed in the Text tab");
    }
  }
}

// Each arrow taken away moves the lines under it, so the steps are read again for the next.
function dropArrowsInto(lines: string[], id: string) {
  for (let n = 0; n < 500 && dropOneArrowInto(lines, id); n++);
}

// Each of these takes one arrow away and says so; false when it found none.
const dropOneArrowInto = (lines: string[], id: string): boolean =>
  (readSteps(lines)?.items ?? []).some((step) => dropCapInto(lines, step, id) || dropStallInto(lines, step, id) || dropOutcomeInto(lines, step, id) || dropMoveInto(lines, step, id));

function dropCapInto(lines: string[], step: StepLines, id: string): boolean {
  const cap = step.keys.get("on_cap");
  if (!cap || !leadsTo(cap, id)) return false;
  removeEntry(lines, cap);
  return true;
}

// stall_after goes with on_stall: the two keys go together. The later one first, so the earlier stays where it is.
function dropStallInto(lines: string[], step: StepLines, id: string): boolean {
  const stall = step.keys.get("on_stall"), after = step.keys.get("stall_after");
  if (!stall || !leadsTo(stall, id)) return false;
  const both = after ? [stall, after] : [stall];
  for (const entry of both.sort((a, b) => b.line - a.line)) removeEntry(lines, entry);
  return true;
}

function dropOutcomeInto(lines: string[], step: StepLines, id: string): boolean {
  const outcomes = step.keys.get("outcomes");
  if (!outcomes || outcomes.kv.value) return false;
  const entries = entriesUnder(lines, outcomes);
  const hit = entries.list.find((e) => leadsTo(e, id));
  if (!hit) return false;
  removeOutcome(lines, outcomes, entries, hit);
  return true;
}

// A line left blank with nothing else between the `[` and the `]` of a list written over several lines.
function isAloneInList(lines: string[], i: number): boolean {
  const above = lines.slice(0, i).reverse().find((l) => !isQuiet(l)) ?? "", below = lines.slice(i + 1).find((l) => !isQuiet(l)) ?? "";
  return !lines[i].trim() && /\[\s*$/.test(withoutQuotes(above, true)) && /^\s*\]/.test(below);
}

function dropMoveInto(lines: string[], step: StepLines, id: string): boolean {
  for (const i of actionLines(lines, step)) {
    const move = movesOn(lines[i]).find((m) => m.to === id);
    if (!move) continue;
    const before = lines[i].slice(0, move.at), after = lines[i].slice(move.end).replace(/^\s*,?\s*/, "");
    lines[i] = (after.startsWith("]") ? before.replace(/,\s*$/, "") : before) + after;
    // An item (`- move_to: x`), or the only action of a trigger: the line has nothing left to say.
    if (/^\s*-\s*(#.*)?$/.test(lines[i]) || isEmptyForm(splitKey(lines[i], keyColumn(lines[i]))?.value ?? "")) removeAction(lines, i);
    else if (/\[\s*\]/.test(withoutQuotes(lines[i], true)) || isAloneInList(lines, i)) throw triggersOnOneLine();
    return true;
  }
  return false;
}

// ------------------------------------------------------------------------------------------------------------
// A step's outcomes.

const outcomesOnOneLine = () => new FlowForm("outcomes written on one line are changed in the Text tab");

function outcomeEntries(lines: string[], outcomes: Entry): Entries {
  if (outcomes.kv.value && !isEmptyForm(outcomes.kv.value)) throw outcomesOnOneLine();
  return entriesUnder(lines, outcomes);
}

// `outcomes:` goes with its last word.
const removeOutcome = (lines: string[], outcomes: Entry, entries: Entries, hit: Entry) => removeEntry(lines, entries.list.length === 1 ? outcomes : hit);

export function setOutcome(lines: string[], o: OpOf<"outcome">) {
  const step = stepLines(lines, o.step);
  const outcomes = step.keys.get("outcomes");
  const written = (indent: number) => `${spaces(indent)}${scalar(o.word)}: ${scalar(o.to)}`;
  if (!outcomes) { insertLines(lines, step.end, `${spaces(step.keyIndent)}outcomes:`, written(step.keyIndent + 2)); return; }
  const { indent, list } = outcomeEntries(lines, outcomes);
  const hit = list.find((e) => e.key === o.word);
  if (hit) { replaceValue(lines, hit, scalar(o.to)); return; }
  if (outcomes.kv.value) openEmpty(lines, outcomes);
  insertLines(lines, list.at(-1)?.end ?? outcomes.line + 1, written(indent >= 0 ? indent : step.keyIndent + 2));
}

export function dropOutcome(lines: string[], o: OpOf<"drop-outcome">) {
  const outcomes = stepLines(lines, o.step).keys.get("outcomes");
  if (!outcomes) return;
  const entries = outcomeEntries(lines, outcomes);
  const hit = entries.list.find((e) => e.key === o.word);
  if (hit) removeOutcome(lines, outcomes, entries, hit);
}

export function renameOutcome(lines: string[], o: OpOf<"rename-outcome">) {
  const outcomes = stepLines(lines, o.step).keys.get("outcomes");
  const hit = outcomes && outcomeEntries(lines, outcomes).list.find((e) => e.key === o.word);
  if (!hit) return;
  const line = lines[hit.line];
  lines[hit.line] = line.slice(0, hit.kv.keyAt) + scalar(o.to) + line.slice(hit.kv.colonAt);
}

// ------------------------------------------------------------------------------------------------------------
// A step's actions, under `on:` and a trigger.

// One of a step's actions (`start_agent` on enter, `use_outcome` on turn_end) written or taken away. A list in block
// form (`- start_agent`) or on one line (`[start_agent]`) is changed where it is; a trigger left with no action goes,
// and `on:` with its last trigger. A step with no `on:` gets one, above its outcomes, in the form the docs write.
export function setAction(lines: string[], o: OpOf<"action">) {
  const step = stepLines(lines, o.step);
  const on = step.keys.get("on");
  const triggers = on && triggerEntries(lines, on);
  const trigger = triggers?.list.find((e) => e.key === o.trigger);
  if (on && trigger) {
    if (trigger.kv.value.startsWith("[")) setActionOnOneLine(lines, trigger, o);
    else if (trigger.kv.value) throw actionsInTextTab(o.trigger);
    else setActionInBlock(lines, trigger, triggers!.indent, on.end, o);
  } else if (o.on) addTrigger(lines, step, triggers, `${o.trigger}: [${o.action}]`, o.trigger === "enter");
}

const actionsInTextTab = (trigger: string) => new FlowForm(`the actions of ${trigger} are changed in the Text tab`);

const triggersOnOneLine = () => new FlowForm("triggers written on one line are changed in the Text tab");

function triggerEntries(lines: string[], on: Entry): Entries {
  if (isEmptyForm(on.kv.value)) return { indent: -1, list: [] };
  if (on.kv.value) throw triggersOnOneLine();
  return entriesUnder(lines, on);
}

// `enter` first, as the docs write it; another trigger after the ones there.
function addTrigger(lines: string[], step: StepLines, triggers: Entries | undefined, written: string, first: boolean) {
  const on = step.keys.get("on");
  if (!on || !triggers) {
    const outcomes = step.keys.get("outcomes");
    const at = outcomes && outcomes.line > step.start ? outcomes.line : step.end; // never above the step's dash
    insertLines(lines, at, `${spaces(step.keyIndent)}on:`, `${spaces(step.keyIndent + 2)}${written}`);
    return;
  }
  if (on.kv.value) openEmpty(lines, on);
  const { indent, list } = triggers;
  const last = list.at(-1);
  const at = !last ? on.line + 1 : first ? list[0].line : endUnder(lines, last.line, indent, on.end);
  insertLines(lines, at, `${spaces(indent >= 0 ? indent : step.keyIndent + 2)}${written}`);
}

// `enter: [start_agent, ...]`
function setActionOnOneLine(lines: string[], trigger: Entry, o: OpOf<"action">) {
  const value = trigger.kv.value, inside = value.slice(1, -1);
  if (!value.endsWith("]") || /[{}[\]]/.test(inside)) throw actionsInTextTab(o.trigger);
  const actions = inside.split(",").map((a) => a.trim()).filter(Boolean);
  if (o.on === actions.some((a) => unquote(a) === o.action)) return;
  const next = o.on ? [...actions, o.action] : actions.filter((a) => unquote(a) !== o.action);
  if (next.length) replaceValue(lines, trigger, `[${next.join(", ")}]`);
  else removeAction(lines, trigger.line); // it had only this one: the trigger's line goes as an action's does
}

// `enter:` then `- start_agent`, one a line.
function setActionInBlock(lines: string[], trigger: Entry, indent: number, limit: number, o: OpOf<"action">) {
  const end = endUnder(lines, trigger.line, indent, limit), items = itemsOf(lines, trigger.line, end);
  const written = new RegExp(`^\\s*-\\s*${idPattern(o.action)}\\s*(#.*)?$`);
  const mine = items.filter((i) => written.test(lines[i]));
  if (!o.on) { for (const line of mine.reverse()) removeAction(lines, line); return; } // from the last up: the others keep their numbers
  if (mine.length) return;
  const last = items.at(-1);
  if (last === undefined) insertLines(lines, trigger.line + 1, `${spaces(indent + 2)}- ${o.action}`);
  else insertLines(lines, endUnder(lines, last, indentOf(lines[last]), end), `${spaces(indentOf(lines[last]))}- ${o.action}`);
}

// The lines the items of a list in block form start on, the list being under `line` and up to `end`.
function itemsOf(lines: string[], line: number, end: number): number[] {
  const items: number[] = [];
  for (let i = line + 1; i < end; i++) if (isListItem(lines[i]) && (!items.length || indentOf(lines[i]) === indentOf(lines[items[0]]))) items.push(i);
  return items;
}

// Whether a command of a step may run again after a restart that cut it: written into its own action, or taken out. The
// list is in block form; the action's own map is under it or on its line (`- run_command: { run: [...] }`).
export function setAgain(lines: string[], o: OpOf<"again">) {
  const on = stepLines(lines, o.step).keys.get("on"), triggers = on && triggerEntries(lines, on);
  const trigger = triggers?.list.find((e) => e.key === o.trigger);
  if (!trigger || trigger.kv.value) throw actionsInTextTab(o.trigger);
  const end = endUnder(lines, trigger.line, triggers!.indent, on!.end);
  const line = itemsOf(lines, trigger.line, end)[o.at] ?? -1;
  const kv = line < 0 ? null : splitKey(lines[line], keyColumn(lines[line]));
  if (!kv || kv.key !== "run_command") throw actionsInTextTab(o.trigger);
  const command: Entry = { key: kv.key, line, end: endUnder(lines, line, kv.keyAt, end), kv };
  if (kv.value) { againOnOneLine(lines, command, o); return; }
  const { indent, list } = entriesUnder(lines, command), had = list.find((e) => e.key === RUN_AGAIN);
  if (!list.length) throw actionsInTextTab(o.trigger);
  if (had && o.on) replaceValue(lines, had, "true");
  else if (had) removeEntry(lines, had);
  else if (o.on) insertLines(lines, list.at(-1)!.end, `${spaces(indent)}${RUN_AGAIN}: true`);
}

// `run_command: { run: [...], timeout: 600 }`: its keys stand between the commas that are in no bracket of their own.
function againOnOneLine(lines: string[], command: Entry, o: OpOf<"again">) {
  const { value } = command.kv, bare = withoutQuotes(value, true);
  if (!/^\{.*\S.*\}$/.test(bare) || command.end !== command.line + 1) throw actionsInTextTab(o.trigger);
  const cuts = [0];
  let depth = 0;
  for (let i = 0; i < bare.length; i++) {
    if ("[{".includes(bare[i])) depth++;
    else if ("]}".includes(bare[i])) depth--;
    else if (bare[i] === "," && depth === 1) cuts.push(i);
  }
  cuts.push(bare.length - 1);
  const parts = cuts.slice(1).map((end, n) => value.slice(cuts[n] + 1, end));
  const mine = (part: string) => splitKey(part.trim(), 0)?.key === RUN_AGAIN;
  const room = /\s$/.test(parts.at(-1)!) ? " " : "", kept = parts.filter((p) => p.trim() && !mine(p)).map((p) => p.trimEnd());
  if (!o.on && !parts.some(mine)) return;
  if (o.on) kept.push(` ${RUN_AGAIN}: true`);
  replaceValue(lines, command, `{${kept.join(",")}${room}}`);
}

const TRIGGER_KEYS = ["on", "enter", "turn_end", "comment", "children_done", "unblocked"];

// The line of an action of a step's `on:` list taken away. A trigger left with no action would read as null, which the
// program refuses (on.turn_end must be a list), so it goes too, and `on:` when it was the last.
function removeAction(lines: string[], line: number) {
  let parent = parentOf(lines, line);
  removeLines(lines, line, line + 1);
  while (parent >= 0 && isEmptyTrigger(lines, parent)) {
    const above = parentOf(lines, parent);
    removeLines(lines, parent, parent + 1);
    parent = above;
  }
}

function isEmptyTrigger(lines: string[], line: number): boolean {
  const kv = splitKey(lines[line], keyColumn(lines[line]));
  return !!kv && kv.value === "" && TRIGGER_KEYS.includes(kv.key) && !hasChildren(lines, line);
}

// The line a line is written under: the nearest above it that is less deep, or as deep and not an item when the line is
// an item (`turn_end:` then `- move_to: x` at the same depth is a list too). -1 when there is none.
function parentOf(lines: string[], line: number): number {
  for (let above = line - 1; above >= 0; above--) if (!isQuiet(lines[above]) && isUnder(lines[line], lines[above])) return above;
  return -1;
}

function hasChildren(lines: string[], line: number): boolean {
  const next = lines.slice(line + 1).find((l) => !isQuiet(l)), column = keyColumn(lines[line]);
  return next !== undefined && (indentOf(next) > column || (indentOf(next) === column && isListItem(next)));
}

const isUnder = (line: string, above: string) =>
  indentOf(above) < indentOf(line) || (indentOf(above) === indentOf(line) && isListItem(line) && !isListItem(above));
