// The words and files in a task's reply box that were not sent yet, so that opening another page or task does not throw
// them away. Each task has its own: nothing typed for one task shows in another. The words stay for as long as this
// browser tab is open, also when the page loads again; the files stay until it does.
export type Draft = { text: string; files: File[] };

const KEY = "workroom.draft.";
const files = new Map<number, File[]>();
// Where the browser keeps nothing (storage blocked, or full), the words stay here until the page loads again.
const words = new Map<number, string>();

export function readDraft(task: number): Draft {
  let text = words.get(task);
  if (text === undefined) try { text = sessionStorage.getItem(KEY + task) ?? ""; } catch { text = ""; }
  return { text, files: files.get(task) ?? [] };
}

export function keepWords(task: number, text: string) { words.set(task, text); store(task); }

// Messages on their way: the box is empty already, and a load of the page before they went brings them back into it (the
// notice of a key may stand there for minutes). What is written in the box meanwhile comes before them.
const going = new Map<number, string[]>();
export function onItsWay(task: number, text: string) {
  going.set(task, [...going.get(task) ?? [], text]); store(task);
  return () => { const all = [...going.get(task) ?? []], at = all.indexOf(text); if (at >= 0) all.splice(at, 1); going.set(task, all); store(task); };
}
function store(task: number) {
  const text = words.get(task) || (going.get(task) ?? []).join("\n");
  try { if (text) sessionStorage.setItem(KEY + task, text); else sessionStorage.removeItem(KEY + task); } catch { /* kept above */ }
}

export function keepFiles(task: number, list: File[]) {
  if (list.length) files.set(task, list); else files.delete(task);
}

// A message that was refused comes back into its task's box. One that is open takes it, unless something newer is being
// written there. With none open it waits for the next one, before what was written since. Words the person adds
// (`addBelow`) come `below` what is typed, always.
type Take = (back: Draft, below?: boolean) => void;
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

// Signing out leaves no words behind for whoever uses this browser next. Its other tabs see the mark of a signed-in
// browser go (Shell.tsx) and forget theirs too, but for the box that is open: that page stays as it was under the
// sign-in form (lib/signin.ts), and its words with it.
addEventListener("storage", (e) => { if (e.key === "workroom.signed-in" && e.newValue === null) forgetDrafts([...open.keys()]); });
export function forgetDrafts(but: number[] = []) {
  for (const kept of [words, files, going]) for (const task of [...kept.keys()]) if (!but.includes(task)) kept.delete(task);
  try { for (const k of Object.keys(sessionStorage)) if (k.startsWith(KEY) && !but.includes(Number(k.slice(KEY.length)))) sessionStorage.removeItem(k); } catch { /* nothing kept */ }
}
