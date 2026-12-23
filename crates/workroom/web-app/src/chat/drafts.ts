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

export function keepWords(task: number, text: string) {
  words.set(task, text);
  try { if (text) sessionStorage.setItem(KEY + task, text); else sessionStorage.removeItem(KEY + task); } catch { /* kept above */ }
}

export function keepFiles(task: number, list: File[]) {
  if (list.length) files.set(task, list); else files.delete(task);
}

// Signing out leaves no words behind for whoever uses this browser next.
export function forgetDrafts() {
  words.clear(); files.clear();
  try { for (const k of Object.keys(sessionStorage)) if (k.startsWith(KEY)) sessionStorage.removeItem(k); } catch { /* nothing kept */ }
}
