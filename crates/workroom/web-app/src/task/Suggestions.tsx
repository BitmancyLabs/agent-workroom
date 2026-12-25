// What an agent suggested for an agent's notes and skills (docs/agents.md, "Notes" and "Skills"): each waits in Needs you
// until the person approves it, with other words if they like, or dismisses it. Nothing about an agent changes before that.
//
// The agent may have read a page that told it to suggest something. So its words are shown as plain text, never as
// Markdown, all of them and never folded, above the buttons.
import { useId, useState, type ReactNode } from "react";
import { BookMarked, NotebookPen, TriangleAlert } from "lucide-react";
import { Textarea } from "@/components/ui/textarea";
import { takenOut } from "../lib/api";
import { noteAct, skillParts, suggestionsOf, type Suggestion } from "../lib/agentNotes";
import { lineDiff } from "../lib/compare";
import { ELSEWHERE, useHere } from "../lib/here";
import { place, useNav } from "../lib/route";
import { SkillFields } from "../pages/AgentNotes";
import { TrialSaid, TryFirst } from "./TrySuggestion";
import { CardButton, FromTask, WaitCard } from "./WaitCard";

const MOST = 600;

export function Words({ name, label, quiet, children }: { name: string; label: string; quiet?: boolean; children: string }) {
  return (
    <div data-words={name} className="min-w-0">
      <p className="mb-1 text-xs font-semibold text-muted-foreground">{label}</p>
      <p data-slot="as-it-is" className={quiet ? "text-sm leading-5 whitespace-pre-wrap wrap-anywhere"
        : "rounded-lg border border-solid border-border bg-muted/50 px-3 py-2 text-sm leading-5 whitespace-pre-wrap wrap-anywhere"}>{children}</p>
    </div>
  );
}

function Careful({ children }: { children: ReactNode }) {
  return <p role="note" className="suggestion-careful flex items-start gap-1.5 text-xs text-wb-s-amber"><TriangleAlert className="mt-0.5 size-3.5 flex-none" aria-hidden /><span className="min-w-0 wrap-anywhere">{children}</span></p>;
}

/** What a skill says: what it is for, and its whole text. */
export function SkillWords({ says, label }: { says: string; label: string }) {
  const p = skillParts(says);
  return <>
    {p ? <Words name="about" label="What it is for">{p.about}</Words> : null}
    <Words name="text" label={label}>{p?.text ?? says}</Words>
  </>;
}

/** The lines of a skill that would go and come, each marked; lines that stay are left out, since the whole text is below. */
export function Differences({ was, now }: { was: string; now: string }) {
  const lines = lineDiff(was.split("\n"), now.split("\n")).filter((l) => l.was !== "same" && l.text.trim());
  return (
    <div data-words="differences" className="min-w-0">
      <p className="mb-1 text-xs font-semibold text-muted-foreground">What is different</p>
      <div className="overflow-hidden rounded-lg border border-solid border-border text-sm leading-5">
        {lines.length ? lines.map((l, i) => (
          <p key={i} data-line={l.was} className={`flex gap-2 px-3 py-0.5 ${l.was === "add" ? "bg-wb-s-green-bg text-wb-s-green" : "bg-wb-s-red-bg text-wb-s-red"}`}>
            <span className="flex-none font-mono" aria-hidden>{l.was === "add" ? "+" : "−"}</span>
            <span className="sr-only">{l.was === "add" ? "Added:" : "Taken out:"}</span>
            <span className="min-w-0 whitespace-pre-wrap wrap-anywhere">{l.text}</span>
          </p>
        )) : <p className="px-3 py-2 text-muted-foreground">Only empty lines, or nothing.</p>}
      </div>
    </div>
  );
}

const KINDS = { add: "Suggested note", change: "Suggested change of a note", remove: "Suggested removal of a note", advice: "Advice about an agent" };

