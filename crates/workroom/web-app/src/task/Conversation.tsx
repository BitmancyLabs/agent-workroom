// The conversation as the person reads it: the blocks buildConversation makes, drawn with the page's own classes.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { chipLetters } from "../chat/attach";
import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { hm, spentWords } from "../lib/time";
import { agentName } from "../lib/words";
import { NOTE_MAX, stepText, sumSteps, type Block, type Item, type Step } from "./conversation";
import { Markdown } from "../lib/Markdown";
import { act, api } from "../lib/api";
import { attemptOf } from "../lib/attempts";
import { useKeptWords } from "../lib/keyNotice";
import { openProjectSettings } from "../lib/openSettings";
import { ONLY_MARKS } from "../lib/marks";
import { SaidMarks } from "./SaidMarks";
import { OWN_COMMAND } from "../lib/ownWords";
import { readTask } from "../lib/queries";
import { toast } from "../lib/toast";
import { Said } from "@/components/app/said";
import { useConfirm, type ConfirmAsk } from "@/components/workbench/confirm";
import { plainWhy } from "../lib/plain";
import { Begun, StartFrom } from "./StartFrom";
import { AlwaysWhere } from "./AlwaysWhere";
import { AskVersions, GetVersions } from "./versions";
import { Behind } from "./Newest";

function StepRow({ s }: { s: Step }) {
  const [open, setOpen] = useState(s.open);
  useEffect(() => { if (s.open) setOpen(true); }, [s.open]);
  return (
    <div className={`step${s.out ? " has-out" : ""}`} data-cat={s.cat} data-kind={s.think ? "think" : "tool"} data-state={s.state || undefined}>
      <button type="button" className="step-line" aria-expanded={open && !!s.out} title={s.title || undefined} onClick={() => { if (s.out) setOpen(!open); }}>
        <span className="step-dot" aria-hidden="true" /><span className="step-text">{stepText(s)}</span><span className={`step-tag ${s.state}`}>{s.tag}</span>
      </button>
      {s.detail ? <div className="step-cmd mono">{s.detail}</div> : null}
      {/* What it thought is Markdown, as what it says is; what a tool printed is shown as it was printed. */}
      {s.think ? open && s.out ? <div className="step-out"><Markdown text={s.out} /></div> : null
        : <pre className="step-out" hidden={!open || !s.out}>{s.out}</pre>}
    </div>
  );
}

function Steps({ steps }: { steps: Step[] }) {
  const { sum, waiting, refused, failed, stopped } = sumSteps(steps);
  return (
    <details className="steps" data-kind="steps">
      <summary><span className="steps-sum">{sum}</span><span className="steps-state">
        {waiting ? <span className="pill warn">waiting for you</span> : null}
        {refused ? <span className="bad">{`${refused} refused`}</span> : null}
        {failed ? <span className="bad">{`${failed} failed`}</span> : null}
        {stopped ? <span className="dim">{`${stopped} not run`}</span> : null}
      </span></summary>
      <div className="steps-list">{steps.map((s) => <StepRow key={s.key} s={s} />)}</div>
    </details>
  );
}

function Chip({ ic, name, title }: { ic: string; name: string; title: string }) {
  return <span className="cm-chip" title={title}><span className="ic">{ic}</span><span className="nm">{name}</span></span>;
}

// A file or picture that went with a message: one saved in the work copy says where.
export function AttachedChip({ a }: { a: any }) {
  const size = `${Math.max(1, Math.round((a.size ?? 0) / 1024))} KB`;
  return <Chip ic={/^image\/(png|jpeg|gif|webp)$/.test(a.type) ? "img" : chipLetters(String(a.name))} name={a.name}
    title={a.path ? `${a.name} · ${size} · saved in the work copy at ${a.path}` : a.not_saved ? `${a.name} · ${size} · not saved: ${a.not_saved}` : `${a.name} · ${size}`} />;
}

