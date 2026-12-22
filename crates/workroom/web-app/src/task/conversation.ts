// The conversation, built from the task's events. Each event goes into the block it belongs to: what you sent, what
// the agent said and did in one turn (under its name), or what Workroom did to set the session up. Between two things
// the agent says, its steps (tools, thinking, the answers to its requests) fold into one group that counts them:
// "Read 3 files, searched 2 times, ran 1 command". A step that failed, was refused or waits on you says so.
//
// A pure function of the events: the same events always give the same conversation, however they arrived.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { ownToolWords } from "../lib/ownTools";
import { capital, local, lower1, plural, quoted, seconds, short } from "../lib/words";
import { cost } from "../lib/figures";
import { plainWhy } from "../lib/plain";

export type Ev = { id: number; kind: string; ts?: number; session_id?: string | null; task_id?: number | null; data?: any };

type StepState = "" | "waiting" | "refused" | "failed" | "allowed" | "stopped";
export type Step = {
  key: string; id?: string; tool?: string; think: boolean;
  done: string; doing: string; cat: string; same?: string;
  detail: string; out: string; open: boolean;
  state: StepState; tag: string; title: string; answered: boolean;
};
export type Item =
  | { t: "steps"; key: string; steps: Step[] }
  | { t: "you"; key: string; text: string; attachments: any[]; mentions: string[]; steered: boolean }
  | { t: "say"; key: string; text: string; kind: string }
  | { t: "asked"; key: string; question: string }
  | { t: "event"; key: string; kind: string; text: string };
export type Block =
  | { t: "msg"; key: string; who: "you" | "agent" | "reviewer"; role: string; name?: string; session?: string | null; ts?: number; items: Item[] }
  | { t: "setup"; key: string; ts?: number; sum: string; bad: boolean; stop?: string; rows: { key: string; text: string; error: boolean; lines: string[] }[] }
  | { t: "event"; key: string; kind: string; text: string; cls?: string; more?: string }
  | { t: "turnEnd"; key: string; text: string; bad: boolean }
  | { t: "wake"; key: string; ts?: number; ids: number[]; text: string; from: { name: string; item: number }[] }
  // `sent`: the button no longer applies (Workroom sent it, a newer check came, or the person sent it). `who`: who has
  // the failure now, in words ("The agent has it: ..." or "Not sent to the agent: ..."), when that is known.
  | { t: "check"; key: string; ts?: number; passed: boolean; failed: boolean; ci: boolean; words: string; why: string; command: string; output: string; failing: string[]; task: number; project: number; sent: boolean; who: string }
  // The agent's own runs of a check (run_check): one line each, the command and output folded.
  | { t: "tried"; key: string; run: number | null; command: string; state: string; secs: number | null; failing: string[]; output: string }
  // The project's quick check, run by the agent on what the task changed so far: never shown as a check, whatever it
  // found. What it prints shows as it comes.
  | { t: "quick"; key: string; run: number | null; command: string; state: string; why: string; secs: number | null; output: string }
  // The project's base is behind its remote branch: the note, with a button that brings it up to date (until it has).
  | { t: "behind"; key: string; text: string; more?: string; project: number; task: number; done: boolean }
  // Two versions of a file wait for the person: the note, with a button that opens the choice (until it is settled, or
  // asked anew further down).
  | { t: "askVersions"; key: string; text: string; task: number; done: boolean }
  // What became of two versions, with each that can still be had: `note` is the event's number, and `get` its list.
  | { t: "versions"; key: string; text: string; task: number; note: number; get: { says: string; name: string }[] }
  // The task's copy of the project is too big for a sandbox: what is big in it and in no commit, each with a button that
  // deletes it (until it went, or a sandbox was made after all).
  | { t: "tooBig"; key: string; text: string; ways: string[]; more?: string; task: number; done: boolean; items: { path: string; shown: string; size: string; kind: string; inFolder: boolean; gone: boolean }[] }
  // What Workroom cleared from a task's copy that had grown too big, with a button for each build folder it only moved
  // out of it, which puts that back (until it was, or its day is over).
  | { t: "setAside"; key: string; text: string; task: number; ts: number; items: { id: string; shown: string; size: string; gone: boolean }[] }
  // The end of the project's command after Finish that did not end well, with a button to run it again (until a run
  // after it started).
  | { t: "afterAgain"; key: string; text: string; task: number; done: boolean }
  // How the project's own step after Finish ended, in plain words: what it did (a pull request it opened), why it
  // stopped, what to do, and where it is set. What it printed folds below. One that did not end well offers to run it
  // again (until a run after it started).
  | { t: "afterEnd"; key: string; ts?: number; summary: string; output: string; hint: string; pulls: string[]; project: number; task: number; ok: boolean; done: boolean;
      // A failed check in CI of the same work that ended soon after: shown in this block, not as one of its own.
      check?: Block & { t: "check" }; asked?: boolean };

