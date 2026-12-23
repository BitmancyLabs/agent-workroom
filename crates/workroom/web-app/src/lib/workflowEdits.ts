// What each kind of change does to the lines of a workflow's file. Each function changes the list of lines it is given,
// and only the lines it is about. What the same change does to the page's model is in workflowModel.ts, under the same
// name; how lines are read is in workflowLines.ts.

import {
  entriesUnder, endUnder, FlowForm, indentOf, insertLines, isListItem, isQuiet, openEmptyMap, readSteps, removeEntry, replaceValue, scalar, spaces,
  splitKey, stepLines, unquote, withoutQuietEnd, type Entries, type Entry, type StepLines,
} from "./workflowLines";
import type { OpOf } from "./workflowModel";

// ------------------------------------------------------------------------------------------------------------
// The keys at the top of the file.

export const setTopKey = (lines: string[], o: OpOf<"top">) => setTop(lines, o.key, o.value);

const topLine = (lines: string[], key: string) => lines.findIndex((l) => l.startsWith(`${key}:`));

function setTop(lines: string[], key: string, value: string) {
  const line = topLine(lines, key);
  if (line < 0) { if (value !== "") addTop(lines, key, value); return; }
  const kv = splitKey(lines[line], 0);
  if (!kv) return;
  const entry = { key, line, end: endUnder(lines, line, 0, lines.length), kv };
  if (value === "" && key === "about") removeEntry(lines, entry);
  else replaceValue(lines, entry, scalar(value));
}

// A new key goes under `name`, or the first of the others that is there.
function addTop(lines: string[], key: string, value: string) {
  const above = ["name", "id", "schema"].map((k) => topLine(lines, k)).find((line) => line >= 0) ?? -1;
  insertLines(lines, above + 1, `${key}: ${scalar(value)}`);
}

function startIs(lines: string[], id: string): boolean {
  const line = topLine(lines, "start");
  return line >= 0 && unquote(splitKey(lines[line], 0)?.value ?? "") === id;
}

// ------------------------------------------------------------------------------------------------------------
// A step and its keys.

export function setStepKey(lines: string[], o: OpOf<"key">) {
  const step = stepLines(lines, o.step);
  const entry = step.keys.get(o.key);
  if (o.value === undefined || o.value === "") {
    // The key behind the step's dash stays: the dash would go with it.
    if (entry && entry.line !== step.start) removeEntry(lines, entry);
  } else if (entry) {
    replaceValue(lines, entry, scalar(o.value));
  } else {
    const above = step.keys.get("category") ?? step.keys.get("name") ?? step.keys.get("id");
    insertLines(lines, above ? above.end : step.start + 1, `${spaces(step.keyIndent)}${o.key}: ${scalar(o.value)}`);
  }
}

export function addStep(lines: string[], o: OpOf<"add">) {
  const steps = readSteps(lines);
  const written = (indent: number) => [`- id: ${scalar(o.step)}`, `  name: ${scalar(o.name)}`, `  category: ${o.category}`].map((l) => spaces(indent) + l);
  if (steps) {
    const blank = steps.items.length ? [""] : [];
    insertLines(lines, withoutQuietEnd(lines, steps.end, steps.line), ...blank, ...written(steps.seqIndent));
  } else {
    while (lines.length && lines[lines.length - 1] === "") lines.pop();
    lines.push("", "steps:", ...written(2), "");
  }
  if (!lines.some((l) => /^start:\s*\S/.test(l))) setTop(lines, "start", o.step);
}

// A step taken away, the arrows into it with it. A file that started there starts at its first step.
export function removeStep(lines: string[], o: OpOf<"remove">) {
  const { start, end } = stepLines(lines, o.step);
  const atGap = end >= lines.length || lines[end] === "" || indentOf(lines[end]) === 0;
  const from = start > 0 && lines[start - 1] === "" && atGap ? start - 1 : start; // one blank line of the two around it
  lines.splice(from, end - from);
  dropArrowsInto(lines, o.step);
  if (!startIs(lines, o.step)) return;
  const first = readSteps(lines)?.items[0]?.id;
  if (first) setTop(lines, "start", first);
}