function ItemView({ item }: { item: Item }) {
  // What Ctrl K finds is an event's words: its number is on what shows them (the item's key is "e" and the number).
  const entry = item.key.slice(1);
  switch (item.t) {
    case "steps": return <Steps steps={item.steps} />;
    case "you": {
      const sent = [
        ...item.attachments.map((a: any, i: number) => <AttachedChip key={`a-${i}-${a.name}`} a={a} />),
        ...item.mentions.map((m) => <Chip key={`m-${m}`} ic="@" name={m} title="Pointed at in the work copy" />)];
      return <div data-kind="prompt" data-entry={entry}>
        {item.from != null ? <StartFrom message={item.from} /> : null}
        {sent.length ? <div className="sent-with">{sent}</div> : null}
        <SaidMarks marks={item.marks} />
        {item.marks?.length && item.text === ONLY_MARKS ? null : <div className="say">{item.text}</div>}
        {item.steered ? <div className="dim small steered">Sent while it worked: it went in after a step</div> : null}
      </div>;
    }
    // The agent's words are Markdown; an answer the person picked stays as they gave it.
    case "say": return item.kind === "say"
      ? <div className="say md-say" data-kind={item.kind} data-entry={entry}><Markdown text={item.text} /></div>
      : <div className="say" data-kind={item.kind} data-entry={entry}>{item.text}</div>;
    case "asked": return <div className="say asked md-say" data-kind="ask" data-entry={entry}><span className="asked-label">Asks you</span>{item.questions.length > 1 ? <ol className="asked-list">{item.questions.map((q, i) => <li key={i}><Markdown text={q} /></li>)}</ol> : <Markdown text={item.questions[0] ?? ""} />}</div>;
    case "event": return <div className="event" data-kind={item.kind}>{item.text}</div>;
  }
}

// The task's copy of the project is too big for the agent: what happened, what the person can do, and a button for each
// big part that can be removed from the copy. They are asked first, with what it is and whether it can come back. The
// words are for someone who may know nothing of git, builds or sandboxes; what is technical is under Details.
type Big = (Block & { t: "tooBig" })["items"][number];

function TooBig({ b }: { b: Block & { t: "tooBig" } }) {
  const [busy, setBusy] = useState("");
  const [dialog, confirm] = useConfirm();
  const go = async (x: Big) => {
    if (!await confirm(deleteAsk(x))) return;
    setBusy(x.path);
    await act(() => api("POST", `/api/tasks/${b.task}/clear`, { path: x.path }));
    setBusy("");
  };
  const left = b.done ? [] : b.items.filter((x) => !x.gone);
  return <div className="event warn too-big" data-kind="note">
    <span className="too-big-lead">{b.text}</span>
    {!b.done && b.ways.length ? <ul className="too-big-ways">{b.ways.map((way) => <li key={way}>{way}</li>)}</ul> : null}
    {left.map((x) => <div key={x.path}><button type="button" className="link too-big-delete" disabled={!!busy} onClick={() => void go(x)}>
      {busy === x.path ? `Removing ${x.shown}…` : `Remove ${x.shown} (${x.size}) from this task's copy`}</button>
      {WHY_ASKED[x.kind] ? <span className="small dim too-big-why"> {WHY_ASKED[x.kind]}</span> : null}</div>)}
    <Said more={b.more} />
    {dialog}
  </div>;
}

// What it is, as far as Workroom can tell: why it asks.
const WHY_ASKED: Record<string, string> = {
  downloads: "holds downloaded files",
  mixed: "may hold files worth keeping",
  made: "made in this task",
  other: "not known what made it",
};

// How long a build folder moved out of a task's copy is kept (KEPT_SECS in engine/big_copy.rs).
const KEPT_SECS = 24 * 3600;

function SetAside({ b }: { b: Block & { t: "setAside" } }) {
  const [busy, setBusy] = useState("");
  const go = async (id: string) => {
    setBusy(id);
    await act(() => api("POST", `/api/tasks/${b.task}/put-back`, { id }));
    setBusy("");
  };
  const kept = Date.now() / 1000 - b.ts < KEPT_SECS ? b.items.filter((x) => !x.gone) : [];
  return <div className="event set-aside" data-kind="note">
    <Said text={b.text} max={NOTE_MAX} />
    {kept.map((x) => <div key={x.id}><button type="button" className="link put-back" disabled={!!busy} onClick={() => void go(x.id)}
      title="Moves it back into this task's copy, if it fits there">
      {busy === x.id ? `Putting ${x.shown} back…` : `Put ${x.shown} back (${x.size})`}</button></div>)}
  </div>;
}

// The button's words are those the sentence names (engine/copy_unread.rs).
function NewCopy({ b }: { b: Block & { t: "newCopy" } }) {
  const [busy, setBusy] = useState(false);
  const go = async () => {
    setBusy(true);
    await act(() => api("POST", `/api/tasks/${b.task}/prompt`, { new_copy: true }));
    setBusy(false);
  };
  return <div className="event warn" data-kind="note">
    <Said text={b.text} more={b.more} max={NOTE_MAX} />
    {b.done ? null : <div><button type="button" className="link new-copy-go" disabled={busy} onClick={() => void go()}>
      {busy ? "Making a new copy…" : "Go on in a new copy"}</button></div>}
  </div>;
}

