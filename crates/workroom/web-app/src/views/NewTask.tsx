// New task: a prompt plus a project, with the agent, the model and the choice on file edits the person's rules leave them. The
// project can be none: a quick chat, which starts at once in a scratch folder of its own. A chat carried into a task
// opens the dialog on the person's projects with what was said in the chat.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useQuery } from "@tanstack/react-query";
import { useEffect, useReducer, useRef, useState } from "react";
import { act, api, takenOut } from "../lib/api";
import { asked, askFns, CHAT, type Before, type Carry } from "../lib/newTask";
import { loadState } from "../lib/appState";
import { byId, hide, useOpen } from "../lib/overlay";
import { Camera, FolderGit2, MessageSquare, Paperclip, ShieldCheck, Target, Users } from "lucide-react";
import { Choose, type Option } from "../lib/Choose";
import { go } from "../lib/route";
import { A_TASK, titleFrom } from "../lib/words";
import { startMade } from "../lib/startTask";
import { useAllGoals } from "../lib/goals";
import { useHere } from "../lib/here";
import { agentsPath } from "../lib/queries";
import { initialRuns, isLetGo, menusKept, menusNow, offerGoes, runsNow, itsProblemOf, sayNoneOf, unsettledOf, type Attempt } from "../lib/newTaskRuns";
import { openProjectDialog } from "./AddProject";
import { AlsoChange, alsoOf } from "./AlsoChange";
import { noProjectYet } from "./Projects";
import { attachWords } from "../chat/attach";
import { Chips, useHeld } from "../chat/AttachChips";
import { pasteKeys, shortcutWords } from "../chat/screenshot";
import { joinSpoken, stopDictation } from "../chat/dictation";
import { MIC_ROUND, MicButton } from "../chat/MicButton";
import { keepNew, readNew } from "../chat/drafts";
import { AgentModel, agentModelBody, kindsOf, namedOptions } from "./agentChoice";
import { FlowChoice, From, GetsLines, useTaskGets, WithFrom } from "./newTaskGets";
import { firstTwo, makeWork, SeveralAgents, useOnlyOne, type Pick } from "./SeveralAgents";

// The choices on file edits for a new task, as the person's rules leave them.
export const editsOptions = (rule: string): Option[] => (rule === "allow" ? [["accept-edits", "Allowed by your rules", "Your rules let agents change files without asking"]]
  : rule === "deny" ? [["ask", "Refused by your rules", "Your rules refuse every change to a file"]]
  : [["ask", "Ask me each time", "Every edit waits for you in Needs you"], ["accept-edits", "Allow in the sandbox", "Edits its copy freely; you still review before anything is finished"]]);
// The rule on edits for a task of this project: its own, when it has one, else the one every project has.
export const editsRuleOf = (st: any, projectId: string) => st?.projects?.find((p: any) => String(p.id) === projectId)?.agent?.rules?.edits ?? st?.agent?.rules?.edits ?? "ask";
// Whether the agent a task form names takes pictures, as it last said: until it has said, it is taken to.
const takesImages = (st: any, projectId: string, kind: string) => {
  const kinds = kindsOf(st, projectId);
  const k = kinds.find((x) => x.word === kind) ?? kinds[0];
  return st?.agent_reports?.[k?.word ?? ""]?.images !== false;
};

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
// `others`: how many of the organization's are not among them because they are for other workspaces.
export function useNamedAgents(projectId: string, org?: string): { agents: any[]; reading: boolean; others: number } {
  const chat = projectId === CHAT;
  const on = chat ? !!org : !!projectId;
  const q = useQuery({
    queryKey: ["named-agents", "project", chat ? `${CHAT}:${org}` : projectId], enabled: on, staleTime: 10_000,
    queryFn: () => api("GET", chat ? agentsPath(org!) : `/api/projects/${encodeURIComponent(projectId)}/agents`),
  });
  return { agents: on ? (q.data?.agents ?? []).filter((a: any) => a.ok) : [], reading: q.isFetching, others: on ? q.data?.for_others ?? 0 : 0 };
}
// The edits menu with the named agent's own choice of planning first, when it has it.
const PLAN: Option = ["plan", "Plan first", "The named agent starts in plan mode: it says what it would do before changing anything"];

