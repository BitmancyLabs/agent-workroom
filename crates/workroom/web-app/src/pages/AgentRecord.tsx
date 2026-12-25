// How an agent has done over time: its tasks, what was sent back and why, the person's later messages, what it cost, and
// the same before and after its file last changed. It says what happened and judges nobody: no grade, no share, no order.
// Work done with no named agent has the same record, under the login it ran as (`OtherWork`, on the Agents page).
import { useState, type ReactNode } from "react";
import { ChevronRight, CircleHelp, History, UserRoundX } from "lucide-react";
import { Button } from "@/components/ui/button";
import { AgentAvatar } from "@/components/workbench/agent-avatar";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import { Segmented } from "@/components/app/form";
import { Pill } from "@/components/app/pill";
import { dollars, NOT_KNOWN } from "@/lib/figures";
import { cn } from "@/lib/utils";
import { useOpenTask } from "../lib/openTask";
import { ago, dateTime } from "../lib/time";
import {
  changeWords, count, givenWords, notKeptWords, reasons, shortLine, useTrackRecord, useTrackRecords, type Numbers, type Short, type TaskRow, type TrackRecord, type Who,
} from "../lib/trackRecord";

const FEW = 8;

/** A part of the record under its own small heading. */
function Part({ name, title, children }: { name: string; title: string; children: ReactNode }) {
  return (
    <div data-part={name} className="flex min-w-0 flex-col gap-2 px-4 py-3">
      <h4 className="text-sm font-semibold">{title}</h4>
      {children}
    </div>
  );
}

function Figure({ name, label, value, children }: { name: string; label: string; value: ReactNode; children: ReactNode }) {
  return (
    <div data-figure={name} className="min-w-0">
      <dt className="text-xs font-medium text-muted-foreground">{label}</dt>
      <dd className={cn("wb-num font-display font-semibold tracking-tight", value === NOT_KNOWN ? "text-lg leading-8" : "text-2xl")}>{value}</dd>
      <dd className="text-xs text-pretty text-muted-foreground">{children}</dd>
    </div>
  );
}

const outcomes = (n: Numbers) =>
  [`${n.finished} finished`, n.dropped ? `${n.dropped} dropped` : "", n.open ? `${n.open} still open` : ""].filter(Boolean).join(", ");
const missing = (n: Numbers) => (n.cost.turns_without_cost ? `${count(n.cost.turns_without_cost, "turn")} of ${n.cost.turns} reported no cost` : "");

/** Whether there is anything to say: an attempt that was not kept is no task, and still was some work. */
const hasWork = (n: Numbers) => !!(n.tasks || givenWords(n) || n.cost.not_kept);

/** What it cost beside the tasks: "attempts that were not kept: $1.20". */
function NotKept({ n }: { n: Numbers }) {
  const k = n.cost.not_kept!;
  return <>{`${notKeptWords(n)}: `}<span className="wb-num font-semibold">{dollars(k.usd)}</span>
    {k.usd !== null && k.turns_without_cost ? `, and ${count(k.turns_without_cost, "turn")} of these reported no cost` : ""}</>;
}

/** The same numbers in short, to hold two or more beside each other. */
function Block({ name, title, note, n }: { name: string; title: string; note?: string; n: Numbers }) {
  const why = reasons(n).filter((r) => r.n).map((r) => `${r.n} ${r.short}`).join(", ");
  const facts: [string, string][] = [
    ["Finished", `${n.finished} of ${n.tasks}`], ["Dropped", String(n.dropped)], ["Open", String(n.open)],
    ["Sent back", count(n.sent_back.times, "time")], ["Follow-ups", String(n.follow_ups)],
    ["Cost", dollars(n.cost.usd)], ["For each finished", dollars(n.cost.each_finished)],
  ];
  return (
    <div data-block={name} className="min-w-0 rounded-xl border bg-card p-3">
      <p className="text-sm font-semibold break-words">{title}</p>
      {note ? <p className="text-xs text-muted-foreground">{note}</p> : null}
      {hasWork(n) ? (
        <>
          <dl className="mt-2 grid grid-cols-[repeat(auto-fill,minmax(6.5rem,1fr))] gap-x-3 gap-y-2">
            {facts.map(([label, value]) => (
              <div key={label} className="min-w-0">
                <dt className="text-xs text-muted-foreground">{label}</dt>
                <dd className="wb-num text-sm font-semibold">{value}</dd>
              </div>
            ))}
          </dl>
          {why || missing(n) || n.cost.earlier ? (
            <p className="mt-2 text-xs text-muted-foreground">
              {[why && `Sent back: ${why}.`, missing(n) && `${missing(n)}.`, n.cost.earlier && `${count(n.cost.earlier.tasks, "task")} counted the older way ${n.cost.earlier.tasks === 1 ? "is" : "are"} not in the cost.`].filter(Boolean).join(" ")}
            </p>
          ) : null}
          {givenWords(n) ? <p data-given className="mt-2 text-xs text-muted-foreground">{givenWords(n)}</p> : null}
          {n.cost.not_kept ? <p data-not-kept className="mt-1 text-xs text-muted-foreground">Of the cost, <NotKept n={n} /></p> : null}
        </>
      ) : <p className="mt-1 text-sm text-muted-foreground">No work yet.</p>}
    </div>
  );
}

