// One of several attempts at the same task, as the page of the work shows it beside the others (pages/Attempts.tsx):
// always the same parts in the same order, so that a part of one stands at the height of the same part of the next. What
// is not there yet says so in its place. No attempt is marked as the better one: the person chooses.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useMemo, useState, type ReactNode } from "react";
import { ChevronRight, ShieldOff } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Pill, type Tone } from "@/components/app/pill";
import { Said } from "@/components/app/said";
import { cn } from "@/lib/utils";
import { act, api } from "../lib/api";
import { attemptName, canStart } from "../lib/attempts";
import { usedWords } from "../lib/attemptUse";
import { Markdown } from "../lib/Markdown";
import { useOpenTask } from "../lib/openTask";
import { queryClient } from "../lib/query";
import { spentWords, useNow } from "../lib/time";
import { capital, failWords, seconds } from "../lib/words";
import { AskCard } from "./Asks";
import { kindsOf } from "../views/agentChoice";
import { modelsOf } from "./chatView";
import { Diff, filesWord, parsePatch } from "./Diff";
import { CheckPill, QuickPill } from "./pills";
import { FilePreview, previewOf } from "./Preview";
import { ShareAskCards, shareAsksOf } from "./Shares";
import { Fold, MD_IN_CARD } from "./WaitCard";

/** The work the attempt is one of, as far as a card needs it. `trial`: it only tries a suggestion, and none is kept;
 *  `tokens`: what they used is said in tokens for all of them. */
export type WorkOf = { open: boolean; trial: boolean; project: string; tokens: boolean; documents: boolean; has_check: boolean; kept_task: number };
/** How many parts a card has: the rows of the page's grid it takes. */
export const partsOf = (work: { has_check: boolean }) => (work.has_check ? 8 : 7);
const FILES_SHOWN = 8;

const TONES: Record<string, Tone> = { "asks you": "amber", "waits for you": "amber", failed: "red", "could not start": "red", interrupted: "amber", working: "primary", kept: "green" };

function Part({ name, title, children, className }: { name: string; title: string; children: ReactNode; className?: string }) {
  return (
    <section data-part={name} aria-label={title} className={cn("flex min-w-0 flex-col gap-1.5 border-0 border-t border-solid border-border px-5 py-3.5", className)}>
      <h3 className="m-0 text-xs font-semibold text-muted-foreground">{title}</h3>
      {children}
    </section>
  );
}
const NotYet = ({ children }: { children: ReactNode }) => <p className="m-0 text-sm text-muted-foreground">{children}</p>;

const inside = (a: any) => attemptName({ n: a.place, name: a.name }, true);

/** Who does it: the named agent, the account or program it runs as, its model and thinking level. An account that runs one
 *  model, as one of a model server does, is said as the form for a new task says it, and not as its program names it. */
function whoWords(st: any, agent: any, project: string): string {
  const models = modelsOf(st?.agent_reports?.[agent.runs_as]);
  const word = agent.model || agent.answered;
  const model = kindsOf(st, project).find((k) => k.word === agent.runs_as)?.model
    || (word ? models.find((m: any) => m.value === word)?.name ?? word : "its default model");
  return [agent.runs_as_name || agent.runs_as, model, agent.effort ? `thinking: ${agent.effort}` : ""].filter(Boolean).join(" · ");
}

function Worked({ a }: { a: any }) {
  const since: number | null = a.worked.since;
  const now = useNow(1000, since !== null) / 1000;
  const total = a.worked.secs + (since === null ? 0 : Math.max(0, Math.floor(now - since)));
  return <span className="wb-num">{a.state === "new" ? "Not yet" : spentWords(total)}</span>;
}

