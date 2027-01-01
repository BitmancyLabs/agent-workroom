// Small helpers for the page's words: plurals, task states, the check. Dates and times, short ones too, are in time.ts,
// figures in figures.ts.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { getAppState } from "./appState";
import { anyWorks, couldNotStart, isOpenAttempt, isTrial } from "./attempts";
import { isAside, isMakers, moveOf } from "./move";
import { restEnds } from "./time";

export const capital = (x: unknown) => String(x ?? "").replace(/^./, (c) => c.toUpperCase());
// A word in capitals at the start (MCP, URL) is kept as it is.
export const lower1 = (s: unknown) => String(s ?? "").replace(/^.(?![A-Z])/, (c) => c.toLowerCase());
export const quoted = (s: unknown) => `“${String(s ?? "").length > 60 ? `${String(s).slice(0, 60)}…` : (s ?? "")}”`;
/** A title made of a prompt's first line: a long one ends with a whole word and "…", in at most 80 characters. */
export function titleFrom(prompt: string): string {
  const line = prompt.trim().split("\n")[0].trim();
  if (line.length <= 80) return line;
  const cut = line.slice(0, 79);
  // One long word (an address) has no earlier end near: it is cut where the room ends.
  const whole = /\s/.test(line[79]) ? cut : cut.replace(/\s+\S*$/, "");
  const kept = (whole.length > 40 ? whole : cut).replace(/[\uD800-\uDBFF]$/, "");
  return `${kept.replace(/[\s,;:.–—-]+$/, "") || kept}…`;
}
// The letters whose plain one is no part of them, as the server has them (`PLAIN_LETTERS` in agent_files.rs).
const OWN_SHAPE: Record<string, string> = { ß: "ss", æ: "ae", œ: "oe", þ: "th", ø: "o", ł: "l", đ: "d", ð: "d", ħ: "h", ı: "i", ŋ: "n", ſ: "s", ŧ: "t" };
/** The id a new thing gets by its name, as the server makes it (agent_files::plain_id): "Müller & Söhne" is muller-sohne.
 *  Empty where nothing is left of the name. */
export const idFrom = (name: string): string => name.toLowerCase().normalize("NFD").replace(/[\u0300-\u036f]/g, "").normalize("NFC")
  .replace(/[^a-z0-9]/gu, (c) => OWN_SHAPE[c] ?? (/[\p{Alphabetic}\p{N}]/u.test(c) ? "" : "-"))
  .replace(/-+/g, "-").replace(/^-/, "").slice(0, 40).replace(/-$/, "");
export const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
export const short = (sha?: string | null) => (sha ?? "").slice(0, 10);
export const seconds = (ms?: number | null) => `${Math.round((ms ?? 0) / 100) / 10} s`;
export const ordinal = (n: number) => ["first", "second", "third", "fourth", "fifth"][n - 1] ?? `${n}th`;
export const kTokens = (n: number) => (n >= 1e6 ? `${(n / 1e6).toFixed(n % 1e6 ? 1 : 0)}M` : n >= 1000 ? `${Math.round(n / 1000)}K` : String(n));

// A path inside a session's work copy is shown from the work copy's top: the long folder name in front of it is the
// sandbox's and says nothing to a reader.
export function local(text: unknown): string {
  const home = getAppState()?.home;
  if (typeof text !== "string") return (text as string) ?? "";
  if (!home) return text;
  const top = `${home.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}/sessions/s\\d+/work`;
  return text.replaceAll(new RegExp(`${top}(?:/|(?=[\\s'"\`;|&()>]|$))`, "g"), "");
}
/** The tools that run a command: Claude Code's, and a command of an agent spoken to over ACP. */
export const COMMAND_TOOLS = ["Bash", "acp:execute"];
/** The command of a request or a step, whichever agent's: `line` (empty where none can be read), `why` in the agent's own
 *  words, and `shown`, the fields these say, with how long it waits, which changes nothing about what runs. `byWords`:
 *  the server reads the command too (rules/command.rs), so it can be allowed by the words it starts with. */
