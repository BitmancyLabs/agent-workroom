// How the lines of a workflow's file are read, and the steps every change to them shares: a key's value replaced, a key
// taken away with what is under it. What each change does with them is in workflowEdits.ts.
//
// The block form the docs write is read (`steps:` then `- id: ...`, `outcomes:` then `word: step`), nothing else.

// ------------------------------------------------------------------------------------------------------------
// The file as lines, and back.

// A line of a text that goes over several lines (`prompt: |`) is the person's words, whatever it looks like: a `#` starts
// no comment there and a `-` no list item. While a file is changed, such a line has this mark before its first word, so
// that nothing below takes it for anything else. No YAML file may hold the character itself.
const MARK = "\0";
export const isText = (line: string) => line.trimStart().startsWith(MARK);

export type FileLines = { mark: string; lines: string[]; lineEnd: string };

// A file whose lines all end as Windows ends them keeps that, for the lines written into it too; and so it keeps the
// mark that some editors put before the first word (U+FEFF).
export function readFile(text: string): FileLines {
  const mark = text.startsWith("\uFEFF") ? "\uFEFF" : "";
  const lineEnd = text.includes("\r\n") && !/(^|[^\r])\n/.test(text) ? "\r\n" : "\n";
  const lines = text.slice(mark.length).split(lineEnd);
  markTexts(lines);
  return { mark, lines, lineEnd };
}

export const writeFile = ({ mark, lines, lineEnd }: FileLines): string => mark + lines.join(lineEnd).replaceAll(MARK, "");

function markTexts(lines: string[]) {
  let end = 0;
  for (let i = 0; i < lines.length; i++) {
    if (i < end) lines[i] = lines[i].replace(/\S/, (first) => MARK + first);
    else if (!isQuiet(lines[i])) end = endOfText(lines, i);
  }
}

