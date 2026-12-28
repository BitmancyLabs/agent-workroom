// Whose move a task waits for, as the server says it (engine/whose_move.rs): on each task (`move`), and once for all of
// them (`needs_you`). The page's title, the side column, the phone's tab bar, Needs you, the Overview, a project's page
// and the goals read it here; none of them works it out for itself (tests/pages-whose-move.mjs). The title counts every
// organization's; all else shows the open one's, of the tasks named here (`needsCount` in here.ts).
/* eslint-disable @typescript-eslint/no-explicit-any */
import { canChoose } from "./attempts";
import { ago, dateTime } from "./time";

export type Move = {
  // `you`, `maker` (whoever drives the task for the person), or nobody.
  who: "you" | "maker" | "";
  // Where it stands, in the server's word.
  why: string;
  // How much waits on it: work stops without an answer, a next move, an answer to read.
  level: "stops" | "turn" | "read" | "";
  maker: { kind: "task" | "coordinator" | "command"; id: number; name: string } | null;
  // Since when it waits for the maker; when that one was last heard of, and whether that is too long ago.
  since?: number | null;
  seen: number | null;
  quiet: boolean;
  words: string;
  // A choice between two versions of a file waits: that, with the files, in words.
  choice?: string;
  // The person put aside what it waits for: since when, and until when (0: until something happens). Then it is nobody's.
  later?: { since: number; until: number };
  // It was put aside at this time, and is back; why it can't be put aside; when it goes on by itself.
  put_aside?: number;
  not_later?: string;
  goes_on?: number;
  // A name for each thing that waits now: sent back when it is put aside, so nothing newer goes with it.
  waits_for?: string[];
};
const NOBODY: Move = { who: "", why: "", level: "", maker: null, seen: null, quiet: false, words: "" };
export const moveOf = (t: any): Move => t?.move ?? NOBODY;
export const isYours = (t: any) => moveOf(t).who === "you";
export const isAside = (t: any) => !!moveOf(t).later;
/** What is put aside until later, of the tasks this state holds. */
export const asidesOf = (st: any): any[] => (st?.tasks ?? []).filter(isAside);
/** A task on its own page: put aside or not, it stands where it stands. */
export const asItStands = (t: any): any => (isAside(t) ? { ...t, move: { ...moveOf(t), who: "you", later: undefined } } : t);
/** The folders agents asked for that wait now: not those put aside with their task. */
export const sharesNow = (st: any): any[] => (st?.shares ?? []).filter((s: any) => !s.put_aside);
export const isMakers = (t: any) => moveOf(t).who === "maker";
// It changed no file: its answer is what there is to it, and it can be closed.
export const hasAnswer = (t: any) => t?.state === "idle" && moveOf(t).why === "answer";

type NeedsYou = { count: number; tasks: number[]; others: number[] };
const NONE: NeedsYou = { count: 0, tasks: [], others: [] };
const said = (st: any): NeedsYou => st?.needs_you ?? NONE;
/** How much waits for the person in all organizations together: the number in the tab's title. */
export const needsEverywhere =(st: any): number => said(st).count;
const among = (st: any, ids: number[]): any[] => {
  const by = new Map<number, any>((st?.tasks ?? []).map((t: any) => [t.id, t]));
  // What one of several attempts asks is that attempt's own; the choice between them is their row's (lib/attempts.ts).
  for (const a of st?.attempts ?? []) if (!canChoose(by.get(a.id))) by.set(a.id, a);
  return ids.map((id) => by.get(id)).filter(Boolean);
};
/** The tasks that wait for the person, and those that wait for somebody else, of the tasks this state holds: of the open
 *  organization's part (`here.st`), its own. */
export const yoursOf = (st: any): any[] => among(st, said(st).tasks);
export const othersOf = (st: any): any[] => among(st, said(st).others);

/** Who has the next move, or why it is the person's: a sentence, empty where there is nothing to say of it. */
export function moveWords(t: any): string {
  const m = moveOf(t);
  if (!m.words) return "";
  if (m.quiet) return `${m.words} ${dateTime(m.seen ?? 0)}, so it is yours now.`;
  if (m.who === "maker") return `${m.words.replace(/^./, (c) => c.toUpperCase())}${m.since ? ` for ${ago(m.since)}` : ""}${m.seen ? `, last seen ${ago(m.seen)} ago` : ""}`;
  return m.words;
}
