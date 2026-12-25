// New task: a prompt plus a project, with the agent, the model and the choice on file edits the person's rules leave them. The
// project can be none: a quick chat, which starts at once in a scratch folder of its own. A chat carried into a task
// opens the dialog on the person's projects with what was said in the chat.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { act, api, takenOut } from "../lib/api";
import { asked, askFns, CHAT, type Carry } from "../lib/newTask";
import { loadState } from "../lib/appState";
import { byId, hide, useOpen } from "../lib/overlay";
import { Bot, Camera, Cpu, FolderGit2, MessageSquare, Paperclip, ShieldCheck, Target, Users } from "lucide-react";
import { Choose, type Option } from "../lib/Choose";
import { go } from "../lib/route";
import { titleFrom } from "../lib/words";
import { startMade } from "../lib/startTask";
import { useAllGoals } from "../lib/goals";
import { useHere } from "../lib/here";
import { agentsPath } from "../lib/queries";
import { openProjectDialog } from "./AddProject";
import { AlsoChange, alsoOf } from "./AlsoChange";
import { noProjectYet } from "./Projects";
import { modelsOf } from "../task/chatView";
import { attachWords } from "../chat/attach";
import { Chips, useHeld } from "../chat/AttachChips";
import { pasteKeys, shortcutWords } from "../chat/screenshot";
import { joinSpoken, stopDictation } from "../chat/dictation";
import { MIC_ROUND, MicButton } from "../chat/MicButton";

// The choices on file edits for a new task, as the person's rules leave them.
export const editsOptions = (rule: string): Option[] => (rule === "allow" ? [["accept-edits", "Allowed by your rules", "Your rules let agents change files without asking"]]
  : rule === "deny" ? [["ask", "Refused by your rules", "Your rules refuse every change to a file"]]
  : [["ask", "Ask me each time", "Every edit waits for you in Needs you"], ["accept-edits", "Allow in the sandbox", "Edits its copy freely; you still review before anything is finished"]]);
// The model a task's agent uses. The empty value leaves it to the agent program. These are Claude Code's usual ones, for
// before it has said which it offers.
const MODEL_OPTIONS: Option[] = [["", "Agent's default", "Whatever the agent program is set to use"], ["haiku", "Haiku", "Fastest and cheapest"], ["sonnet", "Sonnet", "Balanced, for everyday work"], ["opus", "Opus", "Most capable, slowest"]];
// The rule on edits for a task of this project: its own, when it has one, else the one every project has.
export const editsRuleOf = (st: any, projectId: string) => st?.projects?.find((p: any) => String(p.id) === projectId)?.agent?.rules?.edits ?? st?.agent?.rules?.edits ?? "ask";
// The agents a task on this project can run: what it runs when nobody chooses first (agent.default, else the project's
// own), then the others agent.kinds adds. An agent's id is its kind's word or an account's id.
function kindsOf(st: any, projectId: string): { word: string; name: string; default?: boolean; own?: boolean; project?: boolean; server?: boolean; way?: string; model?: string | null }[] {
  if (projectId === CHAT && st?.chat_kinds?.length) return st.chat_kinds;
  const p = st?.projects?.find((x: any) => String(x.id) === projectId);
  if (p?.kinds?.length) return p.kinds;
  const a = p?.agent ?? st?.agent;
  return a ? [{ word: a.id ?? "", name: a.kind ?? "" }] : [];
}
// The agent menu: what runs when nobody chooses first, then the others, each said for what it is. A model server of
// the person's own has no sign-in to speak of, nor has an API key.
const WAY_WORDS: Record<string, string> = { server: ", on your model server, with no sign-in", key: ", with an API key you stored", signin: ", with its own sign-in and network list" };
export const kindOptionsFor = (st: any, projectId: string): Option[] => kindsOf(st, projectId).map((k, i): Option =>
  [k.word, k.name || k.word, i === 0 && k.default !== false ? (k.project ? "This project's new tasks run this (its New tasks card)" : k.own === false ? "New work runs this unless you choose another" : "What this project runs")
    : `Instead, for this task only${WAY_WORDS[k.way ?? (k.server ? "server" : "signin")] ?? WAY_WORDS.signin}`]);