function DiskShort({ b }: { b: Block & { t: "diskShort" } }) {
  const [busy, setBusy] = useState(0);
  const [gone, setGone] = useState<Record<number, string>>({});
  const go = async (task: number) => {
    setBusy(task);
    const r = await act(() => api("POST", `/api/tasks/${task}/clear-builds`));
    if (r) setGone((g) => ({ ...g, [task]: r.bytes > 0 ? `${r.size} removed` : "nothing was left to remove" }));
    setBusy(0);
  };
  return <div className="event warn disk-short" data-kind="note">
    <span className="disk-short-lead">{b.text}</span>
    {b.items.map((x) => <div key={x.task} data-task={x.task}>
      {gone[x.task] ? <span className="disk-short-gone">{`${x.title}: ${gone[x.task]}`}</span>
        : <button type="button" className="link disk-short-clear" disabled={!!busy} onClick={() => void go(x.task)} title="Its work, its conversation and all you wrote stay">
          {busy === x.task ? `Removing the build files of “${x.title}”…` : `Remove the build files of “${x.title}”${x.project ? ` in the project ${x.project}` : ""} (${x.size})`}</button>}</div>)}
  </div>;
}

const WHAT_IT_IS: Record<string, string> = {
  built: "A program made these files from the project, and makes them again when it next runs.",
  downloads: "It holds files that were downloaded or installed. The agent may need them, and may not be able to download them again.",
  mixed: "A program writes its files here, but there may be others among them, such as results, notes or an app's data.",
  made: "It was made in this task, and is part of the task's work.",
  other: "Workroom cannot tell what made it. It may be yours or the agent's.",
};

function deleteAsk(x: Big): ConfirmAsk {
  return {
    name: "delete-big",
    title: `Remove ${x.shown} from this task's copy?`,
    body: `${WHAT_IT_IS[x.kind] ?? WHAT_IT_IS.other} ${x.inFolder
      ? "Files with the same names and sizes are in your own folder too, and those stay."
      : x.kind === "built" ? "Nothing in your own folder changes."
      : "Not all of it is in your own folder: what is only in this task's copy cannot be brought back from here."}`,
    yes: "Remove it",
    no: "Keep it",
    danger: true,
  };
}

// Sends the agent what the newest check or quick check of its work found: the server knows which of the two that is.
// `may`: of several attempts only to the one that was kept, as no other takes a message. The task's own view says that (the
// one TaskView reads; nothing is read here): the page's list of tasks may not have an attempt that was just made.
function useSendToAgent(task: number) {
  const { data: may = false } = useQuery({ queryKey: ["task", task], queryFn: () => readTask(task), enabled: false, select: (v) => !!v?.task && (attemptOf(v.task)?.kept ?? task) === task });
  const [busy, setBusy] = useState(false);
  const [sent, setSent] = useState(false);
  const send = async () => {
    setBusy(true);
    await act(() => api("POST", `/api/tasks/${task}/check-fix`, {}));
    setBusy(false);
    setSent(true);
  };
  return { may, busy, sent, send };
}

// How the project's check ended: the tests it named as failed, a button that sends it to the agent to fix (when
// Workroom has not sent it already), where the check is set, and the end of what it printed, folded.
function CheckEnd({ b, inner }: { b: Block & { t: "check" }; inner?: boolean }) {
  const { may, busy, sent, send } = useSendToAgent(b.task);
  return <div className={`event check ${b.passed ? "ok" : b.unsure ? "ask" : b.stopped ? "" : "bad"}${inner ? " inner" : ""}`} data-kind="check">
    <span>{b.words}</span>
    {b.failing.length ? <ul className="check-failing small">{b.failing.map((t) => <li key={t} className="mono">{t}</li>)}</ul> : null}
    {b.passed ? null : <div className="check-who small">{sent ? "The agent has it: you sent it to fix." : b.who}</div>}
    {b.unsure ? <div className="check-do small">What you can do: look at what it printed, under Details, and finish anyway if it is fine. To have it say passed or failed the next time, put its lines into a script in the project that begins with <span className="mono">set -euo pipefail</span>, and make that script the check: it then answers with one end of its own.</div> : null}
    {b.passed ? null : <div className="row">
      {b.sent || sent || !may ? null : <button type="button" className="link check-send" disabled={busy} onClick={() => void send()}
        title="Sends the agent the tests that failed and the end of the check's output, to fix">{busy ? "Sending…" : "Send it to the agent to fix"}</button>}
      {b.project ? <button type="button" className="link check-settings" onClick={() => void openProjectSettings(b.project, "check")}>Where the check is set</button> : null}
    </div>}
    <details className="check-output" open={(b.failed && !b.failing.length && !!b.output) || undefined}><summary className="small dim">Details</summary>
      {b.why ? <p className="check-why small">{b.why}</p> : null}
      <div className="mono small dim check-command">{b.command}</div>
      {b.output ? <pre className="step-out">{b.output}</pre> : null}
    </details>
  </div>;
}

