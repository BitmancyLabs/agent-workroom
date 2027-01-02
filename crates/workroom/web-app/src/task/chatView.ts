// What the reply box shows, in the page's words. The menus are filled from what the task's agent said it offers (its
// models, thinking levels and commands), kept by the server with the task. A message written while the agent works
// waits, and goes when that turn ends (Claude Code takes it in after its current step).
// `chatView`, near the end, puts it together; each part of it is a function of its own above it, where the first
// condition that holds decides the words.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { attachWords, MAX_ATTACH } from "../chat/attach";
import type { Choice, PastTask, View } from "../chat/Composer";
import { placeName } from "../lib/chats";
import { runsAsName } from "../lib/runsAs";
import { agentName, capital, kTokens, ordinal, plural, turnFailed } from "../lib/words";

const WORKROOM_COMMANDS: [string, string][] = [["finish", "Add the task's work to the base (a git merge)"],
  ["update", "Bring what changed in the base into the task's work copy"], ["stop", "Stop the agent's turn"], ["start", "Start the agent"]];
const MODE_WORDS: Record<string, [string, string]> = { ask: ["Asks before edits", "Every change to a file waits for you"], "accept-edits": ["Edits go ahead", "Changes its copy freely; commands still follow your rules"],
  plan: ["Plan first", "Reads and proposes; changes no file until you switch"] };
// By the words, not the mode: on a phone the picture may stand alone, and a rule for edits wins over the mode.
const MODE_ICON: Record<string, string> = { "Asks before edits": "◐", "Edits go ahead": "●", "Plan first": "◇", "No edits": "⊘" };
const MODE_SHORT: Record<string, string> = { "Asks before edits": "Asks first", "Edits go ahead": "Edits go", "Plan first": "Plan" };

// ---- what the task's agent said of itself
const projectAgent = (st: any, projectId: number) => st?.projects?.find((p: any) => p.id === projectId)?.agent ?? {};
// What the task's agent offers: its own last report, else the newest report of the same agent from another task. The
// agent is the one chosen for the task (agent.kinds), whose id is its kind's word, else its project's.
export function reportOf(st: any, task: any) {
  let own = null;
  try { own = task?.agent_report ? JSON.parse(task.agent_report) : null; } catch { /* an old row */ }
  return own ?? st?.agent_reports?.[task?.kind || (projectAgent(st, task?.project_id).id ?? st?.agent?.id)] ?? null;
}
// The name of the task's agent program: the one chosen for it, else its project's.
// A task's own view says it in the server's words (`runs_as_name`, an account's label), which every list may not have.
export const taskAgentName = (st: any, task: any) => (task?.runs_as_name || (task?.kind ? runsAsName(st, task.project_id, task.kind) : null))
  ?? projectAgent(st, task?.project_id).kind ?? st?.agent?.kind;
// The models a menu offers, each once (a report kept from before may list one twice). A model the agent calls "default"
// is the agent's default, shown first by the menus.
export const modelsOf = (report: any) => (report?.models ?? []).filter((m: any, i: number, all: any[]) =>
  m.value && m.value !== "default" && all.findIndex((x: any) => x.value === m.value) === i);