function CostPart({ n }: { n: Numbers }) {
  const { cost } = n, of = cost.each_finished_of, was = cost.earlier;
  return (
    <Part name="cost" title="Cost">
      <ul className="flex flex-col gap-1.5 text-sm">
        <li data-cost="all">
          {cost.usd === null ? `What all of it cost is not known${missing(n) ? `: ${missing(n)}` : ""}.` : <>
            <span className="wb-num font-semibold">{dollars(cost.usd)}</span> for all of it, as its programs reported.
            {missing(n) ? ` ${missing(n)}, so it was more.` : ""}
          </>}
        </li>
        <li data-cost="each">
          {cost.each_finished === null ? `What a finished task cost is not known: ${n.finished ? "no finished task’s cost is known in full" : "none is finished yet"}.`
            : <><span className="wb-num font-semibold">{dollars(cost.each_finished)}</span>{` for each finished task, from ${count(of.finished, "finished task")}${of.dropped ? ` and what ${count(of.dropped, "dropped one")} cost` : ""}.`}</>}
          {cost.each_finished !== null && of.left_out ? ` ${count(of.left_out, "more task")} left out: part of the cost is not known.` : ""}
        </li>
        {cost.not_kept ? <li data-cost="not-kept">Of all of it, <NotKept n={n} />.</li> : null}
        {was ? (
          <li data-cost="earlier" className="rounded-xl bg-muted px-3 py-2 text-muted-foreground">
            Apart from these: <span className="wb-num font-semibold text-foreground">{dollars(was.usd)}</span> reported in {count(was.tasks, "task")} with turns from before Workroom
            counted all that an agent uses, or where it can’t tell. That is too low, some of it by more than half, so it is in no other cost here: newer work would look dearer than it is.
          </li>
        ) : null}
        {n.turns_cut ? (
          <li data-cost="cut" className="text-muted-foreground">
            {count(n.turns_cut, "turn")} did not come to {n.turns_cut === 1 ? "its" : "their"} end: stopped, cut by a restart, refused or failed. What {n.turns_cut === 1 ? "it" : "they"} cost counts; the cut itself counts against nobody.
          </li>
        ) : null}
      </ul>
    </Part>
  );
}

function Changes({ changes, kindName }: { changes: NonNullable<TrackRecord["changes"]>; kindName: (k: string) => string }) {
  const [all, setAll] = useState(false);
  const { dates, latest } = changes;
  if (!dates.length || !latest) return <Part name="changes" title="What changed in it"><p className="text-sm text-muted-foreground">Its instructions, notes, model, login, tools and what it may do without asking have not changed since Workroom keeps track.</p></Part>;
  return (
    <Part name="changes" title="What changed in it">
      <ul className="flex flex-col gap-1.5 text-sm">
        {(all ? dates : dates.slice(0, 3)).map((d) => (
          <li key={d.ts} data-change={d.ts} className="flex min-w-0 flex-wrap gap-x-3">
            <time className="wb-num font-mono text-xs leading-5 text-muted-foreground">{dateTime(d.ts)}</time>
            <span className="min-w-0 break-words">{d.what.map((c) => changeWords(c, kindName)).join("; ")}</span>
          </li>
        ))}
      </ul>
      {dates.length > 3 && !all ? <Button type="button" variant="link" className="h-auto self-start p-0" onClick={() => setAll(true)}>Show all {dates.length} changes</Button> : null}
      <p className="mt-1 text-xs text-muted-foreground">All its work, whatever the period above, before and after the latest change. Different work can move these numbers more than the change did.
        {latest.tasks_on_both_sides ? ` ${count(latest.tasks_on_both_sides, "task")} left out: worked on both before and after, or it is not known which.` : ""}</p>
      <div className="grid gap-2 @min-[34rem]/record:grid-cols-2">
        <Block name="before" title="Before" note={`Until ${dateTime(latest.ts)}`} n={latest.before} />
        <Block name="after" title="After" note={`Since ${dateTime(latest.ts)}`} n={latest.after} />
      </div>
    </Part>
  );
}