// The models a new task can name: those its agent reported last, or Claude Code's usual ones before it has. The first
// choice is the agent's default, named by the model it stands for when the agent said so ("Default (Opus 5.5)"). An
// account that fixes its model (a model server, a key that names one) offers that one alone: another would change
// nothing. A model listed twice is offered once.
// With the project's own model for new tasks (its New tasks card), the first choice is that one: the empty value is
// what the project's agent runs when the task names none, and that is the project's model.
function modelOptionsFor(st: any, projectId: string, kind = ""): Option[] {
  const all = baseModelOptions(st, projectId, kind);
  const kinds = kindsOf(st, projectId);
  const p = st?.projects?.find((x: any) => String(x.id) === projectId);
  const own: string = p?.task_model ?? "";
  if (!own || (kind && kind !== kinds[0]?.word) || kinds[0]?.model) return all;
  const named = all.find(([v]) => v === own);
  return [["", `${named?.[1] ?? own} (this project's)`, "The model this project's new tasks use: its New tasks card sets it"], ...all.filter(([v]) => v && v !== own)];
}
// The models a task of this agent can name, whatever the project sets.
export function baseModelOptions(st: any, projectId: string, kind = ""): Option[] {
  const kinds = kindsOf(st, projectId);
  const k = kinds.find((x) => x.word === kind) ?? kinds[0];
  const report = st?.agent_reports?.[k?.word ?? ""];
  if (k?.model) {
    const said = (report?.models ?? []).find((m: any) => m.value === "default")?.description;
    return [["", k.model, said || "The one model this account runs: no other can be chosen"]];
  }
  const models = modelsOf(report);
  const claude = !k || k.word === "claude" || k.name === "Claude Code";
  const dflt = (report?.models ?? []).find((m: any) => m.value === "default");
  const first: Option = dflt ? ["", dflt.name ?? "Default", dflt.description || "What the agent uses when no model is named"]
    : claude || models.length ? MODEL_OPTIONS[0] : ["", "Agent's default", `${k?.name || "This agent"} says which models it has at its first turn; switch in the task's reply box`];
  if (models.length) return [first, ...models.map((m: any): Option => [m.value, m.name ?? m.value, m.description ?? ""])];
  return claude ? MODEL_OPTIONS : [first];
}

// The agent and model chips of a task form. The agent menu is there even with one agent, to say which one runs; with
// one it cannot be opened, and its title says where more come from.
// `borrowed`: the project is only looked at for its agents, none being chosen yet, so nothing is said of what it runs.
export function AgentModel({ idPrefix, st, projectId, borrowed = false, kind, model, onKind, onModel }: { idPrefix: string; st: any; projectId: string; borrowed?: boolean; kind: string; model: string; onKind: (k: string) => void; onModel: (m: string) => void }) {
  // Where what new work runs as is not offered, nobody is chosen until the person picks, also when there is one to pick.
  const unsaid = kindsOf(st, projectId)[0]?.default === false;
  const kinds: Option[] = [...(unsaid ? [["", "Choose who runs it", "What new work runs as can't be used here"] as Option] : []), ...kindOptionsFor(st, projectId).map((o): Option => (borrowed ? [o[0], o[1]] : o))];
  const kindNow = kinds.some(([v]) => v === kind) ? kind : kinds[0]?.[0] ?? "";
  const models = (borrowed ? baseModelOptions : modelOptionsFor)(st, projectId, kindNow);
  const modelNow = models.some(([v]) => v === model) ? model : "";
  const one = kinds.length < 2;
  return <>
    <Choose id={`${idPrefix}-kind`} name={`${idPrefix}-kind`} label="Agent" icon={Bot} value={kindNow} disabled={one} onChange={onKind} options={kinds}
      title={one ? `${borrowed ? "The agent a task runs" : "The agent this project runs"}. Settings, Agent, More agents to choose adds Antigravity or Copilot.` : "The agent program that does this task"} />
    <Choose id={`${idPrefix}-model`} name={`${idPrefix}-model`} label="Model" icon={Cpu} value={modelNow} onChange={onModel} options={models}
      title="The model the agent uses; it can be changed later in the task's reply box" />
  </>;
}
// Whether the agent a task form names takes pictures, as it last said: until it has said, it is taken to.
const takesImages = (st: any, projectId: string, kind: string) => {
  const kinds = kindsOf(st, projectId);
  const k = kinds.find((x) => x.word === kind) ?? kinds[0];
  return st?.agent_reports?.[k?.word ?? ""]?.images !== false;
};
// The agents a project's New tasks card can choose: none (what new work runs as when nobody chooses), then each one
// a task of the project may run.
export const newTaskAgentOptions = (st: any, projectId: string): Option[] => [["", "Workroom's default", "What new work runs as when nobody chooses (Settings, Agent)"],
  ...kindsOf(st, projectId).map((k): Option => [k.word, k.name || k.word, WAY_WORDS[k.way ?? (k.server ? "server" : "signin")]?.replace(/^, /, "") ?? ""])];