// The item as the agent it was made to run as has it. Its row holds what the agent a step put on it (`agent_on`) runs
// with, and what the person chooses here is kept for the item's own: so that one's choices are shown, and its models.
// Where it is on the item itself, only its mode may differ there: a freer one waits for the next turn.
function asItsOwn(task: any): any {
  let own: any = null;
  try { own = JSON.parse(task.own_agent); } catch { /* none is kept, or an old row */ }
  if (!task.agent_on) return own?.mode ? { ...task, mode: own.mode } : task;
  if (!own) return { ...task, model: "", effort: "" };
  const report = own.runs_program === task.runs_program ? task.agent_report : "";
  return { ...task, kind: own.kind, runs_as_name: null, model: own.model ?? "", effort: own.effort ?? "", mode: own.mode || task.mode, agent_report: report };
}
const nameOn = (task: any): string => (task.agent_on ? task.agent_on.name || task.agent_on.agent || "The step's agent" : "");
// The step's agent that takes the next message, with what it runs with, as the server says it; null for the item's own.
const stepReplies = (v: any) => (v.workflow?.reply_to?.of === "step" && v.workflow.reply_to.mode ? v.workflow.reply_to : null);
// A choice as it shows at once, before the server has it: on the item's own agent, as the server keeps it.
export function withChoice(task: any, body: Record<string, string>): any {
  const row = task.agent_on ? task : { ...task, ...body };
  if (!task.own_agent) return row;
  try { return { ...row, own_agent: JSON.stringify({ ...JSON.parse(task.own_agent), ...body }) }; } catch { return row; }
}
// The model of the item, and beside it that of the step's agent that worked last.
export function modelOfItem(task: any): string {
  const said = (model: unknown) => String(model || "agent's default");
  return task.agent_on ? `${said(asItsOwn(task).model)} (${nameOn(task)}: ${said(task.model)})` : said(task.model);
}
const modelName = (report: any, value: string) => modelsOf(report).find((m: any) => m.value === value)?.name ?? capital(value);
export function effortsOf(report: any, model: string) {
  if (report?.efforts) return report.efforts.map((e: any) => [e.value, e.name ?? e.value]);
  const m = (report?.models ?? []).find((x: any) => x.value === (model || "default")) ?? (report?.models ?? [])[0];
  return (m?.efforts ?? []).map((e: string) => [e, capital(e)]);
}
// Claude Code takes a message into the turn it is working on once its current step (a tool call) ends, as it does in
// a terminal; any other agent gets it when the turn ends.
export const steersIn = (st: any, task: any) => task?.state === "working" && reportOf(st, task)?.protocol === "claude";
// How full the conversation is, after the agent's last answer.
export function contextOf(report: any) {
  const c = report?.context;
  const size = Number.isFinite(c?.size) && c.size > 0 ? c.size : null;
  // Summarised, with no new count yet (Pi's adapter has none it trusts until the model's next answer).
  if (c?.summarised && !Number.isFinite(c.used)) return { used: null, size: size as number | null, pct: null, compactsAt: null, level: "" };
  if (!c || !Number.isFinite(c.used)) return null;
  const pct = size ? Math.round((100 * c.used) / size) : null;
  return { used: c.used as number, size: size as number | null, pct, compactsAt: c.compacts && Number.isFinite(c.compacts_at) ? (c.compacts_at as number) : null, level: levelOf(pct) };
}
function levelOf(pct: number | null): string {
  if (pct == null) return "";
  if (pct >= 80) return "full";
  return pct >= 60 ? "warn" : "";
}

// ---- where the task stands, as far as the reply box's words depend on it
type Standing = {
  state: string;
  running: boolean;
  // A message written now goes into the turn at work (`steersIn`): so only while the agent works.
  steers: boolean;
  // Nothing can be written to it any more.
  closed: boolean;
  failed: boolean;
};
function standingOf(st: any, v: any): Standing {
  const { task } = v;
  return {
    state: task.state,
    running: task.state === "working",
    steers: steersIn(st, task),
    // A finished or discarded task still takes a message: it reopens the task. Only one discarded before it ever ran is shut.
    closed: task.state === "discarded" && !(v.turns ?? []).length,
    failed: turnFailed(task),
  };
}

// ---- the box itself: what it says while it is empty, and its Send button
function placeholderOf(st: any, v: any, now: Standing): string {
  if (now.state === "new") return notStartedWords(v.workflow);
  if (now.state === "merged") return v.project?.history && !v.task?.also?.length
    ? "Its work is in your folder. Write to keep going from there"
    : `Its work is in ${v.task?.also?.length ? "its projects" : "the project"}. Write to keep going from ${v.project?.base_branch ?? "the base branch"}`;
  if (now.state === "done") return "Closed. A message opens it again";
  if (now.closed) return "This task was discarded before it started";
  if (now.state === "discarded") return "Discarded. A message brings it back, with its work";
  if (now.steers) return "Write now: it goes in when the agent's current step ends";
  if (now.running) return "Write now: it waits, and goes when this turn ends";
  if (v.workflow?.reply_to?.of === "workflow") return "Write a message, / for commands, @ for files";
  return `Reply to ${replyToWords(st, v)}, / for commands, @ for files`;
}
// Where the step's comment list begins with a move to another step and the box shows that last line.
function sendsOf(v: any, now: Standing): string | null {
  const to = v.workflow?.reply_to;
  const m = to?.of === "workflow" ? to.moves : null;
  if (!m || now.closed || now.steers || now.running || ["new", "merged", "done", "discarded"].includes(now.state)) return null;
  const name = m.name || m.step;
  return m.starts ? `What you write sends it to ${name}, where ${m.agent || "its agent"} works on it.` : `What you write sends it to ${name}.`;
}
// What a task that has not started waits for. On the built-in workflow, or none, that is the person's Start.
function notStartedWords(workflow: any): string {
  if (workflow?.held) return "Let it in first";
  if (workflow?.needs_person) return "Run the step again, or move it, first";
  if (!workflow || workflow.builtin) return "Start the agent first";
  if (workflow.step?.starts) return "Its agent has not started: see above";
  return "This step starts no agent by itself: see above";
}
// Who a message written now goes to, as the server says it: the step's agent, else the item's own.
// Where a step put another agent on the item, that one spoke last and is not who gets the message: the item's own is
// then named by its account.
function replyToWords(st: any, v: any): string {
  const to = v.workflow?.reply_to;
  const own = to?.of === "item" && v.task.agent_on ? (to.account ? runsAsName(st, v.task.project_id, to.account) : "the item's agent") : null;
  const name = to?.name || agentName("author", own || v.task.speaker);
  return to?.access === "read" ? `${name} (it only reads in this step)` : to?.access === "try" ? `${name} (it only tries things in this step)` : name;
}
function sendTitleOf(now: Standing): string {
  if (now.steers) return "It goes in when the agent's current step ends";
  if (now.running) return "Queue: it goes when this turn ends";
  return "Send";
}