export function commandIn(tool: string | null | undefined, input: any): { line: string; why: string; shown: string[]; byWords: boolean } {
  const i = input ?? {}, c = i.command;
  if (!COMMAND_TOOLS.includes(tool ?? "")) return { line: "", why: "", shown: [], byWords: false };
  // Antigravity CLI's own names.
  if (tool === "acp:execute" && !c && typeof i.CommandLine === "string" && i.CommandLine) {
    const has = (k: string, type: string) => (typeof i[k] === type ? [k] : []);
    const shown = ["CommandLine", ...has("toolSummary", "string"), ...has("WaitMsBeforeAsync", "number"), ...has("NotificationTimeoutSeconds", "number")];
    // As the server does, by words only where it holds nothing else (`antigravity_line`).
    return { line: i.CommandLine, why: typeof i.toolSummary === "string" ? i.toolSummary : "", shown,
      byWords: !!i.CommandLine.trim() && Object.keys(i).every((k) => shown.includes(k)) };
  }
  const line = Array.isArray(c) ? c.join(" ") : typeof c === "string" ? c : "";
  return { line, why: String(i.description ?? ""), shown: ["command", "description", "timeout"],
    byWords: !!line && !(tool === "acp:execute" && "CommandLine" in i) && (!Array.isArray(c) || c.every((w) => typeof w === "string")) };
}
// Who speaks for an agent: the name the server gives (`speaker`: the named agent, else its account's label or its
// program's name), never a word of the page's own. `reviewer` is the role of a session in which an earlier version ran
// a review: its messages are still in the task.
export const agentName = (role?: string, speaker?: string | null) => (role === "reviewer" ? "Reviewer" : speaker?.trim() || "The agent");

// Where a task stands. A task whose agent asks something waits on the person, whatever its state says; a turn that
// failed leaves the task waiting too, with nothing new to finish.
// A quick chat that answered is not waiting on the person as a task's work is.
export const CHAT_IDLE: [string, string] = ["answered", ""];
// The last turn, stopped by the person before it ended: not an answer.
export const STOPPED: [string, string] = ["stopped", "warn"];
// The states Workroom keeps for a task, as the server stores and sends them (TaskState in task_state.rs, whose test
// reads this line), and each in the page's words. A task is ready for the person when its turn has ended (idle).
export const TASK_STATES = ["new", "working", "idle", "merged", "done", "discarded"] as const;
export type TaskState = (typeof TASK_STATES)[number];
export const READY_STATE: TaskState = "idle";
// Each ending says what became of the work: it is in the project, there was nothing to bring in, or it was discarded.
export const STATE_WORDS: Record<TaskState, [string, string]> = { new: ["not started", ""], working: ["agent working", "info"], idle: ["ready for you", "warn"], merged: ["in the project", "ok"], done: ["closed, nothing to bring in", ""], discarded: ["discarded", ""] };
/** A task whose turn has ended and that waits for nobody, as the server says (lib/move.ts): put away by the person, or
 *  waiting for the tasks it made. It is not theirs, so nothing of it says so. */