/** What it changed: each file with how much, and one press on a file shows the change itself. */
function Changes({ a, work }: { a: any; work: WorkOf }) {
  const openTask = useOpenTask();
  const c = a.changes;
  const [all, setAll] = useState(false);
  const [shown, setShown] = useState<string | null>(null);
  const parsed = useMemo(() => parsePatch(c.patch), [c.patch]);
  if (c.problem) return <Said className="text-sm text-muted-foreground" text={capital(c.problem)} />;
  if (!c.count) return <NotYet>{a.state === "new" ? "Nothing yet: it has not begun." : a.state === "working" ? "Nothing yet." : work.documents ? "It changed no document." : "It changed no file."}</NotYet>;
  const files: any[] = all ? c.files : c.files.slice(0, FILES_SHOWN);
  const rest = () => openTask(a.task, "changes");
  return (
    <>
      <p className="m-0 text-sm"><span className="font-medium">{work.documents ? `${c.count} document${c.count === 1 ? "" : "s"}` : filesWord(c.count)}</span>
        {work.documents ? null : <span className="wb-num text-muted-foreground">{` · ${c.add} line${c.add === 1 ? "" : "s"} added, ${c.del} taken out`}</span>}</p>
      <ul className="m-0 flex list-none flex-col p-0">
        {files.map((f) => {
          const open = shown === f.path, id = `at-${a.place}-change`;
          const word = f.status === "A" ? "new" : f.status === "D" ? "removed" : "";
          return (
            <li key={f.path} className="min-w-0">
              <button type="button" data-file={f.path} aria-expanded={open} aria-controls={open ? id : undefined} onClick={() => setShown(open ? null : f.path)}
                className="flex min-h-10 w-full items-center gap-2 rounded-md px-1 text-left text-xs hover:bg-muted focus-visible:outline-2 focus-visible:outline-ring">
                <ChevronRight aria-hidden className={cn("size-3.5 flex-none text-muted-foreground transition-transform", open && "rotate-90")} />
                <span className="min-w-0 flex-1 font-mono wrap-anywhere">{f.path}</span>
                {word ? <span className="flex-none text-muted-foreground">{word}</span> : null}
                {f.add === null ? null : <span className="wb-num flex-none"><span className="text-wb-s-green">{`+${f.add}`}</span>{f.del ? <span className="text-wb-s-red">{` −${f.del}`}</span> : null}</span>}
              </button>
              {open ? <div className="legacy pb-2">{shownChange(f)}</div> : null}
            </li>
          );
        })}
      </ul>
      {c.files.length > FILES_SHOWN ? <Button type="button" variant="link" size="sm" className="h-10 self-start px-1" aria-expanded={all} onClick={() => setAll(!all)}>
        {all ? "Show fewer" : `Show all ${c.files.length}`}</Button> : null}
      {c.cut || c.count > c.files.length ? <p className="m-0 text-xs text-muted-foreground">It is too long to be shown whole here.{" "}
        <button type="button" className="min-h-8 font-medium text-foreground underline underline-offset-2" onClick={rest}>{`Open ${inside(a)} for the rest`}</button></p> : null}
    </>
  );
  function shownChange(f: any) {
    const id = `at-${a.place}-change`, one = parsed.find((x) => x.path === f.path);
    if (work.documents || previewOf(f.path)) return <FilePreview id={id} of={{ task: a.task }} path={f.path} head={c.head} />;
    // The last file of a change that was cut is not whole.
    if (one && !(c.cut && one === parsed[parsed.length - 1])) return <Diff elementId={id} files={parsed} file={one.id} />;
    return <p id={id} className="m-0 text-xs text-muted-foreground">This change is too long to be shown here.</p>;
  }
}

/** What it asks, answered right here; or, where what waits is no question, the way to where it is. */
function Asks({ a, st, projectName }: { a: any; st: any; projectName: string }) {
  const openTask = useOpenTask();
  const folders = shareAsksOf(st).some((s: any) => s.task_id === a.task);
  if (!a.asks.length && !folders && a.says !== "waits for you") return <div data-part="asks" />;
  return (
    <div data-part="asks" className="legacy min-w-0 px-5 pb-4 [&_.ask-card]:mt-0">
      {a.asks.map((p: any) => <AskCard key={p.id} p={p} v={a.ask_view} projectName={projectName} speaker={a.ask_view.task?.speaker} />)}
      <ShareAskCards st={st} taskId={a.task} />
      {a.asks.length || folders ? null : <Button type="button" variant="outline" className="wb-press h-10 rounded-full" onClick={() => openTask(a.task)}>{`See what ${inside(a)} waits for`}</Button>}
    </div>
  );
}

