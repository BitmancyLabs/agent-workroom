// Where a task's time went, in its details: the sums of `workroom task times` in the same nouns, and what took longest
// (docs/task-command.md, "How to read `times`"). The server counts; the page adds no clock of its own. While the answer
// is under way, and when none comes, there is no card and no error: the rest of the details stands without it.
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { useLiveReread } from "../lib/soon";
import { hm, longWords } from "../lib/time";

type Line = {
  what: "turn" | "check" | "wait"; for?: string | null; seconds: number;
  turn?: number; agent?: string | null; step?: string | null; tools_seconds?: number | null; check?: number; quick?: boolean;
};
type Times = {
  to: number; ended: boolean; lines: Line[];
  sums: {
    agents_seconds: number; tools_seconds: number | null; turns_tools_not_known: number; checks_seconds: number; checks_beside_seconds: number;
    waited_seconds: number; waited_for: { for: string | null; seconds: number }[]; all_seconds: number;
  };
};

/** What a wait was for, in the words of the command (`waited_for` in src/task_cli/said.rs): tests/web-lib.mjs holds the
 *  two lists together. A reason that is not here, as from a newer Workroom, is not known. */
const WAITS: Record<string, string> = {
  start: "its start",
  answer: "a person's answer",
  choice: "a person's choice in its workflow",
  finish: "its Finish",
  turn_line: "a place in the line for a turn",
  check_line: "a place in the line for a check",
  finish_line: "its place in the line to finish",
  finish_left: "someone to take it up after its Finish did not go in",
  online: "its pull request online",
  restart: "a restart of Workroom",
  rest: "its account's rest",
  pause: "its agent, which was paused",
  server: "its model server",
};
const waitedFor = (key?: string | null) => WAITS[key ?? ""];

const PACE = { ms: 15_000, mode: "throttle", min: 300 } as const;

/** One line in words. A turn that stood still for an answer has several lines: each is a part of it. */
function lineWords(line: Line, lines: Line[], steps: { id: string; name?: string }[]): string {
  if (line.what === "wait") return `waited for ${waitedFor(line.for)}`;
  const part = lines.filter((l) => l.what === line.what && l.turn === line.turn && l.check === line.check && l.quick === line.quick).length > 1 ? "part of " : "";
  if (line.what === "check") return `${part}${line.quick ? "the quick check" : "the project's check"}`;
  const step = line.step && (steps.find((s) => s.id === line.step)?.name || line.step);
  const tools = line.tools_seconds == null ? "" : `, ${longWords(line.tools_seconds)} of it waiting for tools`;
  return `${part}a turn${line.agent ? ` by ${line.agent}` : ""}${step ? ` in the step ${step}` : ""}${tools}`;
}

function toolsWords({ tools_seconds: tools, turns_tools_not_known: unknown }: Times["sums"]): string {
  if (tools == null) return unknown ? "; how much of it waiting for tools is not known" : "";
  return `, ${longWords(tools)} of it waiting for tools${unknown ? `, and ${unknown} turn${unknown === 1 ? "" : "s"} not known` : ""}`;
}

/** Drawn only while a person can see it: it asks as it is shown, and what it had is not kept for the next time. */
export function TimesCard({ task, steps }: { task: number; steps: { id: string; name?: string }[] }) {
  const key = ["times", task];
  // `signal`: an answer that never comes is given up with the card, so the next opening asks again.
  const { data, isError } = useQuery<Times>({ queryKey: key, queryFn: ({ signal }) => api("GET", `/api/tasks/${task}/times`, undefined, signal), gcTime: 0 });
  useLiveReread([key], (e) => e.task_id === task && (e.kind === "result" || (e.kind === "check" && e.data?.state !== "running")), PACE);
  // The answer for a task that has not begun has the wait for its start.
  if (!data || isError || !data.lines.some((l) => l.what !== "wait")) return null;
  const { sums, lines } = data;
  const reasons = sums.waited_for.map((w) => `${longWords(w.seconds)} ${waitedFor(w.for) ?? "not known"}`);
  const longest = lines.filter((l) => l.seconds > 0 && (l.what !== "wait" || waitedFor(l.for))).sort((a, b) => b.seconds - a.seconds).slice(0, 3);
  return (
    <section id="d-times" className="d-card" aria-labelledby="d-times-h">
      <h4 id="d-times-h" className="d-card-h">Where its time went{data.ended ? null : <span id="d-times-as-of" className="ml-auto text-xs font-normal text-muted-foreground">{`as of ${hm(data.to)}`}</span>}</h4>
      <dl id="d-times-sums" className="kv">
        <dt>Agents worked</dt><dd>{`${longWords(sums.agents_seconds)}${toolsWords(sums)}`}</dd>
        <dt>Checks ran</dt><dd>{`${longWords(sums.checks_seconds)} while no agent worked${sums.checks_beside_seconds ? `, ${longWords(sums.checks_beside_seconds)} beside a turn` : ""}`}</dd>
        <dt>Waited</dt><dd>{`${longWords(sums.waited_seconds)}${reasons.length ? ` (most of it: ${reasons.join(", ")})` : ""}`}</dd>
        <dt>In all</dt><dd>{longWords(sums.all_seconds)}</dd>
      </dl>
      {longest.length ? <>
        <h5 id="d-times-longest-h" className="m-0 text-xs font-semibold">What took longest</h5>
        <ol id="d-times-longest" className="m-0 grid list-none gap-1 p-0 text-xs" aria-labelledby="d-times-longest-h">
          {longest.map((l, i) => <li key={i} className="wrap-anywhere"><b className="wb-num font-semibold">{longWords(l.seconds)}</b>{` ${lineWords(l, lines, steps)}`}</li>)}
        </ol>
      </> : null}
      <p id="d-times-why" className="dim small m-0">Runtime counts whole turns, also while one waited for an answer; “Agents worked” does not.</p>
    </section>
  );
}