// How the project's command after Finish ended, when not well, and its button: Workroom runs the project's command
// (as it is set now) again on the merge of the task's last Finish. What happened comes back as notes of the task.
function AfterAgain({ b }: { b: Block & { t: "afterAgain" } }) {
  const [busy, setBusy] = useState(false);
  const go = async () => {
    setBusy(true);
    await act(() => api("POST", `/api/tasks/${b.task}/after-finish`, b.group ? { group: true } : {}));
    setBusy(false);
  };
  return <div className="event warn after-again" data-kind="note">
    <Said text={b.text} max={NOTE_MAX} />
    {b.done ? null : <div><button type="button" className="link after-finish-again" disabled={busy} onClick={() => void go()}
      title="Runs the project's command for after Finish again, as it is set now, on the merge this task's Finish made">
      {busy ? "Starting it…" : "Run it again"}</button></div>}
  </div>;
}

// How the project's own step after Finish ended (`afterEnd`): the server's plain words, the pull requests it named as
// links, the settings where the step is set, and what it printed folded below.
function AfterEnd({ b }: { b: Block & { t: "afterEnd" } }) {
  const [busy, setBusy] = useState(false);
  const [asking, setAsking] = useState(false);
  const [asked, setAsked] = useState(false);
  const kept = useKeptWords();
  const go = async () => {
    setBusy(true);
    await act(() => api("POST", `/api/tasks/${b.task}/after-finish`, b.group ? { group: true } : {}));
    setBusy(false);
  };
  // The step after Finish runs outside the agent's sandbox, so nothing of it reaches the agent by itself: the button
  // sends what it said as the person's message, which opens the finished task again.
  const ask = async () => {
    setAsking(true);
    const tail = b.output.split("\n").slice(-40).join("\n");
    const text = `The project's step after Finish failed. ${b.summary}\n\nWhat it printed last:\n\`\`\`\n${tail}\n\`\`\`\n\nFix what made it fail. Workroom runs the project's check again on your work.`;
    // What it printed may hold a key: the button stays until the message was sent.
    const sent = await act(() => kept(text, (words) => api("POST", `/api/tasks/${b.task}/prompt`, { text: words })));
    setAsking(false);
    if (sent) setAsked(true);
  };
  const sentAlready = asked || b.asked;
  return <div className={`event after-end${b.ok ? "" : " warn after-again"}`} data-kind="note">
    <span>{b.summary}</span>
    {b.hint ? <div>{b.hint}</div> : null}
    {b.check ? <CheckEnd b={b.check} inner /> : null}
    {b.ok || b.done || b.unsure ? null : <div className="check-who small">{sentAlready ? "The agent has it: you sent it to fix."
      : b.check?.who.startsWith("The agent has it") ? "The agent has the check's failure; the step after Finish runs again when you press Run it again."
      : "The agent does not know about this: the step after Finish runs outside its sandbox."}</div>}
    <div className="row">
      {b.pulls.map((url) => <a key={url} className="link after-pull" href={url} target="_blank" rel="noreferrer">{`Open ${url.replace(/^https:\/\/[^/]+\//, "")}`}</a>)}
      {b.project ? <button type="button" className="link after-settings" onClick={() => void openProjectSettings(b.project, "after")}>Where it is set</button> : null}
      {b.ok || b.done || b.unsure || sentAlready || b.check?.who.startsWith("The agent has it") ? null : <button type="button" className="link after-send" disabled={asking} onClick={() => void ask()}
        title="Sends the agent what the step after Finish said, as your message, to fix">{asking ? "Sending…" : "Send it to the agent to fix"}</button>}
      {b.ok || b.done ? null : <button type="button" className="link after-finish-again" disabled={busy} onClick={() => void go()}
        title="Runs the project's command for after Finish again, as it is set now, on the merge this task's Finish made">
        {busy ? "Starting it…" : "Run it again"}</button>}
    </div>
    {b.output ? <details className="after-output"><summary>What it printed</summary><pre className="mono small">{b.output}</pre></details> : null}
  </div>;
}