// `review` and `decision_reversed` are events of earlier versions, which ran a review of their own and kept agents'
// decisions: a task that has them still shows them, each as one line. Nothing makes them now.
export const STREAM_KINDS = new Set(["prompt", "say", "think", "tool", "tool_result", "ask", "answer", "note", "result", "review", "raw", "check", "decision_reversed", "status"]);
const SCOPE_WORDS: Record<string, string> = { project: "in every task of this project", task: "for the rest of this task" };

// What an agent did, in the words a person uses: "Read AGENTS.md", "Searched for “provider” in crates", "Ran cargo
// test". `done` is the step as it shows, `doing` the same while it runs, `cat` the kind that the group's line counts,
// and `same` what makes two steps the same file.
const PROGRAM_WORDS: Record<string, [string, string]> = { ls: ["Listed files", "listing files"], cat: ["Read a file", "reading a file"], head: ["Read the start of a file", "reading a file"], tail: ["Read the end of a file", "reading a file"],
  grep: ["Searched the files", "searching the files"], rg: ["Searched the files", "searching the files"], find: ["Looked for files", "looking for files"], wc: ["Counted lines", "counting lines"],
  sed: ["Read part of a file", "reading a file"], tree: ["Listed files", "listing files"], pwd: ["Checked the folder", "checking the folder"] };
const ACP_CATS: Record<string, string> = { "acp:read": "read", "acp:search": "search", "acp:execute": "run", "acp:edit": "edit", "acp:delete": "edit", "acp:move": "edit", "acp:fetch": "web", "acp:think": "think" };
function commandWords(command: unknown, description?: string): [string, string] {
  if (description) return [capital(description), lower1(description)];
  const first = String(command ?? "").split(/&&|\|\||[;|\n]/).map((s) => s.trim()).find((s) => s && !/^cd(\s|$)/.test(s)) ?? "";
  const words = first.split(/\s+/).filter((w) => !/=/.test(w));
  const program = (words[0] ?? "").split("/").pop() ?? "";
  if (PROGRAM_WORDS[program]) return PROGRAM_WORDS[program];
  const sub = words[1] && /^[a-z][\w:-]*$/.test(words[1]) ? ` ${words[1]}` : "";
  return program ? [`Ran ${program}${sub}`, `running ${program}${sub}`] : ["Ran a command", "running a command"];
}
// Plan mode's plan file, in the session's own settings folder (Workroom's data folder, login/s7/plans/NAME.md): the
// agent's plan, not a change to the project.
const PLAN_FILE = /\/login\/s\d+\/plans\/[^/]+\.md$/;
export function stepWords(name: string | undefined, input: any, kind?: string | null): { done: string; doing: string; cat: string; same?: string } {
  const i = input ?? {};
  const path = local(i.file_path ?? i.notebook_path ?? i.path ?? "") || ".";
  const own = ownToolWords(name, i);
  if (own) return own;
  if (kind?.startsWith("acp:")) {
    // An agent that titles a call with the tool's bare name (Pi's adapter: "read", "edit"), or a command with the
    // command itself, is shown as Workroom shows those: the file, or the program that ran.
    const bare = /^[a-z_]+$/.test(name ?? "");
    const file = local(i.path ?? i.file_path ?? "");
    if (kind === "acp:execute" && typeof i.command === "string" && (bare || name === i.command)) {
      const [done, doing] = commandWords(i.command);
      return { done, doing, cat: "run" };
    }
    if (bare && file && (kind === "acp:read" || kind === "acp:edit")) {
      return kind === "acp:read" ? { done: `Read ${file}`, doing: `reading ${file}`, cat: "read", same: file }
        : { done: `Edited ${file}`, doing: `editing ${file}`, cat: "edit", same: file };
    }
    return { done: capital(name), doing: lower1(name), cat: ACP_CATS[kind] ?? "other", same: name };
  }
  if (["Write", "Edit", "MultiEdit"].includes(name ?? "") && PLAN_FILE.test(String(i.file_path ?? ""))) {
    return name === "Write" ? { done: "Wrote its plan", doing: "writing its plan", cat: "plan" } : { done: "Updated its plan", doing: "updating its plan", cat: "plan" };
  }
  switch (name) {
    case "Read": return { done: `Read ${path}`, doing: `reading ${path}`, cat: "read", same: path };
    case "Write": return { done: `Wrote ${path}`, doing: `writing ${path}`, cat: "edit", same: path };
    case "Edit": case "MultiEdit": case "NotebookEdit": return { done: `Edited ${path}`, doing: `editing ${path}`, cat: "edit", same: path };
    case "Grep": { const where = i.path && local(i.path) ? ` in ${local(i.path)}` : ""; return { done: `Searched for ${quoted(i.pattern)}${where}`, doing: `searching for ${quoted(i.pattern)}`, cat: "search" }; }
    case "Glob": return { done: `Looked for files named ${i.pattern ?? ""}`, doing: "looking for files", cat: "search" };
    case "LS": return { done: `Listed ${path}`, doing: `listing ${path}`, cat: "read", same: path };
    case "Bash": { const [done, doing] = commandWords(i.command, i.description); return { done, doing, cat: "run" }; }
    case "BashOutput": return { done: "Checked on a running command", doing: "checking on a command", cat: "run" };
    case "KillShell": case "KillBash": return { done: "Stopped a running command", doing: "stopping a command", cat: "run" };
    case "WebFetch": return { done: `Read ${i.url ?? "a web page"}`, doing: "reading a web page", cat: "web" };
    case "WebSearch": return { done: `Searched the web for ${quoted(i.query)}`, doing: "searching the web", cat: "web" };
    case "TodoWrite": return { done: "Updated its to-do list", doing: "planning", cat: "plan" };
    case "Task": case "Agent": return { done: `Handed part of the work to a helper${i.description ? `: ${i.description}` : ""}`, doing: "working with a helper", cat: "other" };
    case "ExitPlanMode": return { done: "Asked to start work on its plan", doing: "starting work on its plan", cat: "plan" };
    default: return { done: `Used ${name ?? "a tool"}`, doing: `using ${name ?? "a tool"}`, cat: "other" };
  }
}
// What a step shows when it is opened: the command it ran, or its to-do list.
function stepDetail(name: string | undefined, input: any, kind?: string | null) {
  const i = input ?? {};
  if (name === "Bash" || kind === "acp:execute") return i.command ? `$ ${local(Array.isArray(i.command) ? i.command.join(" ") : i.command)}` : "";
  if (name === "TodoWrite") return (i.todos ?? []).map((t: any) => `${t.status === "completed" ? "✓" : t.status === "in_progress" ? "›" : "○"} ${t.content ?? ""}`).join("\n");
  if (name === "Grep" && (i.glob || i.type)) return `only ${i.glob ?? i.type}`;
  // The plan comes with the request to start on it (Claude Code adds the plan file's text), not with the call.
  if (name === "ExitPlanMode") return typeof i.plan === "string" ? i.plan.trim() : "";
  return "";
}

