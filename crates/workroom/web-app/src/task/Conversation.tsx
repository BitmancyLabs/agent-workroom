// The conversation as the person reads it: the blocks buildConversation makes, drawn with the page's own classes.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { chipLetters } from "../chat/attach";
import { useEffect, useState } from "react";
import { hm, spentWords } from "../lib/time";
import { agentName } from "../lib/words";
import { stepText, sumSteps, type Block, type Item, type Step } from "./conversation";
import { Markdown } from "../lib/Markdown";
import { act, api, type ApiError } from "../lib/api";
import { openProjectSettings } from "../lib/openSettings";
import { OWN_COMMAND } from "../lib/ownWords";
import { toast } from "../lib/toast";
import { Said } from "@/components/app/said";
import { useConfirm, type ConfirmAsk } from "@/components/workbench/confirm";
import { plainWhy } from "../lib/plain";
import { AskVersions, GetVersions } from "./versions";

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
        {sent.length ? <div className="sent-with">{sent}</div> : null}
        <div className="say">{item.text}</div>
        {item.steered ? <div className="dim small steered">Sent while it worked: it went in after a step</div> : null}
      </div>;
    }
    // The agent's words are Markdown; an answer the person picked stays as they gave it.
    case "say": return item.kind === "say"
      ? <div className="say md-say" data-kind={item.kind} data-entry={entry}><Markdown text={item.text} /></div>
      : <div className="say" data-kind={item.kind} data-entry={entry}>{item.text}</div>;
    case "asked": return <div className="say asked md-say" data-kind="ask" data-entry={entry}><span className="asked-label">Asks you</span><Markdown text={item.question} /></div>;
    case "event": return <div className="event" data-kind={item.kind}>{item.text}</div>;
  }
}

// The note that a newer version of the project is online, and its button: Workroom fetches again and brings the
// project's copy up to date, then this task from it when its work is at rest. What it did, or why not, comes back in the
// server's words. Where work finished here and the newest version changed the same things, the person is asked whether
// to take the newest: the server then sets the finished work aside, and only from the version named in the question.
type Clash = { head: string; files: string[]; work: string[]; commits: number; kept: string };

function Behind({ b }: { b: Block & { t: "behind" } }) {
  const [busy, setBusy] = useState(false);
  const [dialog, confirm] = useConfirm();
  const go = async () => {
    setBusy(true);
    let clash = undefined as Clash | undefined;
    const update = (more = {}) => api<{ said: string }>("POST", `/api/projects/${b.project}/update-base`, { ...(b.task ? { task: b.task } : {}), ...more });
    let r = await act(() => update().catch((e: ApiError) => {
      clash = e.api?.clash as Clash | undefined;
      if (clash) return null;
      throw e;
    }));
    if (clash && await confirm(clashAsk(clash))) {
      const { head } = clash;
      r = await act(() => update({ set_aside: head }));
    }
    setBusy(false);
    if (r?.said) toast(r.said);
  };
  return <div className="event warn behind" data-kind="note">
    <Said text={b.text} more={b.more} max={NOTE_MAX} />
    {b.done ? null : <button type="button" className="link base-update" disabled={busy} onClick={() => void go()}
      title="Brings the newer changes into this project, and into this task (when the agent's turn ends, if one runs)">
      {busy ? "Getting it…" : "Get the newest version"}</button>}
    {dialog}
  </div>;
}

// What is asked before the newest version takes the place of work finished here.
function clashAsk(c: Clash): ConfirmAsk {
  const more = c.commits - c.work.length;
  const list = (items: string[]) => <span className="my-2 block">{items.map((x, i) => <span key={i} className="block break-words">• {x}</span>)}</span>;
  return {
    name: "newest-version",
    title: "Use the newest version instead of the work finished here?",
    body: <>
      <span className="block">This was finished here and is not online:</span>
      {list(more > 0 && c.work.length >= 6 ? [...c.work, `and ${more} more`] : c.work)}
      <span className="block">The newest version changed the same {c.files.length === 1 ? "file" : "files"} in its own way, so Workroom cannot join the two:</span>
      {list(c.files.length > 6 ? [...c.files.slice(0, 6), `and ${c.files.length - 6} more`] : c.files)}
      <span className="block">If you use the newest version, the work finished here is set aside, not deleted. It is kept as {c.kept}, and an agent can bring back anything you miss.</span>
    </>,
    yes: "Use the newest version",
    no: "Leave it as it is",
  };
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
          {busy === x.task ? `Removing the build files of “${x.title}”…` : `Remove the build files of “${x.title}” (${x.size})`}</button>}</div>)}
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