// A step's id changed, and every place the file names it: `start`, outcomes, `on_cap`, `on_stall` and `move_to`. Only for
// a step the file has not been saved with (the editor asks `renamable`): a saved id is what tasks, the record and the
// layout name.
export function renameStep(lines: string[], o: OpOf<"rename-step">) {
  const to = scalar(o.to);
  replaceValue(lines, stepLines(lines, o.step).keys.get("id")!, to);
  for (const step of readSteps(lines)?.items ?? []) {
    for (const key of ["on_cap", "on_stall"]) {
      const entry = step.keys.get(key);
      if (entry && leadsTo(entry, o.step)) replaceValue(lines, entry, to);
    }
    renameOutcomeTargets(lines, step, o.step, to);
    renameMoves(lines, step, o.step, to);
  }
  if (startIs(lines, o.step)) setTop(lines, "start", o.to);
}

function renameOutcomeTargets(lines: string[], step: StepLines, id: string, to: string) {
  const outcomes = step.keys.get("outcomes");
  if (!outcomes) return;
  if (!outcomes.kv.value) {
    for (const entry of entriesUnder(lines, outcomes).list) if (leadsTo(entry, id)) replaceValue(lines, entry, to);
  } else if (new RegExp(`:\\s*${idPattern(id)}\\s*[,}]`).test(outcomes.kv.value)) throw outcomesOnOneLine();
}

function renameMoves(lines: string[], step: StepLines, id: string, to: string) {
  const onOneLine = new RegExp(`(\\{\\s*move_to:\\s*)${idPattern(id)}(\\s*\\})`, "g");
  const asItem = new RegExp(`^(\\s*-\\s*move_to:\\s*)${idPattern(id)}(\\s*(#.*)?)$`);
  for (let i = step.start; i < step.end; i++) lines[i] = lines[i].replace(onOneLine, `$1${to}$2`).replace(asItem, `$1${to}$2`);
}

// ------------------------------------------------------------------------------------------------------------
// The arrows into a step: outcomes, `on_cap`, `on_stall` and `move_to`.

const leadsTo = (e: Entry, id: string) => unquote(e.kv.value) === id;
const escaped = (s: string) => s.replace(/[.*+?^${}()|[\]\\-]/g, "\\$&");
const idPattern = (id: string) => `["']?${escaped(id)}["']?`; // a word in a line, in quotes or not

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

function dropMoveInto(lines: string[], step: StepLines, id: string): boolean {
  const onOneLine = new RegExp(`\\{\\s*move_to:\\s*${idPattern(id)}\\s*\\}\\s*,?\\s*`);
  const asItem = new RegExp(`^\\s*-\\s*move_to:\\s*${idPattern(id)}\\s*(#.*)?$`);
  for (let i = step.start; i < step.end; i++) {
    if (onOneLine.test(lines[i])) {
      lines[i] = lines[i].replace(onOneLine, "").replace(/,\s*\]/, "]");
      if (/^\s*-\s*$/.test(lines[i])) removeAction(lines, i); // `- {move_to: x}`: the item is gone
      return true;
    }
    if (asItem.test(lines[i])) { removeAction(lines, i); return true; }
  }
  return false;
}

// ------------------------------------------------------------------------------------------------------------
// A step's outcomes.

const outcomesOnOneLine = () => new FlowForm("outcomes written on one line are changed in the Text tab");

