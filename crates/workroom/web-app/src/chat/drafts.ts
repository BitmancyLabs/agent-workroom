// The words and files in a task's reply box that were not sent yet, so that opening another page or task does not throw
// them away. Each task has its own: nothing typed for one task shows in another. The words, and the places the message
// replies to (marks.ts), stay for as long as this browser tab is open, also when the page loads again; the files stay
// until it does.
import { MOST_MARKS, type Mark } from "../lib/marks";
import { toast } from "../lib/toast";
import { fileOf, marksIn } from "./marks";

export type Draft = { text: string; files: File[] };

const KEY = "workroom.draft.";
const MARKS = `${KEY}marks.`;
const files = new Map<number, File[]>();
// Where the browser keeps nothing (storage blocked, or full), the words stay here until the page loads again.
const words = new Map<number, string>();

export function readDraft(task: number): Draft {
  let text = words.get(task);
  if (text === undefined) try { text = sessionStorage.getItem(KEY + task) ?? ""; } catch { text = ""; }
  if (!files.has(task)) {
    let kept: Mark[] = [];
    try { kept = JSON.parse(sessionStorage.getItem(MARKS + task) ?? "[]"); } catch { /* none */ }
    if (kept.length) files.set(task, kept.map(fileOf));
  }
  return { text, files: files.get(task) ?? [] };
}

export function keepWords(task: number, text: string) { words.set(task, text); store(task); }

// Messages on their way: the box is empty already, and a load of the page before they went brings them back into it (the
// notice of a key may stand there for minutes). What is written in the box meanwhile comes before them.
type Going = { text: string; marks: Mark[] };
const going = new Map<number, Going[]>();
export function onItsWay(task: number, text: string, marks: Mark[]) {
  const mine = { text, marks };
  going.set(task, [...going.get(task) ?? [], mine]); store(task);
  return () => { going.set(task, (going.get(task) ?? []).filter((g) => g !== mine)); store(task); };
}
function store(task: number) {
  let text = words.get(task) ?? "", marks = marksIn(files.get(task) ?? []);
  if (!text && !marks.length) { const all = going.get(task) ?? []; text = all.map((g) => g.text).join("\n"); marks = all.flatMap((g) => g.marks); }
  const put = (key: string, what: string) => { if (what) sessionStorage.setItem(key + task, what); else sessionStorage.removeItem(key + task); };
  try { put(KEY, text); put(MARKS, marks.length ? JSON.stringify(marks) : ""); } catch { /* kept above */ }
}

export function keepFiles(task: number, list: File[]) {
  // Also an empty list: what is kept then may be the places of a message on its way, and those are not the box's.
  files.set(task, list);
  store(task);
}

// A message that was refused comes back into its task's box. One that is open takes it, unless something newer is being
// written there. With none open it waits for the next one, before what was written since. Words the person adds
// (`addBelow`) come `below` what is typed, always.
type Take = (back: Draft, below?: boolean, send?: boolean) => void;
const open = new Map<number, Take>();
export function openBox(task: number, take: Take) {
  open.set(task, take);
  return () => { if (open.get(task) === take) open.delete(task); };
}
export function giveBack(task: number, back: Draft) {
  const take = open.get(task);
  if (take) return take(back);
  const newer = readDraft(task);
  keepWords(task, [back.text, newer.text].filter((t) => t.trim()).join("\n")); keepFiles(task, [...back.files, ...newer.files]);
}

/** What stands in the New task form and was not sent yet, for a load of the page. Null puts it away. */
const NEW = `${KEY}new`;
export function keepNew(form: object | null) {
  try { if (form) sessionStorage.setItem(NEW, JSON.stringify(form)); else sessionStorage.removeItem(NEW); } catch { /* the form itself still has it */ }
}
export function readNew<T extends object>(): Partial<T> {
  try { return JSON.parse(sessionStorage.getItem(NEW) ?? "{}") ?? {}; } catch { return {}; }
}

/** Words put in a task's box for the person, below what is typed there. They are the person's from then on. */
export const below = (typed: string, more: string) => (typed.trim() ? `${typed.trimEnd()}\n\n${more}` : more);
export function addBelow(task: number, more: string) {
  const take = open.get(task);
  if (take) take({ text: more, files: [] }, true); else keepWords(task, below(readDraft(task).text, more));
}

/** A place the person replies to joins the message in the task's box, or goes at once with what stands there (`send`).
 *  False where no more fit in one message. */
export function addMark(task: number, mark: Mark, send: boolean): boolean {
  const draft = readDraft(task), take = open.get(task);
  if (marksIn(draft.files).length >= MOST_MARKS) { toast(`A message replies to at most ${MOST_MARKS} places. Send this one first, or take one out.`, true); return false; }
  const file = fileOf(mark);
  if (take) take({ text: "", files: [file] }, true, send); else keepFiles(task, [...draft.files, file]);
  return true;
}

// Signing out leaves no words behind for whoever uses this browser next. Its other tabs see the mark of a signed-in
// browser go (Shell.tsx) and forget theirs too, but for the box that is open: that page stays as it was under the
// sign-in form (lib/signin.ts), and its words with it.
addEventListener("storage", (e) => { if (e.key === "workroom.signed-in" && e.newValue === null) forgetDrafts([...open.keys()]); });
export function forgetDrafts(but: number[] = []) {
  for (const kept of [words, files, going]) for (const task of [...kept.keys()]) if (!but.includes(task)) kept.delete(task);
  const taskOf = (k: string) => Number(k.slice((k.startsWith(MARKS) ? MARKS : KEY).length));
  try { for (const k of Object.keys(sessionStorage)) if (k.startsWith(KEY) && !but.includes(taskOf(k))) sessionStorage.removeItem(k); } catch { /* nothing kept */ }
}
