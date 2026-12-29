// What's new as the page lists it: the entries of GET /api/news (src/news/README.md) put under their version, or their
// day when they are in none, and the order one version's changes are shown in.
import { fieldsOf } from "./putAside";

export type NewsKind = "new" | "improved" | "fixed";
export type NewsEntry = {
  id: string; date: string; time: string; kind: NewsKind; highlight: boolean; version: string; unseen: boolean;
  title: string; body: string; open: string; moved: { was: string; now: string }[];
};
export type NewsVersion = { version: string; date: string; time: string };
/** A version's or a day's changes. `short` names it in the list beside the notes, under `head`. */
export type NewsGroup = { key: string; name: string; short: string; date: string; head: string; entries: NewsEntry[] };

const KINDS: NewsKind[] = ["new", "improved", "fixed"];
/** With more small changes than MANY, only FEW of them show at first. */
const MANY = 8, FEW = 6;

// Each entry and version says its date and time in UTC; the page turns that into the day it was where the browser is,
// and shows that day with `say` for everything it names (a day at noon there is that day here).
const say = (date: string, how: Intl.DateTimeFormatOptions) => new Date(`${date}T12:00:00`).toLocaleDateString([], how);
const localDay = (e: { date: string; time: string }) => fieldsOf(Date.parse(`${e.date}T${e.time}:00Z`) / 1000).day;
const when = (e: { date: string; time: string }) => `${e.date} ${e.time}`;

/** The versions, newest first, with the days of the entries that are in none: above the versions those that wait for
 *  the next one, below them those from before versions (older than every entry a version has). */
export function newsGroups(entries: NewsEntry[], versions: NewsVersion[]): NewsGroup[] {
  const first = entries.filter((e) => e.version).map(when).sort()[0] ?? "";
  const loose = entries.filter((e) => !e.version);
  const thisYear = String(new Date().getFullYear());
  const days = (of: NewsEntry[], key: string, head?: string) => [...new Set(of.map(localDay))].map((d): NewsGroup => ({
    key: `${key}${d}`, date: "", entries: of.filter((e) => localDay(e) === d), head: head ?? month(d), short: say(d, { month: "short", day: "numeric" }),
    name: say(d, { month: "long", day: "numeric", year: d.startsWith(thisYear) ? undefined : "numeric" }),
  }));
  const month = (d: string) => say(d, { month: "long", year: "numeric" });
  return [
    ...days(loose.filter((e) => when(e) >= first), "next-"),
    ...versions.map((v) => ({
      key: v.version, name: `Version ${v.version}`, short: v.version, head: month(localDay(v)),
      date: say(localDay(v), { month: "short", day: "numeric", year: "numeric" }), entries: entries.filter((e) => e.version === v.version),
    })),
    ...days(loose.filter((e) => when(e) < first), "before-", "Before versions"),
  ].filter((g) => g.entries.length);
}

/** One version's changes in the order they show: `lead` with their words in full (the highlights, or the first change
 *  where there is none), and `rest` in one line each, by kind; `few` are those of the rest that show at first. */
export function newsOrder(entries: NewsEntry[]): { lead: NewsEntry[]; rest: NewsEntry[]; few: NewsEntry[] } {
  const sorted = KINDS.flatMap((k) => entries.filter((e) => e.kind === k));
  const big = entries.filter((e) => e.highlight);
  const lead = big.length ? big : sorted.slice(0, 1);
  const rest = sorted.filter((e) => !lead.includes(e));
  if (rest.length <= MANY) return { lead, rest, few: rest };
  // Two of each kind, so none is hidden behind another, then the next ones up to FEW.
  const pick = new Set(KINDS.flatMap((k) => rest.filter((e) => e.kind === k).slice(0, 2)));
  for (const e of rest) if (pick.size < FEW) pick.add(e);
  return { lead, rest, few: rest.filter((e) => pick.has(e)) };
}
