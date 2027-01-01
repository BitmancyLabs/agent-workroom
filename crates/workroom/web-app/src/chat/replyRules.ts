// The reply box's own rules, with no React: what "@" finds, what "/" finds, the headings over what "@" found, the
// order of the models, and how the input turns "@file", "@task:7" and "/review" in words and back again.
import type { TriggerItem } from "@assistant-ui/react";
import type { Choice, PastTask, View } from "./boxTypes";

// How many tasks a bare @ shows above the files: the newest, of every project.
export const RECENT_TASKS = 5;

// What the list behind "@" shows for the words typed after it: the tasks the server gave, then the files, as they came
// sifted from the server. A message that takes no attachment now takes no task either. Tasks come first, above the
// files: a bare @ shows the newest few, so a long list of files never hides them; words after the @ look through more.
export function atFound(q: string, list: { path: string; changed?: boolean }[], all: PastTask[], plusDisabled: boolean): { items: TriggerItem[]; tasks: PastTask[] } {
  const found = list.map((f) => ({ id: f.path, type: "file", label: f.path, description: f.changed ? "changed in this task" : undefined }));
  const tasks = plusDisabled ? [] : q.trim() ? all : all.slice(0, RECENT_TASKS);
  return { tasks, items: [...tasks.map((t) => ({ id: String(t.id), type: "task", label: t.title, description: t.project })), ...found] };
}

// What the list behind "/" shows for the words typed after it: Workroom's own commands that can be used now, then the
// agent's, those whose name begins with the words first, and at most 40 of them.
export function slashFound(slash: View["slash"], q: string, usable: (name: string) => boolean): TriggerItem[] {
  const w = q.toLowerCase();
  const ours = slash.ours.filter((c) => c.name.startsWith(w) && usable(c.name)).map((c) => ({ id: c.name, type: "ours", label: `/${c.name}`, description: c.desc }));
  const theirs = slash.theirs.filter((c) => c.name.toLowerCase().includes(w))
    .sort((a, b) => Number(b.name.toLowerCase().startsWith(w)) - Number(a.name.toLowerCase().startsWith(w))).slice(0, 40)
    .map((c) => ({ id: c.name, type: "command", label: `/${c.name}`, description: c.desc }));
  return [...ours, ...theirs];
}

// The two headings over what "@" found. The task's heading follows the words typed now; the file's follows the words
// the files it shows were asked for, which are those of an earlier look while the server is still answering. The
// server's own words for why there are no files stand alone over them.
export function tasksHead(q: string): string { return q.trim() && q !== "\u0000" ? "Tasks" : "Recent tasks"; }
export function filesHead(q: string, why?: string): string { return why ? why : `Files in the work copy${q && q !== "\u0000" ? ` · “${q}”` : ""}`; }

// The default first, then the starred models, then the rest, each in the order the agent gave.
export function orderedModels(items: Choice[], favs: string[]): Choice[] {
  const [dflt, ...rest] = items;
  return dflt ? [dflt, ...rest.filter((c) => favs.includes(c.value)), ...rest.filter((c) => !favs.includes(c.value))] : [];
}

// / and @: chips in the input that go to the agent as plain "/name" and "@path"
export const formatter = {
  serialize: (item: TriggerItem) => (item.type === "file" ? `@${item.id}` : item.type === "task" ? `@task:${item.id}` : `/${item.id}`),
  parse: (text: string) => {
    const out: ({ kind: "text"; text: string } | { kind: "mention"; type: string; label: string; id: string })[] = [];
    const re = /(^\/[\w:.-]+|(?<=^|\s)@[^\s@]+)/g;
    let at = 0;
    for (const m of text.matchAll(re)) {
      if (m.index! > at) out.push({ kind: "text", text: text.slice(at, m.index) });
      const file = m[0].startsWith("@");
      out.push({ kind: "mention", type: file ? "file" : "command", label: m[0], id: m[0].slice(1) });
      at = m.index! + m[0].length;
    }
    if (at < text.length) out.push({ kind: "text", text: text.slice(at) });
    return out;
  },
};