export const atRest = (t: any) => t?.state === "idle" && !!t.move && moveOf(t).who === "" && moveOf(t).why !== "working";
export const atRestWords = (t: any) => (moveOf(t).why === "waits_for_items" ? "waits for the tasks it made" : isOpenAttempt(t) || t.try ? "done" : "at rest");
// The stage of what waits for the person, unless the server says that it does not wait for them now.
const theirs = (t: any) => (atRest(t) ? "rest" : "yours");
export const CLOSE_WORDS = "Close: nothing to bring in";
export const isClosed = (t: any) => ["merged", "done", "discarded"].includes(t?.state);
// What a task's next turn waits for, which then starts by itself (the server's waits.rs): its account's usage limit
// (`limit`), "Before you start" to be accepted (`consent`), a restart of Workroom (`restart`), or the next try after a
// start that was refused (`refused`). In a few words and in whole sentences; `at` is when it starts, if that is known.
// It is no failure, whatever the last turn came to. One that waits in line has its reason there (`TaskLine`). `paused`: the
// person paused its agent, and it goes on once they start that one again.
export type Waits = { for: "paused" | "limit" | "consent" | "restart" | "refused"; words: string; why: string; at: number | null };
export const isResting = (t: any) => ["idle", "new"].includes(t.state) && !!t.waits;
// A task whose next turn waits in line for room on its account or on the machine (the server's turn_line.rs): how many
// are ahead of it, what it waits for (`for`: `held`, `server`, `consent` or `restart` for something else than room, and
// `paused` for its agent, which the person paused and starts again), and both in
// words. One that leaves the rest of a plan to the person (`kept`, the server's kept_for_me.rs) is theirs to start now, as one
// that waits for room is. It starts by itself, so nothing waits on the person. One that starts once other tasks are finished
// (starts_after.rs) is said the same way, with `for` of `after`; so is one its workflow has no room for (actions/room.rs):
// `step`, a full step, or `start`, nothing new starts now. `begins`: it has not begun.
export type TaskLine = { ahead: number; for: string; words: string; why: string; since: number; begins?: boolean };
export const notForRoom = (l: TaskLine) => ["held", "server", "paused", "consent", "restart"].includes(l.for);
export const lineOf = (t: any): TaskLine | null => t?.line ?? null;
// A finished task's place in the line of finished work (the server's finish_line.rs), which says in what order work goes
// into the project: it waits, goes in now, or left without going in (`kind`: why). `still`: the line stands still for
// something only the person can put right; `cut`: what a restart left half done in their folder is theirs to judge;
// `stays`: it waits to learn whether its work is in an unreadable project folder, so it is not taken out yet;
// `order`: the lower goes in first; `waits_for`: a command after Finish that the line waits for, which runs or has ended
// and not well. `online`: its work goes in through a pull request online (finish_pull.rs), and as a `state`, it is in one
// (`url`, `number`) that somebody or GitHub merges there, or that waits for the person (`still`, and `kind`: why). `newer`: the task
// has work that is not in that yet, so it can be finished again.
export type FinishPlace = {
  state: "waits" | "going" | "combines" | "left" | "online"; ahead: number; order: number; words: string; why: string; still: boolean; cut: boolean; stays?: boolean; kind: string;
  waits_for: "runs" | "ended" | null; waits_run?: string | null; online?: boolean; newer?: boolean; url?: string; number?: number;
};
export const finishPlace = (t: any): FinishPlace | null => t?.finish_line ?? null;
/** Its pull request is over online, and its work does not come in by itself: closed there, or merged into another branch. */
const pullOver = (p: FinishPlace | null) => p?.state === "online" && ["closed", "elsewhere"].includes(p.kind);
/** Its work is in a pull request that is open online, and nothing came since. */
const inPull = (p: FinishPlace | null) => p?.state === "online" && !p.newer && !pullOver(p);
/** Finished, and it goes in by itself: nothing to finish again meanwhile. */
export const finishWaits = (t: any) => ["waits", "going", "combines"].includes(finishPlace(t)?.state ?? "") || inPull(finishPlace(t));
/** Its pull request ended online, and its work is not in. */
export const finishClosed = (t: any) => pullOver(finishPlace(t)) && !finishPlace(t)?.newer;
/** Finished, and it did not go in: what the person looks at next. */
export const finishBack = (t: any) => t?.state === "idle" && !isResting(t) && !t.line && (finishPlace(t)?.state === "left" || finishClosed(t));
/** It did not go in because its agent combined it with newer work, which the person has not seen yet. */
export const finishCombined = (t: any) => finishBack(t) && finishPlace(t)?.kind === "combined";
// Its last turn was to combine it with newer work, and failed at that: why it did not go in says both.
const notCombined = (t: any) => finishBack(t) && ["clash", "choice", "choose"].includes(finishPlace(t)?.kind ?? "");
/** It did not go in because newer work changed the same: the agent combines them next. */
export const finishClash = (t: any) => finishBack(t) && finishPlace(t)?.kind === "clash";
/** Which agent combines the item's work with newer work: the one that wrote it, or the one that stands in for it
 *  (`instead_of`, and `why`). Null for a task with one agent. The server decides it (engine/writer.rs). */
