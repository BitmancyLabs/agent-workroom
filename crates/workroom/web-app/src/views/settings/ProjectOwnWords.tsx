/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { Textarea } from "@/components/ui/textarea";
import { api } from "../../lib/api";
import { loadState } from "../../lib/appState";
import { takenOut } from "../../lib/keyNotice";
import { openTask } from "../../lib/openTask";
import { hide } from "../../lib/overlay";
import { ownWordsOf, ownWordsUsed, READS } from "../../lib/ownWords";
import { isClosed, isResting, restWhy } from "../../lib/words";
import { CardFoot } from "./cards";

// A quick check for somebody who writes no command: what must always be true of the work, one sentence a line. Asked for
// here and nowhere offered; an agent writes it in a task of its own, where the person sees it work before their yes.
export function ProjectOwnWords({ p, st }: { p: any; st: any }) {
  const own = ownWordsOf(p);
  const task = own ? st?.tasks?.find((t: any) => t.id === own.task) : null;
  const over = task?.state === "merged", open = !!task && !isClosed(task);
  const used = ownWordsUsed(p, own, over);
  // One asked for and then discarded: the sentences are those of the check that is in use.
  const [text, setText] = useState(((task?.state === "discarded" ? own?.used?.sentences : null) ?? own?.sentences ?? []).join("\n"));
  const [why, setWhy] = useState("");
  const [busy, setBusy] = useState(false);
  const show = (id: number) => { hide("project-settings"); openTask(id); };
  const ask = async () => {
    setWhy("");
    if (!text.trim()) { setWhy("Write at least one sentence that must be true of the work."); return; }
    setBusy(true);
    try {
      const made: any = await api("POST", `/api/projects/${p.id}/own-words`, { text });
      await loadState().catch(() => {});
      show(made.task);
    } catch (e) { setText(takenOut()); setWhy((e as Error).message); }
    setBusy(false);
  };
  const shown = own?.shown?.state, changed = !!own?.shown?.changed && !used;
  const stands = open
    ? task.pending ? "It waits for you: the agent asks something in the task."
      : shown === "ready" && !own?.yes ? own?.shown?.changed ? "A task changed its rules since you said yes: see what the new ones catch, then say yes or no." : "It is made, and waits for you: see what it catches, then say yes or no."
      : own?.yes ? "You said yes. It is used once the task that made it is finished."
      : shown === "none" ? "None of these sentences can be checked by a program. The task says why."
      : shown === "not_ready" && task.state !== "working" ? own?.shown?.tree ? "It is not ready: Workroom tried it and it did not work. The task says why." : "The agent stopped and has not written it yet. See what it says in the task."
      : isResting(task) ? restWhy(task)
      : !shown && task.state === "idle" && !task.own_words_tries && !task.line ? "The agent has stopped, and the check is not made yet. See what it says in the task."
      : "An agent is making it. You see it work before it is used."
    : used ? "In use: agents of this project look at their work with it."
    : over && changed ? "Not in use: the rules changed since you said yes. See what the new ones catch, then say yes or no."
    : over && shown === "ready" ? "It is made, and not in use: you have not said yes to it."
    : over && shown ? "It is not in use: it did not work when Workroom tried it. The task says why." : "";
  return (
    <section className="settings-sec" data-section="own-words" id="ps-own-words"><h3 className="text-balance">A quick check in your own words</h3>
      <p className="dim small">Write what must always be true of the work, one sentence to a line. An agent makes a quick check from it, and you see what it catches before you say yes. {`It reads ${READS}, and no other kind.`}</p>
      <Textarea id="ps-own-words-text" className="min-h-28" rows={5} value={text} spellCheck disabled={open} aria-label="What must always be true of the work, one sentence to a line"
        placeholder={"e.g. Every page names the product the same way\nNo link leads to a page that is not there\nEvery table's total is the sum of its rows"}
        onChange={(e) => { setText(e.target.value); setWhy(""); }} />
      <p className="dim small">A program cannot say whether a text sounds friendly, and the check has no internet: such sentences are named, not checked. For those, give a workflow a review step.</p>
      {stands ? <p id="ps-own-words-stands" className="small">{stands}{task ? <> <button type="button" className="link" onClick={() => show(task.id)}>Open the task</button></> : null}</p> : null}
      {open ? null : <CardFoot id="ps-own-words-make" words={own ? "Make it again" : "Make a quick check"} same={busy} why={why} onSave={() => void ask()}>
        <span className="dim small grow">It uses your agent's usage, as any task.</span>
      </CardFoot>}
    </section>
  );
}