/** One attempt. `hidden`: another one is looked at, where there is room for one; `keep`: chooses this one. */
export function AttemptCard({ a, st, work, projectName, hidden, keep }: {
  a: any; st: any; work: WorkOf; projectName: string; hidden: boolean; keep: () => void;
}) {
  const openTask = useOpenTask();
  const [starting, setStarting] = useState(false);
  const begun = a.state !== "new", mine = work.kept_task === a.task;
  const start = async () => {
    setStarting(true);
    await act(() => api("POST", `/api/tasks/${a.task}/start`, {}), null);
    void queryClient.invalidateQueries({ queryKey: ["try"] });
    setStarting(false);
  };
  const why = a.says === "failed" ? failWords(a.last_turn) : a.says === "could not start" ? a.note : a.says === "interrupted" ? a.last_turn?.outcome : a.waits ? capital(a.waits) : "";
  const title = `at-${a.place}-title`;
  return (
    <article data-attempt={a.place} data-task={a.task} data-says={a.says} aria-labelledby={title} hidden={hidden} style={{ gridRow: `span ${partsOf(work)}` }}
      className={cn("wb-lift min-w-0 grid-cols-[minmax(0,1fr)] grid-rows-subgrid gap-0 rounded-2xl border border-solid border-border bg-card text-card-foreground", hidden ? "hidden" : "grid")}>
      <header className="flex min-w-0 flex-col gap-1 px-5 pb-3 pt-5">
        <h2 id={title} className="m-0 font-display text-lg font-semibold tracking-tight">{attemptName({ n: a.place, name: a.name })}</h2>
        {a.agent.named ? <div className="text-sm font-medium wrap-anywhere">{a.agent.named}</div> : null}
        <div data-slot="who" className="text-sm text-muted-foreground wrap-anywhere">{whoWords(st, a.agent, work.project)}</div>
        {a.ask_view.no_sandbox ? <Pill tone="amber" icon={ShieldOff} className="self-start" title="It runs as you, and can read whatever you can, the other attempts too">no sandbox</Pill> : null}
      </header>
      <div data-part="stands" className="flex min-w-0 flex-col gap-1.5 px-5 pb-3.5">
        <Pill tone={TONES[a.says] ?? "muted"} data-slot="stands" className="self-start">{capital(a.says)}</Pill>
        {why ? <Said className="text-xs text-muted-foreground wrap-anywhere" text={why} /> : null}
      </div>
      <Asks a={a} st={st} projectName={projectName} />
      <Part name="said" title="What it said last">
        {a.said ? <Fold><Markdown text={a.said} className={MD_IN_CARD} /></Fold> : <NotYet>{begun ? "Nothing yet." : "Nothing yet: it has not begun."}</NotYet>}
        {a.said_cut ? <button type="button" className="min-h-8 self-start text-xs font-medium underline underline-offset-2" onClick={() => openTask(a.task)}>{`Open ${inside(a)} for the rest of it`}</button> : null}
      </Part>
      <Part name="changes" title="What it changed"><Changes a={a} work={work} /></Part>
      {work.has_check ? <Part name="check" title="What the project’s check said">
        {a.check || a.quick_check ? <div className="legacy flex flex-wrap items-center gap-2 text-xs text-muted-foreground"><CheckPill c={a.check} />
          {a.check?.duration_ms ? <span className="wb-num">{seconds(a.check.duration_ms)}</span> : null}<QuickPill q={a.quick_check} />
          {a.check?.why ? <Said className="basis-full" text={capital(a.check.why)} /> : null}</div> : <NotYet>It has not run yet.</NotYet>}
      </Part> : null}
      <Part name="used" title="Time and use">
        <dl className="m-0 grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1 text-sm">
          <dt className="text-muted-foreground">Worked</dt><dd className="m-0"><Worked a={a} /></dd>
          <dt className="text-muted-foreground">Used</dt><dd data-slot="used" className="wb-num m-0 wrap-anywhere">{usedWords(a, work.tokens, true)}</dd>
        </dl>
      </Part>
      <div data-part="actions" className="flex flex-wrap items-center gap-2 border-0 border-t border-solid border-border px-5 py-3.5">
        {work.open && !work.trial && begun && a.state !== "discarded" ? <Button type="button" data-act="keep" variant="outline" className="wb-press h-10 rounded-full px-4" aria-label={`Keep this one: ${inside(a)}`} onClick={keep}>Keep this one</Button> : null}
        {work.open && canStart(a) ? <Button type="button" data-act="start" variant="outline" className="wb-press h-10 rounded-full px-4" disabled={starting} aria-label={`Start ${inside(a)}`} onClick={() => void start()}>{starting ? "Starting…" : "Start it"}</Button> : null}
        <Button type="button" data-act="open" variant={mine ? "default" : "ghost"} className="wb-press h-10 rounded-full px-4" aria-label={mine ? `Open the kept one: ${inside(a)}` : `Open ${inside(a)}`} onClick={() => openTask(a.task)}>{mine ? "Open the kept one" : "Open it"}</Button>
      </div>
    </article>
  );
}