export type Combines = { name: string; of: string; instead_of: string | null; why: string | null };
export const combinesOf = (v: any): Combines | null => v?.workflow?.combines ?? null;
/** Who to say it is: a name, or the agent. */
export const combiner = (name?: string | null) => name || "the agent";
// A heavy command of the task (its check, its setup, its workflow's command) that waits until the machine has room beside
// other tasks' (the server's check_line.rs): whose it is, its place, and what it waits for, in words.
export type CommandWaits = { what: string; ahead: number; words: string; why: string; since: number };
export const commandWaits = (t: any): CommandWaits | null => t?.command_waits ?? null;
export const checkWaits = (t: any) => commandWaits(t)?.what === "The project's check";
export const quickWaits = (t: any) => commandWaits(t)?.what === "The project's quick check";
// An update left two versions of a file for the person to choose from: no work goes on or in until they chose. The server
// says so, and which files (engine/whose_move.rs), however the last turn ended, and also where the update started none.
export const choiceWaits = (t: any) => !!moveOf(t).choice;
export const choiceWords = (t: any) => `${moveOf(t).choice}.`;
// A turn that left such a choice is kept as failed, in the server's words: no reason once the choice waits no more.
export const failedWhy = (turn: any): string => { const why = String(turn?.outcome ?? ""); return why.startsWith("Two versions wait for your choice") ? "" : why; };
export const turnFailed = (t: any) => t.state === "idle" && t.last_turn?.state === "failed" && !isResting(t) && !t.line && !choiceWaits(t) && !notCombined(t);
// The limit's words are the page's own, with the time as this browser writes it. Empty for a task that waits for nothing.
export const restWords = (t: any): string => (t.waits?.for === "limit" ? `resting until ${restEnds(t.waits.at)}` : t.waits?.words ?? "");
/** What such an item waits for, as a sentence. */
export const restWhy = (t: any): string => (t.waits?.for === "limit" ? `Its account reached its usage limit. Its next turn starts by itself at ${restEnds(t.waits.at)}.` : t.waits?.why ?? "");
// A turn cut before it ended, its work so far kept: by a restart of Workroom (`interrupted`, the server's recover.rs)
// or by a Stop (`stopped`). The item waits for a follow-up to go on, not as one whose turn ended, and a Finish would
// take half-done work. A turn that its own step ended, as the check beside it had settled where the item goes, left nothing
// undone (the server's `ended_early`).
const endedEarly = (t: any) => String(t?.last_turn?.outcome ?? "").startsWith("ended early: ");
export const turnCut = (t: any): "interrupted" | "stopped" | null =>
  t?.state === "idle" && !choiceWaits(t) && !endedEarly(t) && !isResting(t) && !t.line && ["interrupted", "stopped"].includes(t.last_turn?.state) ? t.last_turn.state : null;