// The longest line of a note in the conversation: the server's notes are a few sentences of its own on purpose (where
// a step is set, what runs where); what a program printed is longer, or on lines of its own, and goes under Details.
const NOTE_MAX = 600;

// How the project's check ended: the tests it named as failed, a button that sends it to the agent to fix (when
// Workroom has not sent it already), where the check is set, and the end of what it printed, folded.
function CheckEnd({ b, inner }: { b: Block & { t: "check" }; inner?: boolean }) {
  const [busy, setBusy] = useState(false);
  const [sent, setSent] = useState(false);
  const send = async () => {
    setBusy(true);
    await act(() => api("POST", `/api/tasks/${b.task}/check-fix`, {}));
    setBusy(false);
    setSent(true);
  };
  return <div className={`event check ${b.passed ? "ok" : b.unsure ? "ask" : "bad"}${inner ? " inner" : ""}`} data-kind="check">
    <span>{b.words}</span>
    {b.failing.length ? <ul className="check-failing small">{b.failing.map((t) => <li key={t} className="mono">{t}</li>)}</ul> : null}
    {b.passed ? null : <div className="check-who small">{sent ? "The agent has it: you sent it to fix." : b.who}</div>}
    {b.unsure ? <div className="check-do small">What you can do: look at what it printed, under Details, and finish anyway if it is fine. To have it say passed or failed the next time, put its lines into a script in the project that begins with <span className="mono">set -euo pipefail</span>, and make that script the check: it then answers with one end of its own.</div> : null}
    {b.passed ? null : <div className="row">
      {b.sent || sent || !b.task ? null : <button type="button" className="link check-send" disabled={busy} onClick={() => void send()}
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
    await act(() => api("POST", `/api/tasks/${b.task}/prompt`, { text }));
    setAsking(false);
    setAsked(true);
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
  const how = b.state === "waiting" ? "asked for another check: it waits until the one before it is done"
    : b.state === "room" ? `asked for a check: it waits for ${b.copy ? "this task’s copy of the ready-made build" : "room on this machine"}`
    : b.state === "running" ? "is checking its work…"
    : b.state === "passed" ? "checked its work: all good"
    : b.state === "failed" ? `checked its work: ${b.failing.length ? `${b.failing.length} failed` : "the check failed"}`
    : b.state === "unsure" ? "checked its work: not known whether it passed"
    : b.state === "dropped" ? "finished before its last check could begin, so that check was not run"
    : "tried to check its work, and the check could not run";
  const plain = ["waiting", "room", "running", "dropped"].includes(b.state);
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
  const how = b.state === "waiting" ? "Quick check: it waits until the run before it is done"
    : b.state === "room" ? `Quick check: it waits for ${b.copy ? "this task’s copy of the ready-made build" : "room on this machine"}`
    : b.state === "running" ? "Quick check: looking at what this task has changed…"
    : b.state === "dropped" ? "Quick check: not run, as the agent finished before it could begin"
    : b.state === "nothing" ? "Quick check: it found nothing in what it looked at"
    : b.state === "found" ? "Quick check: it found something"
    : b.state === "unsure" ? "Quick check: it is not known whether it looked at everything"
    : `Quick check: ${own ? "it did not look" : "it could not run to its end"}${b.why ? `: ${plainWhy(b.why).head}` : ""}`;
  return <details key={b.state} className={`event tried quick${["found", "unsure", "error"].includes(b.state) ? " ask" : ""}`} data-kind="note" data-state={b.state}
    open={!["waiting", "room", "dropped", "nothing"].includes(b.state)}>
    <summary>{`${how}${b.secs != null ? ` · ${spentWords(Math.round(b.secs))}` : ""}`}</summary>
    {(b.state === "found" || b.state === "unsure") && b.why && !own ? <p className="check-why small">{b.why}</p> : null}
    {own ? <p className="own-said small whitespace-pre-wrap wrap-anywhere">{b.output}</p>
      : <pre className="step-out mono small">{`$ ${b.command}${b.output ? `\n\n${b.output}` : ""}`}</pre>}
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
        <div className="setup-list">{b.rows.map((r) => <div key={r.key} data-kind="note" data-entry={r.key.slice(1)}><div className={`step ${r.error ? "bad" : ""}`}><Said text={r.text} max={NOTE_MAX} /></div>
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
    case "tooBig": return <TooBig b={b} />;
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