// The agent's own run of a check (run_check): how it went on one line, the command and the end of its output folded
// below. In words for any project: a check may be a program's tests, or that a summary's numbers match the sheet.
function Tried({ b }: { b: Block & { t: "tried" } }) {
  // One of what it tried in a copy that is thrown away says nothing of the item's work.
  const work = b.thrown ? "what it tried in its copy" : "its work";
  const how = b.state === "waiting" ? "asked for another check: it waits until the one before it is done"
    : b.state === "room" ? `asked for a check: it waits for ${b.copy ? "this task’s copy of the ready-made build" : "room on this machine"}`
    : b.state === "running" ? `is checking ${work}…`
    : b.state === "passed" ? `checked ${work}: all good`
    : b.state === "failed" ? `checked ${work}: ${b.failing.length ? `${b.failing.length} failed` : "the check failed"}`
    : b.state === "unsure" ? `checked ${work}: not known whether it passed`
    : b.state === "dropped" ? "finished before its last check could begin, so that check was not run"
    // Workroom was started again (an update, say) while the check went, or before it began: nothing the agent did.
    : b.state === "cut" ? (b.began ? `was checking ${work} when Workroom restarted, so that check did not end` : "had asked for a check that had not begun when Workroom restarted, so it was not run")
    : `tried to check ${work}, and the check could not run`;
  const plain = ["waiting", "room", "running", "dropped", "cut"].includes(b.state);
  return <details className={`event tried ${b.state === "passed" ? "ok" : plain ? "" : b.state === "unsure" ? "ask" : "bad"}`} data-kind="note" data-state={b.state}>
    <summary>{`The agent ${how}${b.secs != null ? ` · ${spentWords(Math.round(b.secs))}` : ""}`}</summary>
    {b.failing.length ? <ul className="check-failing small">{b.failing.slice(0, 8).map((t) => <li key={t} className="mono">{t}</li>)}</ul> : null}
    {b.why ? <p className="check-why small">{b.why}</p> : null}
    <pre className="step-out mono small">{`$ ${b.command}${b.output ? `\n\n${b.output}` : ""}`}</pre>
  </details>;
}

// The project's quick check: what it printed shows while it runs and when it found something, and folds when it found
// nothing. No tick and no green: it is not the check, and finding nothing is not passing.
function Quick({ b }: { b: Block & { t: "quick" } }) {
  // One made from the person's own sentences reads as a note from a colleague: no command, and no number it ended with.
  const own = b.command === OWN_COMMAND;
  const { may, busy, sent, send } = useSendToAgent(b.task);
  const what = b.after ? "Quick check after this turn" : "Quick check";
  const how = b.state === "waiting" ? `${what}: it waits until the run before it is done`
    : b.state === "room" ? `${what}: it waits for ${b.copy ? "this task’s copy of the ready-made build" : "room on this machine"}`
    : b.state === "running" ? `${what}: looking at ${b.thrown ? "what the agent tries in its copy" : "what this task has changed"}…`
    : b.state === "dropped" ? `${what}: ${b.after ? `ended before it was done${b.endedWhy ? `: ${b.endedWhy}` : ""}` : "not run, as the agent finished before it could begin"}`
    : b.state === "cut" ? `${what}: ${b.began ? "it did not end, as Workroom restarted before it was done" : "not run, as Workroom restarted before it could begin"}`
    : b.state === "nothing" ? `${what}: it found nothing in ${b.thrown ? "what the agent tried in its copy" : "what it looked at"}`
    : b.state === "found" ? `${what}: it found something${b.thrown ? " in what the agent tried in its copy" : ""}`
    : b.state === "unsure" ? `${what}: it is not known whether it looked at everything`
    : `${what}: ${own ? "it did not look" : "it could not run to its end"}${b.why ? `: ${plainWhy(b.why).head}` : ""}`;
  return <details key={b.state} className={`event tried quick${["found", "unsure", "error"].includes(b.state) ? " ask" : ""}`} data-kind="note" data-state={b.state}
    open={!["waiting", "room", "dropped", "cut", "nothing"].includes(b.state)}>
    <summary>{`${how}${b.secs != null ? ` · ${spentWords(Math.round(b.secs))}` : ""}`}</summary>
    {(b.state === "found" || b.state === "unsure") && b.why && !own ? <p className="check-why small">{b.why}</p> : null}
    {b.ended && !b.endedWhy ? <p className="quick-ended small">{b.ended}</p> : null}
    {own ? <p className="own-said small whitespace-pre-wrap wrap-anywhere">{b.output}</p>
      : <pre className="step-out mono small">{`$ ${b.command}${b.output ? `\n\n${b.output}` : ""}`}</pre>}
    {sent || b.who ? <p className="quick-who small dim">{sent ? "The agent has it: you sent it to put right." : b.who}</p> : null}
    {b.sent || sent || !may ? null : <button type="button" className="link quick-send" disabled={busy} onClick={() => void send()}
      title="Sends the agent what the quick check found, to put right">{busy ? "Sending…" : "Send it to the agent"}</button>}
  </details>;
}

