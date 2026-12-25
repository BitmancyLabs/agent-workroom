// "Try it first", on the card of a suggested note or skill (docs/agents.md, "Try it first"): the agent does one of its
// tasks twice, once with the suggestion and once without, and the card says how the two stand and then what differed.
//
// Design: a quiet part of the card, above its buttons, in the card's own type. The facts of the two stand beside each
// other and nothing says which is better: no colour, no mark, no order but "without" and "with".
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useId, useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { act, api, takenOut } from "../lib/api";
import type { Suggestion, Trial } from "../lib/agentNotes";
import { useAppState } from "../lib/appState";
import { inTokens, usedWords } from "../lib/attemptUse";
import { Choose } from "../lib/Choose";
import { useNav } from "../lib/route";
import { queryClient } from "../lib/query";
import { useLiveReread } from "../lib/soon";
import { spentWords } from "../lib/time";
import { capital, CHECK_WORDS, QUICK_WORDS } from "../lib/words";
import { filesWord } from "./Diff";
import { modelWords, type RunsAs } from "./ranAs";
import { CardButton } from "./WaitCard";

const enc = encodeURIComponent;
const LINK = "rounded-sm font-medium text-foreground underline decoration-border underline-offset-2 hover:decoration-current focus-visible:outline-2 focus-visible:outline-ring";
const Quiet = ({ children, ...props }: { children: ReactNode; [data: `data-${string}`]: unknown }) => <p {...props} className="m-0 text-xs text-muted-foreground wrap-anywhere">{children}</p>;

function Box({ name, title, children }: { name: string; title: string; children: ReactNode }) {
  return <section data-trial={name} aria-label={title} className="flex min-w-0 flex-col gap-2 border-0 border-t border-solid border-border pt-3">
    <h4 className="m-0 text-xs font-semibold text-muted-foreground">{title}</h4>
    {children}
  </section>;
}

/** `now`: what the agent runs as today, as both attempts will; `ran`: what the task ran on, where that was another model. */
type Offer = { from: number; why: string; tasks: { id: number; title: string; stepless: boolean; ran: RunsAs | null }[]; now: RunsAs | null };
const STEPLESS = "This task follows a workflow of your own. It is done here without the steps of its workflow.";

/** Which task to do again, and Start. `body`: what the card shows, the person's own words where they changed them;
 *  `onWords`: the words again when a key was taken out of them. */
export function TryFirst({ s, body, close, onWords }: { s: Suggestion; body: { text?: string; was?: string }; close: () => void; onWords: (words: string) => void }) {
  const [picked, setPicked] = useState("");
  const [busy, setBusy] = useState(false);
  const st = useAppState();
  const id = useId();
  const what = s.kind === "skill" ? "skill" : "note";
  const q = useQuery<Offer>({ queryKey: ["trial-tasks", s.id], queryFn: () => api("GET", `/api/suggestions/${s.id}/trial`), refetchOnMount: "always", gcTime: 0 });
  const tasks = q.data?.tasks ?? [];
  const task = tasks.find((t) => String(t.id) === picked) ?? tasks[0];
  const now = q.data?.now, model = (of: RunsAs) => modelWords(st, of, "");
  const start = async () => {
    if (!task) return;
    setBusy(true);
    const done = await act(() => api("POST", `/api/suggestions/${s.id}/trial`, { task: task.id, ...body }), null);
    void queryClient.invalidateQueries({ queryKey: ["try"] });
    setBusy(false);
    if (done) return close();
    void q.refetch();
    const rest = body.text === undefined ? undefined : takenOut()(body.text);
    if (rest !== undefined && rest !== body.text) onWords(rest);
  };
  return (
    <Box name="choose" title="Try it first">
      {q.data?.why ? <Quiet data-slot="why-not">{`The task it came from can’t be done again: ${q.data.why}.`}</Quiet> : null}
      {q.isLoading ? <Quiet>Reading its tasks…</Quiet>
        : q.error ? <Quiet data-slot="none">{capital((q.error as Error).message)}</Quiet>
        : !task ? <Quiet data-slot="none">{`No task of ${s.agent_name} can be done again, so there is nothing to try this on.`}</Quiet> : <>
          <div className="min-w-0">
            <p id={id} className="mb-1 text-xs font-semibold text-muted-foreground">The task to do again</p>
            <Choose name={`trial-task-${s.id}`} label="The task to do again" variant="field" className="trial-task w-full" value={String(task.id)} onChange={setPicked}
              options={tasks.map((t) => [String(t.id), t.title, t.id === s.from_task ? "The one this came from" : ""])} />
          </div>
          {task.stepless ? <Quiet data-slot="stepless">{STEPLESS}</Quiet> : null}
          <p className="m-0 text-sm leading-5">{s.action === "add" ? `The agent does this task twice, once with the ${what} and once without. That uses its plan or budget twice. Nothing of it goes into your project.`
            : `The agent does this task twice, once with the ${s.action === "change" ? "change" : what} and once without. That uses its plan or budget twice. Nothing of it goes into your project.`}</p>
          {now ? <p data-slot="runs-as" className="m-0 text-sm leading-5 wrap-anywhere">{`Both run as ${s.agent_name} does now: ${model(now)}${now.effort ? `, thinking: ${now.effort}` : ""}.${task.ran ? ` The first time it ran on ${model(task.ran)}.` : ""}`}</p> : null}
        </>}
      <div className="flex flex-wrap gap-1.5">
        {task ? <CardButton className="trial-start" disabled={busy} onClick={() => void start()}>{busy ? "Starting…" : "Start"}</CardButton> : null}
        <CardButton quiet className="trial-close" onClick={close}>Not now</CardButton>
      </div>
    </Box>
  );
}

