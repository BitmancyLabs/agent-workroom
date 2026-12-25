// How agents have done: what GET /api/track-record answers (docs/agents.md, "Track record"), and the words the page has
// for it. Numbers and what they are out of; never a share, a score or an order of agents.
import { useQuery } from "@tanstack/react-query";
import { api } from "./api";

export type Numbers = {
  tasks: number; finished: number; dropped: number; open: number;
  sent_back: { times: number; tasks: number; by_agent: number; by_person: number; by_workflow: number; check: number; reopened: number };
  follow_ups: number; turns: number; turns_cut: number;
  /** Work given to several agents at once, each piece once: where one was kept (`times`), where it was this one's
   *  (`kept`), and where none was (`none`). An attempt that was not kept is none of the tasks above. */
  given: { times: number; kept: number; none: number };
  cost: {
    /** What the attempts that were not kept cost, and those of trials of a suggestion: a part of `usd`. */
    not_kept: { usd: number | null; turns: number; turns_without_cost: number; attempts: number; trials: number } | null;
    usd: number | null; turns: number; turns_without_cost: number; each_finished: number | null;
    each_finished_of: { finished: number; dropped: number; left_out: number };
    /** What turns reported that were counted the older way, apart from every other cost. */
    earlier: { usd: number | null; turns: number; turns_without_cost: number; tasks: number } | null;
  };
  /** Whether a step or a check could send this work back at all. */
  has_steps: boolean; has_check: boolean;
};
export type Short = { tasks: number; finished: number; dropped: number; open: number; sent_back: number; follow_ups: number; last_ts: number };
export type AgentRow = Short & { agent: string; life: number; name: string; current: boolean; ended_ts: number | null };
export type LoginRow = Short & { login: string; name: string };
type List = { agents: AgentRow[]; logins: LoginRow[]; unknown: Short | null; counting: boolean };
type Change = { what: string; from?: string; to?: string };
export type TaskRow = {
  id: number; title: string; project: string; outcome: "finished" | "dropped" | "open"; last_ts: number; turns: number;
  sent_back: number; follow_ups: number; cost_usd: number | null; turns_without_cost: number; cost_whole: boolean;
  /** In another organization by now, with its project: only its number is said here. */
  elsewhere?: true;
};
export type TrackRecord = {
  who: { name?: string; agent?: string; life?: number; current?: boolean; ended_ts?: number | null; login?: string; unknown?: boolean };
  numbers: Numbers; tasks: TaskRow[]; counting: boolean;
  by_model: { kind: string; kind_name: string; model: string; tasks_of_several: number; numbers: Numbers }[];
  changes?: { dates: { ts: number; what: Change[] }[]; latest: { ts: number; before: Numbers; after: Numbers; tasks_on_both_sides: number } | null };
};

/** Whose record: as the address of the page and the API both name it. */
export type Who = { agent: string; life?: string } | { login: string } | { unknown: "1" };

const path = (query: Record<string, string>) => `/api/track-record?${new URLSearchParams(query)}`;
// While older work is still being counted, look again soon.
const again = (q: { state: { data?: { counting: boolean } } }) => (q.state.data?.counting ? 3000 : false);

/** The short numbers of everyone who worked in an organization, over all time. */
export const useTrackRecords = (org: string) =>
  useQuery<List>({ queryKey: ["track-record", org], queryFn: () => api("GET", path({ org })), staleTime: 10_000, refetchOnMount: "always", refetchInterval: again });

/** One record, over the last `days` or, with none, everything. */
export const useTrackRecord = (org: string, who: Who, days: string) => {
  const query = { org, ...who, ...(days ? { days } : {}) } as Record<string, string>;
  return useQuery<TrackRecord>({
    queryKey: ["track-record", org, query], queryFn: () => api("GET", path(query)), staleTime: 10_000, refetchOnMount: "always", refetchInterval: again,
    // Another period of the same one: its numbers stay until the new ones are there.
    placeholderData: (was) => was,
  });
};

export const count = (n: number, one: string, more = `${one}s`) => `${n} ${n === 1 ? one : more}`;

/** "Given beside others: 6 times, kept 4"; empty where it never was, or no choice was made. */
export function givenWords({ given: g }: Numbers): string {
  const said = [g.times ? `${count(g.times, "time")}, kept ${g.kept}` : "", g.none ? `none was kept ${count(g.none, "time")}` : ""].filter(Boolean);
  return said.length ? `Given beside others: ${said.join("; ")}` : "";
}
/** What the cost of attempts that were not kept is called; empty where there is none. */
export const notKeptWords = ({ cost: { not_kept: k } }: Numbers): string =>
  !k ? "" : k.trials ? "attempts that were not kept, and trials" : "attempts that were not kept";

/** One short line for a card: "12 finished, 2 tasks sent back". It counts tasks; the record says how many times too.
 *  Nothing for no work. */
export function shortLine(n: Short | undefined): string {
  if (!n || !n.tasks) return "";
  const parts = n.finished ? [`${n.finished} finished`] : [n.open ? `${n.open} open` : "", n.dropped ? `${n.dropped} dropped` : ""];
  return [...parts, n.sent_back ? `${count(n.sent_back, "task")} sent back` : ""].filter(Boolean).join(", ");
}

/** Why work came back, each reason with its own number; only the reasons there can be for this work. */
export function reasons(n: Numbers): { key: string; words: string; short: string; n: number }[] {
  const b = n.sent_back;
  return [
    ...(n.has_steps ? [
      { key: "by_agent", words: "An agent in a later step returned it", short: "by an agent", n: b.by_agent },
      { key: "by_person", words: "You returned it from a later step", short: "by you", n: b.by_person },
      ...(b.by_workflow ? [{ key: "by_workflow", words: "A command in a later step failed", short: "by a failed command", n: b.by_workflow }] : []),
    ] : []),
    ...(n.has_check ? [{ key: "check", words: "The project’s check failed on it", short: "by its check", n: b.check }] : []),
    { key: "reopened", words: "You reopened the task after it was finished", short: "reopened", n: b.reopened },
  ];
}

const CHANGED: Record<string, string> = { instructions: "Instructions", kind: "Program", account: "Login", model: "Model", effort: "Thinking", mode: "What it may do without asking", tools: "Tools", notes: "Notes", skills: "Skills" };
const EMPTY: Record<string, string> = { account: "the program’s own", model: "the program’s default", effort: "the program’s default", mode: "not said, so it asks first", tools: "none" };
const MODES: Record<string, string> = { ask: "nothing, it asks first", "accept-edits": "change files in its own copy", plan: "nothing, it plans first" };
/** What changed in an agent's file: "Model: opus, before: sonnet". */
export function changeWords(c: Change, kindName: (kind: string) => string): string {
  const word = CHANGED[c.what] ?? c.what;
  if (c.to === undefined) return word;
  const said = (v?: string) => (v ? (c.what === "kind" ? kindName(v) : c.what === "mode" ? MODES[v] ?? v : v) : EMPTY[c.what] ?? "none");
  return `${word}: ${said(c.to)} (was ${said(c.from)})`;
}