export function BlockView({ b }: { b: Block }) {
  switch (b.t) {
    case "msg": {
      const name = b.who === "you" ? "You" : agentName(b.role, b.name);
      return <div className={`msg ${b.who}`}><div className="avatar">{name[0]}</div>
        <div><div className="who">{name}<span>{` · ${hm(b.ts)}`}</span></div>
          <div className="body">{b.items.map((it) => <ItemView key={it.key} item={it} />)}</div></div></div>;
    }
    case "setup":
      // One note with nothing more to it: the line says it all, so it does not open to say it again.
      if (b.rows.length === 1 && !b.rows[0].lines.length && b.rows[0].text === b.sum && !b.bad)
        return <div className="setup one" data-kind="note" data-entry={b.rows[0].key.slice(1)}><span className="setup-sum">{plainWhy(b.sum).head}</span><span className="dim">{` · ${hm(b.ts)}`}</span></div>;
      return <details className={`setup${b.bad ? " bad" : ""}`} open={b.bad || undefined}>
        <summary><span className="setup-sum">{plainWhy(b.sum).head}</span><span className="dim">{` · ${hm(b.ts)}`}</span></summary>
        <div className="setup-list">{b.rows.map((r) => <div key={r.key} data-kind="note" data-entry={r.key.slice(1)}><div className={`step ${r.error ? "bad" : ""}`}><span className="dim">{`${hm(r.ts)} `}</span><Said text={r.text} max={NOTE_MAX} /></div>
          {r.lines.length ? <div className="sub">{r.lines.map((x, i) => <div key={i}>{x}</div>)}</div> : null}</div>)}</div>
      </details>;
    case "event": return <div className={`event${b.cls ? ` ${b.cls}` : ""}`} data-kind={b.kind} data-entry={b.key.slice(1)}><Said text={b.text} more={b.more} max={NOTE_MAX} /></div>;
    // A turn that a message from another item's agent started, not the person: one quiet line that links the sender.
    case "wake": return <div className="event wake" data-kind="wake">
      <span>{`Started by ${b.text} from `}</span>
      {b.from.map((f, i) => <span key={`${f.item}-${i}`}>{i ? ", " : ""}{f.name} (<a href={`#task-${f.item}`} title={`Open item ${f.item}`}>{`item ${f.item}`}</a>)</span>)}
      <span>{b.ts ? ` · ${hm(b.ts)}` : ""}</span>
    </div>;
    case "behind": return <Behind b={b} />;
    case "askVersions": return <AskVersions b={b} />;
    case "versions": return <GetVersions b={b} />;
    case "begun": return <Begun b={b} />;
    case "alwaysAllowed": return <div className="event always-allowed" data-kind="note" data-entry={b.key.slice(1)}><span>{b.text} </span><AlwaysWhere project={b.project} /></div>;
    case "tooBig": return <TooBig b={b} />;
    case "newCopy": return <NewCopy b={b} />;
    case "setAside": return <SetAside b={b} />;
    case "diskShort": return <DiskShort b={b} />;
    case "afterAgain": return <AfterAgain b={b} />;
    case "afterEnd": return <AfterEnd b={b} />;
    case "turnEnd": return <div className={`turn-end ${b.bad ? "bad" : ""}`} data-kind="result">{b.text}</div>;
    case "check": return <CheckEnd b={b} />;
    case "tried": return <Tried b={b} />;
    case "quick": return <Quick b={b} />;
  }
}
