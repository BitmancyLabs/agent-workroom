// The conversation as the person reads it: the blocks buildConversation makes, drawn with the page's own classes.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { chipLetters } from "../chat/attach";
import { useEffect, useState } from "react";
import { hm, spentWords } from "../lib/time";
import { agentName } from "../lib/words";
import { stepText, sumSteps, type Block, type Item, type Step } from "./conversation";
import { Markdown } from "../lib/Markdown";
import { act, api } from "../lib/api";
import { openProjectSettings } from "../views/Settings";
import { toast } from "../shell/toast";
import { Said } from "@/components/app/said";
import { plainWhy } from "../lib/plain";

function StepRow({ s }: { s: Step }) {
  const [open, setOpen] = useState(s.open);
  useEffect(() => { if (s.open) setOpen(true); }, [s.open]);
  return (
    <div className={`step${s.out ? " has-out" : ""}`} data-cat={s.cat} data-kind={s.think ? "think" : "tool"} data-state={s.state || undefined}>
      <button type="button" className="step-line" aria-expanded={open && !!s.out} title={s.title || undefined} onClick={() => { if (s.out) setOpen(!open); }}>
        <span className="step-dot" aria-hidden="true" /><span className="step-text">{stepText(s)}</span><span className={`step-tag ${s.state}`}>{s.tag}</span>
      </button>
      {s.detail ? <div className="step-cmd mono">{s.detail}</div> : null}
      <pre className="step-out" hidden={!open || !s.out}>{s.out}</pre>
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
  switch (item.t) {
    case "steps": return <Steps steps={item.steps} />;
    case "you": {
      const sent = [
        ...item.attachments.map((a: any, i: number) => <AttachedChip key={`a-${i}-${a.name}`} a={a} />),
        ...item.mentions.map((m) => <Chip key={`m-${m}`} ic="@" name={m} title="Pointed at in the work copy" />)];
      return <div data-kind="prompt">
        {sent.length ? <div className="sent-with">{sent}</div> : null}
        <div className="say">{item.text}</div>
        {item.steered ? <div className="dim small steered">Sent while it worked: it went in after a step</div> : null}
      </div>;
    }
    // The agent's words are Markdown; an answer the person picked stays as they gave it.
    case "say": return item.kind === "say"
      ? <div className="say md-say" data-kind={item.kind}><Markdown text={item.text} /></div>
      : <div className="say" data-kind={item.kind}>{item.text}</div>;
    case "asked": return <div className="say asked md-say" data-kind="ask"><span className="asked-label">Asks you</span><Markdown text={item.question} /></div>;
    case "event": return <div className="event" data-kind={item.kind}>{item.text}</div>;
  }
}

// The note that the project's base is behind its remote branch, and its button: Workroom fetches again and moves the
// base forward (only as a fast-forward), then updates this task from it when its work is at rest. What it did, or why
// not, comes back in the server's words.
function Behind({ b }: { b: Block & { t: "behind" } }) {
  const [busy, setBusy] = useState(false);
  const go = async () => {
    setBusy(true);
    const r = await act(() => api<{ said: string }>("POST", `/api/projects/${b.project}/update-base`, b.task ? { task: b.task } : {}));
    setBusy(false);
    if (r?.said) toast(r.said);
  };
  return <div className="event warn behind" data-kind="note">
    <span>{b.text}</span>
    {b.done ? null : <>{" "}<button type="button" className="link base-update" disabled={busy} onClick={() => void go()}
      title={`Fetches again and moves the project's ${b.base} forward to it, only where nothing of yours is lost (as git pull --ff-only), then updates this task from it (when its turn ends, if one runs)`}>
      {busy ? `Updating ${b.base}…` : `Update ${b.base}`}</button></>}
  </div>;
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
  return <div className={`event check ${b.passed ? "ok" : "bad"}${inner ? " inner" : ""}`} data-kind="check">
    <span>{b.words}</span>
    {b.failing.length ? <ul className="check-failing small">{b.failing.map((t) => <li key={t} className="mono">{t}</li>)}</ul> : null}
    {b.passed ? null : <div className="check-who small">{sent ? "The agent has it: you sent it to fix." : b.who}</div>}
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
    await act(() => api("POST", `/api/tasks/${b.task}/after-finish`, {}));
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
    await act(() => api("POST", `/api/tasks/${b.task}/after-finish`, {}));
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
    {b.ok || b.done ? null : <div className="check-who small">{sentAlready ? "The agent has it: you sent it to fix."
      : b.check?.who.startsWith("The agent has it") ? "The agent has the check's failure; the step after Finish runs again when you press Run it again."
      : "The agent does not know about this: the step after Finish runs outside its sandbox."}</div>}
    <div className="row">
      {b.pulls.map((url) => <a key={url} className="link after-pull" href={url} target="_blank" rel="noreferrer">{`Open ${url.replace(/^https:\/\/[^/]+\//, "")}`}</a>)}
      {b.project ? <button type="button" className="link after-settings" onClick={() => void openProjectSettings(b.project, "after")}>Where it is set</button> : null}
      {b.ok || b.done || sentAlready || b.check?.who.startsWith("The agent has it") ? null : <button type="button" className="link after-send" disabled={asking} onClick={() => void ask()}
        title="Sends the agent what the step after Finish said, as your message, to fix">{asking ? "Sending…" : "Send it to the agent to fix"}</button>}
      {b.ok || b.done ? null : <button type="button" className="link after-finish-again" disabled={busy} onClick={() => void go()}
        title="Runs the project's command for after Finish again, as it is set now, on the merge this task's Finish made">
        {busy ? "Starting it…" : "Run it again"}</button>}
    </div>
    {b.output ? <details className="after-output"><summary>What it printed</summary><pre className="mono small">{b.output}</pre></details> : null}
  </div>;
}

// The agent's run of tests in the check's sandbox (run_check): how it went on one line, the command and the end of
// its output folded below.
function Tried({ b }: { b: Block & { t: "tried" } }) {
  const how = b.state === "running" ? "is running tests in the check's sandbox…"
    : b.state === "passed" ? "ran tests in the check's sandbox: they passed"
    : b.state === "failed" ? `ran tests in the check's sandbox: ${b.failing.length ? `${b.failing.length} failed` : "they failed"}`
    : "tried to run tests in the check's sandbox, and they could not run";
  return <details className={`event tried ${b.state === "passed" ? "ok" : b.state === "running" ? "" : "bad"}`} data-kind="note">
    <summary>{`The agent ${how}${b.secs != null ? ` · ${spentWords(Math.round(b.secs))}` : ""}`}</summary>
    {b.failing.length ? <ul className="check-failing small">{b.failing.slice(0, 8).map((t) => <li key={t} className="mono">{t}</li>)}</ul> : null}
    <pre className="step-out mono small">{`$ ${b.command}${b.output ? `\n\n${b.output}` : ""}`}</pre>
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
      return <details className={`setup${b.bad ? " bad" : ""}`} open={b.bad || undefined}>
        <summary><span className="setup-sum">{plainWhy(b.sum).head}</span><span className="dim">{` · ${hm(b.ts)}`}</span></summary>
        <div className="setup-list">{b.rows.map((r) => <div key={r.key} data-kind="note"><div className={`step ${r.error ? "bad" : ""}`}><Said text={r.text} max={NOTE_MAX} /></div>
          {r.lines.length ? <div className="sub">{r.lines.map((x, i) => <div key={i}>{x}</div>)}</div> : null}</div>)}</div>
      </details>;
    case "event": return <div className={`event${b.cls ? ` ${b.cls}` : ""}`} data-kind={b.kind}><Said text={b.text} more={b.more} max={NOTE_MAX} /></div>;
    // A turn that a message from another item's agent started, not the person: one quiet line that links the sender.
    case "wake": return <div className="event wake" data-kind="wake">
      <span>{`Started by ${b.text} from `}</span>
      {b.from.map((f, i) => <span key={`${f.item}-${i}`}>{i ? ", " : ""}{f.name} (<a href={`#task-${f.item}`} title={`Open item ${f.item}`}>{`item ${f.item}`}</a>)</span>)}
      <span>{b.ts ? ` · ${hm(b.ts)}` : ""}</span>
    </div>;
    case "behind": return <Behind b={b} />;
    case "afterAgain": return <AfterAgain b={b} />;
    case "afterEnd": return <AfterEnd b={b} />;
    case "turnEnd": return <div className={`turn-end ${b.bad ? "bad" : ""}`} data-kind="result">{b.text}</div>;
    case "check": return <CheckEnd b={b} />;
    case "tried": return <Tried b={b} />;
  }
}