const TONES = { finished: "green", dropped: "muted", open: "primary" } as const;
function Tasks({ rows, total }: { rows: TaskRow[]; total: number }) {
  const openTask = useOpenTask();
  const [all, setAll] = useState(false);
  return (
    <Part name="tasks" title="The tasks behind these numbers">
      <ul className="-mx-2 flex flex-col">
        {(all ? rows : rows.slice(0, FEW)).map((t) => (
          <li key={t.id}>
            <button type="button" data-task={t.id} disabled={t.elsewhere} onClick={() => openTask(t.id)}
              className="flex min-h-10 w-full min-w-0 items-center gap-3 rounded-lg px-2 py-1.5 text-left enabled:hover:bg-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
              <span className="min-w-0 flex-1">
                <span className="block truncate text-sm font-medium" title={t.title}>{t.elsewhere ? `#${t.id}, in another organization now` : t.title}</span>
                <span className="block text-xs text-muted-foreground">
                  {[t.project, ago(t.last_ts), t.sent_back ? `sent back ${count(t.sent_back, "time")}` : "", t.follow_ups ? count(t.follow_ups, "follow-up") : "",
                    t.cost_usd === null ? "cost not known" : `${dollars(t.cost_usd)}${t.cost_whole ? "" : ", counted the older way"}`].filter(Boolean).join(" · ")}
                </span>
              </span>
              <Pill tone={TONES[t.outcome]} className="flex-none">{t.outcome}</Pill>
              <ChevronRight className={cn("size-4 flex-none text-muted-foreground", t.elsewhere && "invisible")} aria-hidden />
            </button>
          </li>
        ))}
      </ul>
      {rows.length > FEW && !all ? <Button type="button" variant="outline" className="rec-more h-9 self-start rounded-full" onClick={() => setAll(true)}>Show {rows.length === total ? `all ${total}` : `the newest ${rows.length} of ${total}`}</Button> : null}
    </Part>
  );
}

/** The record of one agent, or of the work of one login. */
export function AgentRecord({ org, who, kindName }: { org: string; who: Who; kindName: (kind: string) => string }) {
  const [days, setDays] = useState("");
  const q = useTrackRecord(org, who, days);
  const r = q.data, n = r?.numbers;
  return (
    <section id="ag-record" aria-labelledby="ag-record-h" aria-busy={q.isFetching || undefined} data-days={days || "all"} className="@container/record flex min-w-0 flex-col gap-2">
      <div className="flex flex-wrap items-center gap-2 px-1">
        <History className="size-4 text-muted-foreground" aria-hidden />
        <h3 id="ag-record-h" className="mr-auto font-display text-base font-bold tracking-tight">Track record</h3>
        <Segmented name="record-days" label="Period" value={days} onChange={setDays} options={[{ value: "30", label: "Last 30 days" }, { value: "", label: "Everything" }]} />
      </div>
      <p className="px-1 text-xs text-muted-foreground">What happened with the work, not a grade: the kind of work moves these numbers more than who does it.{days ? " Each task worked on in the last 30 days, counted whole." : ""}</p>
      <div className="flex min-w-0 flex-col divide-y rounded-2xl border bg-background/60">
        {q.isError ? <ErrorState name="track-record" title="The track record didn’t load" body={(q.error as Error).message} onRetry={() => void q.refetch()} />
          : !r || !n ? <LoadingRows rows={3} label="Counting the work" />
          : <>
            {r.counting ? <p role="status" className="rec-counting px-4 py-3 text-sm text-muted-foreground">Older work is still being counted. These numbers will change.</p> : null}
            {!hasWork(n) ? <p className="rec-none px-4 py-3 text-sm text-muted-foreground">{days ? `No task was worked on in the last 30 days.` : "No task yet. The record begins with the first one."}</p> : <>
              <dl className="grid grid-cols-[repeat(auto-fit,minmax(8.5rem,1fr))] gap-4 px-4 py-3">
                <Figure name="tasks" label="Tasks" value={n.tasks}>{outcomes(n)}</Figure>
                <Figure name="sent-back" label="Sent back" value={count(n.sent_back.times, "time")}>{n.sent_back.times ? `in ${n.sent_back.tasks} of ${count(n.tasks, "task")}` : "no work came back"}</Figure>
                <Figure name="follow-ups" label="Follow-ups" value={n.follow_ups}>your later messages; many are new wishes</Figure>
                <Figure name="cost" label="Cost for each finished task" value={dollars(n.cost.each_finished)}>{n.cost.usd !== null ? `${dollars(n.cost.usd)} reported in all` : n.cost.earlier ? "see Cost, below" : "no turn reported a cost"}</Figure>
              </dl>
              {givenWords(n) ? <p id="rec-given" className="px-4 py-3 text-sm">{givenWords(n)}</p> : null}
              <Part name="reasons" title="Why work was sent back">
                <ul className="flex flex-col gap-1 text-sm">
                  {reasons(n).map((x) => (
                    <li key={x.key} data-reason={x.key} className="flex items-baseline gap-3"><span className="min-w-0 flex-1">{x.words}</span><span className={cn("wb-num font-semibold", !x.n && "text-muted-foreground")}>{x.n}</span></li>
                  ))}
                </ul>
              </Part>
              <CostPart n={n} />
              <Part name="models" title="By program and model">
                <div className="flex flex-col gap-2">
                  {r.by_model.map((m) => (
                    <Block key={`${m.kind}/${m.model}`} name={m.model || m.kind} title={[m.kind_name, m.model || "model not reported"].join(" · ")} n={m.numbers}
                      note={m.tasks_of_several ? `${count(m.tasks_of_several, "task")} also ran on another, so ${m.tasks_of_several === 1 ? "it is" : "they are"} not in the cost for each finished task` : undefined} />
                  ))}
                </div>
              </Part>
            </>}
            {r.changes && (hasWork(n) || r.changes.dates.length) ? <Changes changes={r.changes} kindName={kindName} /> : null}
            {r.tasks.length ? <Tasks key={days} rows={r.tasks} total={n.tasks} /> : null}
          </>}
      </div>
    </section>
  );
}