// The goals a task of this project can be put in: the active ones of the project's organization, none first. A goal
// spans projects, but only of one organization (docs/goals.md).
export function useGoalOptions(st: any, projectId: string, open: boolean): Option[] {
  const on = !!projectId && projectId !== CHAT;
  // Read anew each time the form opens; the goals it has read stand in the menu meanwhile.
  const all = useAllGoals({ enabled: on && open, staleTime: 0 }).data?.goals ?? [];
  if (!on) return [];
  const org = st?.projects?.find((p: any) => String(p.id) === projectId)?.org || "default";
  const mine = all.filter((g) => g.ok && g.org === org && g.status === "active");
  return mine.length ? [["", "No goal", "This task stands on its own"], ...mine.map((g): Option => [g.id, g.name, g.about || "A goal from the Goals page"])] : [];
}

// The menu's value while the agent that a task would get cannot be used and the person has not chosen another: no agent's id.
const UNSETTLED = "?";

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

// What a task that begins from an earlier message is told, and what of it does not go along.
function FromLines({ from, left, runs }: { from: Before; left: string[]; runs: { kind: string; agent: string } }) {
  const c = from.conversation, who = c?.first_agent ?? runs;
  const copy = c?.copy && c.copy.kind === who.kind && c.copy.agent === who.agent ? c.copy : null;
  return <div id="task-from" className="mb-3 grid gap-1.5 [&>p]:m-0">
    <p className="small"><b>{from.told.from}</b>{from.told.into ? ` ${from.told.into}` : ""}</p>
    <p className="dim small">{from.told.outside}</p>
    {c ? <p id="task-from-talk" className="dim small" data-as={copy ? "copy" : "text"}>{copy ? [copy.said, copy.again].filter(Boolean).join(" ") : c.text}</p> : null}
    {left.length ? <p id="task-from-left" className="small">{`${left.join(", ")} ${left.length === 1 ? "is" : "are"} not kept any more, so attach ${left.length === 1 ? "it" : "them"} again if the agent needs ${left.length === 1 ? "it" : "them"}.`}</p> : null}
  </div>;
}