// A turn a restart cut goes on by itself; one that stays cut is the person's, such as when Workroom gave up starting it again.
export const INTERRUPTED: [string, string] = ["needs you to go on", "warn"];
// The server says how often it was cut, and why it does not go on by itself.
export const cutWords = (t: any) => {
  // An attempt takes no follow-up before it is kept.
  const why = turnCut(t) === "interrupted" ? t.last_turn.outcome || "Workroom was stopped while this turn ran" : "Stopped by you";
  if (isTrial(t)) return `${why}. It only tries a suggestion, and does not go on.`;
  if (isOpenAttempt(t)) return `${why}. It can go on once you have kept it.`;
  return turnCut(t) === "interrupted" ? `${why}. Send a follow-up to go on.` : `${why}: send a follow-up to go on.`;
};
export const CUT_FINISH = "The last turn did not finish: Finish would merge its work as it was cut.";
// What a task's own workflow says of it now (the `flow` column, as the state sends it): empty on the built-in one.
export function flowOf(t: any): { waiting?: string; why?: string; running?: { action?: string; waits?: boolean } | null } {
  if (t?.flow && typeof t.flow === "object") return t.flow;
  try { return typeof t?.flow === "string" && t.flow ? JSON.parse(t.flow) ?? {} : {}; } catch { return {}; }
}
// An item that came from outside and waits to be let in: nothing of it runs until the person has read it.
export const isHeld = (t: any) => t.state === "new" && flowOf(t).waiting === "held";
// An item that waits in a step of its workflow for the project's own check, or its quick one: it goes on by itself, so
// nothing waits on the person meanwhile.
export const waitsForCheck = (t: any) => (t.state === "idle" || t.state === "new") && ["run_check", "run_quick_check"].includes(flowOf(t).running?.action ?? "");
export const CHECK_WAIT = "waits for its check";
export const checkWait = (t: any) => (flowOf(t).running?.action === "run_quick_check" ? "waits for its quick check" : CHECK_WAIT);
// An item whose workflow's command waits for its place on this machine: it goes on by itself too.
export const COMMAND_WAIT = "waits for its command";
export const waitsForCommand = (t: any) => (t.state === "idle" || t.state === "new") && flowOf(t).running?.action === "run_command" && flowOf(t).running?.waits === true;
// The stages in which work goes on without the person: its agent works, or its workflow waits for the check or for
// its command's place. Of several attempts at one piece of work: one of them works, whichever has the row.
export const goesOn = (t: any) => anyWorks(t) || ["running", "checking", "command"].includes(stageOf(t));
// An item whose own workflow ended in a final step of the done kind, its work neither merged nor discarded: what is left
// is the person's Finish, which merges it (docs/workflows.md: no step merges). With no change on its branch there is
// nothing to finish (`endedDone`). `ended_in` is what the program sends, in the state's tasks and in a task's own view.
const endedDone = (t: any) => t?.state === "idle" && !t.chat && t.ended_in?.category === "done";
export const finishLeft = (t: any) => endedDone(t) && t.ended_in.changed !== false;
export const doneNothingLeft = (t: any) => endedDone(t) && t.ended_in.changed === false;
export const finishWords = (t: any, base?: string, plain = false) =>
  `Done in its workflow${t?.ended_in?.name ? ` (${t.ended_in.name})` : ""}${plain ? ". Press Keep the work to put it in your folder." : `: finish it to merge its work into ${base || "the base branch"}.`}`;
// Finish, in the words of a person who does not use git: the task's work is added to the base in the project folder.
// The git words (a merge of the task's branch) are in its title, for whoever wants them.
// Where the project says that finished work goes in through a pull request (`online`), it is sent there instead; and so is
// what came since of a `task` that has one open, also when the project's setting was turned off.
export const goesOnline = (project: any, task?: any): boolean =>
  project?.finish_by === "pull_request" || (finishPlace(task)?.state === "online" && !pullOver(finishPlace(task)));
// Of work that GitHub would merge by itself but for a file it changes (`diff.online.held`, engine/pull_files.rs).
export const personMerges = (diff: any): string => (diff?.online?.held ? `A person merges it online, because it changes ${diff.online.held}.` : "");
// `several`: the task changes other projects too, and goes into all of them or into none.
export const finishLabel = (base: string, online = false, several = false) => (online ? "Finish: send online" : several ? "Finish: add to its projects" : `Finish: add to ${base}`);
export const finishTitle = (base: string, online = false, several = false) => online
  ? "Sends the task's work online as a pull request. Your project folder stays as it is until it is merged there; you are asked first."
  : several ? "Puts the work into each project it changes. Nothing goes in unless all of it fits; you are asked first."
  : `Adds the task's work to ${base} in your project folder. In git words: merges the task's branch into ${base}; you are asked first.`;
