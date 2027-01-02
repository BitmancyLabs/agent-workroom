// The types of the task's reply box: what the page hands the box, and what the box may ask of it. One file of its own,
// below the box and its parts, so each of them can take what it needs without importing the others.
import type { Mark } from "../lib/marks";
import type { Sent } from "./lastMessage";

export type Choice = { value: string; name: string; sub?: string; on?: boolean; inUse?: boolean; disabled?: boolean; ico?: string };
// `sending`: sent by the person, and not yet in Workroom's line (it shows there as soon as the server has it).
export type Queued = { id: number; label: string; text: string; when: string; sending?: boolean };
// Another task the person can point at with @: its number, title, the project it is on, and the task as the state lists it.
export type PastTask = { id: number; title: string; project: string; task: unknown };
export type View = {
  taskId: number;
  disabled: boolean; plusDisabled: boolean; closed: boolean; running: boolean; steers: boolean;
  placeholder: string; sends: string | null; sendTitle: string;
  mode: { ico: string; words: string; short: string; cls: string; title: string };
  modeMenu: { head: string; items: Choice[] };
  when: string; // when a choice of these menus applies, and to whom where that is not the agent that replies
  // The agent or account the task runs as, and the others it can be switched to.
  agent: { main: string; title: string; items: Choice[]; foot: string };
  model: { main: string; sub: string; short: string; title: string };
  effort: null | { main: string; title: string; why?: string }; // why: there is nothing to choose, said in the menu's place
  modelMenu: { head: string; items: Choice[]; note: string; efforts: Choice[]; foot: string[] };
  ctx: null | { cls: string; words: string; pct: string; title: string; head: string; big: string; bigPct: string; bar: number | null; level: string; foot: string[]; compact: string | null };
  plus: { attachSub: string };
  queue: { head: string; items: Queued[] };
  slash: { ours: { name: string; desc: string }[]; theirs: { name: string; desc: string }[]; theirsHead: string };
  images: boolean; maxAttach: number;
  // Words that came back from a turn stopped before it began: put into an empty box once.
  textBack: null | { n: number; text: string; marks?: Mark[] };
  // What the person sent last here, which the up arrow brings back into an empty box.
  last?: Sent | null;
};
export type Bridge = {
  send(text: string, attachments: unknown[]): Promise<boolean>;
  stop(): void;
  queue(id: number, action: "now" | "drop" | "edit" | "move", body?: Record<string, unknown>): Promise<boolean>;
  config(body: Record<string, string>, words: string): void;
  // Run the task as another agent or account (asked first); and the page where accounts are added.
  agent(word: string, name: string): void;
  accounts(): void;
  files(q: string): Promise<{ files: { path: string; changed?: boolean }[]; why?: string } | null>;
  // The person's other tasks whose title holds the words, newest first; and one's summary, as the server builds it.
  tasks(q: string): PastTask[];
  summary(id: number): Promise<{ name: string; text: string } | null>;
  ours(name: string): void;
  // Whether one of Workroom's own commands can be used now (its button is shown).
  usable(name: string): boolean;
  toast(text: string, bad?: boolean): void;
  // Move what is written into a side question instead of sending it to the task.
  aside(text: string): Promise<boolean>;
};