// ---- how the agent works: the task's mode, under the person's rules for edits
type Rules = { edits?: string };
const refusedByRules = (rules: Rules, mode: string) => mode === "accept-edits" && rules.edits === "deny";
function modeButton(rules: Rules, taskMode: string): View["mode"] {
  const mode = refusedByRules(rules, taskMode) ? "ask" : taskMode;
  const words = modeWords(rules, mode);
  return { ico: MODE_ICON[words] ?? "◐", words, short: MODE_SHORT[words] ?? "", cls: modeClass(rules, mode), title: "How the agent works in this task. Your rules in Settings still win." };
}
// A rule that lets edits go ahead, or refuses them, is said instead of the mode; but Plan first is said as it is.
function modeWords(rules: Rules, mode: string): string {
  if (mode !== "plan" && rules.edits === "allow") return "Edits go ahead";
  if (mode !== "plan" && rules.edits === "deny") return "No edits";
  return MODE_WORDS[mode]?.[0] ?? mode;
}
function modeClass(rules: Rules, mode: string): string {
  if (mode === "plan") return "plan";
  return mode === "accept-edits" || rules.edits === "allow" ? "edits" : "";
}
function modeMenu(rules: Rules, taskMode: string, whose: string): View["modeMenu"] {
  const choice = (mode: string): Choice => ({ value: mode, ico: MODE_ICON[MODE_WORDS[mode][0]], name: MODE_WORDS[mode][0], on: taskMode === mode,
    disabled: refusedByRules(rules, mode), sub: modeChoiceWords(rules, mode) });
  return { head: `How ${whose || "the agent"} works · your rules in Settings still win`, items: ["ask", "accept-edits", "plan"].map(choice) };
}
function modeChoiceWords(rules: Rules, mode: string): string {
  if (refusedByRules(rules, mode)) return "Your rules refuse every change to a file";
  if (mode === "ask" && rules.edits === "allow") return "Your rules let edits go ahead anyway";
  return MODE_WORDS[mode][1];
}