/** The page's stage for each word the server says of where a task stands (`move.why`): `word_for` in engine/standing.rs,
 *  `whose_move.rs`, `word_of_files` in maker.rs and `say_choice` in attempts_row.rs. A new word there needs its stage here:
 *  tests/web-lib.mjs reads both. The closed ones come from the task's own state (`stageOf`). */
export const STAGE_OF: Record<string, string> = {
  // A request that is open is said first (`stageOf`): what is left to this word is a folder the agent asked to read.
  asks: "yours",
  held: "held", decide: "yours", choice: "yours", choose: "yours", line_stands: "yours",
  working: "busy", not_started: "new",
  before_you_start: "resting", resting: "resting", restarting: "resting", starts_later: "resting", agent_paused: "resting",
  in_line: "line", waits_for_room: "line", waits_for_tasks: "line", waits_for_items: "rest",
  line_to_finish: "finishing", online: "online", online_back: "yours", sent_back: "yours",
  failed: "failed", stopped: "yours", interrupted: "yours", check_failed: "yours", check_unsure: "yours", quick_check_found: "yours",
  ready: "yours", answer: "answer", answered: "chat", ended: "ended",
  // `finishing`: merged, and the project's command after Finish runs.
  finishing: "finished", finished: "finished", done: "closed", discarded: "other",
};
const NEXT_TURN_WAITS = ["before_you_start", "resting", "restarting", "starts_later", "agent_paused", "in_line"];
const inFinish = (t: any) => (finishPlace(t)!.still ? theirs(t) : finishPlace(t)!.state === "online" ? "online" : "finishing");
/** Where a task stands, for the page: the server's word through `STAGE_OF`. What goes on by itself is said before what is
 *  left to the person, and a word that waits for them hides nothing else that does, but for a turn in the line for room,
 *  which is said also while its agent is paused. A line of its own has only what the word does not say ("More"), or what
 *  waits for the person beside the word ("Beside"). */
export function stageOf(t: any) {
  // More: the word stays what the task waits for, while the person has put that aside (lib/putAside.ts).
  if (isAside(t)) return "aside";
  // More: `asks` is also said of a folder the agent wants to read, which is no request to answer in the task.
  if (t.pending > 0) return "asks";
  // More: the server says no word of a closed task. Its work may still be on its way in.
  if (isClosed(t)) return finishWaits(t) ? inFinish(t) : STAGE_OF[t.state === "merged" ? "finished" : t.state];
  // More: such a choice also waits beside another word that stops work (`before_you_start`).
  const why = choiceWaits(t) ? "choice" : moveOf(t).why;
  const says = (...words: string[]) => words.includes(why);
  const stage = STAGE_OF[why];
  if (!stage) return "other";
  if (says("choice", "choose")) return theirs(t);
  // More: a turn that waits in line for room may have the word of what else holds it.
  if (lineOf(t) && says(...NEXT_TURN_WAITS)) return "line";
  // More: of what is at the task, whether it is its agent, or its workflow that waits for the check or a command's place.
  if (t.state === "working") return "running";
  if (says("working") && waitsForCheck(t)) return "checking";
  if (says("working") && waitsForCommand(t)) return "command";
  // Beside: neither word goes on by itself, and of a paused agent nobody is told. So what its workflow or its pull request
  // waits for is said, but of a task the person has put away.
  if (says("before_you_start", "agent_paused") && (["flagged", "asked"].includes(flowOf(t).waiting ?? "") || (finishWaits(t) && finishPlace(t)!.still))) return t.archived_ts > 0 ? theirs(t) : "yours";
  // More: a start that was refused is the person's; and whose move it is: somebody else's comes before what the turn left.
  if (couldNotStart(t)) return "yours";
  if (isMakers(t)) return "maker";
  if (stage === "yours" && !says("decide", "line_stands") && !finishWaits(t)) {
    // Beside a folder asked for, or a pull request that is over: the turn that failed, to be tried again.
    if (turnFailed(t)) return "failed";
    // More: a quick chat waits on nothing, also when its turn was cut: it is read when the person comes back to it.
    if (t.chat && !says("asks")) return "chat";
    // More, and beside a folder asked for: done in its own workflow, where Finish is left. Without a change nothing is.
    if (finishLeft(t) && !finishBack(t)) return "finish";
    if (doneNothingLeft(t) && !finishBack(t) && !says("asks")) return "ended";
  }
  // More: the word stays when it is nobody's move, such as of a task the person has archived.
  return ["yours", "answer"].includes(stage) && atRest(t) ? "rest" : stage;
}
// Whether a task stands with those not started, whatever is at it or it waits for before its first turn.
export const notStarted = (t: any) => t.state === "new" && ["new", "resting", "busy", "rest"].includes(stageOf(t));
/** Whether its failed turn is said of it: also where its workflow stopped for that (`decide`), or its maker has the move. */
export const saysFailed = (t: any) => stageOf(t) === "failed" || (["yours", "maker"].includes(stageOf(t)) && turnFailed(t) && !finishWaits(t));
/** Something is at it, or its items take it further: what its last turn or its workflow left is not said meanwhile. */
export const goesFirst = (t: any) => ["working", "waits_for_items"].includes(moveOf(t).why);
/** What `busy` is called: what follows a turn goes on, a check runs again, or the next turn is being started. */
export const busyWords = (t: any) => (t.state === "new" ? "getting ready" : "under way");
export function failWords(turn: any) {
  const why = failedWhy(turn).split("; ")[0];
  return why ? `The agent's last turn failed: ${why}.` : "The agent's last turn failed.";
}