export function SuggestionCard({ s }: { s: Suggestion }) {
  const here = useHere();
  const { go } = useNav();
  const [busy, setBusy] = useState(false);
  const [mine, setMine] = useState<string | null>(null);
  const box = useId();
  const skill = s.kind === "skill", what = skill ? "skill" : "note";
  // A new skill whose name was taken meanwhile: there is nothing to approve.
  const taken = s.action === "add" && s.now !== null;
  const lost = s.gone || taken || ((s.action === "change" || s.action === "remove") && s.now === null);
  const send = async (what: "approve" | "dismiss", body: unknown, said: string) => {
    setBusy(true);
    const done = await noteAct(s.org, `/api/suggestions/${s.id}/${what}`, body, said);
    setBusy(false);
    // A key that was taken out of the agent's words makes them the person's, to read over and approve.
    const words = mine ?? s.text, rest = done ? words : takenOut()(words);
    if (rest !== words) setMine(rest);
  };
  // What the card says the note says now goes along: where the file says something else by then, nothing is written.
  const shown = { ...(s.action === "remove" ? {} : { text: mine ?? s.text }), ...(s.now === null ? {} : { was: s.now }) };
  const [trying, setTrying] = useState(false);
  const tryable = !lost && s.action !== "advice" && !s.trial?.runs;
  const approve = () => send("approve", shown,
    s.action === "remove" ? `Removed. ${s.agent_name} is not told ${skill ? "of it" : "it"} in new tasks.` : `Approved. ${s.agent_name} is told ${skill ? "of it" : "it"} from its next task on.`);
  // A task it came from may have moved to another organization with its project: its title stays there.
  const nameOf = (id: number, name: string | null | undefined) => (here && !here.holdsTask(id) ? `a task in ${ELSEWHERE}` : name || undefined);
  const title = { add: `A new ${what} for ${s.agent_name}`, change: `Change a ${what} of ${s.agent_name}`, remove: `Remove a ${what} of ${s.agent_name}`, advice: `Something else would help ${s.agent_name}` }[s.action];
  return (
    <WaitCard className="suggestion" data-suggestion={s.id} data-action={s.action} data-task={s.from_task} tone="blue" icon={skill ? BookMarked : NotebookPen}
      kind={KINDS[s.action].replace("note", what)} project={here?.many ? here.orgs.find((o) => o.id === s.org)?.name || undefined : undefined} ts={s.ts} title={title}
      from={<>
        <FromTask className="suggestion-from" who={s.by_name} id={s.from_task} title={nameOf(s.from_task, s.from_title)} />
        {s.tasks.length ? <span className="suggestion-tasks">{" · based on "}{s.tasks.map((t, i) => <span key={t.id}>{i ? ", " : ""}<a href={`#task-${t.id}`} className="text-foreground underline decoration-border underline-offset-2">{nameOf(t.id, t.title) ?? `task ${t.id}`}</a></span>)}</span> : null}
      </>}
      actions={<>
        {lost ? null : s.action === "advice" ? <>
          <CardButton main className="suggestion-settings" onClick={() => go(place("agents", [s.org, s.agent]))}>Open its settings</CardButton>
          <CardButton className="suggestion-done" disabled={busy} onClick={() => void send("approve", {}, "Marked as done.")}>Done</CardButton>
        </> : <>
          <CardButton main className="suggestion-approve" disabled={busy} onClick={() => void approve()}>{s.action === "remove" ? `Remove the ${what}` : mine === null ? "Approve" : "Approve my words"}</CardButton>
          {s.action === "remove" ? null : <CardButton className="suggestion-edit" disabled={busy} onClick={() => setMine(mine === null ? s.text : null)}>{mine === null ? "Edit" : "Back to its words"}</CardButton>}
        </>}
        <CardButton className="suggestion-dismiss" disabled={busy} onClick={() => void send("dismiss", {}, "Dismissed. The same suggestion is not shown again.")}>Dismiss</CardButton>
        {tryable && !trying ? <CardButton quiet className="suggestion-try" disabled={busy} onClick={() => setTrying(true)}>{s.trial ? "Try it again" : "Try it first"}</CardButton> : null}
      </>}>
      {s.gone ? <Careful>{`${s.agent_name} is not here any more, so there is nothing to change.`}</Careful>
        : taken ? <Careful>{`${s.agent_name} has a skill of this name by now, so this one cannot be added.`}</Careful>
        : lost ? <Careful>{`The ${what} is not there any more, so there is nothing to change.`}</Careful>
        : s.changed ? <Careful>{`The ${what} has changed since this was suggested. Below is ${skill && s.action === "change" ? "how this differs from what it says now" : "what it says now"}.`}</Careful> : null}
      {skill ? <>
        <Words quiet name="name" label="Its name">{s.note}</Words>
        {s.action === "change" && s.now !== null ? <Differences was={s.now} now={mine ?? s.text} /> : null}
        {mine !== null ? <div className="suggestion-skill flex min-w-0 flex-col gap-2"><SkillFields autoFocus says={mine} onChange={setMine} /></div>
          : <SkillWords says={s.action === "remove" ? s.now ?? s.was : s.text} label={s.action === "remove" ? (lost ? "It said" : "It says now") : s.action === "change" ? "The whole text, as it would read" : "The how-to"} />}
      </> : <>
      {s.action === "change" || s.action === "remove" ? <Words name="now" label={lost ? "It said" : "It says now"}>{s.now ?? s.was}</Words> : null}
      {s.action === "remove" ? null : mine === null ? <Words name="text" label={s.action === "advice" ? "Its advice" : s.action === "change" ? "It would say" : "The note"}>{s.text}</Words> : (
        <div className="min-w-0">
          <label htmlFor={box} className="mb-1 block text-xs font-semibold text-muted-foreground">Your words</label>
          <Textarea id={box} autoFocus className="suggestion-text" value={mine} maxLength={MOST} rows={4} onChange={(e) => setMine(e.target.value)} />
        </div>
      )}
      </>}
      <Words quiet name="why" label="Why">{s.why}</Words>
      <Words quiet name="happened" label="What happened">{s.happened}</Words>
      {s.action === "advice" ? <p className="text-xs text-muted-foreground">This is only advice. Nothing changes unless you change it on the agent’s page.</p> : null}
      {s.trial ? <TrialSaid s={s} trial={s.trial} words={s.action === "remove" ? null : mine ?? s.text} /> : null}
      {tryable && trying ? <TryFirst s={s} body={shown} close={() => setTrying(false)} onWords={setMine} /> : null}
    </WaitCard>
  );
}

export function SuggestionCards({ st }: { st: any }) { // eslint-disable-line @typescript-eslint/no-explicit-any
  return <>{suggestionsOf(st).map((s) => <SuggestionCard key={`s${s.id}`} s={s} />)}</>;
}
