// What a quick check made from the person's own sentences does, shown before they say yes to it: for each sentence one
// file of theirs that it lets through and one made-up mistake that it catches, both tried by Workroom, or why no program
// can check it. In the conversation of the task that made it, and no code in sight.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { ListChecks, LoaderCircle } from "lucide-react";
import { act, api } from "../lib/api";
import { loadState } from "../lib/appState";
import { useKeptWords } from "../lib/keyNotice";
import { OWN_COMMAND, ownWordsOf, ownWordsUsed, ownWordsWaits, type OwnRow } from "../lib/ownWords";
import { place } from "../lib/route";
import { finishLabel, goesOnline } from "../lib/words";
import { CardButton, Fold, WaitCard } from "./WaitCard";

const more = (all: number | undefined, some: string[] | undefined) => (all ?? 0) - (some?.length ?? 0);

/** What it finds in their own files as they are: theirs to read, and no fault of the check. */
function Now({ r }: { r: OwnRow }) {
  if (r.finds === undefined) return null;
  return <>
    <span className="own-now">{r.finds ? `In your files as they are now it finds ${r.finds === 1 ? "one thing" : `${r.finds} things`}:` : "In your files as they are now it finds nothing."}</span>
    {r.found?.map((f, i) => <span key={i} className="border-0 border-l-2 border-solid border-border pl-3">{f}</span>)}
    {r.found?.length && more(r.finds, r.found) ? <span>{`and ${more(r.finds, r.found)} more`}</span> : null}
    {r.misses ? <span className="own-missed">{`It cannot check ${r.misses === 1 ? "one place" : `${r.misses} places`}${r.missed?.length ? `: ${r.missed.join("; ")}` : ""}${r.missed?.length && more(r.misses, r.missed) ? `; and ${more(r.misses, r.missed)} more` : ""}.`}</span> : null}
    {r.left ? <span>{`There was no time to look at ${r.left} more of your files.`}</span> : null}
  </>;
}

function Row({ r }: { r: OwnRow }) {
  return (
    <li className="flex min-w-0 flex-col gap-1 wrap-anywhere" data-can={r.can ? "yes" : r.needs}>
      <span className="font-medium text-foreground">{r.sentence}</span>
      {r.can ? <>
        <span>{r.example ? `Lets through: ${r.example}` : "None of your files keeps to this yet."}</span>
        <span>{r.becomes ? `If ${r.place} of ${r.file} said “${r.becomes}”` : `If ${r.place} of ${r.file} were empty`}{", it says:"}</span>
        <span className="own-says border-0 border-l-2 border-solid border-border pl-3 text-foreground">{r.says}</span>
        <Now r={r} />
      </> : r.needs === "internet" ? <span>{`Not checked: it needs the internet, which the check does not have. ${r.why ?? ""}`}</span>
        : <span>{`Not checked: a program cannot judge it. ${r.why ?? ""} `}<a href={`#${place("workflows")}`}>A review step in a workflow</a> can: an agent reads the work with your sentence in hand.</span>}
    </li>
  );
}

/** `onFinish`: the page's own Finish, when the task can be finished now. After the yes it is what is left to do, and on a
 *  phone the page's button for it is far from this card. */