function outcomeEntries(lines: string[], outcomes: Entry): Entries {
  if (outcomes.kv.value && outcomes.kv.value !== "{}") throw outcomesOnOneLine();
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
  if (outcomes.kv.value === "{}") openEmptyMap(lines, outcomes);
  insertLines(lines, (list.at(-1) ?? outcomes).line + 1, written(indent >= 0 ? indent : step.keyIndent + 2));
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
  const line = lines[hit.line], at = hit.kv.keyAt;
  lines[hit.line] = line.slice(0, at) + scalar(o.to) + line.slice(line.indexOf(":", at));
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

function triggerEntries(lines: string[], on: Entry): Entries {
  if (on.kv.value === "{}") return { indent: -1, list: [] };
  if (on.kv.value) throw new FlowForm("triggers written on one line are changed in the Text tab");
  return entriesUnder(lines, on);
}

// `enter` first, as the docs write it; another trigger after the ones there.
function addTrigger(lines: string[], step: StepLines, triggers: Entries | undefined, written: string, first: boolean) {
  const on = step.keys.get("on");
  if (!on || !triggers) {
    const at = step.keys.get("outcomes")?.line ?? step.end;
    insertLines(lines, at, `${spaces(step.keyIndent)}on:`, `${spaces(step.keyIndent + 2)}${written}`);
    return;
  }
  if (on.kv.value === "{}") openEmptyMap(lines, on);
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
  const end = endOfList(lines, trigger.line, indent, limit);
  const items: number[] = [];
  for (let i = trigger.line + 1; i < end; i++) if (isListItem(lines[i]) && indentOf(lines[i]) <= indent + 2) items.push(i);
  const written = new RegExp(`^\\s*-\\s*${idPattern(o.action)}\\s*(#.*)?$`);
  const mine = items.find((i) => written.test(lines[i]));
  if (!o.on) { if (mine !== undefined) removeAction(lines, mine); return; }
  if (mine !== undefined) return;
  const last = items.at(-1);
  if (last === undefined) insertLines(lines, trigger.line + 1, `${spaces(indent + 2)}- ${o.action}`);
  else insertLines(lines, endUnder(lines, last, indentOf(lines[last]), end), `${spaces(indentOf(lines[last]))}- ${o.action}`);
}

// Where the list under a trigger ends. Its items are deeper than the trigger, or as deep and written as items (YAML
// takes both).
function endOfList(lines: string[], trigger: number, indent: number, limit: number): number {
  const inList = (line: string) => isQuiet(line) || indentOf(line) > indent || (indentOf(line) === indent && isListItem(line));
  let end = trigger + 1;
  while (end < limit && inList(lines[end])) end++;
  return end;
}

const TRIGGER_KEYS = ["on", "enter", "turn_end", "comment", "children_done", "unblocked"];

// The line of an action of a step's `on:` list taken away. A trigger left with no action would read as null, which the
// program refuses (on.turn_end must be a list), so it goes too, and `on:` when it was the last.
function removeAction(lines: string[], line: number) {
  let parent = parentOf(lines, line);
  lines.splice(line, 1);
  while (parent >= 0 && isEmptyTrigger(lines, parent)) {
    const above = parentOf(lines, parent);
    lines.splice(parent, 1);
    parent = above;
  }
}

function isEmptyTrigger(lines: string[], line: number): boolean {
  const kv = isListItem(lines[line]) ? null : splitKey(lines[line], indentOf(lines[line]));
  return !!kv && kv.value === "" && TRIGGER_KEYS.includes(kv.key) && !hasChildren(lines, line);
}

// The line a line is written under: the nearest above it that is less deep, or as deep and not an item when the line is
// an item (`turn_end:` then `- move_to: x` at the same depth is a list too). -1 when there is none.
function parentOf(lines: string[], line: number): number {
  for (let above = line - 1; above >= 0; above--) if (!isQuiet(lines[above]) && isUnder(lines[line], lines[above])) return above;
  return -1;
}

function hasChildren(lines: string[], line: number): boolean {
  const next = lines.slice(line + 1).find((l) => !isQuiet(l));
  return next !== undefined && (indentOf(next) > indentOf(lines[line]) || (indentOf(next) === indentOf(lines[line]) && isListItem(next)));
}

const isUnder = (line: string, above: string) =>
  indentOf(above) < indentOf(line) || (indentOf(above) === indentOf(line) && isListItem(line) && !isListItem(above));
