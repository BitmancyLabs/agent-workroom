// The conversation, built from the task's events. Each event goes into the block it belongs to: what you sent, what
// the agent said and did in one turn (under its name), or what Workroom did to set the session up. Between two things
// the agent says, its steps (tools, thinking, the answers to its requests) fold into one group that counts them:
// "Read 3 files, searched 2 times, ran 1 command". A step that failed, was refused or waits on you says so.
//
// A pure function of the events: the same events always give the same conversation, however they arrived.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { ownToolWords, withoutMarks } from "../lib/ownTools";
import { allowedWords, capital, commandIn, local, lower1, plural, quoted, seconds, short } from "../lib/words";
import { cost } from "../lib/figures";
import type { Mark } from "../lib/marks";
import { plainWhy } from "../lib/plain";
import { searchOf } from "../lib/searches";

export type Ev = { id: number; kind: string; ts?: number; session_id?: string | null; task_id?: number | null; data?: any };

type StepState = "" | "waiting" | "refused" | "failed" | "allowed" | "stopped";
export type Step = {
  key: string; id?: string; tool?: string; think: boolean; own?: boolean;
  done: string; doing: string; cat: string; same?: string;
  detail: string; out: string; open: boolean;
  state: StepState; tag: string; title: string; answered: boolean;
};
export type Item =
  | { t: "steps"; key: string; steps: Step[] }
  | { t: "you"; key: string; text: string; attachments: any[]; marks?: Mark[]; mentions: string[]; steered: boolean;
      // The message by its number, where a new task can begin before it: where Workroom knows the turn it went into.
      from?: number }
  | { t: "say"; key: string; text: string; kind: string }
  | { t: "asked"; key: string; questions: string[] }
  | { t: "event"; key: string; kind: string; text: string };
export type Block =
  | { t: "msg"; key: string; who: "you" | "agent" | "reviewer"; role: string; name?: string; session?: string | null; ts?: number; items: Item[] }
  | { t: "setup"; key: string; ts?: number; sum: string; bad: boolean; stop?: string; rows: { key: string; text: string; error: boolean; lines: string[]; ts?: number }[] }
  | { t: "event"; key: string; kind: string; text: string; cls?: string; more?: string }
  | { t: "turnEnd"; key: string; text: string; bad: boolean }
  | { t: "wake"; key: string; ts?: number; ids: number[]; text: string; from: { name: string; item: number }[] }
  // `sent`: the button no longer applies (Workroom sent it, a newer check came, or the person sent it). `who`: who has
  // the failure now, in words ("The agent has it: ..." or "Not sent to the agent: ..."), when that is known.
  // `unsure`: it ended without an error, and is not known to have passed: neither a pass nor a failure.
  | { t: "check"; key: string; ts?: number; passed: boolean; failed: boolean; unsure: boolean; stopped: boolean; ci: boolean; words: string; why: string; command: string; output: string; failing: string[]; task: number; project: number; sent: boolean; who: string }
  // The agent's own runs of a check (run_check): one line each, the command and output folded. `copy`: what a run in the
  // state `room` waits for is the task's copy of the ready-made build, not a place on the machine. `thrown`: it was of
  // what the agent tried in a copy that is thrown away (`access: try`), not of the item's work.
  | { t: "tried"; key: string; run: number | null; command: string; state: string; began: boolean; copy: boolean; thrown: boolean; why: string; secs: number | null; failing: string[]; output: string }
  // The project's quick check, run by the agent on what the task changed so far: never shown as a check, whatever it
  // found. What it prints shows as it comes. `after`: Workroom ran it by itself after a turn; then `who` and `sent` say
  // who has what it found, as for a check, and `ended` why one came to no end of its own.
  | { t: "quick"; key: string; run: number | null; command: string; state: string; began: boolean; copy: boolean; thrown: boolean; why: string; secs: number | null; output: string; after: boolean; ended: string; endedWhy: string; task: number; sent: boolean; who: string }
  // The project's base is behind its remote branch: the note, with a button that brings it up to date (until it has).
  // `clash`: it changed the same files as the work finished here.
  | { t: "behind"; key: string; text: string; more?: string; project: number; task: number; clash?: boolean; done: boolean }
  // Two versions of a file wait for the person: the note, with a button that opens the choice (until it is settled, or
  // asked anew further down).
  | { t: "askVersions"; key: string; text: string; task: number; done: boolean }
  // What became of two versions, with each that can still be had: `note` is the event's number, and `get` its list.
  | { t: "versions"; key: string; text: string; task: number; note: number; get: { says: string; name: string }[] }
  // The task's copy of the project is too big for a sandbox: what is big in it and in no commit, each with a button that
  // deletes it (until it went, or a sandbox was made after all).
  | { t: "tooBig"; key: string; text: string; ways: string[]; more?: string; task: number; done: boolean; items: { path: string; shown: string; size: string; kind: string; inFolder: boolean; gone: boolean }[] }
  // The task's folder can't be read or is gone: the press to go on in a new copy, until a turn begins or it is over else.
  | { t: "newCopy"; key: string; text: string; more?: string; task: number; done: boolean }
  // What Workroom cleared from a task's copy that had grown too big, with a button for each build folder it only moved
  // out of it, which puts that back (until it was, or its day is over).
  | { t: "setAside"; key: string; text: string; task: number; ts: number; items: { id: string; shown: string; size: string; gone: boolean }[] }
  // The disk is short of room as a new task starts: the tasks that hold the most of what a build makes again, each with
  // a button that removes it there.
  | { t: "diskShort"; key: string; text: string; items: { task: number; title: string; project?: string; size: string }[] }
  // A task begun from an earlier message of another: each of the two says where the other is. `older`: that is the one
  // this task came from.
  | { t: "begun"; key: string; text: string; task: number; older: boolean }
  // A message to or from another project went with nobody asked, as its direction is always allowed: `project` is the one
  // of this task, whose settings say so.
  | { t: "alwaysAllowed"; key: string; text: string; project: number }
  // The end of the project's command after Finish that did not end well, with a button to run it again (until a run
  // after it started).
  | { t: "afterAgain"; key: string; text: string; task: number; group: boolean; done: boolean }
  // How the project's own step after Finish ended, in plain words: what it did (a pull request it opened), why it
  // stopped, what to do, and where it is set. What it printed folds below. One that did not end well offers to run it
  // again (until a run after it started).
  | { t: "afterEnd"; key: string; ts?: number; summary: string; output: string; hint: string; pulls: string[]; project: number; task: number; group: boolean; ok: boolean; unsure: boolean; done: boolean;
      // A failed check in CI of the same work that ended soon after: shown in this block, not as one of its own.
      check?: Block & { t: "check" }; asked?: boolean };