// Where the text that starts on a line ends; the next line when none goes on after it.
function endOfText(lines: string[], line: number): number {
  const column = keyColumn(lines[line]), kv = splitKey(lines[line], column);
  const value = kv ? kv.value : lines[line].slice(column);
  if (/^[|>]/.test(value)) return endOfBlock(lines, line, value, kv ? column : lines[line].lastIndexOf("-", column));
  if (/^["']/.test(value) && closingQuote(value, 0) < 0) {
    const last = lines.findIndex((l, i) => i > line && closingQuote(value[0] + l, 0) >= 0);
    if (last >= 0) return last + 1;
  }
  return line + 1;
}

// The lines of a text under `prompt: |` are as deep as its first one, or as the number after the `|` says.
function endOfBlock(lines: string[], line: number, value: string, parent: number): number {
  const first = lines.slice(line + 1).find((l) => l.trim() !== "") ?? "";
  const said = /\d/.exec(value)?.[0];
  const depth = said ? parent + Number(said) : indentOf(first);
  let end = line + 1;
  while (depth > parent && end < lines.length && (lines[end].trim() === "" || indentOf(lines[end]) >= depth)) end++;
  return end;
}

// A change refused: the lines it is about are written in a form it does not change. Its words say where to change them.
export class FlowForm extends Error {}

// ------------------------------------------------------------------------------------------------------------
// One line.

export const indentOf = (line: string) => line.length - line.trimStart().length;
export const isQuiet = (line: string) => /^\s*(#.*)?$/.test(line); // blank, or only a comment
// The column of a line's key: behind the dash when it is the first of a list item.
export const keyColumn = (line: string) => /^\s*(-\s+)*/.exec(line)![0].length;
export const isListItem = (line: string) => /^\s*-(\s|$)/.test(line); // `- ...`, where a key may start with a dash too
export const spaces = (n: number) => " ".repeat(n);

// "key: value  # comment" split so the value can be replaced and the rest kept: `tail` is all that follows the value. A
// key ends at the first colon with a space, or nothing, after it (`a:b: x` has the key `a:b`).
export type KeyValue = { key: string; keyAt: number; colonAt: number; valueAt: number; value: string; tail: string };

export function splitKey(line: string, from: number): KeyValue | null {
  const m = /^("(?:[^"\\]|\\.)*"|'(?:[^']|'')*'|(?:[^\s:#'"{[\]},-]|-(?=\S))(?:[^:#]|:(?=\S)|(?<=\S)#)*?):(\s+|$)/.exec(line.slice(from));
  if (!m) return null;
  const valueAt = from + m[0].length;
  const rest = line.slice(valueAt);
  const value = rest.slice(0, withoutQuotes(rest).length).trimEnd();
  return { key: unquote(m[1].trim()), keyAt: from, colonAt: from + m[1].length, valueAt, value, tail: rest.slice(value.length) };
}

// What a line says outside quotes, up to its comment (a `#` first or after a space): each character in quotes is made a
// `_`, so that places stay the same. A quote is one only where a value starts: `It's here` has none.
export function withoutQuotes(text: string, inFlow = /^[[{]/.test(text)): string {
  const valueStarts = inFlow ? /(^|[[{,:]|^\s*-)\s*$/ : /^$/;
  let bare = "";
  for (let i = 0; i < text.length; i++) {
    if (text[i] === "#" && (i === 0 || /\s/.test(text[i - 1]))) break;
    if (/["']/.test(text[i]) && valueStarts.test(bare)) {
      const close = closingQuote(text, i), last = close < 0 ? text.length - 1 : close;
      bare += "_".repeat(last + 1 - i);
      i = last;
    } else bare += text[i];
  }
  return bare;
}

// Where the quote that opens at `open` closes; -1 when it does not. `''` is an apostrophe of the text, `\"` a quote.
function closingQuote(text: string, open: number): number {
  const quote = text[open];
  for (let i = open + 1; i < text.length; i++) {
    if (quote === '"' ? text[i] === "\\" : text[i] === "'" && text[i + 1] === "'") i++;
    else if (text[i] === quote) return i;
  }
  return -1;
}

export function unquote(value: string): string {
  if (value.startsWith('"')) { try { return JSON.parse(value); } catch { return value.slice(1, -1); } }
  if (value.startsWith("'")) return value.slice(1, -1).replace(/''/g, "'");
  return value;
}

// A value written so YAML 1.2 reads it back as the same text.
export function scalar(value: string | number | boolean): string {
  if (typeof value !== "string") return String(value);
  const plain = /^[A-Za-z_./][\w ./()+'-]*$/.test(value) && !/\s$/.test(value) && !/^(true|false|null|\.\d.*|\.inf|\.nan)$/i.test(value);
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

// Where the lines under a key or a list item at `indent` end, it being on `line`: at the next line that is not deeper. A
// key's list may also stand as deep as the key itself.
export function endUnder(lines: string[], line: number, indent: number, limit: number): number {
  const isItem = isListItem(lines[line]) && indentOf(lines[line]) === indent;
  const isPart = (l: string) => isQuiet(l) || isText(l) || indentOf(l) > indent || (!isItem && indentOf(l) === indent && isListItem(l));
  let end = line + 1;
  while (end < limit && isPart(lines[end])) end++;
  return withoutQuietEnd(lines, end, line);
}

// The line of a key at the top of the file, -1 when it has none.
export const topLine = (lines: string[], key: string) => lines.findIndex((l) => splitKey(l, 0)?.key === key);

export const stepsOnOneLine = () => new FlowForm("steps written on one line are changed in the Text tab");

// A list or map written empty on one line, `[]` or `{}`.
export const isEmptyForm = (value: string) => /^(\[\s*\]|\{\s*\})$/.test(value);

// The file's `steps:` list; null when it has none, or has it empty on its own line.
export function readSteps(lines: string[]): StepsBlock | null {
  const line = topLine(lines, "steps");
  if (line < 0 || splitKey(lines[line], 0)!.value) return null;
  let end = line + 1;
  while (end < lines.length && (isQuiet(lines[end]) || isText(lines[end]) || indentOf(lines[end]) > 0 || /^-/.test(lines[end]))) end++;
  const first = lines.slice(line + 1, end).find((l) => !isQuiet(l));
  if (first && !isListItem(first)) throw stepsOnOneLine();
  const seqIndent = first ? indentOf(first) : 2;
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
    if (i > start && (isQuiet(lines[i]) || isText(lines[i]) || indentOf(lines[i]) !== keyIndent)) continue;
    const kv = splitKey(lines[i], keyIndent);
    if (!kv) continue;
    const entry = { key: kv.key, line: i, end: endUnder(lines, i, keyIndent, end), kv };
    if (["outcomes", "on", "on_cap", "on_stall"].includes(kv.key)) refuseValueBelow(lines, entry);
    keys.set(kv.key, entry);
  }
  return { start, end, keyIndent, id: unquote(keys.get("id")?.kv.value ?? ""), keys };
}

// A value on the line under its key (`on_cap:` then `b`, `outcomes:` then `{ok: b}`) is not looked for: a change that
// needs to know it would miss it.
export function refuseValueBelow(lines: string[], e: Entry) {
  const below = e.kv.value ? undefined : lines.slice(e.line + 1, e.end).find((l) => !isQuiet(l));
  if (below !== undefined && !isListItem(below) && !splitKey(below, indentOf(below))) throw new FlowForm(`a value on the line under ${e.key} is changed in the Text tab`);
}

export function stepLines(lines: string[], id: string): StepLines {
  const step = readSteps(lines)?.items.find((s) => s.id === id);
  if (!step) throw new FlowForm(`the step ${id} is not written in the form this view changes`);
  return step;
}

// The entries of the block map under a key (`outcomes:` then `word: step`), and how deep they are
// (-1 when nothing is under it).
export type Entries = { indent: number; list: Entry[] };

export function entriesUnder(lines: string[], parent: Entry): Entries {
  const list: Entry[] = [];
  let indent = -1;
  for (let i = parent.line + 1; i < parent.end; i++) {
    if (isQuiet(lines[i]) || isText(lines[i])) continue;
    if (indent < 0) indent = indentOf(lines[i]);
    if (indentOf(lines[i]) !== indent) continue;
    const kv = splitKey(lines[i], indent);
    if (!kv) continue;
    const entry = { key: kv.key, line: i, end: endUnder(lines, i, indent, parent.end), kv };
    refuseValueBelow(lines, entry);
    list.push(entry);
  }
  return { indent, list };
}

// ------------------------------------------------------------------------------------------------------------
// The changes made to an entry, whatever it is.

export const insertLines = (lines: string[], at: number, ...added: string[]) => { lines.splice(at, 0, ...added); };
export const removeEntry = (lines: string[], e: Entry) => removeLines(lines, e.line, e.end);

// `end` moved on over the comments after it that are deeper than the key taken away at `column`. They are about it, and
// would be read as more of a text (`prompt: |`) that now stands right above them.
export function withDeeperNotes(lines: string[], end: number, column: number): number {
  let last = end;
  for (let i = end; i < lines.length && isQuiet(lines[i]); i++) if (lines[i].trim() && indentOf(lines[i]) > column) last = i + 1;
  return last;
}

// Lines taken away that start with a key. Was that key behind a list item's dash, the item's next key takes its place.
export function removeLines(lines: string[], from: number, end: number) {
  const column = keyColumn(lines[from]);
  const dash = isListItem(lines[from]) ? lines[from].slice(0, column) : "";
  lines.splice(from, withDeeperNotes(lines, end, column) - from);
  const next = lines.findIndex((l, i) => i >= from && !isQuiet(l));
  if (dash && next >= 0 && indentOf(lines[next]) === column) lines[next] = dash + lines[next].slice(column);
}

// The value of a key replaced, its comment kept. A key written with no value but a comment (`agent:  # later`) gets a
// space between the new value and the comment: `reviewer# later` would be read as one value.
export function replaceValue(lines: string[], e: Entry, value: string) {
  const line = lines[e.line];
  const before = e.kv.valueAt === line.length && !line.endsWith(" ") ? " " : "";
  const tail = tailOf(lines, e);
  const after = tail && !/^\s/.test(tail) ? " " : "";
  lines.splice(e.line, e.end - e.line, line.slice(0, e.kv.valueAt) + before + value + after + tail);
}

// What follows a value; one that goes over several lines has it on its last line.
function tailOf(lines: string[], e: Entry): string {
  const { value, tail } = e.kv;
  if (!value || /^[|>]/.test(value) || e.end === e.line + 1) return tail;
  const last = lines[e.end - 1];
  // The last line as the end of a value in quotes: the quote put before it, then its place is one further than here.
  if (/^["']/.test(value)) return last.slice(closingQuote(value[0] + last, 0));
  return last.slice(withoutQuotes(last, /^[[{]/.test(value)).trimEnd().length);
}

// `key: {}` or `key: []` made `key:`, its comment kept, so that entries can be written under it.
export function openEmpty(lines: string[], e: Entry) {
  lines[e.line] = lines[e.line].slice(0, e.kv.valueAt).trimEnd() + e.kv.tail.replace(/^\s*$/, "");
}
