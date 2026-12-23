// How the lines of a workflow's file are read, and the steps every change to them shares: a key's value replaced, a key
// taken away with what is under it. What each change does with them is in workflowEdits.ts.
//
// The block form the docs write is read (`steps:` then `- id: ...`, `outcomes:` then `word: step`), nothing else.

// A change refused: the lines it is about are written in a form it does not change. Its words say where to change them.
export class FlowForm extends Error {}

// ------------------------------------------------------------------------------------------------------------
// One line.

export const indentOf = (line: string) => line.length - line.trimStart().length;
export const isQuiet = (line: string) => /^\s*(#.*)?$/.test(line); // blank, or only a comment
export const isListItem = (line: string) => /^\s*-(\s|$)/.test(line); // `- ...`, where a key may start with a dash too
export const spaces = (n: number) => " ".repeat(n);

// "key: value  # comment" split so the value can be replaced and the rest kept: `tail` is all that follows the value.
export type KeyValue = { key: string; keyAt: number; valueAt: number; value: string; tail: string };

export function splitKey(line: string, from: number): KeyValue | null {
  const m = /^("(?:[^"\\]|\\.)*"|'[^']*'|[^\s:#'"{[\]},-][^:#]*?|-[^\s:#][^:#]*?):(\s+|$)/.exec(line.slice(from));
  if (!m) return null;
  const valueAt = from + m[0].length;
  const rest = line.slice(valueAt);
  const value = rest.slice(0, commentAt(rest)).trimEnd();
  return { key: unquote(m[1].trim()), keyAt: from, valueAt, value, tail: rest.slice(value.length) };
}

// Where the comment after a value starts: a `#` outside quotes, first or after a space. The line's end when it has none.
function commentAt(rest: string): number {
  let quote = "";
  for (let i = 0; i < rest.length; i++) {
    const c = rest[i];
    if (quote) { if (c === quote && !(quote === '"' && rest[i - 1] === "\\")) quote = ""; }
    else if (c === '"' || c === "'") quote = c;
    else if (c === "#" && (i === 0 || /\s/.test(rest[i - 1]))) return i;
  }
  return rest.length;
}

export function unquote(value: string): string {
  if (value.startsWith('"')) { try { return JSON.parse(value); } catch { return value.slice(1, -1); } }
  if (value.startsWith("'")) return value.slice(1, -1).replace(/''/g, "'");
  return value;
}

// A value written so YAML 1.2 reads it back as the same text.
export function scalar(value: string | number | boolean): string {
  if (typeof value !== "string") return String(value);
  const plain = /^[A-Za-z_./][\w ./()+'-]*$/.test(value) && !/\s$/.test(value) && !/^(true|false|null|~)$/i.test(value);
  return plain ? value : JSON.stringify(value);
}

// ------------------------------------------------------------------------------------------------------------
// The keys of a file, each with its lines. Line numbers hold until lines are added or taken away: read again after.

// A key's lines go from `line` up to `end`, which is not one of them.
export type Entry = { key: string; line: number; end: number; kv: KeyValue };
export type StepLines = { start: number; end: number; keyIndent: number; id: string; keys: Map<string, Entry> };
type StepsBlock = { line: number; end: number; seqIndent: number; items: StepLines[] };

// `end` moved back over the blank lines and comments before it, but never to the line `first` or above it.
export function withoutQuietEnd(lines: string[], end: number, first: number): number {
  while (end > first + 1 && isQuiet(lines[end - 1])) end--;
  return end;
}

// Where the lines under a key at `indent` end, the key being on `line`: at the next line that is not deeper.
export function endUnder(lines: string[], line: number, indent: number, limit: number): number {
  let end = line + 1;
  while (end < limit && (isQuiet(lines[end]) || indentOf(lines[end]) > indent)) end++;
  return withoutQuietEnd(lines, end, line);
}

// The file's `steps:` list; null when it has none, or has it on one line.
export function readSteps(lines: string[]): StepsBlock | null {
  const line = lines.findIndex((l) => /^steps:\s*(#.*)?$/.test(l));
  if (line < 0) return null;
  let end = line + 1;
  while (end < lines.length && (isQuiet(lines[end]) || indentOf(lines[end]) > 0 || /^-/.test(lines[end]))) end++;
  const first = lines.slice(line + 1, end).find((l) => !isQuiet(l));
  const seqIndent = first && isListItem(first) ? indentOf(first) : 2;
  const starts: number[] = [];
  for (let i = line + 1; i < end; i++) if (isListItem(lines[i]) && indentOf(lines[i]) === seqIndent) starts.push(i);
  const items = starts.map((start, n) => readStep(lines, start, withoutQuietEnd(lines, starts[n + 1] ?? end, start), seqIndent));
  return { line, end, seqIndent, items };
}

function readStep(lines: string[], start: number, end: number, seqIndent: number): StepLines {
  const dash = /^\s*-\s+/.exec(lines[start]);
  const keyIndent = dash ? dash[0].length : seqIndent + 2;
  const keys = new Map<string, Entry>();
  for (let i = start; i < end; i++) {
    // The first key is behind the dash; the others start where it does.
    if (i > start && (isQuiet(lines[i]) || indentOf(lines[i]) !== keyIndent)) continue;
    const kv = splitKey(lines[i], keyIndent);
    if (kv) keys.set(kv.key, { key: kv.key, line: i, end: endUnder(lines, i, keyIndent, end), kv });
  }
  return { start, end, keyIndent, id: unquote(keys.get("id")?.kv.value ?? ""), keys };
}

export function stepLines(lines: string[], id: string): StepLines {
  const step = readSteps(lines)?.items.find((s) => s.id === id);
  if (!step) throw new FlowForm(`the step ${id} is not written in the form this view changes`);
  return step;
}

// The entries of the block map under a key (`outcomes:` then `word: step`), each as its one line, and how deep they are
// (-1 when nothing is under it).
export type Entries = { indent: number; list: Entry[] };

export function entriesUnder(lines: string[], parent: Entry): Entries {
  const list: Entry[] = [];
  let indent = -1;
  for (let i = parent.line + 1; i < parent.end; i++) {
    if (isQuiet(lines[i])) continue;
    if (indent < 0) indent = indentOf(lines[i]);
    if (indentOf(lines[i]) !== indent) continue;
    const kv = splitKey(lines[i], indent);
    if (kv) list.push({ key: kv.key, line: i, end: i + 1, kv });
  }
  return { indent, list };
}

// ------------------------------------------------------------------------------------------------------------
// The changes made to an entry, whatever it is.

export const insertLines = (lines: string[], at: number, ...added: string[]) => { lines.splice(at, 0, ...added); };
export const removeEntry = (lines: string[], e: Entry) => { lines.splice(e.line, e.end - e.line); };

// The value of a key replaced, its comment kept. A key written with no value but a comment (`agent:  # later`) gets a
// space between the new value and the comment: `reviewer# later` would be read as one value.
export function replaceValue(lines: string[], e: Entry, value: string) {
  const line = lines[e.line];
  const before = e.kv.valueAt === line.length && !line.endsWith(" ") ? " " : "";
  const after = e.kv.tail && !/^\s/.test(e.kv.tail) ? " " : "";
  lines.splice(e.line, e.end - e.line, line.slice(0, e.kv.valueAt) + before + value + after + e.kv.tail);
}

// `key: {}` made `key:`, its comment kept, so that entries can be written under it.
export function openEmptyMap(lines: string[], e: Entry) {
  lines[e.line] = lines[e.line].slice(0, e.kv.valueAt).trimEnd() + e.kv.tail.replace(/^\s*$/, "");
}