export function NewTask({ el }: { el: HTMLElement }) {
  // The open organization's part: its projects, and what its quick chats can run as.
  const here = useHere();
  const st = here?.st;
  const open = useOpen(el);
  // What stood in it before the page loaded again.
  const [kept] = useState(() => readNew<{ prompt: string; title: string; project: string; model: string; kind: string; picks: Pick[]; hideWho: boolean }>());
  const [prompt, setPrompt] = useState(kept.prompt ?? "");
  const [title, setTitle] = useState(kept.title ?? "");
  const [project, setProject] = useState(kept.project ?? "");
  // One task for several agents: a line for each attempt, none for a task of one agent.
  const [picks, setPicks] = useState<Pick[]>(kept.picks ?? []);
  // Whether it is hidden who did what until the person has chosen.
  const [hideWho, setHideWho] = useState(!!kept.hideWho);
  // The workflow the person chose; "" is the one the task gets by itself.
  const [flow, setFlow] = useState("");
  const [goal, setGoal] = useState("");
  const [also, setAlso] = useState<number[]>([]);
  const [carry, setCarry] = useState<Carry | null>(null);
  const [missing, setMissing] = useState<string | null>(null);
  const [noProject, setNoProject] = useState(false);
  const picker = useRef<HTMLInputElement>(null);
  // What the form stands on: the agent it stands on, the program and model menus, the file-edits choice. One value, one
  // function for each event that changes it (lib/newTaskRuns.ts); this component draws what comes out of it.
  const [r, dispatch] = useReducer(runsNow, kept, initialRuns);
  const rRef = useRef(r);
  rRef.current = r;
  // What the person had written, for an ask that comes later: read afresh where it came from.
  const written = useRef({ prompt: "", title: "" });
  written.current = { prompt, title };
  // A paused or archived project takes no new task: it is not offered (pages/ProjectControls.tsx).
  const projects: any[] = (here?.projects ?? [])
    .filter((p: any) => !(p.paused_ts > 0) && !(p.archived_ts > 0));
  // A task that begins from an earlier message of another is in that one's project.
  const from = carry?.before;
  const listed: Option[] = [...(carry ? [] : [CHAT_OPTION]), ...projectOptions(from ? projects.filter((p) => String(p.id) === project) : projects, here?.nameOf)];
  // Nothing in a chat says which of several projects its task is for: the person does, and none is chosen for them. ""
  // until then.
  const unsaid = carry !== null && !from && projects.length > 1 && !listed.some(([v]) => v === project);
  const options: Option[] = unsaid ? [["", "Choose one"], ...listed] : listed;
  const chosen = options.some(([v]) => v === project) ? project : String(projects[0]?.id ?? CHAT);
  const chat = chosen === CHAT;
  // Other projects it changes too: only of those that this one's tasks may.
  const others = from ? [] : alsoOf(projects, projects.find((p) => String(p.id) === chosen));
  const alsoNow = others.map((p) => p.id).filter((x) => also.includes(x));
  // Until then the form shows the agent the chat ran as, as a project that offers it does.
  const like = unsaid ? String((projects.find((p) => kindsOf(st, String(p.id)).some((k) => k.word === r.kind)) ?? projects[0]).id) : chosen;
  // Another project may be in another organization, with other named agents.
  const { agents, reading, others: agentsOfOthers } = useNamedAgents(chosen, here?.id);
  const gets = useTaskGets(here, open && !chat && !unsaid ? projects.find((p) => String(p.id) === chosen) : undefined);
  const flowNow = gets.workflow && gets.flows.some((w) => w.id === flow) ? flow : "";
  const namedNow = agents.find((a) => a.id === r.named);
  // Another project may be in another organization, with other goals: a goal it has not got is none.
  const goals = useGoalOptions(st, chosen, open);
  const goalNow = goals.some(([v]) => v === goal) ? goal : "";
  const its = r.said ? "" : gets.agent?.id ?? "";
  const itsThere = agents.some((a) => a.id === its);
  const itsProblem = itsProblemOf(r, gets.agent, itsThere, reading);
  const sayNone = sayNoneOf(r, gets.on, gets.agent, itsProblem);
  const unsettled = unsettledOf(r, gets.failed, itsProblem);
  const { kind: kindNow, model: modelNow } = menusNow(r, unsettled);
  // A named agent asked for (from the Agents page, or the one a chat was held with) is picked once its file has been
  // read: the task would be made without it, and nothing would say so. A chat's is, where the project's tasks can run
  // what it runs as: elsewhere the form keeps what the project offers.
  const askedNow = agents.find((a) => a.id === r.pending);
  const runIt = !!askedNow && kindsOf(st, chosen).some((k) => k.word === (askedNow.account || askedNow.kind));
  useEffect(() => { dispatch({ what: "asked", agents, reading, carried: carry?.agent ?? "", runIt }); },
    [r.pending, agents, reading]); // eslint-disable-line react-hooks/exhaustive-deps
  // The agent that new tasks of the project get stands in the form as if it were picked, until the person says another
  // or none.
  useEffect(() => { dispatch({ what: "its", agents, getsId: its, itsThere }); }, [its, itsThere, r.named, r.said]); // eslint-disable-line react-hooks/exhaustive-deps
  // One the person picked that another project may not use is let go, and the form stands on what that project's tasks get.
  const letGo = isLetGo(r, namedNow, reading, gets.on);
  useEffect(() => { if (letGo) dispatch({ what: "gone" }); }, [letGo]); // eslint-disable-line react-hooks/exhaustive-deps
  const sayNamed = (id: string) => dispatch({ what: "sayAs", id, agents });
  // A chat's agent is picked anew in another project, with all it brings: one that can't run it goes on without.
  const pickProject = (p: string) => {
    setProject(p); if (p) setNoProject(false);
    dispatch({ what: "project", picked: p, carryAgent: carry?.agent ?? "" });
  };
  const rule = editsRuleOf(st, chosen);
  const edits = namedNow?.mode === "plan" && !chat ? [PLAN, ...editsOptions(rule)] : editsOptions(rule);
  const seen = useRef(-1);
  // Opened afresh: the file-edits choice starts at the first; a project asked for is chosen.
  useEffect(() => {
    const take = () => {
      const w = written.current;
      const fresh = asked.n !== seen.current;
      if (asked.project) setProject(asked.project);
      if (fresh) {
        seen.current = asked.n;
        const carryNow = asked.carry?.from || asked.carry?.before ? asked.carry : null;
        const o = rRef.current.offer;
        setGoal(asked.goal ?? ""); setAlso([]); setCarry(carryNow); setMissing(null); setNoProject(false); held.clear(); setFlow("");
        if (!asked.project) setProject(carryNow?.from ? "" : rRef.current.stood);
        if (o && offerGoes(o, w.prompt, w.title)) { setPrompt(o.was.prompt); setTitle(o.was.title); }
        // What the carry brings is put in the form, also when it is a task Workroom offers and not a chat's.
        if (asked.carry) {
          setPrompt(asked.carry.prompt); setTitle(asked.carry.title);
          if (asked.carry.before) setPicks([]);
          if (asked.carry.files?.length) void held.take(asked.carry.files);
        }
        if (asked.agent) { setPicks([]); setHideWho(false); }
        dispatch({ what: "open", fresh, carry: asked.carry ?? null, agent: asked.agent, project: asked.project, prompt: w.prompt, title: w.title });
      } else if (asked.project || asked.agent) {
        if (asked.agent) { setPicks([]); setHideWho(false); }
        dispatch({ what: "open", fresh, carry: null, agent: asked.agent, project: asked.project, prompt: w.prompt, title: w.title });
      }
    };
    take();
    askFns.add(take);
    return () => { askFns.delete(take); };
  }, []);
  // Kept for a load of the page, but for what Workroom or a chat put in: that is asked for again where it came from.
  const fromBefore = menusKept(r);
  const draft = !prompt && !title && !picks.length ? "" : JSON.stringify({ prompt, title, project, ...fromBefore, picks, hideWho });
  useEffect(() => { if (!r.offer) keepNew(draft ? JSON.parse(draft) : null); }, [draft]); // eslint-disable-line react-hooks/exhaustive-deps
  // Whether the project's workflow lets a task go to several is not known while what its new tasks get is not.
  const onlyOne = useOnlyOne(here?.id, projects.find((p) => String(p.id) === chosen), open, chat, carry !== null, alsoNow.length > 0, !!from, flowNow)
    || (gets.failed ? "Until that is read, a task here goes to one agent." : "");
  const several = picks.length > 1 && !onlyOne;
  // What the first of several stood on when they were begun. Back to one agent with the same, nobody chose anything by it:
  // the form is as it was before. (After a load of the page the form's own choice is what they were begun with.)
  const one: Attempt = { named: namedNow ? r.named : "", kind: kindNow, model: modelNow, effort: "" };
  const pickSeveral = (now: Attempt[]) => {
    if (now.length > 1) return setPicks(now);
    setPicks([]); setHideWho(false);
    dispatch({ what: "several", list: now, one });
    setTimeout(() => byId("task-several")?.focus());
  };
  const modeNow = several ? modeOf(editsOptions(rule), r.mode) : modeOf(edits, r.mode || (namedNow?.mode ?? ""));
  // The program a choice in the agent menu stands for: the empty one is the project's own.
  const program = (k: string) => k || (kindsOf(st, like)[0]?.word ?? "");
  const images = takesImages(st, like, namedNow ? (namedNow.account || namedNow.kind) : kindNow);
  // Files and pictures attached to the prompt: from the file chooser, a paste, a drop or a screenshot.
  const held = useHeld("A task's prompt");
  // Made, and with `start` started too: what a person who fills in this form wants of it nearly always.
  const create = async (start: boolean) => {
    stopDictation();
    // Refused here, before anything is made: the field is focused at its end, where the words go.
    // Everything that is missing is said at once.
    const why = promptMissing(prompt, from ? undefined : carry?.prompt);
    setNoProject(unsaid);
    if (why) {
      setMissing(why);
      const box = byId("task-prompt") as HTMLTextAreaElement | null;
      box?.focus(); box?.setSelectionRange(box.value.length, box.value.length);
      return;
    }
    if (unsaid) { byId("task-project")?.querySelector("button")?.focus(); return; }
    const noNamed = sayNone ? { no_named_agent: true } : {};
    // A quick chat is no project's, so it says which organization it is begun in: its notes, limits and list are that one's.
    const body = chat ? { title: title.trim(), prompt, ...(here ? { org: here.id } : {}), ...agentModelBody(st, chosen, r.kind, r.model), mode: modeNow, ...(namedNow ? { agent: namedNow.id, kind: namedNow.kind } : {}) }
      : { ...taskBody(st, chosen, { prompt, title, kind: kindNow, model: modelNow, mode: modeNow }), mode: modeNow, from_chat: carry?.from, ...(from ? { from: { task: from.task, message: from.message } } : {}), ...(namedNow ? { agent: namedNow.id, kind: namedNow.kind } : noNamed), ...(flowNow ? { workflow: flowNow } : {}), ...(goalNow ? { goal: goalNow } : {}), ...(alsoNow.length ? { also: alsoNow } : {}) };
    const attachments = held.files.length ? { attachments: held.wire() } : {};
    const work = several ? await act(() => makeWork(st, chosen, agents, picks, sayNone, { title: title.trim() || titleFrom(prompt), prompt, mode: modeNow, ...(goalNow ? { goal: goalNow } : {}), ...(hideWho ? { hide: true } : {}), ...attachments }), null) : null;
    const t = several ? work : await act(() => api("POST", chat ? "/api/chats" : "/api/tasks", { ...body, ...attachments }), null);
    if (!t) { const out = takenOut(); setPrompt(out); setTitle(out); held.mend(out); return; }
    // Read when the server answers, not from the state of the press: the form may have been closed and opened again
    // meanwhile, and the words left in it are then the ones it stands on now.
    const was = rRef.current.offer?.was;
    // A chat's agent was the chat's: the next task starts from what the person had chosen themselves.
    dispatch({ what: "made", keep: !!carry && !!was });
    setTitle(was?.title ?? ""); setPrompt(was?.prompt ?? ""); setCarry(null); held.clear(); hide("task-dialog");
    setPicks([]); setHideWho(false);
    // One attempt that could not start says why on the page of the work, and the others go on.
    if (start) await (work ? act(() => api("POST", `${work.path}/start`, {}), null) : startMade(t.id));
    await loadState().catch(() => {});
    go(work ? work.page : `task-${t.id}`);
  };
  // An agent asked for is waited for while its file is read: the task would be made without it, and nothing would say so.
  // So is one that stands in the form and is not among those read, as in a draft after a load of the page.
  const unread = (several ? picks.map((p) => p.named) : [r.named]).some((id) => id && !agents.some((a) => a.id === id));
  const runs = { kind: program(namedNow ? namedNow.account || namedNow.kind : r.kind), agent: namedNow?.id ?? "" };
  const off = !open || (carry !== null && !projects.length) || ((!!r.pending || unread) && reading) || gets.reading || (!!its && !r.named && (itsThere || reading));
  return (
    <div className="panel narrow" role="dialog" aria-modal="true" aria-labelledby="task-dialog-title">
      <div className="row"><h2 className="text-balance" id="task-dialog-title">{from ? "New task from an earlier message" : carry ? "Make a task from this chat" : chat ? "New quick chat" : "New task"}</h2></div>
      <p id="task-dialog-help" className="dim small">{from ? "The message is below as you sent it. Change it as you like, then start the task." : carry ? `Pick the project. The prompt holds what was said in the chat: say what to do now at its end.${carry.files?.length ? " The files made in the chat are attached." : ""}${notAlong(carry.left ?? [])}`
        : chat ? "Ask an agent anything, with no project. It works in a scratch folder of its own, in the sandbox. A chat that turns into work can become a task on a project later."
        : A_TASK}</p>
      {from ? <FromLines from={from} left={carry?.left ?? []} runs={runs} /> : null}
      <div id="task-form" className="stack" onDragOver={held.onDragOver} onDrop={held.onDrop}>
        <label className="field">{chat ? "What do you want to ask?" : "What should the agent do?"}<textarea id="task-prompt" rows={carry && !from ? 9 : undefined} placeholder={chat ? "Ask or describe anything" : "Describe the work"} value={prompt}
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
          <Choose id="task-project" name="task-project" label="Project" icon={chat ? MessageSquare : FolderGit2} value={chosen} disabled={!!from} onChange={pickProject} options={options} />
          {others.length && !chat ? <AlsoChange others={others} picked={alsoNow} onPick={setAlso} /> : null}
          {goals.length && !chat ? <Choose id="task-goal" name="task-goal" label="Goal" icon={Target} value={goalNow} onChange={setGoal} options={goals}
            title="A goal from the Goals page: the task counts toward it, and its agent is told the goal's notes" /> : null}
          {(agents.length || unsettled) && !several ? <WithFrom><Choose id="task-named" name="task-named" label="As" icon={Users} value={unsettled ? UNSETTLED : namedNow ? r.named : ""} onChange={(id) => { if (id !== UNSETTLED) sayNamed(id); }}
            options={unsettled ? [itsProblem ? [UNSETTLED, "Choose one", itsProblem] : [UNSETTLED, "Not known", "Whichever agent new tasks here get"], ...namedOptions(agents)] : namedOptions(agents)}
            title="A named agent from the Agents page: its program, model, mode and instructions" />
            <From id="task-named-from" gets={gets.agent} now={namedNow?.id ?? ""} from={gets.from} /></WithFrom> : null}
          {several ? null : <FlowChoice gets={gets} value={flowNow} onChange={setFlow} />}
          {several ? null : <AgentModel idPrefix="task" st={st} projectId={like} borrowed={unsaid} kind={kindNow} model={modelNow}
            onKind={(k) => dispatch({ what: "program", kind: k, namedWord: namedNow ? namedNow.account || namedNow.kind : "" })}
            onModel={(m) => dispatch({ what: "model", model: m, program })} />}
          {several || onlyOne ? null : <button id="task-several" type="button" className="link min-h-8" title="Give this task to two or three agents, and keep the result you like" onClick={() => { dispatch({ what: "beginSeveral", one }); setPicks(firstTwo(st, chosen, one)); }}>Try with more than one agent</button>}
          <Choose id="task-mode" name="task-mode" label="File edits" icon={ShieldCheck} value={modeNow} disabled={edits.length < 2} onChange={(m) => dispatch({ what: "edits", mode: m })} options={several ? editsOptions(rule) : edits} />
        </div>
        {several ? <SeveralAgents st={st} projectId={chosen} agents={agents} picks={picks} onPicks={pickSeveral} hide={hideWho} onHide={setHideWho} /> : null}
        <GetsLines gets={gets} agentSaid={r.said} agentProblem={itsProblem} flow={flowNow} agentsOfOthers={agentsOfOthers} />
        {onlyOne ? <p id="task-only-one" className="dim small">{onlyOne}</p> : null}
        {noProject ? <p id="task-project-missing" role="alert" className="text-xs font-medium text-destructive">Choose the project this task is for.</p> : null}
        {here?.many && !here.projects.length ? <p id="task-no-project" className="dim small">{`${noProjectYet(here)}, so this is a quick chat. `}
          <button type="button" className="link" onClick={() => { hide("task-dialog"); openProjectDialog(); }}>Add a project to it</button></p> : null}
        {namedNow?.instructions && !several ? <p id="task-named-note" className="dim small">The agent is told {namedNow.name}'s instructions, as they are now. Change them on the Agents page.</p> : null}
        <div className="row spaced">
          <button id={chat ? "task-create" : "task-start"} className="primary" type="button" disabled={off} onClick={() => void create(!chat)}>{chat ? "Start chat" : several ? `Start ${picks.length} attempts` : "Start the task"}</button>
          {chat ? null : <button id="task-create" type="button" disabled={off} title="The task is made and waits: start it from its page" onClick={() => void create(false)}>Create, start later</button>}
          <button id="task-cancel" type="button" onClick={() => hide("task-dialog")}>Cancel</button>
        </div>
      </div>
    </div>
  );
}