// The agent a project's tasks run when nobody chooses and the project names none: its own, as Settings has it.
export const ownKindOf = (st: any, projectId: string) => (kindsOf(st, projectId).find((k) => k.own) ?? kindsOf(st, projectId)[0])?.word ?? "";
// What a task form sends for its agent and model: the empty kind is what new work runs as. Where that is not
// offered, the first of the list is sent by its name once the person picked it, and nothing is run unasked.
export function agentModelBody(st: any, projectId: string, kind: string, model: string) {
  const kinds = kindsOf(st, projectId);
  const k = kinds.some((x) => x.word === kind) ? kind : kinds[0]?.word ?? "";
  const models = modelOptionsFor(st, projectId, k);
  return { kind: k === kinds[0]?.word && (kind !== k || kinds[0].default !== false) ? "" : k, model: models.some(([v]) => v === model) ? model : "" };
}

// The project menu's choices: each project by its name, with its folder.
export const projectOptions = (projects: any[], nameOf?: (id: number) => string): Option[] => projects.map((p): Option => [String(p.id), nameOf?.(p.id) ?? p.name, p.path]);
// The file-edits choice a form sends: the one picked when the rules leave it, else the first the rules leave.
export const modeOf = (edits: Option[], mode: string) => (edits.some(([v]) => v === mode) ? mode : edits[0][0]);
// What a form sends to make a task on a project (POST /api/tasks): a title from the prompt's first line when none is
// given, the agent and model as the project offers them, and the file-edits choice its rules leave.
export function taskBody(st: any, projectId: string, f: { prompt: string; title?: string; kind: string; model: string; mode: string }) {
  return { project_id: Number(projectId), title: f.title?.trim() || titleFrom(f.prompt), prompt: f.prompt,
    ...agentModelBody(st, projectId, f.kind, f.model), mode: modeOf(editsOptions(editsRuleOf(st, projectId)), f.mode) };
}

// The named agents a task can be started as: those of the project's organization whose files can be used. A quick chat
// has no project: those of the organization it is begun in (`org`). `reading`: their files are being read again, and what is
// shown may be from before a change.
export function useNamedAgents(projectId: string, org?: string): { agents: any[]; reading: boolean } {
  const chat = projectId === CHAT;
  const on = chat ? !!org : !!projectId;
  const q = useQuery({
    queryKey: ["named-agents", "project", chat ? `${CHAT}:${org}` : projectId], enabled: on, staleTime: 10_000,
    queryFn: () => api("GET", chat ? agentsPath(org!) : `/api/projects/${encodeURIComponent(projectId)}/agents`),
  });
  return { agents: on ? (q.data?.agents ?? []).filter((a: any) => a.ok) : [], reading: q.isFetching };
}
// The named-agent menu's choices: none first, then each by its name, with what it is for.
const namedOptions = (agents: any[]): Option[] => [["", "None", "Choose the agent and model yourself"],
  ...agents.map((a): Option => [a.id, a.name, a.about || "A named agent from the Agents page"])];
// The edits menu with the named agent's own choice of planning first, when it has it.
const PLAN: Option = ["plan", "Plan first", "The named agent starts in plan mode: it says what it would do before changing anything"];