// A step's line: what it did, or, while it waits for the person's answer, what it asks to do. A file that is not
// written yet is not "Wrote".
export function stepText(s: Step) {
  if (s.state !== "waiting" || s.answered || !s.doing) return s.done;
  const m = /^(\w+)ing\b(.*)$/.exec(s.doing);
  return m && VERB[m[1]] ? `Asks to ${VERB[m[1]]}${m[2]}` : `Asks to go on: ${s.doing}`;
}
const VERB: Record<string, string> = { writ: "write", edit: "edit", runn: "run", read: "read", search: "search", list: "list", look: "look", us: "use", fetch: "fetch",
  check: "check", stopp: "stop", plann: "plan", count: "count", send: "send", work: "work", start: "start", updat: "update" };

// The line over a group of steps: what they did, counted.
export function sumSteps(steps: Step[]) {
  const of = (cat: string) => steps.filter((s) => s.cat === cat);
  const files = (cat: string) => new Set(of(cat).map((s) => s.same ?? s.done)).size;
  const parts = [
    of("read").length && `read ${plural(files("read"), "file")}`,
    of("search").length && `searched ${of("search").length === 1 ? "once" : `${of("search").length} times`}`,
    of("run").length && `ran ${plural(of("run").length, "command")}`,
    of("edit").length && `changed ${plural(files("edit"), "file")}`,
    of("web").length && `looked at ${plural(of("web").length, "web page")}`,
    of("plan").length && "planned",
    of("other").length && `used ${plural(of("other").length, "other tool")}`,
  ].filter(Boolean) as string[];
  const real = steps.filter((s) => s.cat !== "think");
  return {
    sum: real.length === 1 ? stepText(real[0]) : parts.length ? capital(parts.join(", ")) : "Thought it over",
    waiting: steps.filter((s) => s.state === "waiting").length,
    refused: steps.filter((s) => s.state === "refused").length,
    failed: steps.filter((s) => s.state === "failed").length,
    stopped: steps.filter((s) => s.state === "stopped").length,
  };
}

// A turn a message between agents started (docs/messages.md): Workroom's words are "Started by message 8 from QA
// (item 2)." or "Started by 2 messages from QA (item 2), Docs (item 3).". Read back into the message ids it names (the
// first only, for several) and who sent them from which item.
function wakeOf(text: unknown): { ids: number[]; text: string; from: { name: string; item: number }[] } | null {
  const m = /^Started by (?:message (\d+)|(\d+) messages) from (.+)\.$/s.exec(String(text ?? ""));
  if (!m) return null;
  const from = [...m[3].matchAll(/(.+?) \(item (\d+)\)(?:, |$)/g)].map((x) => ({ name: x[1], item: Number(x[2]) }))
    .filter((f, i, all) => all.findIndex((g) => g.item === f.item && g.name === f.name) === i);
  if (!from.length) return null;
  return { ids: m[1] ? [Number(m[1])] : [], text: m[1] ? `message #${m[1]}` : `${m[2]} messages`, from };
}

// The words of the note that the project's base is behind its remote branch, as Workroom writes them. A note written
// before the note carried what its button needs (`base_behind`) is known by them.
const BEHIND = /^This project's \S+ is \d+ changes? behind /;