const SCOPE_WORDS: Record<string, string> = { project: "in every task of this project", task: "for the rest of this task" };
const REFUSAL_LATER = "\n(This agent hears only the no while it works: your words go to it as your next message.)";
const isRefusalText = (promptText: string, message: string) =>
  promptText.startsWith("About the request I said no to (") && promptText.endsWith(`): ${message.trim()}`);

// What an agent did, in the words a person uses: "Read AGENTS.md", "Searched for “provider” in crates", "Ran cargo
// test". `done` is the step as it shows, `doing` the same while it runs, `cat` the kind that the group's line counts,
// and `same` what makes two steps the same file.
const PROGRAM_WORDS: Record<string, [string, string]> = { ls: ["Listed files", "listing files"], cat: ["Read a file", "reading a file"], head: ["Read the start of a file", "reading a file"], tail: ["Read the end of a file", "reading a file"],
  grep: ["Searched the files", "searching the files"], rg: ["Searched the files", "searching the files"], find: ["Looked for files", "looking for files"], wc: ["Counted lines", "counting lines"],
  sed: ["Read part of a file", "reading a file"], tree: ["Listed files", "listing files"], pwd: ["Checked the folder", "checking the folder"] };
const ACP_CATS: Record<string, string> = { "acp:read": "read", "acp:search": "search", "acp:execute": "run", "acp:edit": "edit", "acp:delete": "edit", "acp:move": "edit", "acp:fetch": "web", "acp:think": "think" };
// The shell's own words are no program: a loop is said as what it runs, and what only sets the stage is passed over.
const SHELL_BEFORE = /^(?:(?:if|then|elif|else|while|until|do|time|!|\{|\()(?:\s+|$))+/;
const SHELL_ALONE = /^(?:cd|for|case|select|set|export|done|fi|esac|\}|\)|#.*)(?:\s|$)/;
function commandWords(command: unknown, description?: string): [string, string] {
  if (description) return [capital(description), lower1(description)];
  const first = String(command ?? "").split(/&&|\|\||[;|\n]/).map((s) => s.trim().replace(SHELL_BEFORE, "")).find((s) => s && !SHELL_ALONE.test(s)) ?? "";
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
    // command itself, is shown as Workroom shows those: the file, or what the command is for, else the program that ran.
    // A request on its own names only its kind.
    const bare = /^[a-z_]+$/.test(name ?? "");
    const file = local(i.path ?? i.file_path ?? "");
    const command = commandIn(kind, i);
    if (command.line && !Array.isArray(i.command) && (bare || name === kind || name === command.line)) {
      const [done, doing] = commandWords(command.line, command.why);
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
  // A search that goes through one of the person's accounts is a search of the web all the same (lib/searches.ts).
  if (searchOf(name)) return { done: `Searched the web for ${quoted(i.query)}`, doing: "searching the web", cat: "web" };
  switch (name) {
    case "Read": return { done: `Read ${path}`, doing: `reading ${path}`, cat: "read", same: path };
    case "Write": return { done: `Wrote ${path}`, doing: `writing ${path}`, cat: "edit", same: path };
    case "Edit": case "MultiEdit": case "NotebookEdit": return { done: `Edited ${path}`, doing: `editing ${path}`, cat: "edit", same: path };
    case "Grep": { const where = i.path && local(i.path) ? ` in ${local(i.path)}` : ""; return { done: `Searched for ${quoted(i.pattern)}${where}`, doing: `searching for ${quoted(i.pattern)}`, cat: "search" }; }
    case "Glob": return { done: `Looked for files named ${i.pattern ?? ""}`, doing: "looking for files", cat: "search" };
    case "LS": return { done: `Listed ${path}`, doing: `listing ${path}`, cat: "read", same: path };
    case "Bash": { const { line, why } = commandIn(name, i), [done, doing] = commandWords(line, why); return { done, doing, cat: "run" }; }
    case "BashOutput": return { done: "Checked on a running command", doing: "checking on a command", cat: "run" };
    case "KillShell": case "KillBash": return { done: "Stopped a running command", doing: "stopping a command", cat: "run" };
    case "WebFetch": return { done: `Read ${i.url ?? "a web page"}`, doing: "reading a web page", cat: "web" };
    case "TodoWrite": return { done: "Updated its to-do list", doing: "planning", cat: "plan" };
    case "Task": case "Agent": return { done: `Handed part of the work to a helper${i.description ? `: ${i.description}` : ""}`, doing: "working with a helper", cat: "other" };
    case "ExitPlanMode": return { done: "Asked to start work on its plan", doing: "starting work on its plan", cat: "plan" };
    case "ToolSearch": return { done: "Looked for a tool to use", doing: "looking for a tool to use", cat: "other" };
    default: return { done: `Used ${name ?? "a tool"}`, doing: `using ${name ?? "a tool"}`, cat: "other" };
  }
}
// What a step shows when it is opened: the command it ran, or its to-do list.
function stepDetail(name: string | undefined, input: any, kind?: string | null) {
  const i = input ?? {};
  const { line } = commandIn(kind || name, i);
  if (line) return `$ ${local(line)}`;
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
  check: "check", stopp: "stop", plann: "plan", count: "count", send: "send", work: "work", start: "start", updat: "update", mak: "make", sav: "save" };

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

// The longest line of a note in the conversation: the server's notes are a few sentences of its own on purpose (where
// a step is set, what runs where); what a program printed is longer, or on lines of its own, and goes under Details.
export const NOTE_MAX = 600;

// The words of the note that the project's base is behind its remote branch, as Workroom writes them. A note written
// before the note carried what its button needs (`base_behind`) is known by them.
const BEHIND = /^This project's \S+ is \d+ changes? behind /;

// ------------------------------------------------------------------ the conversation while it is built

type BlockOf<T extends Block["t"]> = Extract<Block, { t: T }>;
type StepGroup = Extract<Item, { t: "steps" }>;
type Where = { project: number; task: number };
/** What the agent does with the work in each turn, by the turn's id, in a sentence; nothing is said of one not in it. */
export type TurnAccess = Record<number, string>;

// All that is kept from one event to the next, and the few ways to change it. The functions further down, one for each
// kind of event and each kind of note, are given it with their event.
class Building {
  readonly blocks: Block[] = [];
  /** Who answers the turn under way: each prompt names its agent (a step of a workflow can put another one on). */
  answering: string | undefined;
  /** The block that goes on when the next event is of its kind too; none after a block that stands alone. */
  private open: { kind: "you" | "agent" | "setup"; session?: string | null; block: BlockOf<"msg" | "setup"> } | null = null;

  /** The steps by the id of their tool call. */
  readonly stepOfCall = new Map<string, Step>();
  /** What each request to the person was for: a step, or a question of the agent's. */
  readonly stepOfRequest = new Map<string, Step | "question">();
  /** The questions of each card that asked the person something, in their order. */
  readonly questionsOf = new Map<string, string[]>();
  /** The steps whose request to the person has no answer written down yet. */
  private readonly unanswered = new Set<Step>();
  /** The person said no to a request in the turn that runs: calls that then fail with nothing to say were not tried. */
  saidNo = false;
  /** Calls that failed with nothing to say while a request still waited on the person: the agent may have dropped them
   *  on the no before Workroom wrote the no down, so a no that follows still makes them "not run". */
  private failedWhileAsked: Step[] = [];
  /** Steered prompt texts seen in this turn, to tell when a refusal's words went in rather than waiting. */
  steeredNoes: string[] = [];
  /** Refusal steps in this turn whose answer had `goes_next: true` and have not yet matched a steered prompt. */
  waitingNoes: { s: Step; message: string }[] = [];

  constructor(private readonly roles: Record<string, string>, private readonly speaker: string | undefined, readonly where: Where | undefined, private readonly access: TurnAccess) {}

  /** What the agent may do with the work in the turn a prompt begins: a line of its own under it. */
  sayAccess(e: Ev, turn: number) {
    const text = this.access[turn];
    if (text) this.alone({ t: "event", key: `a${e.id}`, kind: "access", text });
  }

  // ---- where a thing goes

  /** A block that stands alone: nothing later goes into it by itself, and what comes next begins a new one. */
  alone(b: Block) { this.blocks.push(b); this.open = null; }
  /** A line of its own, never folded into a group. */
  line(e: Ev, text: string, more: { cls?: string; more?: string } = {}) { this.alone({ t: "event", key: `e${e.id}`, kind: e.kind, text, ...more }); }
  /** What the person or the agent says and does: the open message, when it is theirs, else a new one. */
  message(who: "you" | "agent", e: Ev): BlockOf<"msg"> {
    if (this.open?.kind === who && (who === "you" || this.open.session === e.session_id)) return this.open.block as BlockOf<"msg">;
    const role = (e.session_id && this.roles[e.session_id]) || "author";
    return this.begin(who, e, { t: "msg", key: `b${e.id}`, who: who === "you" ? "you" : role === "reviewer" ? "reviewer" : "agent", role,
      name: who === "agent" ? this.answering ?? this.speaker : undefined, session: e.session_id, ts: e.ts, items: [] });
  }
  /** The group of what Workroom did to set the session up: the open one, else a new one. */
  setup(e: Ev): BlockOf<"setup"> {
    if (this.open?.kind === "setup") return this.open.block as BlockOf<"setup">;
    return this.begin("setup", e, { t: "setup", key: `b${e.id}`, ts: e.ts, sum: "Workroom set up the sandbox", bad: false, rows: [] });
  }
  private begin<B extends BlockOf<"msg" | "setup">>(kind: "you" | "agent" | "setup", e: Ev, block: B): B {
    this.blocks.push(block);
    this.open = { kind, session: e.session_id, block };
    return block;
  }

  // ---- blocks that are there already

  /** The newest block that `is` holds for. */
  newest<B extends Block>(is: (b: Block) => b is B): B | undefined {
    for (let i = this.blocks.length - 1; i >= 0; i--) { const b = this.blocks[i]; if (is(b)) return b; }
    return undefined;
  }
  /** The newest check, in a block of its own or in the block of a failed step after Finish. */
  newestCheck(): BlockOf<"check"> | undefined {
    const b = this.newest((x): x is BlockOf<"check" | "afterEnd"> => x.t === "check" || (x.t === "afterEnd" && !!x.check));
    return b?.t === "afterEnd" ? b.check : b;
  }
  /** What these blocks offer or ask is over: their buttons go. */
  over(...kinds: ("behind" | "askVersions" | "tooBig" | "newCopy")[]) {
    for (const b of this.blocks) if ("done" in b && (kinds as string[]).includes(b.t)) b.done = true;
  }

  // ---- the agent's steps

  /** Adds a step to the agent's open group of steps, or to a new one when it said something since. */
  addStep(e: Ev, s: { id?: string; name?: string; kind?: string | null; input?: any; think?: boolean }): Step {
    const group = this.stepGroup(e);
    const w = s.think ? { done: "Thought it over", doing: "thinking", cat: "think" } : stepWords(s.name, s.input, s.kind);
    const step: Step = { key: `s${e.id}-${group.steps.length}`, id: s.id, tool: s.kind ?? s.name, think: !!s.think, own: !!ownToolWords(s.name, s.input), ...w,
      detail: s.think ? "" : stepDetail(s.name, s.input, s.kind), out: "", open: false, state: "", tag: "", title: "", answered: false };
    group.steps.push(step);
    if (s.id) this.stepOfCall.set(s.id, step);
    return step;
  }
  private stepGroup(e: Ev): StepGroup {
    const b = this.message("agent", e);
    const tail = b.items[b.items.length - 1];
    if (tail?.t === "steps") return tail;
    const group: StepGroup = { t: "steps", key: `g${b.key}-${b.items.length}`, steps: [] };
    b.items.push(group);
    return group;
  }
  /** The step a request or its answer is for: the tool call it names, else the last step of that tool with no answer. */
  stepFor(e: Ev, d: any): Step {
    const named = d.call && this.stepOfCall.get(d.call);
    if (named) return named;
    const open = [...this.stepGroup(e).steps].reverse().find((s) => s.tool === d.tool && !s.answered && s.state !== "waiting");
    return open ?? this.addStep(e, { id: d.call, name: d.tool, kind: d.tool?.startsWith("acp:") ? d.tool : null, input: d.input });
  }

  // ---- requests to the person, and what a no stops

  asks(s: Step) { setState(s, "waiting", "waiting for you"); this.unanswered.add(s); }
  answered(s: Step) { s.answered = true; this.unanswered.delete(s); }
  /** A call failed with nothing to say: kept for a no still to come, when a request other than its own waits. */
  failedBlank(s: Step) { if (this.waitsForAnswer(s)) this.failedWhileAsked.push(s); }
  /** The person's no: what failed blank while they were asked was not run. */
  personSaidNo() {
    this.saidNo = true;
    for (const s of this.failedWhileAsked) if (s.state === "failed") { notRun(s); setOut(s, ""); s.open = false; }
  }
  /** A request got its answer, whichever: calls that failed before it wait for no other. */
  forgetFailed() { this.failedWhileAsked = []; }
  turnEnded() {
    this.saidNo = false;
    // The turn can end before the no is written down: the calls it dropped and its steered notes wait for that no.
    if (!this.waitsForAnswer()) {
      this.forgetFailed();
      this.steeredNoes = [];
      this.waitingNoes = [];
    }
  }
  private waitsForAnswer(but?: Step) { return this.unanswered.size > (but && this.unanswered.has(but) ? 1 : 0); }
}

function setOut(s: Step, text: unknown, open = false) {
  const said = String(text ?? "");
  s.out = local(s.own ? withoutMarks(said) : said).split("\n").slice(0, 40).join("\n");
  if (open) s.open = true;
}
function setState(s: Step, state: StepState, tag = "", title = "") { s.state = state; s.tag = tag; if (title) s.title = title; }
const notRun = (s: Step) => setState(s, "stopped", "not run after your no");

// ------------------------------------------------------------------ each kind of event

// `d` is the event's data, of any shape. When a function throws on it, buildConversation goes on with the next event, and
// what the function had changed by then stays: work out a new block or item whole before it is added.
type Show = (c: Building, e: Ev, d: any) => void;

function showPrompt(c: Building, e: Ev, d: any) {
  c.over("newCopy");
  if (typeof d.agent === "string" && d.agent.trim()) c.answering = d.agent;
  if (d.role === "reviewer") return c.line(e, "An earlier version of Workroom asked a second agent to review this change (the full request is in the record).");
  if (d.by === "person") {
    const text = String(d.text ?? "");
    if (d.steered) {
      const i = c.waitingNoes.findIndex((w) => isRefusalText(text, w.message));
      if (i >= 0) {
        const [w] = c.waitingNoes.splice(i, 1);
        setOut(w.s, `You said: ${w.message}`, true);
      } else {
        c.steeredNoes.push(text);
      }
    } else {
      c.steeredNoes = [];
      c.waitingNoes = [];
    }
    const said: Item = { t: "you", key: `e${e.id}`, text: d.text ?? "", attachments: d.attachments ?? [], marks: d.marks, mentions: d.mentions ?? [], steered: !!d.steered, from: d.turn != null ? e.id : undefined };
    c.message("you", e).items.push(said);
    return c.sayAccess(e, d.turn);
  }
  const wake = d.by === "workroom" && wakeOf(d.text);
  if (wake) c.alone({ t: "wake", key: `e${e.id}`, ts: e.ts, ...wake });
  else c.line(e, `Workroom to the agent: ${d.text ?? ""}`);
  c.sayAccess(e, d.turn);
}

function showSay(c: Building, e: Ev, d: any) {
  const text = String(d.text ?? "");
  if (text.trim()) c.message("agent", e).items.push({ t: "say", key: `e${e.id}`, text, kind: e.kind });
}

function showThink(c: Building, e: Ev, d: any) {
  setOut(c.addStep(e, { think: true }), d.text);
}

function showTool(c: Building, e: Ev, d: any) {
  // A question to the person is a part of the conversation, not a step: its request shows it.
  if (d.name === "AskUserQuestion") return;
  c.addStep(e, { id: d.id, name: d.name, kind: d.kind, input: d.input });
}

function showToolResult(c: Building, _e: Ev, d: any) {
  const s = c.stepOfCall.get(d.id);
  if (!s) return;
  s.answered = true;
  if (s.state === "refused") return;
  const failedBlank = d.is_error && !String(d.text ?? "").trim();
  // After the person said no in this turn, the agent dropped the calls it had lined up (Antigravity CLI does): it did
  // not try them.
  if (failedBlank && c.saidNo) return notRun(s);
  if (failedBlank) c.failedBlank(s);
  setOut(s, d.text, !!d.is_error);
  if (d.is_error) setState(s, "failed", "failed");
}

function showAsk(c: Building, e: Ev, d: any) {
  if (d.question) {
    c.stepOfRequest.set(d.permission_id, "question");
    const questions: string[] = (d.input?.questions ?? []).map((q: any) => String(q?.question ?? ""));
    c.questionsOf.set(d.permission_id, questions);
    const asked: Item = { t: "asked", key: `e${e.id}`, questions };
    c.message("agent", e).items.push(asked);
    return;
  }
  const s = c.stepFor(e, d);
  c.stepOfRequest.set(d.permission_id, s);
  if (d.tool === "ExitPlanMode") s.detail = stepDetail(d.tool, d.input) || "No plan text was sent with this request.";
  c.asks(s);
}

function showAnswer(c: Building, e: Ev, d: any) {
  const asked = c.stepOfRequest.get(d.permission_id);
  if (d.tool === "AskUserQuestion" || asked === "question") return showAnswerToQuestion(c, e, d);
  const s = (d.permission_id && asked) || c.stepFor(e, d);
  c.answered(s);
  if (d.decision === "deny") refuse(c, s, d);
  else allow(c, s, d);
}

// What the person answered, in the order it was asked (answers are kept by the question's words, in no order): one
// alone as it is, several numbered as the questions above them are.
function answersInOrder(answers: Record<string, unknown>, questions: string[]): string {
  const given = Object.entries(answers);
  if (questions.length < 2 && given.length < 2) return given.map(([, a]) => a).join("");
  // The questions may stand further up than what is loaded, or an answer have other words: it is said with its own.
  const others = given.filter(([q]) => !questions.includes(q)).map(([q, a]) => `${q} ${a}`);
  return [...questions.map((q, i) => `${i + 1}. ${answers[q] ?? "no answer"}`), ...others].join("\n");
}

function showAnswerToQuestion(c: Building, e: Ev, d: any) {
  const said: Item = d.decision === "deny" ? { t: "event", key: `e${e.id}`, kind: e.kind, text: "You did not answer the question." }
    : { t: "say", key: `e${e.id}`, text: answersInOrder(d.answers ?? {}, c.questionsOf.get(d.permission_id) ?? []), kind: e.kind };
  c.message("you", e).items.push(said);
}

function refuse(c: Building, s: Step, d: any) {
  const you = d.by === "person";
  if (you) c.personSaidNo();
  c.forgetFailed();
  setState(s, "refused", you ? "you said no" : "refused by your rules");
  let wentIn = false;
  if (d.goes_next && d.message) {
    const i = c.steeredNoes.findIndex((t) => isRefusalText(t, String(d.message)));
    if (i >= 0) {
      c.steeredNoes.splice(i, 1);
      wentIn = true;
    } else {
      c.waitingNoes.push({ s, message: String(d.message) });
    }
  }
  const later = d.goes_next && !wentIn ? REFUSAL_LATER : "";
  setOut(s, d.message ? (you ? `You said: ${d.message}${later}` : d.message) : "", !!d.message);
}

function allow(c: Building, s: Step, d: any) {
  const always = d.decision === "allow_always" ? ` · from now on${allowedWords(d).length ? ` for ${allowedWords(d).map((w) => `"${w}"`).join(", ")}` : ""} ${SCOPE_WORDS[d.scope] ?? SCOPE_WORDS.task}` : "";
  if (d.by === "person") setState(s, "allowed", `you allowed it${always}`);
  else setState(s, "", "", `Went ahead: ${d.message ?? "a rule allowed it"}`);
  c.forgetFailed();
}

function showResult(c: Building, e: Ev, d: any) {
  c.turnEnded();
  c.alone({ t: "turnEnd", key: `e${e.id}`, bad: !!d.is_error, text: `${d.is_error ? "Stopped with an error" : "Done"}${d.num_turns ? ` · ${plural(d.num_turns, "step")}` : ""}${d.cost_usd ? ` · ${cost(d.cost_usd)}` : ""}` });
}

function showRaw(c: Building, e: Ev, d: any) {
  const s = c.addStep(e, { name: "Other output" });
  s.done = "Wrote something Workroom could not read";
  setOut(s, d.text);
}

function showReview(c: Building, e: Ev, d: any) {
  c.line(e, `Review verdict: ${d.verdict === "approve" ? "approve" : d.verdict === "request_changes" ? "changes asked" : "none given"}`, { cls: d.verdict === "approve" ? "ok" : "bad" });
}

function showDecisionReversed(c: Building, e: Ev, d: any) {
  c.line(e, `You reversed "${d.was ?? ""}" (${d.area ?? ""}): now ${d.choice ?? ""}${d.reason ? ` · ${d.reason}` : ""}`);
}

// The project's check, run by Workroom itself after the turn: its result always shows, its output when it failed.
function showCheck(c: Building, e: Ev, d: any) {
  if (d.state === "running") return c.alone({ t: "event", key: `e${e.id}`, kind: "check-running", text: "Workroom is running the project's check…" });
  // Its "running" line is said by the end, which takes its place.
  const running = c.newest((b): b is BlockOf<"event"> => b.t === "event" && b.kind === "check-running");
  if (running) c.blocks.splice(c.blocks.lastIndexOf(running), 1);
  // Only the newest check offers to send itself: an older one's button would send the newest.
  offerNoMore(c);
  const check = checkBlock(e, d, c.where);
  const step = check.ci && !check.passed ? failedStepBefore(c, e) : undefined;
  if (step) step.check = check;
  else c.alone(check);
}

function offerNoMore(c: Building) {
  for (const b of c.blocks) { if (b.t === "check" || b.t === "quick") b.sent = true; if (b.t === "afterEnd" && b.check) b.check.sent = true; }
}

function checkBlock(e: Ev, d: any, where?: Where): BlockOf<"check"> {
  const passed = d.state === "passed", failed = d.state === "failed", unsure = d.state === "unsure";
  // The server's why says how it ended ("it ended with 101; 1 test failed: ..."), and the tests it named.
  // Its line is the reason's first plain words; the whole reason, with what a program printed, is under Details.
  const reason = plainWhy(d.why);
  const ended = passed ? "✓ The check passed" : failed ? "✕ The project's check failed" : unsure ? "? It is not known whether the project's check passed" : d.state === "stopped" ? "The check was stopped" : "✕ The check could not run";
  return { t: "check", key: `e${e.id}`, ts: e.ts, passed, failed, unsure, stopped: d.state === "stopped", ci: /^in the project's CI/.test(String(d.why ?? "")),
    words: `${ended}${reason.head ? `: ${reason.head}` : ""} · ${seconds(d.duration_ms)}${d.no_sandbox ? " · no sandbox" : ""}`, why: reason.more ? String(d.why).trim() : "",
    // A check the person asked for is theirs to send; Workroom sends only its own.
    who: !failed ? "" : d.workflow ? "The item's workflow waited for this check and decides what follows."
      : !d.by || d.by === "workroom" ? "" : "Not sent to the agent: you ran this check.",
    command: `$ ${d.command ?? ""} on ${short(d.head).slice(0, 7)}`, output: !d.output ? "" : failed ? String(d.output).split("\n").slice(-12).join("\n") : String(d.output),
    failing: failed || unsure ? wordsIn(d.failing) : [], task: where?.task ?? 0, project: Number(d.project ?? where?.project ?? 0), sent: !failed || !!d.workflow };
}

// A failed check in CI soon after the project's step after Finish failed is the same failure, seen twice: it is said in
// that step's block, not in one of its own. Not when another check came between them.
function failedStepBefore(c: Building, e: Ev): BlockOf<"afterEnd"> | undefined {
  const b = c.newest((x): x is BlockOf<"check" | "afterEnd"> => x.t === "check" || x.t === "afterEnd");
  return b?.t === "afterEnd" && !b.ok && !b.check && (e.ts ?? 0) - (b.ts ?? 0) <= 20 * 60 ? b : undefined;
}

// ------------------------------------------------------------------ each kind of note

const outputOf = (d: any) => (d.output ? String(d.output) : undefined);
const wordsIn = (list: unknown): string[] => (Array.isArray(list) ? list.map(String) : []);
const secondsIn = (d: any) => (d.duration_ms != null ? Number(d.duration_ms) / 1000 : null);

function showBaseBehind(c: Building, e: Ev, d: any) {
  const { project, task } = d.base_behind;
  // It says more than those before it, and does what they offer too.
  if (d.base_behind.clash) c.over("behind");
  c.alone({ t: "behind", key: `e${e.id}`, text: d.text ?? "", more: outputOf(d), project: Number(project), task: Number(task ?? 0),
    clash: Array.isArray(d.base_behind.clash), done: false });
}

function showOldBaseBehind(c: Building, e: Ev, d: any) {
  c.alone({ t: "behind", key: `e${e.id}`, text: d.text ?? "", project: c.where!.project, task: c.where!.task, done: false });
}

// The base was brought up to date: the notes before it say so, and offer it no more.
function showBaseUpdated(c: Building, e: Ev, d: any) {
  c.over("behind");
  c.line(e, d.text ?? "", { more: outputOf(d) });
}

// The task was taken up again to combine the two versions: the offer to do so is over.
function showBaseCombines(c: Building, e: Ev, d: any) {
  c.over("behind");
  c.line(e, d.text ?? "");
}

// Who has the failed check now: Workroom sent it to the agent, or did not, and why. Said in the check's own block (the
// newest), not on a line of its own; one sent offers its button no more.
function showWhoHasCheck(c: Building, e: Ev, d: any) {
  const check = c.newestCheck();
  if (!check) return c.line(e, d.text ?? "");
  check.who = d.check_fix && !d.waits ? `The agent has it: Workroom sent it to fix (${d.check_fix} of ${d.of ?? d.check_fix} in a row).` : String(d.text ?? "");
  if (d.check_fix || d.send === false) check.sent = true;
}

// Workroom sends the failed check no more: said in the check's own block too.
function showCheckFixDone(c: Building, e: Ev, d: any) {
  const check = c.newestCheck();
  if (check) check.who = String(d.text ?? "");
  else c.line(e, d.text ?? "", { cls: "warn" });
}

// A run of the agent's own makes one block of its wait, its start and its end, joined by the run's number. A run from
// before runs had one goes alone, so its end is the one's that runs.
function openRun<T extends "quick" | "tried">(c: Building, t: T, d: any, state: unknown) {
  return c.newest((b): b is BlockOf<T> => b.t === t && (d.run != null
    ? b.run === Number(d.run) && ["waiting", "room", "running"].includes(b.state)
    : b.state === "running" && state !== "running"));
}

function showQuickCheck(c: Building, e: Ev, d: any) {
  const open = openRun(c, "quick", d, d.check_quick);
  const now = { run: d.run != null ? Number(d.run) : null, command: String(d.command ?? ""), state: String(d.check_quick), began: d.began === true, copy: d.for === "copy", thrown: d.tried === true || !!open?.thrown, why: String(d.why ?? ""), output: String(d.output ?? ""), secs: secondsIn(d),
    after: !!d.after_turn, ended: d.after_turn && d.check_quick === "dropped" ? String(d.text ?? "") : "", endedWhy: "" };
  now.endedWhy = /^The quick check of this work was ended: (.+?)\.?$/.exec(now.ended)?.[1] ?? "";
  // Newer work is looked at: only what is said of that can be sent. The agent's own runs are its own to act on.
  if (now.after) offerNoMore(c);
  const own = { ...now, sent: !now.after || now.state !== "found", task: c.where?.task ?? 0 };
  if (open) Object.assign(open, own, { command: own.command || open.command });
  else c.alone({ t: "quick", key: `e${e.id}`, who: "", ...own });
}

// Who has what the quick check after a turn found: said in its own block, as for a check.
function showWhoHasQuick(c: Building, e: Ev, d: any) {
  const quick = c.newest((b): b is BlockOf<"quick"> => b.t === "quick" && b.after && b.state !== "dropped");
  if (!quick) return c.line(e, d.text ?? "");
  quick.who = d.quick_fix && !d.waits ? `The agent has it: Workroom sent it to put right (${d.quick_fix} of ${d.of ?? d.quick_fix} in a row).` : String(d.text ?? "");
  if (d.quick_fix || d.send === false) quick.sent = true;
}

function showTriedCheck(c: Building, e: Ev, d: any) {
  const open = openRun(c, "tried", d, d.check_try);
  if (open) {
    open.state = String(d.check_try); open.began = d.began === true; open.copy = d.for === "copy"; open.thrown ||= d.tried === true; open.secs = secondsIn(d);
    open.failing = wordsIn(d.failing); open.output = String(d.output ?? ""); open.why = String(d.why ?? "");
    return;
  }
  // A note from before it carried the command has it in its words only.
  const command = d.command ?? (d.text ?? "").replace(/^The agent(?:'s run of| runs) `([\s\S]*)` in the check's sandbox[\s\S]*$/, "$1");
  c.alone({ t: "tried", key: `e${e.id}`, run: d.run != null ? Number(d.run) : null, command: String(command), state: String(d.check_try), began: d.began === true, copy: d.for === "copy", thrown: d.tried === true, why: String(d.why ?? ""),
    secs: secondsIn(d), failing: wordsIn(d.failing), output: String(d.output ?? "") });
}

// The project's command after Finish: its start and how it ended are each a line of their own, never folded. One that
// failed offers to run it again; a later start offers it no more.
function showAfterFinish(c: Building, e: Ev, d: any) {
  // `group`: the project's command for all that was finished together, beside the one for this task alone. A new run of
  // the one says nothing of the other.
  const state = d.after_finish, task = c.where?.task, group = Array.isArray(d.group);
  if (state === "started") for (const b of c.blocks) if ((b.t === "afterAgain" || b.t === "afterEnd") && b.group === group) b.done = true;
  if (task && state !== "started" && typeof d.summary === "string") {
    c.alone({ t: "afterEnd", key: `e${e.id}`, ts: e.ts, summary: d.summary, output: String(d.output ?? ""), hint: String(d.hint ?? ""),
      pulls: wordsIn(d.pulls), project: Number(d.project ?? c.where!.project ?? 0), task, group, ok: state === "done", unsure: state === "unsure", done: false });
  } else if (task && (state === "failed" || state === "unknown")) c.alone({ t: "afterAgain", key: `e${e.id}`, text: d.text ?? "", task, group, done: false });
  else c.line(e, d.text ?? "", d.warn ? { cls: "warn" } : {});
}

function showAskVersions(c: Building, e: Ev, d: any) {
  c.over("askVersions");
  c.alone({ t: "askVersions", key: `e${e.id}`, text: d.text ?? "", task: c.where!.task, done: false });
}

function showVersions(c: Building, e: Ev, d: any) {
  // Chosen: the question above is answered.
  if (d.kept_version) c.over("askVersions");
  c.alone({ t: "versions", key: `e${e.id}`, text: d.text ?? "", task: c.where!.task, note: e.id, get: d.get.map((g: any) => ({ says: String(g.says ?? ""), name: String(g.name ?? "") })) });
}

function showTooBig(c: Building, e: Ev, d: any) {
  // Only the newest one offers its buttons: it says what is big now.
  c.over("tooBig");
  c.alone({ t: "tooBig", key: `e${e.id}`, text: d.lead ?? d.text ?? "", ways: wordsIn(d.ways), more: outputOf(d), task: c.where?.task ?? 0, done: false,
    items: d.too_big.map((x: any) => ({ path: String(x.path), shown: String(x.shown ?? x.path), size: String(x.size ?? ""), kind: String(x.kind ?? ""), inFolder: !!x.in_folder, gone: false })) });
}

// What was cleared from the task's copy, by Workroom or by the person: a line of its own, never folded.
function showCleared(c: Building, e: Ev, d: any) {
  for (const b of c.blocks) if (b.t === "tooBig") for (const x of b.items) if (d.cleared.includes(x.path)) x.gone = true;
  if (d.fits) c.over("tooBig");
  if (!Array.isArray(d.set_aside) || !d.set_aside.length) return c.line(e, d.text ?? "");
  c.alone({ t: "setAside", key: `e${e.id}`, text: d.text ?? "", task: c.where?.task ?? 0, ts: e.ts ?? 0,
    items: d.set_aside.map((x: any) => ({ id: String(x.id), shown: String(x.shown ?? x.path), size: String(x.size ?? ""), gone: false })) });
}

function showDiskShort(c: Building, e: Ev, d: any) {
  c.alone({ t: "diskShort", key: `e${e.id}`, text: d.text ?? "",
    items: d.disk_short.map((x: any) => ({ task: Number(x.task), title: String(x.title ?? ""), project: String(x.project ?? ""), size: String(x.size ?? "") })) });
}

const showBegun = (from: string, older: boolean): Show => (c, e, d) => c.alone({ t: "begun", key: `e${e.id}`, text: d.text ?? "", task: Number(d[from].task), older });

function showPutBack(c: Building, e: Ev, d: any) {
  for (const b of c.blocks) if (b.t === "setAside") for (const x of b.items) if (x.id === d.put_back) x.gone = true;
  c.line(e, d.text ?? "");
}

// Workroom started the agent, and why (after the person's no; to combine two versions), or combined two versions itself
// and wrote the project's made files again: never folded away.
function showStartedOrCombined(c: Building, e: Ev, d: any) {
  // Asked again, the agent has the two versions now; not while its turn waits, or when it could not start.
  if (d.combine && d.begun !== false) c.over("askVersions");
  c.line(e, d.text ?? "");
}

// A note the person should read (made files that could not be written, say): a line of its own, never folded into the
// setup group, whose line shows only the latest note.
function showWarning(c: Building, e: Ev, d: any) {
  c.line(e, d.text ?? "", { cls: "warn", more: outputOf(d) });
}

// What came of the agent's files at the end of a turn, for the group's line. The note's own words, with their numbers
// and each file, are in its row.
function plainNote(text: string, lines: string[]): string {
  if (/^Sandbox ready/.test(text)) return "Workroom set up the sandbox";
  if (/^No sandbox,/.test(text)) return "The agent runs with no sandbox";
  const out = /^Out of the sandbox: (\d+) files written, (\d+) removed, (\d+) left out\./.exec(text);
  if (!out) return text;
  const [saved, removed, left] = out.slice(1).map(Number);
  // The folder's own `.git` is never the agent's work, and says of no file that it was lost.
  const own = lines.filter((l) => /^left out \.git: git metadata(: not removed on the host)?$/.test(l)).length;
  const did = [saved && `${plural(saved, "file")} saved`, removed && `${plural(removed, "file")} removed`, left > own && `${plural(left - own, "file")} not taken over`].filter(Boolean);
  return `The agent's work: ${did.join(", ") || "no file saved or removed"}`;
}

function showSetupNote(c: Building, e: Ev, d: any) {
  const ready = /^(Sandbox ready|No sandbox)/.test(d.text ?? "");
  // A sandbox was made: the copy fits, however it came to.
  if (ready) c.over("tooBig");
  const b = c.setup(e);
  b.rows.push({ key: `e${e.id}`, text: d.text ?? "", error: !!d.error, lines: d.lines ?? [], ts: e.ts });
  // The workflow stopped for the person: that stays the group's line, marked, until a note says it went on (the
  // item was moved, or let in). A later ordinary note, such as the person's own message, does not undo it.
  if (d.error && (d.workflow?.waiting === "flagged" || /^The workflow stopped/.test(d.text ?? ""))) b.stop = d.text;
  else if (d.moved || d.workflow?.waiting === "") {
    b.stop = undefined;
    // The person's message may have stood between the stop and this note, so the stop can be in an earlier group.
    for (const block of c.blocks) if (block.t === "setup" && block.stop !== undefined) { block.stop = undefined; block.bad = false; }
  }
  // Otherwise the line says the latest note, marked as that note is: an earlier error stays marked on its own row.
  b.sum = d.error ? d.text : b.stop ?? plainNote(d.text ?? "", d.lines ?? []);
  b.bad = !!d.error || b.stop !== undefined;
  // The group's line shows the note whose words it shows, at that note's time: an error, or when no stop stays the line.
  if (d.error || b.stop === undefined) b.ts = e.ts;
}

// Which note goes where. Each kind is known by a field of its own, and the FIRST line here that takes a note shows it:
// a note with the fields of two kinds goes to the upper one. A new kind of note is a function above and a line at the
// end of this list, where it takes nothing from the kinds before it.
//
// A note no line takes is an ordinary one: a warning when it says `warn` (as notes of the kinds here may too, which is
// why the kinds are asked first), else a row of the setup group.
const NOTES: { is: (d: any, where?: Where) => unknown; show: Show }[] = [
  { is: (d) => d.warn && d.base_behind?.project, show: showBaseBehind },
  { is: (d) => d.base_combines, show: showBaseCombines },
  { is: (d, where) => where?.project && !d.base_behind && BEHIND.test(d.text ?? ""), show: showOldBaseBehind },
  { is: (d) => d.base_updated, show: showBaseUpdated },
  { is: (d) => d.check_fix || d.check_held, show: showWhoHasCheck },
  { is: (d) => d.check_fix_done, show: showCheckFixDone },
  { is: (d) => d.check_quick, show: showQuickCheck },
  { is: (d) => d.quick_fix || d.quick_held || d.quick_fix_done, show: showWhoHasQuick },
  { is: (d) => d.check_try, show: showTriedCheck },
  { is: (d) => d.after_finish, show: showAfterFinish },
  { is: (d, where) => where?.task && Array.isArray(d.ask_versions), show: showAskVersions },
  { is: (d, where) => where?.task && Array.isArray(d.get), show: showVersions },
  { is: (d) => Array.isArray(d.too_big), show: showTooBig },
  { is: (d) => Array.isArray(d.cleared), show: showCleared },
  { is: (d) => d.put_back, show: showPutBack },
  { is: (d) => Array.isArray(d.disk_short), show: showDiskShort },
  { is: (d) => d.begun_from?.task, show: showBegun("begun_from", true) },
  { is: (d) => d.begun?.task, show: showBegun("begun", false) },
  // What failed or was found, mostly by a check, moved the item: said in sight, not folded away with what the next turn
  // starts with.
  { is: (d) => d.moved?.by === "workflow" && ["found", "failed"].includes(d.moved.word), show: (c, e, d) => c.line(e, d.text ?? "") },
  { is: (d) => d.ended_early, show: (c, e, d) => c.line(e, d.text ?? "") },
  // Work that went in although its check had not passed on it.
  { is: (d) => d.went_in_check, show: (c, e, d) => c.line(e, d.text ?? "") },
  { is: (d) => d.builds_cleared > 0, show: (c, e, d) => c.line(e, d.text ?? "") },
  // Where the task's folder is now: the last note of a Discard would hide it.
  { is: (d) => typeof d.set_aside === "string", show: (c, e, d) => c.line(e, d.text ?? "") },
  { is: (d) => d.after_no || d.combine || d.made === "wrote", show: showStartedOrCombined },
  { is: (d) => d.always_allowed?.project, show: (c, e, d) => c.alone({ t: "alwaysAllowed", key: `e${e.id}`, text: d.text ?? "", project: Number(d.always_allowed.project) }) },
  // That files which were not saved are only in the old folder: not folded away either.
  { is: (d) => d.new_copy_made, show: (c, e, d) => c.line(e, d.text ?? "") },
  { is: (d, where) => where?.task && d.new_copy, show: (c, e, d) => c.alone({ t: "newCopy", key: `e${e.id}`, text: d.text ?? "", more: outputOf(d), task: c.where!.task, done: false }) },
];

function showNote(c: Building, e: Ev, dIn: any) {
  // What they wrote with a choice or a move is their message too: Workroom's line about the move no longer says those
  // words again. The block's key begins with "w", where the group the note opens next is `b` with the event's number.
  let d = dIn;
  const said = d.moved?.message;
  if (typeof said === "string" && said) {
    const item: Item = { t: "you", key: `e${e.id}`, text: said, attachments: [], marks: d.marks, mentions: [], steered: false };
    c.alone({ t: "msg", key: `w${e.id}`, who: "you", role: "author", session: e.session_id, ts: e.ts, items: [item] });
    // The words go with the full stop that may follow them (a kept message adds one), so the line keeps one full stop.
    const line = String(d.text ?? ""), at = line.indexOf(`: ${said}`);
    if (at >= 0) {
      const tail = line.slice(at + said.length + 2);
      d = { ...d, text: `${line.slice(0, at)}.${tail.startsWith(".") ? tail.slice(1) : tail}` };
    }
  }

  // Only the newest line about the folder offers the press, and none once there is a new copy or the task is discarded.
  if (d.unread || d.new_copy_made || /^Task discarded\b/.test(d.text ?? "")) c.over("newCopy");
  // A message to a step of a workflow shows as any other message that does, with its marks where it has them.
  if (d.comment) {
    c.message("you", e).items.push({ t: "you", key: `e${e.id}`, text: String(d.text ?? "").replace(/^You wrote: /, ""), attachments: [], marks: d.marks, mentions: [], steered: false });
    return;
  }
  const kind = NOTES.find((n) => n.is(d, c.where));
  const show = kind?.show ?? (d.warn ? showWarning : showSetupNote);
  show(c, e, d);
}

// ------------------------------------------------------------------ the conversation

// The function that shows each kind of event. A kind that is not here is no part of the conversation.
const EVENTS: Record<string, Show> = {
  prompt: showPrompt,
  say: showSay,
  think: showThink,
  tool: showTool,
  tool_result: showToolResult,
  ask: showAsk,
  answer: showAnswer,
  note: showNote,
  result: showResult,
  raw: showRaw,
  check: showCheck,
  // What the agent is doing now (thinking, with no words of it shown): for the line under the conversation only.
  status: () => {},
  // Events of earlier versions, which ran a review of their own and kept agents' decisions: a task that has them still
  // shows them, each as one line. Nothing makes them now.
  review: showReview,
  decision_reversed: showDecisionReversed,
};
export const STREAM_KINDS = new Set(Object.keys(EVENTS));

// `speaker` names the agent's words where no turn of them said who answered (a task from before turns did). `where` is
// the task's project and the task itself: an older note that the base is behind gets its button from them. `access`:
// what each turn may do with the work, where the page says it (an item in a workflow of the person's own).
export function buildConversation(events: Ev[], roles: Record<string, string>, speaker?: string, where?: Where, access: TurnAccess = {}): Block[] {
  const c = new Building(roles, speaker, where, access);
  for (const e of events) {
    if (!STREAM_KINDS.has(e.kind)) continue;
    // One event of a shape this code does not expect leaves the rest of the conversation as it is.
    try { EVENTS[e.kind](c, e, e.data ?? {}); } catch (err) { console.error("an event the conversation could not show", e, err); }
  }
  return c.blocks;
}

// ------------------------------------------------------------------ what the agent is doing now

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