// ---- the model, and how hard it thinks: a small menu of its own beside the model, when the agent said which levels
// the model has. With none, a level the task names is said on the model's button.
type Levels = [value: string, name: string][];
function modelButton(report: any, task: any, levels: Levels): View["model"] {
  return {
    main: task.model ? modelName(report, task.model) : "Default model",
    sub: task.effort && !levels.length ? `· ${task.effort}` : "",
    short: task.model ? "" : "Default",
    title: levels.length ? "The model, from the next turn" : "The model and how hard it thinks, from the next turn",
  };
}
// With no level to choose and a reason known (`effort_why`), the button stays and its menu says why.
function effortButton(report: any, task: any, levels: Levels): View["effort"] {
  if (!levels.length) return report?.effort_why ? { main: "Thinking", title: report.effort_why, why: report.effort_why } : null;
  const name = levels.find(([value]) => value === task.effort)?.[1] ?? capital(task.effort);
  return { main: task.effort ? `Thinking: ${name}` : "Thinking", title: "How hard the model thinks, from the next turn" };
}
function effortChoices(report: any, task: any, levels: Levels): Choice[] {
  // A level chosen while there were some can still be let go, in the menu that says why there are none now.
  if (!levels.length && !(report?.effort_why && task.effort)) return [];
  return [{ value: "", name: "Default", sub: "What the agent uses when no level is named", on: !task.effort },
    ...levels.map(([value, name]) => ({ value, name, on: task.effort === value }))];
}
function modelMenu(report: any, task: any, agent: string, levels: Levels, steps: string): View["modelMenu"] {
  const dflt = (report?.models ?? []).find((m: any) => m.value === "default");
  return {
    head: report ? `${agent}'s models · as it reported them` : `${agent} has not said which models it offers yet`,
    items: [{ value: "", name: dflt?.name ?? "Agent's default", sub: dflt?.description || "Whatever the agent program is set to use", on: !task.model },
      ...modelsOf(report).map((m: any) => ({ value: m.value, name: m.name ?? m.value, sub: m.description ?? "", on: task.model === m.value, inUse: !steps && report.model_now === m.value }))],
    note: report ? "" : "Workroom asks the agent when it starts; an agent that wants its sign-in first fills this at its first turn.",
    efforts: effortChoices(report, task, levels),
    foot: [...(steps ? [`This is for the item's own agent. ${steps} keeps the model its own page names.`] : []), "A change applies from the next turn. A new model reads the whole conversation again without the cache, so that turn costs more."],
  };
}

// ---- how full the conversation is: nothing before the agent said it, nor in a task nobody can write to
type Context = NonNullable<ReturnType<typeof contextOf>>;
function contextRing(report: any, closed: boolean): View["ctx"] {
  const c = contextOf(report);
  if (!c || closed) return null;
  return c.used == null ? summarisedRing(c.size) : fullnessRing(c, c.used, report);
}
// Summarised, with no new count yet.
function summarisedRing(size: number | null): View["ctx"] {
  return {
    cls: "", level: "", bar: 0, pct: "",
    words: size ? `summarised / ${kTokens(size)}` : "summarised",
    title: "The agent summarised the conversation; how full it is now shows after its next answer",
    head: "Context · summarised",
    big: "Summarised", bigPct: "",
    foot: ["The agent summarised the conversation to free room. How full it is now shows after its next answer."],
    compact: null,
  };
}
function fullnessRing(c: Context, used: number, report: any): View["ctx"] {
  return {
    cls: c.level, level: c.level, bar: c.pct,
    ...(c.size ? shareWords(used, c.size, c.pct) : countWords(used)),
    head: "Context · after the agent's last answer",
    foot: [roomWords(c.level), ...(c.compactsAt ? [compactsAtWords(c.compactsAt)] : [])],
    compact: compactWords(report),
  };
}
// The tokens in the conversation, of how many the agent said there is room for; `countWords` when it did not say.
const shareWords = (used: number, size: number, pct: number | null) => ({
  words: `${kTokens(used)} / ${kTokens(size)}`, pct: `${pct}%`,
  title: `The conversation holds about ${used.toLocaleString()} of ${size.toLocaleString()} tokens (${pct}%), after the agent's last answer`,
  big: `${used.toLocaleString()} of ${size.toLocaleString()} tokens`, bigPct: ` · ${pct}%`,
});
const countWords = (used: number) => ({
  words: `${kTokens(used)} tokens`, pct: "",
  title: `The conversation holds about ${used.toLocaleString()} tokens, after the agent's last answer`,
  big: `${used.toLocaleString()} tokens`, bigPct: "",
});
function roomWords(level: string): string {
  if (level === "full") return "Nearly full: the agent will soon have to summarise the conversation, and may lose detail.";
  if (level === "warn") return "Filling up: a summary now keeps what matters while there is room.";
  return "Room to spare.";
}
const compactsAtWords = (at: number) => `The agent summarises it by itself at about ${at.toLocaleString()} tokens, so this counts up to its own limit, not the model's whole window.`;
// What the row that summarises now says; null, and no row, for an agent with no such command.
function compactWords(report: any): string | null {
  const command = report?.commands?.find((x: any) => x.name === "compact");
  return command ? command.description || "The agent summarises it to free room" : null;
}