// ------------------------------------------------------------------ work with no named agent

const sameWho = (a: Who | null, b: Who) => JSON.stringify(a) === JSON.stringify(b);

/** Under the agents: work done with none of them, by login; and that of agents that are gone. Nothing where there is none. */
export function OtherWork({ org, open, onOpen, alone }: { org: string; open: Who | null; onOpen: (who: Who) => void; alone: boolean }) {
  const list = useTrackRecords(org).data;
  if (!list) return null;
  const gone = list.agents.filter((a) => !a.current);
  const card = (who: Who, name: string, about: string, n: Short, icon: ReactNode) => (
    <button key={JSON.stringify(who)} type="button" data-work={Object.values(who).join("/")} onClick={() => onOpen(who)}
      className={cn("rec-open wb-enter flex min-w-0 items-center gap-3 rounded-2xl border bg-card p-3 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
        sameWho(open, who) ? "border-primary/50 bg-primary/5" : "wb-lift wb-hover-lift")}>
      {icon}
      <span className="min-w-0 flex-1">
        <span className="block truncate font-semibold">{name}</span>
        <span className="block truncate text-xs text-muted-foreground">{about}</span>
        <span className="rec-line block truncate text-xs">{shortLine(n)}</span>
      </span>
      <ChevronRight className="size-4 flex-none text-muted-foreground" aria-hidden />
    </button>
  );
  const sign = (Icon: typeof CircleHelp) => <span className="grid size-10 flex-none place-items-center rounded-full bg-muted text-muted-foreground"><Icon className="size-4" aria-hidden /></span>;
  const cards = cn("grid gap-3", alone && "grid-cols-[repeat(auto-fill,minmax(min(100%,20rem),1fr))]");
  return (
    <>
      {list.logins.length || list.unknown ? (
        <section id="other-work" aria-labelledby="other-work-h" className="mt-3 flex min-w-0 flex-col gap-3">
          <div>
            <h2 id="other-work-h" className="font-display text-xl font-bold tracking-tight text-balance">Work with no named agent</h2>
            <p className="max-w-prose text-sm text-muted-foreground">Tasks started without picking an agent, by the login they ran as.</p>
          </div>
          <div className={cards}>
            {list.logins.map((l) => card({ login: l.login }, l.name, l.name === l.login ? "Login" : `Login ${l.login}`, l, <AgentAvatar name={l.name} className="size-10 text-xs" />))}
            {list.unknown ? card({ unknown: "1" }, "Agent not known", "Older turns, from before Workroom kept who took them", list.unknown, sign(CircleHelp)) : null}
          </div>
        </section>
      ) : null}
      {gone.length ? (
        <section id="gone-agents" aria-labelledby="gone-agents-h" className="mt-3 flex min-w-0 flex-col gap-3">
          <h2 id="gone-agents-h" className="font-display text-xl font-bold tracking-tight text-balance">Agents no longer here</h2>
          <div className={cards}>
            {gone.map((a) => card({ agent: a.agent, life: String(a.life) }, a.name, a.ended_ts ? `Removed ${ago(a.ended_ts)} ago` : "An earlier agent of this name", a, sign(UserRoundX)))}
          </div>
        </section>
      ) : null}
    </>
  );
}