// `speaker` names the agent's words where no turn of them said who answered (a task from before turns did). `where` is
// the task's project and the task itself: an older note that the base is behind gets its button from them.
export function buildConversation(events: Ev[], roles: Record<string, string>, speaker?: string,
  where?: { project: number; task: number }): Block[] {
  const blocks: Block[] = [];
  // Who answers the turn under way: each prompt names its agent (a step of a workflow can put another one on).
  let answering: string | undefined;
  let last: { kind: string; session?: string | null; block: Block & { t: "msg" | "setup" } } | null = null;
  const steps = new Map<string, Step>();
  // The person said no to a request in the turn that runs: calls that then fail with nothing to say were not tried.
  let saidNo = false;
  // Calls that failed with nothing to say while a request still waited on the person: the agent may have dropped them
  // on the no before Workroom wrote the no down, so a no that follows still makes them "not run".
  let blankWhileAsked: Step[] = [];
  // The steps whose request to the person has no answer written down yet.
  const unanswered = new Set<Step>();
  const waitingAsk = (but?: Step) => [...unanswered].some((x) => x !== but);
  const permCall = new Map<string, Step | "question">();

  const block = (kind: "you" | "agent" | "setup", e: Ev) => {
    if (last && last.kind === kind && (kind !== "agent" || last.session === e.session_id)) return last.block;
    const role = (e.session_id && roles[e.session_id]) || "author";
    const b: Block & { t: "msg" | "setup" } = kind === "setup"
      ? { t: "setup", key: `b${e.id}`, ts: e.ts, sum: "Workroom set up the sandbox", bad: false, rows: [] }
      : { t: "msg", key: `b${e.id}`, who: kind === "you" ? "you" : role === "reviewer" ? "reviewer" : "agent", role, name: kind === "agent" ? answering ?? speaker : undefined, session: e.session_id, ts: e.ts, items: [] };
    blocks.push(b);
    last = { kind, session: e.session_id, block: b };
    return b;
  };
  const msg = (kind: "you" | "agent", e: Ev) => block(kind, e) as Block & { t: "msg" };
  const alone = (b: Block) => { blocks.push(b); last = null; };
  // The newest check, in a block of its own or in the block of a failed step after Finish.
  const lastCheck = (): (Block & { t: "check" }) | undefined => {
    for (let i = blocks.length - 1; i >= 0; i--) {
      const b = blocks[i];
      if (b.t === "check") return b;
      if (b.t === "afterEnd" && b.check) return b.check;
    }
    return undefined;
  };
  const into = (kind: "you" | "agent", e: Ev, item: Item) => { msg(kind, e).items.push(item); };
  const stepsOf = (b: Block & { t: "msg" }) => {
    const tail = b.items[b.items.length - 1];
    if (tail?.t === "steps") return tail;
    const g: Item & { t: "steps" } = { t: "steps", key: `g${b.key}-${b.items.length}`, steps: [] };
    b.items.push(g);
    return g;
  };
  const addStep = (g: Item & { t: "steps" }, e: Ev, s: { id?: string; name?: string; kind?: string | null; input?: any; think?: boolean }) => {
    const w = s.think ? { done: "Thought it over", doing: "thinking", cat: "think" } : stepWords(s.name, s.input, s.kind);
    const step: Step = { key: `s${e.id}-${g.steps.length}`, id: s.id, tool: s.kind ?? s.name, think: !!s.think, ...w,
      detail: s.think ? "" : stepDetail(s.name, s.input, s.kind), out: "", open: false, state: "", tag: "", title: "", answered: false };
    g.steps.push(step);
    if (s.id) steps.set(s.id, step);
    return step;
  };
  const setOut = (s: Step, text: unknown, open = false) => {
    s.out = local(String(text ?? "")).split("\n").slice(0, 40).join("\n");
    if (open) s.open = true;
  };
  const setState = (s: Step, state: StepState, tag = "", title = "") => { s.state = state; s.tag = tag; if (title) s.title = title; };
  // The step a request or its answer is for: the tool call it names, else the last step of that tool with no answer.
  const stepFor = (e: Ev, d: any) => {
    const byId = d.call && steps.get(d.call);
    if (byId) return byId;
    const g = stepsOf(msg("agent", e));
    const open = [...g.steps].reverse().find((s) => s.tool === d.tool && !s.answered && s.state !== "waiting");
    return open ?? addStep(g, e, { id: d.call, name: d.tool, kind: d.tool?.startsWith("acp:") ? d.tool : null, input: d.input });
  };

  for (const e of events) {
    if (!STREAM_KINDS.has(e.kind)) continue;
    // One event of a shape this code does not expect leaves the rest of the conversation as it is.
    try {
      const d = e.data ?? {};
      const k = e.kind;
      // What the agent is doing now (thinking, with no words of it shown): for the line under the conversation only.
      if (k === "status") continue;
      if (k === "prompt") {
        if (typeof d.agent === "string" && d.agent.trim()) answering = d.agent;
        if (d.role === "reviewer") alone({ t: "event", key: `e${e.id}`, kind: k, text: "An earlier version of Workroom asked a second agent to review this change (the full request is in the record)." });
        else if (d.by === "person") into("you", e, { t: "you", key: `e${e.id}`, text: d.text ?? "", attachments: d.attachments ?? [], mentions: d.mentions ?? [], steered: !!d.steered });
        else if (d.by === "workroom" && wakeOf(d.text)) alone({ t: "wake", key: `e${e.id}`, ts: e.ts, ...wakeOf(d.text)! });
        else alone({ t: "event", key: `e${e.id}`, kind: k, text: `Workroom to the agent: ${d.text ?? ""}` });
      } else if (k === "say") {
        const text = String(d.text ?? "");
        if (text.trim()) into("agent", e, { t: "say", key: `e${e.id}`, text, kind: k });
      } else if (k === "decision_reversed") alone({ t: "event", key: `e${e.id}`, kind: k, text: `You reversed "${d.was ?? ""}" (${d.area ?? ""}): now ${d.choice ?? ""}${d.reason ? ` · ${d.reason}` : ""}` });
      else if (k === "think") setOut(addStep(stepsOf(msg("agent", e)), e, { think: true }), d.text);
      // A question to the person is a part of the conversation, not a step.
      else if (k === "tool" && d.name === "AskUserQuestion") continue;
      else if (k === "tool") addStep(stepsOf(msg("agent", e)), e, { id: d.id, name: d.name, kind: d.kind, input: d.input });
      else if (k === "tool_result") {
        const s = steps.get(d.id);
        if (!s) continue;
        s.answered = true;
        if (s.state === "refused") continue;
        // A call that failed with nothing to say, after the person said no in this turn: the agent dropped the calls
        // it had lined up (Antigravity CLI does), it did not try them.
        if (d.is_error && !String(d.text ?? "").trim() && saidNo) { setState(s, "stopped", "not run after your no"); continue; }
        if (d.is_error && !String(d.text ?? "").trim() && waitingAsk(s)) blankWhileAsked.push(s);
        setOut(s, d.text, !!d.is_error);
        if (d.is_error) setState(s, "failed", "failed");
      } else if (k === "ask") {
        if (d.question) {
          permCall.set(d.permission_id, "question");
          into("agent", e, { t: "asked", key: `e${e.id}`, question: d.input?.questions?.[0]?.question ?? "" });
        } else {
          const s = stepFor(e, d);
          permCall.set(d.permission_id, s);
          if (d.tool === "ExitPlanMode") s.detail = stepDetail(d.tool, d.input) || "No plan text was sent with this request.";
          setState(s, "waiting", "waiting for you");
          unanswered.add(s);
        }
      } else if (k === "answer") {
        if (d.tool === "AskUserQuestion" || permCall.get(d.permission_id) === "question") {
          if (d.decision === "deny") into("you", e, { t: "event", key: `e${e.id}`, kind: k, text: "You did not answer the question." });
          else into("you", e, { t: "say", key: `e${e.id}`, text: Object.values(d.answers ?? {}).join(", "), kind: k });
          continue;
        }
        const known = d.permission_id ? permCall.get(d.permission_id) : undefined;
        const s = (known && known !== "question" ? known : null) ?? stepFor(e, d);
        s.answered = true;
        unanswered.delete(s);
        const you = d.by === "person";
        if (d.decision === "deny") {
          if (you) {
            saidNo = true;
            for (const b of blankWhileAsked) if (b.state === "failed") { setState(b, "stopped", "not run after your no"); setOut(b, ""); b.open = false; }
          }
          blankWhileAsked = [];
          setState(s, "refused", you ? "you said no" : "refused by your rules");
          const later = d.goes_next ? "\n(This agent hears only the no while it works: your words go to it as your next message.)" : "";
          setOut(s, d.message ? (you ? `You said: ${d.message}${later}` : d.message) : "", !!d.message);
        } else {
          const always = d.decision === "allow_always" ? ` · from now on${d.prefix ? ` for "${d.prefix}"` : ""} ${SCOPE_WORDS[d.scope] ?? SCOPE_WORDS.task}` : "";
          setState(s, you ? "allowed" : "", you ? `you allowed it${always}` : "", you ? "" : `Went ahead: ${d.message ?? "a rule allowed it"}`);
          blankWhileAsked = [];
        }
      } else if (k === "note" && d.warn && d.base_behind?.project) {
        const bb = d.base_behind;
        alone({ t: "behind", key: `e${e.id}`, text: d.text ?? "", more: d.output ? String(d.output) : undefined, project: Number(bb.project), task: Number(bb.task ?? 0), done: false });
      } else if (k === "note" && where?.project && !d.base_behind && BEHIND.test(d.text ?? "")) {
        alone({ t: "behind", key: `e${e.id}`, text: d.text ?? "", project: where.project, task: where.task, done: false });
      } else if (k === "note" && d.base_updated) {
        // The base was brought up to date: the notes before it say so, and offer it no more.
        for (const b of blocks) if (b.t === "behind") b.done = true;
        alone({ t: "event", key: `e${e.id}`, kind: k, text: d.text ?? "", more: d.output ? String(d.output) : undefined });
      } else if (k === "note" && (d.check_fix || d.check_held)) {
        // Who has the failed check now: Workroom sent it to the agent, or did not, and why. Said in the check's own
        // block (the newest), not on a line of its own; one sent offers its button no more.
        const c = lastCheck();
        if (c) {
          c.who = d.check_fix && !d.waits ? `The agent has it: Workroom sent it to fix (${d.check_fix} of ${d.of ?? d.check_fix} in a row).` : String(d.text ?? "");
          if (d.check_fix || d.send === false) c.sent = true;
        } else alone({ t: "event", key: `e${e.id}`, kind: k, text: d.text ?? "" });
      } else if (k === "note" && d.check_fix_done) {
        const c = lastCheck();
        if (c) c.who = String(d.text ?? "");
        else alone({ t: "event", key: `e${e.id}`, kind: k, cls: "warn", text: d.text ?? "" });
      } else if (k === "note" && d.check_quick) {
        // Its wait, its start and its end make one block, joined by the run's number, as below.
        const open = [...blocks].reverse().find((b): b is Block & { t: "quick" } => b.t === "quick"
          && (d.run != null ? b.run === Number(d.run) && ["waiting", "room", "running"].includes(b.state) : b.state === "running" && d.check_quick !== "running"));
        const now = { run: d.run != null ? Number(d.run) : null, command: String(d.command ?? ""), state: String(d.check_quick), why: String(d.why ?? ""), output: String(d.output ?? ""),
          secs: d.duration_ms != null ? Number(d.duration_ms) / 1000 : null };
        if (open) Object.assign(open, now);
        else alone({ t: "quick", key: `e${e.id}`, ...now });
      } else if (k === "note" && d.check_try) {
        // The agent's own run of a check: its wait for the one before it, its start and its end make one line. They
        // are joined by the run's number; a run from before runs had one goes alone, so its end is the open one's.
        const same = (b: Block): b is Block & { t: "tried" } => b.t === "tried"
          && (d.run != null ? b.run === Number(d.run) && ["waiting", "room", "running"].includes(b.state) : b.state === "running" && d.check_try !== "running");
        const open = [...blocks].reverse().find(same);
        if (open) {
          open.state = String(d.check_try); open.secs = d.duration_ms != null ? Number(d.duration_ms) / 1000 : null;
          open.failing = Array.isArray(d.failing) ? d.failing.map(String) : []; open.output = String(d.output ?? "");
        } else {
          alone({ t: "tried", key: `e${e.id}`, run: d.run != null ? Number(d.run) : null, command: String(d.command ?? (d.text ?? "").replace(/^The agent(?:'s run of| runs) `([\s\S]*)` in the check's sandbox[\s\S]*$/, "$1")),
            state: String(d.check_try), secs: d.duration_ms != null ? Number(d.duration_ms) / 1000 : null,
            failing: Array.isArray(d.failing) ? d.failing.map(String) : [], output: String(d.output ?? "") });
        }
      } else if (k === "note" && d.after_finish) {
        // The project's command after Finish: its start and how it ended are each a line of their own, never folded.
        // One that failed offers to run it again; a later start offers it no more.
        if (d.after_finish === "started") for (const b of blocks) if (b.t === "afterAgain" || b.t === "afterEnd") b.done = true;
        if (d.after_finish !== "started" && typeof d.summary === "string" && where?.task) {
          alone({ t: "afterEnd", key: `e${e.id}`, ts: e.ts, summary: d.summary, output: String(d.output ?? ""), hint: String(d.hint ?? ""),
            pulls: Array.isArray(d.pulls) ? d.pulls.map(String) : [], project: Number(d.project ?? where.project ?? 0), task: where.task,
            ok: d.after_finish === "done", done: false });
        } else if ((d.after_finish === "failed" || d.after_finish === "unknown") && where?.task) {
          alone({ t: "afterAgain", key: `e${e.id}`, text: d.text ?? "", task: where.task, done: false });
        } else {
          alone({ t: "event", key: `e${e.id}`, kind: k, ...(d.warn ? { cls: "warn" } : {}), text: d.text ?? "" });
        }
      } else if (k === "note" && where?.task && Array.isArray(d.ask_versions)) {
        for (const b of blocks) if (b.t === "askVersions") b.done = true;
        alone({ t: "askVersions", key: `e${e.id}`, text: d.text ?? "", task: where.task, done: false });
      } else if (k === "note" && where?.task && Array.isArray(d.get)) {
        // Chosen: the question above is answered.
        if (d.kept_version) for (const b of blocks) if (b.t === "askVersions") b.done = true;
        alone({ t: "versions", key: `e${e.id}`, text: d.text ?? "", task: where.task, note: e.id, get: d.get.map((g: any) => ({ says: String(g.says ?? ""), name: String(g.name ?? "") })) });
      } else if (k === "note" && Array.isArray(d.too_big)) {
        // Only the newest one offers its buttons: it says what is big now.
        for (const b of blocks) if (b.t === "tooBig") b.done = true;
        alone({ t: "tooBig", key: `e${e.id}`, text: d.lead ?? d.text ?? "", ways: Array.isArray(d.ways) ? d.ways.map(String) : [],
          more: d.output ? String(d.output) : undefined, task: where?.task ?? 0, done: false,
          items: d.too_big.map((x: any) => ({ path: String(x.path), shown: String(x.shown ?? x.path), size: String(x.size ?? ""), kind: String(x.kind ?? ""), inFolder: !!x.in_folder, gone: false })) });
      } else if (k === "note" && Array.isArray(d.cleared)) {
        // What was cleared from the task's copy, by Workroom or by the person: a line of its own, never folded.
        for (const b of blocks) if (b.t === "tooBig") {
          for (const x of b.items) if (d.cleared.includes(x.path)) x.gone = true;
          if (d.fits) b.done = true;
        }
        if (Array.isArray(d.set_aside) && d.set_aside.length) {
          alone({ t: "setAside", key: `e${e.id}`, text: d.text ?? "", task: where?.task ?? 0, ts: e.ts ?? 0,
            items: d.set_aside.map((x: any) => ({ id: String(x.id), shown: String(x.shown ?? x.path), size: String(x.size ?? ""), gone: false })) });
        } else alone({ t: "event", key: `e${e.id}`, kind: k, text: d.text ?? "" });
      } else if (k === "note" && d.put_back) {
        for (const b of blocks) if (b.t === "setAside") for (const x of b.items) if (x.id === d.put_back) x.gone = true;
        alone({ t: "event", key: `e${e.id}`, kind: k, text: d.text ?? "" });
      } else if (k === "note" && (d.after_no || d.combine || d.made === "wrote")) {
        // Asked again, the agent has them now; not while its turn waits, or when it could not start.
        if (d.combine && d.begun !== false) for (const b of blocks) if (b.t === "askVersions") b.done = true;
        // Workroom started the agent, and why (after the person's no; to combine two versions), or combined two
        // versions itself and wrote the project's made files again: never folded away.
        alone({ t: "event", key: `e${e.id}`, kind: k, text: d.text ?? "" });
      } else if (k === "note" && d.warn) {
        // A note the person should read (the base is behind its remote, say): a line of its own, never folded into
        // the setup group, whose line shows only the latest note.
        alone({ t: "event", key: `e${e.id}`, kind: k, cls: "warn", text: d.text ?? "", more: d.output ? String(d.output) : undefined });
      } else if (k === "note") {
        // A sandbox was made: the copy fits, however it came to.
        if (/^Sandbox ready/.test(d.text ?? "")) for (const b of blocks) if (b.t === "tooBig") b.done = true;
        const b = block("setup", e) as Block & { t: "setup" };
        b.rows.push({ key: `e${e.id}`, text: d.text ?? "", error: !!d.error, lines: d.lines ?? [] });
        // The workflow stopped for the person: that stays the group's line, marked, until a note says it went on (the
        // item was moved, or let in). A later ordinary note, such as the person's own message, does not undo it.
        if (d.error && (d.workflow?.waiting === "flagged" || /^The workflow stopped/.test(d.text ?? ""))) b.stop = d.text;
        else if (d.moved || d.workflow?.waiting === "") b.stop = undefined;
        // Otherwise the line says the latest note, marked as that note is: an earlier error stays marked on its own row.
        b.sum = d.error ? d.text : b.stop ?? (/^Sandbox ready/.test(d.text ?? "") ? "Workroom set up the sandbox" : d.text);
        b.bad = !!d.error || b.stop !== undefined;
      } else if (k === "result") {
        saidNo = false;
        // The turn can end before the no is written down: the calls it dropped wait for that no.
        if (!waitingAsk()) blankWhileAsked = [];
        alone({ t: "turnEnd", key: `e${e.id}`, bad: !!d.is_error, text: `${d.is_error ? "Stopped with an error" : "Done"}${d.num_turns ? ` · ${plural(d.num_turns, "step")}` : ""}${d.cost_usd ? ` · ${cost(d.cost_usd)}` : ""}` });
      } else if (k === "review") {
        alone({ t: "event", key: `e${e.id}`, kind: k, cls: d.verdict === "approve" ? "ok" : "bad", text: `Review verdict: ${d.verdict === "approve" ? "approve" : d.verdict === "request_changes" ? "changes asked" : "none given"}` });
      } else if (k === "raw") {
        const s = addStep(stepsOf(msg("agent", e)), e, { name: "Other output" });
        s.done = "Wrote something Workroom could not read";
        setOut(s, d.text);
      } else if (k === "check") {
        // The project's check, run by Workroom itself after the turn: its result always shows, its output when it failed.
        if (d.state === "running") alone({ t: "event", key: `e${e.id}`, kind: "check-running", text: "Workroom is running the project's check…" });
        else {
          // Its "running" line is said by the end, which takes its place.
          for (let i = blocks.length - 1; i >= 0; i--) {
            const b = blocks[i];
            if (b.t === "event" && b.kind === "check-running") { blocks.splice(i, 1); break; }
          }
          const passed = d.state === "passed";
          // Only the newest check offers to send itself: an older one's button would send the newest.
          for (const b of blocks) { if (b.t === "check") b.sent = true; if (b.t === "afterEnd" && b.check) b.check.sent = true; }
          // The server's why says how it ended ("it ended with 101; 1 test failed: ..."), and the tests it named.
          // Its line is the reason's first plain words; the whole reason, with what a program printed, is under Details.
          const reason = plainWhy(d.why);
          const words = `${passed ? "✓ The check passed" : d.state === "failed" ? "✕ The project's check failed" : "✕ The check could not run"}${reason.head ? `: ${reason.head}` : ""} · ${seconds(d.duration_ms)}`;
          const ci = /^in the project's CI/.test(String(d.why ?? ""));
          // A check the person asked for is theirs to send; Workroom sends only its own.
          const who = !passed && d.state === "failed" && d.by && d.by !== "workroom" ? "Not sent to the agent: you ran this check." : "";
          const check: Block & { t: "check" } = { t: "check", key: `e${e.id}`, ts: e.ts, passed, failed: d.state === "failed", ci, words, why: reason.more ? String(d.why).trim() : "", who, command: `$ ${d.command ?? ""} on ${short(d.head).slice(0, 7)}`, output: !d.output ? "" : d.state === "failed" ? String(d.output).split("\n").slice(-12).join("\n") : String(d.output),
            failing: d.state === "failed" && Array.isArray(d.failing) ? d.failing.map(String) : [], task: where?.task ?? 0, project: Number(d.project ?? where?.project ?? 0), sent: d.state !== "failed" };
          // A failed check in CI soon after the project's step after Finish failed is the same failure, seen twice:
          // it is said in that step's block, not in one of its own.
          const after = ci && !passed ? [...blocks].reverse().find((b): b is Block & { t: "afterEnd" } => b.t === "afterEnd") : undefined;
          if (after && !after.ok && !after.check && (e.ts ?? 0) - (after.ts ?? 0) <= 20 * 60 && !blocks.slice(blocks.indexOf(after)).some((b) => b.t === "check")) after.check = check;
          else alone(check);
        }
      }
    } catch (err) { console.error("an event the conversation could not show", e, err); }
  }
  return blocks;
}

const LONG = 32_000;
/** A wait for the model's first word this long, on a long conversation, is said to be one: before it, the wait is
 *  ordinary (a model that has the conversation in its prompt cache answers in seconds). */
export const LONG_WAIT_S = 30;
function waitingWords(on: string, held: number | null | undefined, waited: number | null) {
  const k = held != null && held >= LONG ? `${Math.round(held / 1000)}K` : null;
  // A summary is always the model reading the conversation: that it does so is no guess.
  if (on === "compact") return k ? `summarising the conversation (all ${k} of it)` : "summarising the conversation";
  const base = on === "server" ? "waiting for its model server to answer" : "waiting for the model to answer";
  // Whether the model reads the conversation again is not known here (it does when its cache no longer holds it): a
  // long wait on a long conversation is said as what it may be, never as what it is. Only for a model server of the
  // person's own: a hosted model keeps a conversation in its cache for minutes to an hour, and a long wait there is
  // nearly always the model thinking, which it says on its own.
  return on === "server" && k && waited != null && waited >= LONG_WAIT_S ? `${base}; a ${k} conversation it no longer has in its cache takes a while to read` : base;
}

// What the agent is doing now, for the line under the conversation: from the newest event that says.
// `since`: when the step now running began, for a tool call that has not ended (none once its result came).
// `held`: how many tokens the conversation held after the agent's last answer, when it said. `now`: seconds, for how
// long a wait has gone on.
export function nowDoing(events: Ev[], held?: number | null, now?: number): { words: string | null; ts?: number; since?: number } | null {
  let step: { words: string | null; ts?: number; since?: number } | null = null;
  for (const e of events) {
    if (!STREAM_KINDS.has(e.kind)) continue;
    const d = e.data ?? {};
    // The program is running (it started, or was kept ready) and its prompt is with the model: until the model's
    // first word, the turn waits for it.
    if (e.kind === "note") {
      if (d.waiting) step = { words: waitingWords(d.waiting, held, now != null && e.ts != null ? now - e.ts : null), ts: e.ts };
      continue;
    }
    const words: Record<string, () => string | null | undefined> = {
      tool: () => (d.name === "AskUserQuestion" ? "asking you a question" : stepWords(d.name, d.input, d.kind).doing), think: () => "thinking", say: () => null,
      status: () => (d.thinking ? "thinking" : step?.words),
      tool_result: () => step?.words, check: () => (d.state === "running" ? "check" : null), prompt: () => "getting started", result: () => null };
    const f = words[e.kind];
    if (!f) continue;
    step = { words: f() ?? null, ts: e.ts, since: e.kind === "tool" ? e.ts : undefined };
  }
  return step;
}