function endedWords(a: any): string {
  const why = a.says === "could not start" ? a.note : "";
  return why ? `${capital(a.says)}: ${why}` : capital(a.says);
}
function checkWords(a: any): string {
  const said = [a.check ? (CHECK_WORDS[a.check.state]?.[0] ?? `check: ${a.check.state}`) : "", a.quick_check ? (QUICK_WORDS[a.quick_check.state]?.[0] ?? "") : ""].filter(Boolean);
  return said.length ? capital(said.join(", ")) : "It has not run";
}
function changedWords(c: any): string {
  if (c.problem) return capital(c.problem);
  return c.count ? `${filesWord(c.count)}, ${c.add} line${c.add === 1 ? "" : "s"} added, ${c.del} taken out` : "No file";
}

/** What the two did, each fact of one beside the same fact of the other. */
function Facts({ attempts, hasCheck }: { attempts: any[]; hasCheck: boolean }) {
  const tokens = inTokens(attempts);
  const facts: [string, string, (a: any) => string][] = [
    ["ended", "How it stands", endedWords],
    ...(hasCheck ? [["check", "The project’s check", checkWords] as [string, string, (a: any) => string]] : []),
    ["worked", "Worked", (a) => (a.worked.secs || a.state !== "new" ? spentWords(a.worked.secs) : "Not at all")],
    ["used", "Used", (a) => usedWords(a, tokens)],
    ["changed", "Changed", (a) => changedWords(a.changes)],
  ];
  return (
    <table data-slot="facts" className="w-full table-fixed border-collapse text-left text-xs leading-5">
      <thead><tr><td className="w-1/4 p-0" />{attempts.map((a) => <th key={a.task} scope="col" className="px-2 pb-1 align-bottom font-semibold wrap-anywhere">{a.name}</th>)}</tr></thead>
      <tbody>{facts.map(([key, label, of]) => (
        <tr key={key} data-fact={key} className="border-0 border-t border-solid border-border">
          <th scope="row" className="py-1.5 align-top font-normal text-muted-foreground wrap-anywhere">{label}</th>
          {attempts.map((a) => <td key={a.task} className="wb-num px-2 py-1.5 align-top wrap-anywhere">{of(a)}</td>)}
        </tr>
      ))}</tbody>
    </table>
  );
}

/** What the last trial of a suggestion says on its card. `words`: what the card shows now, null for a removal. */
export function TrialSaid({ s, trial, words }: { s: Suggestion; trial: Trial; words: string | null }) {
  return trial.moved ? <Box name="moved" title="It was tried"><Quiet>The project it was tried in is in another organization now, so nothing is said of it here.</Quiet></Box>
    : <TrialHere s={s} trial={trial} words={words} />;
}

function TrialHere({ s, trial, words }: { s: Suggestion; trial: Trial; words: string | null }) {
  const { go } = useNav();
  const key = ["try", String(trial.project_id), String(trial.try)];
  const q = useQuery<any>({ queryKey: key, enabled: !trial.runs, queryFn: () => api("GET", `/api/projects/${enc(trial.project_id)}/tries/${enc(trial.try)}`) });
  const attempts: any[] = q.data?.attempts ?? [];
  // The page's state says how the two stand; a check of their work can end later.
  useLiveReread([key], (e) => e.kind === "state" || (["check", "quick_check", "result"].includes(e.kind) && attempts.some((a) => a.task === e.task_id)), { ms: 1000, min: 200, mode: "throttle" }, !trial.runs);
  const page = <a href={`#${trial.page}`} className={`trial-page ${LINK}`} onClick={(e) => { e.preventDefault(); go(trial.page); }}>See the two beside each other</a>;
  if (trial.runs) return <Box name="runs" title="It is being tried"><p role="status" data-slot="stands" className="m-0 text-sm leading-5 wrap-anywhere">{trial.words}</p><p className="m-0 text-xs">{page}</p></Box>;
  const what = s.kind === "skill" ? "skill" : "note";
  const tried = trial.text, other = words !== null && words.trim() !== tried.trim();
  // One that never began did nothing that could be held against the other.
  const alone = attempts.some((a) => a.worked.secs === 0 && !a.used.tokens && !a.said && ["new", "discarded"].includes(a.state));
  return (
    <Box name="over" title="What the trial showed">
      <Quiet data-slot="task">{"Tried on "}<a href={`#task-${trial.task.id}`} className={LINK}>{trial.task.title || `task ${trial.task.id}`}</a>{trial.stepless ? ", without the steps of its workflow" : ""}{trial.open ? "." : ". The trial is over."}</Quiet>
      {words === null ? null : <div data-slot="words" className="min-w-0"><Quiet>{other ? `The words on this card are not the ones that were tried. These were:` : `The words that were tried are the ones on this card.`}</Quiet>
        {other ? <p data-slot="as-it-is" className="mt-1 mb-0 rounded-lg border border-solid border-border bg-muted/50 px-3 py-2 text-xs leading-5 whitespace-pre-wrap wrap-anywhere">{tried}</p> : null}</div>}
      {words === null && s.now !== null && s.now !== trial.was ? <Quiet data-slot="words">{`The ${what} says something else now than when this was tried.`}</Quiet> : null}
      {q.error ? <Quiet>{capital((q.error as Error).message)}</Quiet> : attempts.length ? <Facts attempts={attempts} hasCheck={!!q.data.has_check} /> : <Quiet>Reading what they did…</Quiet>}
      {alone ? <Quiet data-slot="nothing">One of the two never began, so there is nothing to compare.</Quiet>
        : attempts.length ? <Quiet data-slot="one-try">One try is one try: a second could come out another way.</Quiet> : null}
      <p className="m-0 text-xs">{page}</p>
    </Box>
  );
}