export function OwnWordsCard({ project, task, asks, onFinish }: { project: any; task: any; asks: number; onFinish?: () => void }) {
  const [busy, setBusy] = useState(false);
  const kept = useKeptWords();
  const own = ownWordsOf(project);
  const shown = own?.task === task.id ? own?.shown : null;
  const waits = ownWordsWaits(own, task, asks);
  if (waits) return (
    <WaitCard id="own-words" className="mt-2 max-w-3xl" data-state={waits.state} tone={waits.state === "asks" ? "amber" : "grey"} icon={["asks", "stands"].includes(waits.state) ? ListChecks : LoaderCircle}
      kind="Your quick check" title={waits.title} actions={<span className="text-sm text-muted-foreground wrap-anywhere">{waits.words}</span>} />
  );
  if (!own || !shown || task.state === "working" || task.state === "discarded") return null;
  const can = shown.rows.filter((r) => r.can).length, all = shown.rows.length;
  const used = ownWordsUsed(project, own, true);
  // The button that brings the task's work into the project, by its own words.
  const last = project.history ? "Keep the work" : finishLabel(project.base_branch, goesOnline(project, task));
  const run = async (what: () => Promise<unknown>, ok: string) => {
    setBusy(true);
    await act(what, ok);
    await loadState().catch(() => {});
    setBusy(false);
  };
  const yes = () => run(() => api("POST", `/api/projects/${project.id}/own-words/yes`, { tree: shown.tree }),
    task.state === "merged" ? "In use from now on." : `Your yes is kept. Now press ${last}.`);
  const written = shown.state !== "not_ready" || !!shown.tree;
  const mend = () => run(() => kept(written
    ? shown.ask || `Workroom tried the quick check, and it is not ready: ${shown.why}\n\nMend this. Run no command: Workroom tries it again when your turn is over.`
    : "The quick check is not written yet. Write it now, as I asked at the start of this task.",
  (text) => api("POST", `/api/tasks/${task.id}/prompt`, { text })), written ? "The agent mends it." : "The agent goes on.");
  const other = project.quick_check && project.quick_check !== OWN_COMMAND;
  const ready = shown.state === "ready";
  const rows = <ul className="m-0 flex list-none flex-col gap-4 p-0 text-sm leading-5 text-muted-foreground">{shown.rows.map((r) => <Row key={r.sentence} r={r} />)}</ul>;
  return (
    <WaitCard id="own-words" className="mt-2 max-w-3xl" data-state={own.yes ? "yes" : shown.state} tone={ready ? "blue" : "grey"} icon={ListChecks}
      kind={shown.changed && !used ? "The rules changed since you said yes" : ready ? "Your quick check, tried" : shown.state === "none" ? "No quick check from these sentences" : "Your quick check is not ready"}
      title={ready ? `It can check ${can} of your ${all} ${all === 1 ? "sentence" : "sentences"}` : shown.state === "none" ? "A program can check none of your sentences" : written ? shown.slow ? "It could not be tried to its end" : shown.over ? "It could not be made to work" : "It did not work when Workroom tried it" : "The agent has not written it yet"}
      actions={ready ? own.yes || used ? <>
          {!used && onFinish ? <CardButton main id="own-words-finish" disabled={busy} onClick={onFinish}>{last}</CardButton> : null}
          <span className="self-center text-sm">{used ? "In use: agents of this project look at their work with it." : `You said yes. It is used once you press ${last}.`}</span></>
        : <><CardButton main id="own-words-yes" disabled={busy} onClick={() => void yes()}>Yes, use it</CardButton>
          <span className="self-center text-xs text-muted-foreground">Nothing uses it until you say yes. To change it, tell the agent below.</span></>
        : shown.state === "none" ? <span className="text-xs text-muted-foreground">Nothing is set. You can discard this task.</span>
        : task.state === "merged" ? <span className="text-xs text-muted-foreground">It is not in use. You can make it again in the project's settings.</span>
        : shown.slow ? <span className="text-sm text-muted-foreground">The agent cannot mend this. Put a smaller copy of the file in the project, or tell the agent below to try the check on another file.</span>
        : <CardButton main id="own-words-mend" disabled={busy} onClick={() => void mend()}>{written ? "Ask the agent to mend it" : "Ask the agent to write it"}</CardButton>}>
      {/* Whole until they answer: nobody says yes with what is not checked folded away. */}
      {shown.changed && !used ? <p className="m-0 text-sm wrap-anywhere">No agent uses the new rules until you say yes to them.</p> : null}
      {ready && !own.yes && !used ? rows : <Fold>{shown.state === "not_ready" ? !written ? null : <p className="m-0 text-sm text-muted-foreground wrap-anywhere">{shown.over ? `The agent mended its rules three times, and this still does not work: ${shown.why.replace(/\.$/, "")}. Say it in other words below, or tell the agent what to leave out.` : shown.why}</p> : rows}</Fold>}
      {ready && other && !own.yes ? <p className="m-0 text-xs text-muted-foreground">It takes the place of the quick check this project has now.</p> : null}
    </WaitCard>
  );
}