// ---- the messages that wait
function queueOf(queued: any[], now: Standing): View["queue"] {
  return {
    head: now.steers ? `${queued.length} waiting · they go in, in this order, when the agent's current step ends` : `${queued.length} waiting · they go one at a time, in this order, as each turn ends`,
    items: queued.map((x, i) => ({ id: x.id, text: x.text, when: whenItGoes(x, i, now), label: queuedLabel(x) })),
  };
}
// When a waiting message goes. Only the first one says what it waits for; those behind it say their place.
function whenItGoes(message: any, i: number, now: Standing): string {
  const first = i === 0;
  if (message.now) return "goes now";
  if (now.steers) return first ? "goes in after this step" : `goes in ${ordinal(i + 1)}`;
  if (!first) return `goes ${ordinal(i + 1)}`;
  if (now.running) return "goes when this turn ends";
  if (now.failed) return "held: the last turn failed";
  return "waits";
}
function queuedLabel(message: any): string {
  const files = message.attachments?.length;
  const marks = message.marks?.length;
  return `“${message.text}”${files ? ` + ${plural(files, "attachment")}` : ""}${marks ? ` + ${plural(marks, "marked place")}` : ""}`;
}

// ---- the commands under /: Workroom's own, and the agent's
function slashMenu(report: any, agent: string | undefined): View["slash"] {
  return {
    ours: WORKROOM_COMMANDS.map(([name, desc]) => ({ name, desc })),
    theirs: (report?.commands ?? []).map((x: any) => ({ name: x.name, desc: [x.description, x.hint ? `(${x.hint})` : ""].filter(Boolean).join(" ") })),
    theirsHead: `${agent ?? "The agent"} · as it reported them`,
  };
}

// ---- all of it together
export function chatView(st: any, v: any, textBack: View["textBack"], agentPick: View["agent"]): View {
  const { task } = v;
  const now = standingOf(st, v);
  const report = reportOf(st, task);
  const rules: Rules = projectAgent(st, task.project_id).rules ?? st?.agent?.rules ?? {};
  // What is chosen in the menus is for the item's own agent. The buttons say what the next message meets: that agent, or
  // the one its step names, which goes by its own page.
  const own = asItsOwn(task), step = stepReplies(v), steps = step ? step.name || step.agent : nameOn(task);
  const next = step ? { ...task, model: step.model, effort: step.effort, mode: step.mode } : own;
  const byItsPage = step ? { title: `What ${steps} works with in this step, by its own page` } : {};
  const offers = task.agent_on ? reportOf(st, own) : report;
  const agent = taskAgentName(st, own);
  const levels: Levels = effortsOf(offers, own.model);
  const cannotWrite = now.closed || now.state === "new";
  const readsPictures = report?.images !== false;
  return {
    taskId: task.id,
    disabled: cannotWrite, plusDisabled: cannotWrite, closed: now.closed, running: now.running, steers: now.steers,
    placeholder: placeholderOf(st, v, now),
    sends: sendsOf(v, now),
    sendTitle: sendTitleOf(now),
    mode: { ...modeButton(rules, next.mode), ...byItsPage },
    modeMenu: modeMenu(rules, own.mode, steps && "the item's own agent"),
    agent: agentPick,
    model: { ...modelButton(step ? report : offers, next, levels), ...byItsPage },
    effort: effortButton(offers, next, levels),
    when: steps ? "for the item's own agent, from its next turn" : "from the next turn",
    modelMenu: modelMenu(offers, own, agent ?? "the agent", levels, steps),
    ctx: contextRing(report, now.closed),
    plus: { attachSub: attachWords(readsPictures) },
    queue: queueOf(v.queued ?? [], now),
    slash: slashMenu(report, taskAgentName(st, task)),
    images: readsPictures, maxAttach: MAX_ATTACH,
    textBack,
  };
}

// The person's other tasks the reply box offers under @, newest first: of every project, and their quick chats, but not
// this task, nor the chats a team chat's agents answer in (their words are the team chat's). Words after the @ find a
// task whose title holds them; a word cannot hold a space, so "find-where" finds "Find where…" too.
const MAX_PAST_TASKS = 12;
const dashed = (s: string) => s.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "-");
export function pastTasks(st: any, self: number, q: string, nameOf = (id: number) => placeName(st, id)): PastTask[] {
  const w = q.trim().toLowerCase();
  return (st?.tasks ?? [])
    // No attempt still to be chosen from: no other task's agent is told of one.
    .filter((t: any) => t.id !== self && !t.room && !t.try && (!w || String(t.title ?? "").toLowerCase().includes(w) || dashed(String(t.title ?? "")).includes(w)))
    .slice(0, MAX_PAST_TASKS)
    .map((t: any) => ({ id: t.id, title: t.title || `Task ${t.id}`, project: nameOf(t.project_id), task: t }));
}