export const CHECK_WORDS: Record<string, [string, string]> = { running: ["check running", "info"], passed: ["check passed", "ok"], failed: ["check failed", "bad"], unsure: ["check not sure", "warn"], error: ["check could not run", "warn"], stopped: ["check stopped", ""] };
// What the quick check after a turn said, in a list: words that are never a check's, and no colour of one that passed.
export const QUICK_WORDS: Record<string, [string, string]> = { running: ["quick check running", "info"], waiting: ["quick check waits", ""], nothing: ["quick check found nothing", ""], found: ["quick check found something", "warn"], unsure: ["quick check not sure", "warn"], error: ["quick check could not run", "warn"] };
/** When a project's check runs by itself, as it does (the server's `check_when`). One at Finish whose quick check is gone stays at Finish. */
export type CheckWhen = "turn" | "finish" | "asked";
export const checkWhen = (p: any): CheckWhen => (p?.check_when === "asked" ? "asked" : p?.check_when === "finish" && p.check_command ? "finish" : "turn");
/** What looks at the work after a turn in a project whose check waits for Finish. */
export const afterTurns = (quick: unknown) => (quick ? "the quick check after each turn" : "and with no quick check nothing after a turn");
/** The button that finishes a project's work, by its name: the one of a folder whose history Workroom keeps, or Finish. */
export const finishButton = (p: any) => (p?.history ? "Keep the work" : "Finish");
export const lastPress = (project: any, task?: any, several = false) =>
  (project?.history && !several ? "Keep the work" : finishLabel(project?.base_branch ?? "", goesOnline(project, task), several));
export const KEEP_TITLE = "Puts the agent's work into your folder. Files you changed meanwhile stay as you left them; you are asked first.";
/** What a task is, for somebody who has none yet: the empty lists, New task and the setup say it in these words. */
export const A_TASK = "A task is a piece of work that you give an agent in one of your projects. The agent works on a copy: nothing of it goes into your folder until you finish or keep the work.";
// The words an "always allow" was given for, from an answer's detail: none when it was for everything the tool does,
// one, or one for each command of a line (`prefixes`).
export const allowedWords = (d: { prefix?: string; prefixes?: string[] }): string[] => (d.prefixes?.length ? d.prefixes : d.prefix ? [d.prefix] : []);