// The goals a task of this project can be put in: the active ones of the project's organization, none first. A goal
// spans projects, but only of one organization (docs/goals.md).
export function useGoalOptions(st: any, projectId: string): Option[] {
  const on = !!projectId && projectId !== CHAT;
  const all = useAllGoals({ enabled: on }).data?.goals ?? [];
  if (!on) return [];
  const org = st?.projects?.find((p: any) => String(p.id) === projectId)?.org || "default";
  const mine = all.filter((g) => g.ok && g.org === org && g.status === "active");
  return mine.length ? [["", "No goal", "This task stands on its own"], ...mine.map((g): Option => [g.id, g.name, g.about || "A goal from the Goals page"])] : [];
}

const CHAT_OPTION: Option = [CHAT, "No project: quick chat", "A scratch folder of its own, nothing to review or finish"];

// What is missing before a task carried from a chat can be made, in words for the person, or null. Its prompt ends by
// asking what to do now (the carried prompt's last line): with nothing written after it, the agent would be told what
// was said and nothing to do. (Any other task's empty prompt is the server's to refuse, in a toast.)
export function promptMissing(prompt: string, carried?: string): string | null {
  const ask = carried?.trimEnd().split("\n").pop()?.trim();
  if (ask && !prompt.trim()) return "Say what to do: the prompt is empty.";
  if (ask && prompt.trimEnd().endsWith(ask)) return `Say what to do now: write it after “${ask}”, at the end of the prompt.`;
  return null;
}

// Which files of the chat are not attached, by name while they are few.
const notAlong = (left: string[]) => (!left.length ? ""
  : ` ${left.length > 3 ? `${left.length} more files do` : `${left.join(", ")} ${left.length === 1 ? "does" : "do"}`} not go along: save ${left.length === 1 ? "it" : "them"} from the chat's Files tab.`);

export function NewTask({ el }: { el: HTMLElement }) {
  // The open organization's part: its projects, and what its quick chats can run as.
  const here = useHere();
  const st = here?.st;
  const open = useOpen(el);
  const [prompt, setPrompt] = useState("");
  const [title, setTitle] = useState("");
  const [project, setProject] = useState("");
  const [model, setModel] = useState("");
  const [kind, setKind] = useState("");
  // What the person chose under File edits themselves; "" while they have not. An agent's own is never put in here, so
  // that its leave to edit without asking goes when the agent does.
  const [mode, setMode] = useState("");
  const [named, setNamed] = useState("");
  const [goal, setGoal] = useState("");
  const [also, setAlso] = useState<number[]>([]);
  const [carry, setCarry] = useState<Carry | null>(null);
  const [missing, setMissing] = useState<string | null>(null);
  const [noProject, setNoProject] = useState(false);
  const picker = useRef<HTMLInputElement>(null);
  // A paused or archived project takes no new task: it is not offered (pages/ProjectControls.tsx).
  const projects: any[] = (here?.projects ?? [])
    .filter((p: any) => !(p.paused_ts > 0) && !(p.archived_ts > 0));
  const listed: Option[] = [...(carry ? [] : [CHAT_OPTION]), ...projectOptions(projects, here?.nameOf)];
  // Nothing in a chat says which of several projects its task is for: the person does, and none is chosen for them. ""
  // until then.
  const unsaid = carry !== null && projects.length > 1 && !listed.some(([v]) => v === project);
  const options: Option[] = unsaid ? [["", "Choose one"], ...listed] : listed;
  const chosen = options.some(([v]) => v === project) ? project : String(projects[0]?.id ?? CHAT);
  const chat = chosen === CHAT;
  // Other projects it changes too: only of those that this one's tasks may.
  const others = alsoOf(projects, projects.find((p) => String(p.id) === chosen));
  const alsoNow = others.map((p) => p.id).filter((x) => also.includes(x));
  // Until then the form shows the agent the chat ran as, as a project that offers it does.
  const like = unsaid ? String((projects.find((p) => kindsOf(st, String(p.id)).some((k) => k.word === kind)) ?? projects[0]).id) : chosen;
  // Another project may be in another organization, with other named agents.
  const { agents, reading } = useNamedAgents(chosen, here?.id);
  const namedNow = agents.find((a) => a.id === named);
  // Another project may be in another organization, with other goals: a goal it has not got is none.
  const goals = useGoalOptions(st, chosen);
  const goalNow = goals.some(([v]) => v === goal) ? goal : "";
  // Picking a named agent sets the form's choices to its own; they can still be changed before the task is made.
  // What the menus stood on before is there again when the form opens afresh: the person chose the agent, not these. What
  // they choose in them after that is theirs, and stays.
  const before = useRef<{ kind: string; model: string } | null>(null);
  // Whether the person set the model by hand since the form opened: an agent that is picked for them later leaves it.
  const mine = useRef(false);
  const pickNamed = (id: string, forThem = false) => {
    setNamed(id);
    const a = agents.find((x) => x.id === id);
    if (!a) return;
    before.current ??= { kind, model };
    if (!forThem) { mine.current = false; setMode(""); }
    // The agent menu shows what it runs as: its account where it names one (a model server, a second plan), else its
    // program's own login.
    setKind(a.account || a.kind);
    if (!mine.current) setModel(a.model ?? "");
  };
  // A named agent asked for (from the Agents page, or the one a chat was held with) is picked once its file has been read.
  // A chat's is, where the project's tasks can run what it runs as: elsewhere the form keeps what the project offers.
  const [pending, setPending] = useState("");
  useEffect(() => {
    const a = pending && !reading ? agents.find((x) => x.id === pending) : null;
    if (!a || (carry?.agent === pending && !kindsOf(st, chosen).some((k) => k.word === (a.account || a.kind)))) return;
    pickNamed(pending, true); setPending("");
  }, [pending, agents, reading]); // eslint-disable-line react-hooks/exhaustive-deps
  // A chat's agent is picked anew in another project, with all it brings: one that can't run it goes on without.
  const pickProject = (p: string) => {
    setProject(p); if (p) setNoProject(false);
    if (named && carry?.agent === named) {
      setNamed(""); setPending(named);
      if (before.current) { setKind(before.current.kind); if (!mine.current) setModel(before.current.model); }
    }
  };
  const seen = useRef(-1);
  // What the person had written when a task Workroom offers, or a chat, was put into the form, and what was put there. An
  // offer they left as it was and did not create is not there the next time the form opens: their own words are. Nor is a
  // chat's, also when they wrote in it: that form knows nothing of the chat, and may be another organization's.
  const now = useRef({ prompt: "", title: "", kind: "", model: "" });
  now.current = { prompt, title, kind, model };
  // The project the form stood on, for the time a chat's task has none.
  const stood = useRef("");
  if (project) stood.current = project;
  const offer = useRef<{ prompt: string; title: string; chat: boolean; was: { prompt: string; title: string; kind: string; model: string } } | null>(null);
  const putBack = () => {
    const o = offer.current;
    offer.current = null;
    if (!o || !(o.chat || (now.current.prompt === o.prompt && now.current.title === o.title))) return;
    now.current = o.was; setPrompt(o.was.prompt); setTitle(o.was.title); setKind(o.was.kind); setModel(o.was.model);
  };
  const rule = editsRuleOf(st, chosen);
  const edits = namedNow?.mode === "plan" && !chat ? [PLAN, ...editsOptions(rule)] : editsOptions(rule);
  // Opened afresh: the file-edits choice starts at the first; a project asked for is chosen.
  useEffect(() => {
    const take = () => {
      if (asked.project) setProject(asked.project);
      if (asked.n !== seen.current) {
        seen.current = asked.n; setMode(""); setNamed(""); setGoal(asked.goal ?? ""); setAlso([]); setCarry(asked.carry?.from ? asked.carry : null); setMissing(null); setNoProject(false); setPending(asked.carry?.agent ?? ""); held.clear();
        if (!asked.project) setProject(asked.carry?.from ? "" : stood.current);
        mine.current = false;
        if (before.current) { now.current = { ...now.current, ...before.current }; setKind(before.current.kind); setModel(before.current.model); before.current = null; }
        putBack();
        if (asked.carry) offer.current = { prompt: asked.carry.prompt, title: asked.carry.title, chat: !!asked.carry.from, was: now.current };
        // A chat carried into a task keeps the agent it ran as, where the project offers it. A task Workroom offers is one
        // like any other from here on.
        if (asked.carry) { setPrompt(asked.carry.prompt); setTitle(asked.carry.title); setKind(asked.carry.kind ?? ""); }
        if (asked.carry?.files?.length) void held.take(asked.carry.files);
      }
      if (asked.agent) setPending(asked.agent);
    };
    take();
    askFns.add(take);
    return () => { askFns.delete(take); };
  }, []);
  const modeNow = modeOf(edits, mode || (namedNow?.mode ?? ""));
  // The program a choice in the agent menu stands for: the empty one is the project's own.
  const program = (k: string) => k || (kindsOf(st, like)[0]?.word ?? "");
  const images = takesImages(st, like, namedNow ? (namedNow.account || namedNow.kind) : kind);
  // Files and pictures attached to the prompt: from the file chooser, a paste, a drop or a screenshot.
  const held = useHeld("A task's prompt");
  // Made, and with `start` started too: what a person who fills in this form wants of it nearly always.
  const create = async (start: boolean) => {
    stopDictation();
    // Refused here, before anything is made: the field is focused at its end, where the words go.
    // Everything that is missing is said at once.
    const why = promptMissing(prompt, carry?.prompt);
    setNoProject(unsaid);
    if (why) {
      setMissing(why);
      const box = byId("task-prompt") as HTMLTextAreaElement | null;
      box?.focus(); box?.setSelectionRange(box.value.length, box.value.length);
      return;
    }
    if (unsaid) { byId("task-project")?.querySelector("button")?.focus(); return; }
    // A quick chat is no project's, so it says which organization it is begun in: its notes, limits and list are that one's.
    const body = chat ? { title: title.trim(), prompt, ...(here ? { org: here.id } : {}), ...agentModelBody(st, chosen, kind, model), mode: modeNow, ...(namedNow ? { agent: namedNow.id, kind: namedNow.kind } : {}) }
      : { ...taskBody(st, chosen, { prompt, title, kind, model, mode: modeNow }), mode: modeNow, from_chat: carry?.from, ...(namedNow ? { agent: namedNow.id, kind: namedNow.kind } : {}), ...(goalNow ? { goal: goalNow } : {}), ...(alsoNow.length ? { also: alsoNow } : {}) };
    const attachments = held.files.length ? { attachments: held.wire() } : {};
    const t = await act(() => api("POST", chat ? "/api/chats" : "/api/tasks", { ...body, ...attachments }), null);
    if (!t) { const out = takenOut(); setPrompt(out); setTitle(out); held.mend(out); return; }
    const was = offer.current?.was;
    offer.current = null;
    // A chat's agent was the chat's: the next task starts from what the person had chosen themselves.
    if (carry && was) { setKind(was.kind); setModel(was.model); before.current = null; }
    setTitle(was?.title ?? ""); setPrompt(was?.prompt ?? ""); setCarry(null); held.clear(); hide("task-dialog");
    if (start) await startMade(t.id);
    await loadState().catch(() => {});
    go(`task-${t.id}`);
  };
  // An agent asked for is waited for while its file is read: the task would be made without it, and nothing would say so.
  const off = !open || (carry !== null && !projects.length) || (!!pending && reading);
  return (
    <div className="panel narrow" role="dialog" aria-modal="true" aria-labelledby="task-dialog-title">
      <div className="row"><h2 className="text-balance" id="task-dialog-title">{carry ? "Make a task from this chat" : chat ? "New quick chat" : "New task"}</h2></div>
      <p id="task-dialog-help" className="dim small">{carry ? `Pick the project. The prompt holds what was said in the chat: say what to do now at its end.${carry.files?.length ? " The files made in the chat are attached." : ""}${notAlong(carry.left ?? [])}`
        : chat ? "Ask an agent anything, with no project. It works in a scratch folder of its own, in the sandbox. A chat that turns into work can become a task on a project later."
        : "A task is a prompt plus a project. You watch it, answer what it asks, then read the change."}</p>
      <div id="task-form" className="stack" onDragOver={held.onDragOver} onDrop={held.onDrop}>
        <label className="field">{chat ? "What do you want to ask?" : "What should the agent do?"}<textarea id="task-prompt" rows={carry ? 9 : undefined} placeholder={chat ? "Ask or describe anything" : "Describe the work"} value={prompt}
          aria-invalid={missing ? true : undefined} aria-describedby={missing ? "task-prompt-missing" : undefined} onChange={(e) => { setPrompt(e.target.value); setMissing(null); }}
          onPaste={held.onPaste} /></label>
        {missing ? <p id="task-prompt-missing" role="alert" className="text-xs font-medium text-destructive">{missing}</p> : null}
        <input ref={picker} id="task-file" type="file" multiple hidden tabIndex={-1} aria-label="Files or pictures to attach"
          onChange={(e) => { const list = [...(e.currentTarget.files ?? [])]; e.currentTarget.value = ""; void held.take(list); }} />
        <div className="row">
          <button id="task-attach" type="button" title={attachWords(images)} onClick={() => picker.current?.click()}><Paperclip className="size-4" aria-hidden="true" />Attach files</button>
          <button id="task-shot" type="button" title={`Take a screenshot of a window or screen and attach it. Or: ${shortcutWords()}.`} onClick={() => void held.screenshot()}><Camera className="size-4" aria-hidden="true" />Screenshot</button>
          <MicButton id="task-mic" side="bottom" align="start" className={`${MIC_ROUND} border border-border`} onWords={(t) => { setPrompt((p) => joinSpoken(p, t)); setMissing(null); }} />
          <span className="dim small">{held.files.length ? attachWords(images) : `You can also paste a screenshot (${pasteKeys()}) or drop files here.`}</span>
        </div>
        <Chips id="task-chips" files={held.files} onRemove={held.remove} off="the prompt" />
        <label className="field">{chat ? "Title (optional)" : "Title"}<input id="task-title" type="text" placeholder="A few words for the list" autoComplete="off" value={title} onChange={(e) => setTitle(e.target.value)} /></label>
        <div className="row chips">
          <Choose id="task-project" name="task-project" label="Project" icon={chat ? MessageSquare : FolderGit2} value={chosen} onChange={pickProject} options={options} />
          {others.length && !chat ? <AlsoChange others={others} picked={alsoNow} onPick={setAlso} /> : null}
          {goals.length && !chat ? <Choose id="task-goal" name="task-goal" label="Goal" icon={Target} value={goalNow} onChange={setGoal} options={goals}
            title="A goal from the Goals page: the task counts toward it, and its agent is told the goal's notes" /> : null}
          {agents.length ? <Choose id="task-named" name="task-named" label="As" icon={Users} value={namedNow ? named : ""} onChange={(id) => { setPending(""); pickNamed(id); }} options={namedOptions(agents)}
            title="A named agent from the Agents page: its program, model, mode and instructions" /> : null}
          <AgentModel idPrefix="task" st={st} projectId={like} borrowed={unsaid} kind={kind} model={model} onKind={(k) => { setKind(k); setPending(""); if (before.current) before.current.kind = k; if (namedNow && k !== (namedNow.account || namedNow.kind)) setNamed(""); }} onModel={(m) => { setModel(m); mine.current = true; if (before.current && program(kind) === program(before.current.kind)) before.current.model = m; }} />
          <Choose id="task-mode" name="task-mode" label="File edits" icon={ShieldCheck} value={modeNow} disabled={edits.length < 2} onChange={setMode} options={edits} />
        </div>
        {noProject ? <p id="task-project-missing" role="alert" className="text-xs font-medium text-destructive">Choose the project this task is for.</p> : null}
        {here?.many && !here.projects.length ? <p id="task-no-project" className="dim small">{`${noProjectYet(here)}, so this is a quick chat. `}
          <button type="button" className="link" onClick={() => { hide("task-dialog"); openProjectDialog(); }}>Add a project to it</button></p> : null}
        {namedNow?.instructions ? <p id="task-named-note" className="dim small">The agent is told {namedNow.name}'s instructions, as they are now. Change them on the Agents page.</p> : null}
        <div className="row spaced">
          <button id={chat ? "task-create" : "task-start"} className="primary" type="button" disabled={off} onClick={() => void create(!chat)}>{chat ? "Start chat" : "Start the task"}</button>
          {chat ? null : <button id="task-create" type="button" disabled={off} title="The task is made and waits: start it from its page" onClick={() => void create(false)}>Create, start later</button>}
          <button id="task-cancel" type="button" onClick={() => hide("task-dialog")}>Cancel</button>
        </div>
      </div>
    </div>
  );
}
