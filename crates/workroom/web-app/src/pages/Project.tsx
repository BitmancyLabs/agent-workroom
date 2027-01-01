// A project's own page, as a project in Claude is a place of its own: what it is and where its work lives at the top, a
// box to say what needs doing (to its coordinator when it has one, else as a new task), every task of it grouped by
// where it stands (what waits on you first), and beside them what every task starts with: the instructions, the
// shared folders, the folder and its check. Workroom decides nothing here about how the work is done: the box only
// starts a task or tells the coordinator, and every rule stays in the project's settings, which the person writes.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useMemo, useState, type KeyboardEvent, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import {
  ArrowUp, Archive, Cpu, Pause, Pencil, Play, Bot, CircleCheck, CircleDot, Clock, FileText, FolderGit2, FolderMinus, FolderOpen, Hand, Hourglass, Inbox, Loader2, MessageSquareText, Plus, Search, Settings2, Sparkles, Users,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { EmptyState } from "@/components/workbench/empty-state";
import { logAction } from "@/components/workbench/log";
import { Pill, type Tone } from "@/components/app/pill";
import { cn } from "@/lib/utils";
import { act, api, takenOut } from "../lib/api";
import { isArchived } from "../lib/archive";
import { placeOfRow, tryWords } from "../lib/attempts";
import { loadState, useAppState } from "../lib/appState";
import { isChatProject } from "../lib/chats";
import { useRooms } from "../lib/rooms";
import { place, useNav, useRoute } from "../lib/route";
import { useLiveReread } from "../lib/soon";
import { startMade } from "../lib/startTask";
import { ago } from "../lib/time";
import { busyWords, checkWhen, finishButton, finishPlace, isClosed, isResting, notStarted, restWhy, restWords, STATE_WORDS, stageOf, type TaskState } from "../lib/words";
import { isAside, isYours } from "../lib/move";
import { asideWords } from "../lib/putAside";
import { MoveLine } from "../task/MoveLine";
import { newTask } from "../lib/newTask";
import { taskBody } from "../views/NewTask";
import { AgentGiven } from "../views/newTaskGets";
import { openProjectSettings } from "../lib/openSettings";
import { OWN_COMMAND } from "../lib/ownWords";

// What happens when the project's check fails, in a line (`check_fix`, 2 when not set): said where the check is shown,
// since each try is a turn of the agent's that uses its usage.
const fixLine = (fix: unknown) => {
  const n = fix === undefined || fix === null || fix === "" ? 2 : Number(fix);
  return n === 0 ? "When it fails, the task waits for you." : n === 1 ? "When it fails, the agent tries once more before the task waits for you."
    : `When it fails, the agent tries up to ${n} more times before the task waits for you.`;
};
import { Page } from "./Page";
import { Field, FormDialog, TextInput } from "@/components/app/form";
import { ClashingFile } from "./ProjectClash";
import { MemoryCard } from "./ProjectMemory";
import { Markdown } from "../lib/Markdown";
import { Fold, MD_IN_CARD } from "../task/WaitCard";
import { heldOf, setProjectHeld } from "./ProjectControls";
import { ProjectFiles } from "./ProjectFiles";
import { ProjectSettingsTab } from "./ProjectSettingsTab";

type Task = any;
// The groups a project's tasks are shown in, in the order they are read: what waits on the person first, what is
// finished last. Each stage of a task (lib/words.ts stageOf) is in one of them;
// one that rests before its first turn stands with those not started, as on the Overview.
export const GROUPS: { id: string; words: string; tone: Tone; icon: typeof Inbox; stages: string[]; about: string }[] = [
  { id: "you", words: "Your turn", tone: "amber", icon: Hand, stages: ["asks", "held", "yours", "failed"], about: "It asks you something, waits for your next message, or its last turn failed" },
  { id: "finish", words: "Ready to finish", tone: "green", icon: CircleCheck, stages: ["finish"], about: "Done in its workflow: Finish adds its work to the base branch" },
  { id: "answer", words: "Answers to read", tone: "primary", icon: MessageSquareText, stages: ["answer"], about: "It changed no file: its answer is ready to read, and it can be closed" },
  { id: "maker", words: "Waiting for someone else", tone: "muted", icon: Hourglass, stages: ["maker"], about: "Whoever started it (a script, a coordinator, another task) looks at it next" },
  { id: "aside", words: "Put aside", tone: "muted", icon: Clock, stages: ["aside"], about: "You put it aside until later: it comes back by itself" },
  { id: "finishing", words: "In line to finish", tone: "green", icon: CircleCheck, stages: ["finishing"], about: "Finished by you: its work goes into the project by itself when its turn comes" },
  { id: "online", words: "Waiting online", tone: "green", icon: CircleCheck, stages: ["online"], about: "Finished by you and sent as a pull request: once it is merged there, it goes into the project by itself" },
  { id: "working", words: "Working", tone: "primary", icon: Loader2, stages: ["running", "busy", "checking", "command"], about: "Its agent is taking a turn, or something else goes on at it, such as its check or its workflow" },
  { id: "line", words: "Waiting to start", tone: "muted", icon: Clock, stages: ["line"], about: "It starts by itself: when there is room for it, or once the tasks it waits for are finished" },
  { id: "new", words: "Not started", tone: "muted", icon: CircleDot, stages: ["new"], about: "Made, with no turn yet" },
  { id: "quiet", words: "Idle", tone: "muted", icon: Clock, stages: ["resting", "rest", "ended", "chat", "other"], about: "Not at work: its next turn starts by itself later, for the reason beside it, or it is done with nothing to finish" },
  { id: "finished", words: "Ended", tone: "muted", icon: CircleCheck, stages: ["finished", "closed"], about: "Its work is in the project, or it changed no file and there was nothing to bring in" },
];
export const groupOf = (t: Task) => notStarted(t) ? "new" : GROUPS.find((g) => g.stages.includes(stageOf(t)))?.id ?? "quiet";
// A project's tasks in their groups, newest change first in each, and those in line to finish in the order they go in:
// the coordinator's own conversation is not one of them.
export function grouped(tasks: Task[]): Record<string, Task[]> {
  const by: Record<string, Task[]> = Object.fromEntries(GROUPS.map((g) => [g.id, []]));
  for (const t of tasks) by[groupOf(t)].push(t);
  for (const k of Object.keys(by)) by[k].sort((a, b) => (b.state_ts ?? b.created_ts ?? 0) - (a.state_ts ?? a.created_ts ?? 0));
  by.finishing.sort((a, b) => (finishPlace(a)?.order ?? 0) - (finishPlace(b)?.order ?? 0));
  return by;
}

// One task's row: where it stands as a dot, its title, how long since it last moved.
function TaskRow({ t }: { t: Task }) {
  const { go } = useNav();
  const g = GROUPS.find((x) => x.id === groupOf(t))!;
  return (
    <li>
      <button type="button" data-task={t.id} data-group={g.id}
        className="pp-task wb-press flex w-full min-w-0 items-center gap-3 rounded-xl px-3 py-2.5 text-left transition-colors duration-(--wb-dur-micro) hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        onClick={() => { logAction("project.task", { id: t.id }); go(placeOfRow(t)); }}>
        <span className={cn("size-2 flex-none rounded-full", g.id === "you" ? "bg-wb-s-amber" : g.id === "finish" ? "bg-wb-s-green" : g.id === "answer" ? "bg-wb-s-blue" : g.id === "working" ? "bg-wb-bright wb-live" : "bg-wb-dim")} aria-hidden />
        <span className="min-w-0 flex-1"><span className="block truncate text-sm font-medium">{t.title}</span>
          <MoveLine task={t} /></span>
        {isAside(t) ? <span className="flex-none text-xs text-muted-foreground">{asideWords(t)}</span> : t.pending > 0 ? <Pill tone="amber">asks you</Pill> : stageOf(t) === "failed" ? <Pill tone="red">turn failed</Pill>
          : stageOf(t) === "busy" ? <span className="flex-none text-xs text-muted-foreground">{busyWords(t)}</span>
          : stageOf(t) === "line" && t.line ? <span className="min-w-0 max-w-[50%] truncate text-xs text-muted-foreground" title={[t.line.words, t.line.why].filter(Boolean).join(" · ")}>{t.line.words}</span>
          : isClosed(t) ? <span className="flex-none text-xs text-muted-foreground">{STATE_WORDS[t.state as TaskState][0]}</span>
          : stageOf(t) === "resting" && isResting(t) ? <span className="flex-none text-xs text-muted-foreground" title={restWhy(t)}>{restWords(t)}</span>
          : t.finish_line ? <span className="min-w-0 max-w-[50%] truncate text-xs text-muted-foreground" title={[t.finish_line.words, t.finish_line.why].filter(Boolean).join(" · ")}>{t.finish_line.words}</span> : null}
        {isArchived(t) ? <span className="flex-none font-mono text-[11px] text-muted-foreground">archived</span> : null}
        <span className="w-8 flex-none text-right font-mono text-[11px] text-muted-foreground wb-num" title="Since it last changed">{ago(t.state_ts ?? t.created_ts)}</span>
      </button>
    </li>
  );
}

// The project's tasks, grouped, with a box that narrows them by their words. Archived tasks are left out until asked
// for, as in the side column; finished ones are folded after the newest five.
function Threads({ tasks }: { tasks: Task[] }) {
  const [find, setFind] = useState("");
  const [archived, setArchived] = useState(false);
  const [allDone, setAllDone] = useState(false);
  const q = find.trim().toLowerCase();
  const hidden = tasks.filter(isArchived).length;
  const shown = tasks.filter((t) => (archived || !isArchived(t)) && (!q || `${t.id} ${t.title}`.toLowerCase().includes(q)));
  const by = useMemo(() => grouped(shown), [shown]);
  return (
    <section id="pp-threads" aria-labelledby="pp-threads-title" className="flex min-w-0 flex-col gap-3 rounded-2xl border bg-card p-5">
      <div className="flex flex-wrap items-center gap-3">
        <h2 id="pp-threads-title" className="font-display text-lg font-bold tracking-tight">Tasks</h2>
        <span className="font-mono text-xs text-muted-foreground wb-num">{tasks.length - hidden}</span>
        <span className="grow" />
        <label className="flex h-9 min-w-0 items-center gap-2 rounded-full border bg-background px-3 text-muted-foreground focus-within:border-ring">
          <Search className="size-4 flex-none" />
          <input id="pp-find" type="search" aria-label="Find a task of this project" placeholder="Find a task" autoComplete="off" spellCheck={false}
            className="w-36 min-w-0 bg-transparent text-sm text-foreground focus-visible:outline-none placeholder:text-muted-foreground" value={find} onChange={(e) => setFind(e.target.value)} />
        </label>
      </div>
      {!tasks.length ? <EmptyState icon={<Inbox className="size-5" />} title="No task yet" body="What you write in the box above starts the first one." />
        : !shown.length ? <p className="text-sm text-muted-foreground">{q ? `No task of this project matches “${find.trim()}”.` : "Every task of this project is archived."}</p>
        : GROUPS.filter((g) => by[g.id].length).map((g) => {
          const list = g.id === "finished" && !allDone && !q ? by[g.id].slice(0, 5) : by[g.id];
          return (
            <div key={g.id} data-group={g.id} className="pp-group flex flex-col gap-1">
              <h3 className="flex items-center gap-2 px-3 pt-1 font-mono text-[11px] uppercase tracking-wide text-muted-foreground" title={g.about}>
                <g.icon className={cn("size-3.5", g.id === "working" && "motion-safe:animate-spin")} />{g.words}<span className="wb-num">{by[g.id].length}</span>
              </h3>
              <ul className="flex flex-col">{list.map((t) => <TaskRow key={t.id} t={t} />)}</ul>
              {list.length < by[g.id].length ? <button type="button" id="pp-more-done" className="self-start px-3 text-xs text-primary hover:underline" onClick={() => setAllDone(true)}>{`Show ${by[g.id].length - list.length} more`}</button> : null}
            </div>
          );
        })}
      {hidden ? <button type="button" id="pp-archived" aria-pressed={archived} className="self-start px-3 text-xs text-muted-foreground hover:text-foreground hover:underline" onClick={() => setArchived((v) => !v)}>
        {archived ? "Hide archived tasks" : `Show ${hidden} archived`}</button> : null}
    </section>
  );
}

// The box at the top: what the person says goes to the coordinator when the project has one, else it starts a task of
// the project with what its settings run. Enter with Ctrl or Cmd sends; an empty send says what is missing.
function SayBox({ p, st, lead }: { p: any; st: any; lead: Task | null }) {
  const { go } = useNav();
  const [text, setText] = useState("");
  const [missing, setMissing] = useState(false);
  const [busy, setBusy] = useState(false);
  const toLead = p.lead_on === 1 && !!lead;
  const send = async () => {
    const t = text.trim();
    if (!t) { setMissing(true); return; }
    setBusy(true);
    try {
      if (toLead) {
        logAction("project.tell", { id: p.id });
        if (!(await act(() => api("POST", `/api/tasks/${lead.id}/prompt`, { text: t }), null))) return setText(takenOut());
        setText("");
        go(`task-${lead.id}`);
      } else {
        logAction("project.start", { id: p.id });
        const made: any = await act(() => api("POST", "/api/tasks", taskBody(st, String(p.id), { prompt: t, kind: "", model: "", mode: "" })), null);
        if (!made) return setText(takenOut());
        setText("");
        await startMade(made.id);
        await loadState().catch(() => {});
        go(`task-${made.id}`);
      }
    } finally { setBusy(false); }
  };
  const onKey = (e: KeyboardEvent<HTMLTextAreaElement>) => { if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) { e.preventDefault(); void send(); } };
  return (
    <section id="pp-say" data-to={toLead ? "coordinator" : "task"} className="wb-float rounded-2xl border bg-card p-3 focus-within:ring-2 focus-within:ring-ring">
      <Textarea id="pp-say-text" value={text} rows={3} onChange={(e) => { setText(e.target.value); setMissing(false); }} onKeyDown={onKey}
        aria-label={toLead ? "Tell the coordinator" : `New task in ${p.name}`} aria-invalid={missing || undefined} aria-describedby="pp-say-help"
        placeholder={toLead ? "Tell the coordinator what needs doing. It starts or proposes tasks, or answers here." : "Describe the work. The first line becomes the task's title."}
        className="min-h-20 resize-none border-0 bg-transparent p-2 text-base shadow-none focus-visible:ring-0 dark:bg-transparent" />
      <div className="flex flex-wrap items-center gap-2 px-1 pt-1">
        <span id="pp-say-help" className={cn("min-w-40 flex-1 text-xs", missing ? "text-destructive" : "text-muted-foreground")} role={missing ? "alert" : undefined}>
          {missing ? "Write what needs doing first." : toLead ? "Goes to the project's coordinator, and opens its conversation." : "Starts a task in this project with the agent its settings run."}
        </span>
        {!toLead ? <Button id="pp-say-more" variant="ghost" size="sm" className="wb-press rounded-full" title="The New task form: agent, model, goal and pictures" onClick={() => newTask(p.id)}>More choices</Button> : null}
        <Button id="pp-say-send" size="sm" className="wb-glow wb-press rounded-full" aria-busy={busy || undefined} onClick={() => void send()}>
          <ArrowUp />{toLead ? "Send" : "Start the task"}
        </Button>
      </div>
    </section>
  );
}

// In place of the box while the project is paused or archived, as a Claude project's banner is: nothing starts in it
// until the person brings it back here.
function HeldBanner({ p, held }: { p: any; held: "paused" | "archived" }) {
  const back = held === "archived" ? "archive" : "pause";
  return (
    <section id="pp-held" data-held={held} role="status" className="flex flex-wrap items-center gap-3 rounded-2xl border bg-card p-4">
      <span className="grid size-9 flex-none place-items-center rounded-xl bg-muted text-muted-foreground">{held === "archived" ? <Archive className="size-5" /> : <Pause className="size-5" />}</span>
      <span className="min-w-0 flex-1 text-sm">
        <span className="block font-semibold">{held === "archived" ? "This project is archived" : "This project is paused"}</span>
        <span className="block text-muted-foreground">{held === "archived" ? "It is out of the side column with its tasks, and nothing runs or starts in it. Its folder, branches and conversations are kept."
          : "Nothing runs or starts in it: no task, coordinator, schedule or hook. Messages wait in their task's box."}</span>
      </span>
      <Button id={held === "archived" ? "pp-unarchive" : "pp-resume"} className="wb-press rounded-full" onClick={() => void setProjectHeld(p, back, false)}>
        <Play />{held === "archived" ? "Unarchive" : "Resume"}
      </Button>
    </section>
  );
}

// What the project's new tasks run as, in words: its agent, model and thinking level, or Workroom's default.
function newTasksWords(p: any): string {
  const kinds: any[] = p.kinds ?? [];
  const agent = p.task_kind ? (kinds.find((k) => k.word === p.task_kind)?.name ?? p.task_kind) : "";
  const parts = [agent, p.task_model, p.task_effort ? `thinking ${p.task_effort}` : ""].filter(Boolean);
  return parts.length ? parts.join(" · ") : "";
}

// The project's name and the one line that says what it is for, changed in a small form: what the page and every
// agent call it, and its goal, which every agent of the project is told. Its folder does not change.
function DescribeDialog({ p, open, onOpenChange }: { p: any; open: boolean; onOpenChange: (o: boolean) => void }) {
  const [name, setName] = useState(p.name);
  const [about, setAbout] = useState(p.about ?? "");
  const [why, setWhy] = useState("");
  const [busy, setBusy] = useState(false);
  const save = async () => {
    if (!name.trim()) { setWhy("A project needs a name."); return; }
    setBusy(true);
    try {
      await api("POST", `/api/projects/${p.id}/about`, { name, about });
      logAction("project.describe", { id: p.id });
      await loadState().catch(() => {});
      onOpenChange(false);
    } catch (e) { setWhy((e as Error).message); } finally { setBusy(false); }
  };
  return (
    <FormDialog open={open} onOpenChange={onOpenChange} id="pp-describe" title="Name and goal" submit="Save" busy={busy} onSubmit={() => void save()}
      description="The name is how the page and its agents call the project; its folder stays where it is. The goal is one line on what the project is for, which every agent of the project is told.">
      <Field label="Name" id="pp-describe-name" error={why && !name.trim() ? why : null}>
        {(f) => <TextInput {...f} value={name} maxLength={80} autoComplete="off" onChange={(e) => { setName(e.target.value); setWhy(""); }} />}
      </Field>
      <Field label="What it is for" optional hint="One line, such as: Keep the shop's site fast and its prices right." id="pp-describe-about">
        {(f) => <TextInput {...f} value={about} maxLength={300} autoComplete="off" onChange={(e) => { setAbout(e.target.value); setWhy(""); }} />}
      </Field>
      {why && name.trim() ? <p className="text-sm text-destructive" role="alert">{why}</p> : null}
    </FormDialog>
  );
}

// A card of the column beside the tasks: a title with its icon, what it holds, and the way to change it.
function Side({ id, icon: Icon, title, edit, editWords = "Edit", children }: { id: string; icon: typeof Inbox; title: string; edit?: () => void; editWords?: string; children: ReactNode }) {
  return (
    <section id={id} className="flex min-w-0 flex-col gap-2 rounded-2xl border bg-card p-4">
      <div className="flex items-center gap-2">
        <Icon className="size-4 text-muted-foreground" /><h2 className="flex-1 text-sm font-semibold">{title}</h2>
        {edit ? <button type="button" className="pp-edit rounded-md px-1.5 py-0.5 text-xs text-primary hover:bg-primary/10 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" onClick={edit}>{editWords}</button> : null}
      </div>
      {children}
    </section>
  );
}

// The team chats that are about this project, newest first, and the way to a new one with the project chosen.
const CHATS_SHOWN = 5;
function TeamChatsCard({ p }: { p: any }) {
  const { go } = useNav();
  useLiveReread([["rooms"]], (e) => e.kind === "room", { ms: 300, mode: "debounce" });
  const q = useRooms();
  const [all, setAll] = useState(false);
  const list = (q.data?.rooms ?? []).filter((r) => r.project?.id === p.id);
  const shown = all ? list : list.slice(0, CHATS_SHOWN);
  const make = p.archived_ts ? undefined : () => { logAction("project.team", { id: p.id }); go(place("team", [], { new: "1", project: String(p.id) })); };
  return (
    <Side id="pp-team-chats" icon={Users} title="Team chats" edit={make} editWords="New">
      {q.error ? <p className="text-xs text-destructive">{(q.error as Error).message}</p> : q.isPending ? <p className="text-xs text-muted-foreground" aria-busy>…</p>
        : list.length ? <ul className="-mx-2 flex flex-col">{shown.map((r) => (
          <li key={r.id}>
            <button type="button" data-room={r.id} title={r.agents.map((a) => a.name).join(", ")} onClick={() => go(place("team", [String(r.id)]))}
              className="wb-press flex min-h-9 w-full min-w-0 items-center gap-2 rounded-lg px-2 text-left text-xs hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
              <span className="min-w-0 flex-1 truncate font-medium">{r.name}</span>
              {r.busy ? <span className="wb-live size-1.5 flex-none rounded-full bg-wb-bright" role="img" aria-label="An agent is answering" /> : null}
              <span className="flex-none font-mono text-[11px] text-muted-foreground wb-num" title="Since the last message">{ago(r.last_ts)}</span>
            </button>
          </li>
        ))}</ul>
        : <p className="text-xs text-muted-foreground">None yet. In a team chat several agents work out something together with you. They read this project's folder and change nothing in it.</p>}
      {shown.length < list.length ? <button type="button" className="self-start text-xs text-primary hover:underline" onClick={() => setAll(true)}>{`Show ${list.length - shown.length} more`}</button> : null}
    </Side>
  );
}

function SharedList({ projectId }: { projectId: number }) {
  const q = useQuery<{ shares: any[] }>({ queryKey: ["shares", `p${projectId}`], queryFn: () => api("GET", `/api/projects/${projectId}/shares`) });
  const list = (q.data?.shares ?? []).filter((s) => s.state === undefined || s.state === "allowed");
  if (q.isPending) return <p className="text-xs text-muted-foreground" aria-busy>…</p>;
  if (q.error) return <p className="text-xs text-destructive">{(q.error as Error).message}</p>;
  return list.length ? (
    <ul className="flex flex-col gap-1">{list.map((s) => (
      <li key={s.id} className="flex min-w-0 items-baseline gap-2 text-xs" data-share={s.id}>
        <span className="truncate font-mono">{s.at}</span><span className="min-w-0 flex-1 truncate text-muted-foreground" title={s.folder}>{s.folder}</span>
        {s.there === false ? <span className="text-wb-s-amber">gone</span> : null}
      </li>
    ))}</ul>
  ) : <p className="text-xs text-muted-foreground">None. Every task sees only its own copy of the project; an agent can ask for another folder and you allow it on a card.</p>;
}

// What the agents of a plain folder do not see of it, by name and with why. Nothing is drawn when nothing is left out.
function LeftOut({ projectId }: { projectId: number }) {
  const q = useQuery<{ groups: { why: string; own: string | null; paths: string[]; more: number }[]; cut: boolean }>({ queryKey: ["left-out", projectId], queryFn: () => api("GET", `/api/projects/${projectId}/left-out`) });
  if (q.error) return <Side id="pp-left-out" icon={FolderMinus} title="Not in agents' copies"><p className="text-xs text-destructive">{(q.error as Error).message}</p></Side>;
  const { groups, cut } = q.data ?? { groups: [], cut: false };
  if (!groups.length && !cut) return null;
  return (
    <Side id="pp-left-out" icon={FolderMinus} title="Not in agents' copies">
      {groups.length ? <p className="text-pretty text-xs text-muted-foreground">These parts of your folder are left out of agents' copies and of the history Workroom keeps. They stay in your folder as they are.</p> : null}
      {groups.map((g) => (
        <div key={g.why} className="flex min-w-0 flex-col gap-0.5 text-xs">
          <ul className="flex min-w-0 flex-col gap-0.5">{g.paths.map((p) => <li key={p} className="font-mono wrap-anywhere">{p}</li>)}</ul>
          <p className="text-pretty text-muted-foreground">{`${g.more ? `and ${g.more} more. ` : ""}Why: ${g.why}.${g.own ? ` ${g.own}.` : ""}`}</p>
        </div>
      ))}
      {cut ? <p id="pp-left-out-cut" className="text-pretty text-xs text-muted-foreground">{groups.length ? "This is a big folder, and Workroom stopped looking after a few seconds, so there may be more." : "This is a big folder, and Workroom stopped looking after a few seconds. Some parts of it may be left out of agents' copies."}</p> : null}
    </Side>
  );
}

export default function ProjectPage() {
  const { go } = useNav();
  const st = useAppState();
  const route = useRoute();
  const id = Number(route.path[0] ?? 0);
  const tab = route.path[1] === "files" ? "files" : route.path[1] === "settings" ? "settings" : "tasks";
  const p = st?.projects?.find((x: any) => x.id === id && !isChatProject(st, x.id));
  const tasks: Task[] = useMemo(() => (st?.tasks ?? []).filter((t: Task) => t.project_id === id), [st, id]);
  const [describing, setDescribing] = useState(false);
  const lead: Task | null = p ? (st?.tasks ?? []).find((t: Task) => t.id === p.lead_task && t.lead_of === p.id) ?? null : null;
  if (!st) return null;
  if (!p) {
    return (
      <Page title="Project" purpose="A folder agents work in, with its tasks and what every task starts with.">
        <EmptyState icon={<FolderGit2 className="size-5" />} title="There is no such project" body="It may have been taken away. The side column lists the projects there are."
          action={<Button variant="outline" className="rounded-full" onClick={() => go("tasks")}>Every project</Button>} />
      </Page>
    );
  }
  const waiting = tasks.filter(isYours).length;
  const held = heldOf(p);
  const runs = newTasksWords(p);
  const leadOn = p.lead_on === 1;
  return (
    <div id="project-page" data-project={p.id} className="contents">
      <Page
        title={<span className="flex min-w-0 items-center gap-3"><span className="grid size-9 flex-none place-items-center rounded-xl bg-primary/10 text-primary"><FolderGit2 className="size-5" /></span><span id="pp-name" className="truncate">{p.name}</span>
          <button type="button" id="pp-rename" title="Rename the project, or say what it is for" aria-label="Rename the project, or say what it is for"
            className="grid size-8 flex-none place-items-center rounded-lg text-muted-foreground hover:bg-muted hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" onClick={() => setDescribing(true)}><Pencil className="size-4" /></button></span>}
        purpose={<span className="flex flex-col gap-1.5">
          {p.about ? <span id="pp-about" className="text-pretty text-sm text-foreground">{p.about}</span>
            : <button type="button" id="pp-about-add" className="self-start text-sm text-muted-foreground hover:text-foreground hover:underline" onClick={() => setDescribing(true)}>Say what this project is for</button>}
          <span className="flex flex-wrap items-center gap-x-3 gap-y-1">
          <span className="font-mono text-xs" title="The project's folder">{p.path}</span>
          {p.history ? null : <span className="font-mono text-xs" title="The branch tasks start from and finish into">{`base ${p.base_branch}`}</span>}
          {waiting ? <Pill tone="amber" icon={Hand} id="pp-waiting">{`${waiting} waiting on you`}</Pill> : null}
          </span>
        </span>}
        actions={<>
          <Button id="pp-settings" variant="outline" className="wb-press rounded-full" onClick={() => void openProjectSettings(p.id)}><Settings2 />Project settings</Button>
          {!held ? <Button id="pp-new" className="wb-glow wb-press rounded-full" onClick={() => newTask(p.id)}><Plus />New task</Button> : null}
        </>}>
        <div className="grid min-w-0 gap-5 @4xl/main:grid-cols-[minmax(0,1fr)_19rem]">
          <div className="flex min-w-0 flex-col gap-5">
            {held ? <HeldBanner p={p} held={held} /> : <SayBox key={`${p.id}:${leadOn}`} p={p} st={st} lead={lead} />}
            {/* Tasks, Files and Settings side by side, as a Claude project's Threads and Context tabs are: #project/ID/files
                opens Files, #project/ID/settings every part of its settings. */}
            <div role="tablist" aria-label="The project's tasks or files" className="flex gap-1 self-start rounded-full border bg-card p-1">
              {([["tasks", "Tasks"], ["files", "Files"], ["settings", "Settings"]] as const).map(([k, words]) => (
                <button key={k} type="button" role="tab" id={`pp-tab-${k}`} aria-selected={tab === k} aria-controls={k === "tasks" ? "pp-threads" : k === "files" ? "pp-files" : "pp-settings-tab"}
                  className={cn("wb-press rounded-full px-4 py-1.5 text-sm font-medium focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring", tab === k ? "bg-primary text-primary-foreground" : "text-muted-foreground hover:text-foreground")}
                  onClick={() => go(place("project", k === "tasks" ? [String(p.id)] : [String(p.id), k]))}>{words}</button>
              ))}
            </div>
            {tab === "files" ? <ProjectFiles projectId={p.id} folder={p.history ? p.path : null} /> : tab === "settings" ? <ProjectSettingsTab p={p} /> : <>
              {!held ? <ClashingFile key={p.id} projectId={p.id} finished={tasks.filter((t) => t.state === "merged").length} /> : null}
              <Threads tasks={tasks.filter((t) => t.lead_of !== p.id)} />
            </>}
          </div>
          <aside className="flex min-w-0 flex-col gap-4" aria-label="What every task of this project starts with">
            <Side id="pp-coordinator" icon={Bot} title="Coordinator" edit={() => void openProjectSettings(p.id, "coordinator")} editWords={leadOn ? "Change" : "Turn on"}>
              {leadOn ? (
                <>
                  <p className="text-xs text-muted-foreground">It takes what you say in the box, starts or proposes tasks, and hears when one needs you or finishes.</p>
                  {lead ? <Button id="pp-lead-open" variant="outline" size="sm" className="wb-press self-start rounded-full" onClick={() => go(`task-${lead.id}`)}>
                    <Sparkles />Open its conversation{lead.state === "working" ? <span className="wb-live size-1.5 rounded-full bg-wb-bright" aria-label="It is working" /> : null}</Button> : null}
                </>
              ) : <p className="text-xs text-muted-foreground">Off. Turned on, an agent of your choosing reads what you say here and turns it into tasks of this project.</p>}
            </Side>
            <TeamChatsCard key={p.id} p={p} />
            <Side id="pp-instructions" icon={FileText} title="Instructions" edit={() => void openProjectSettings(p.id, "instructions")} editWords={p.instructions ? "Edit" : "Write"}>
              {p.instructions ? <Fold><Markdown id="pp-instructions-text" className={cn(MD_IN_CARD, "text-xs text-foreground")} text={p.instructions} /></Fold>
                : <p className="text-xs text-muted-foreground">None yet. What you write is told to every agent of this project each turn: what it is for, how work is checked, what needs your go-ahead.</p>}
            </Side>
            <Side id="pp-new-tasks" icon={Cpu} title="New tasks" edit={() => void openProjectSettings(p.id, "new-tasks")} editWords={runs ? "Change" : "Choose"}>
              {runs ? <p id="pp-new-tasks-runs" className="truncate text-xs" title={runs}>{runs}</p>
                : <AgentGiven project={p}><p className="text-xs text-muted-foreground">Workroom's default agent and model. Choose them here for every new task of this project.</p></AgentGiven>}
            </Side>
            <MemoryCard projectId={p.id} />
            <Side id="pp-shares" icon={FolderOpen} title="Shared folders" edit={() => void openProjectSettings(p.id, "shares")} editWords="Manage">
              <SharedList projectId={p.id} />
            </Side>
            {p.history ? <LeftOut projectId={p.id} /> : null}
            {/* A check is optional: a project of letters or notes needs none, so having none is not shown as a warning. */}
            <Side id="pp-check" icon={CircleCheck} title="Check after each turn" edit={() => void openProjectSettings(p.id, "check")} editWords={p.check_command ? "Change" : "Add one"}>
              {p.check_command ? <>
                <code className="truncate font-mono text-xs" title={p.check_command}>{p.check_command}</code>
                {checkWhen(p) === "finish" ? <p id="pp-check-when" className="text-xs text-muted-foreground">{`Runs when you press ${finishButton(p)}. ${p.quick_check ? "After each turn the quick check runs." : "There is no quick check, so nothing runs after a turn."}`}</p> : null}
                <p id="pp-check-fix" className="text-xs text-muted-foreground">{fixLine(p.check_fix)}</p>
              </> : <p className="text-xs text-muted-foreground">None, which is fine. If you like, add a command Workroom runs on the work after each turn, such as a project's tests.</p>}
              {p.quick_check === OWN_COMMAND ? <p id="pp-quick-check" className="text-xs text-muted-foreground">Quick check while it works: made from your own sentences</p>
                : p.quick_check ? <p id="pp-quick-check" className="truncate text-xs text-muted-foreground" title={p.quick_check}>Quick check while it works: <code className="font-mono">{p.quick_check}</code></p> : null}
            </Side>
          </aside>
        </div>
      </Page>
      {describing ? <DescribeDialog p={p} open={describing} onOpenChange={setDescribing} /> : null}
    </div>
  );
}

// Beside a coordinator's conversation: its project's tasks by where they stand, as Claude's Overview pane shows a
// project's threads beside its conversation, and the way to the project's page.
export function LeadOverview({ st, projectId }: { st: any; projectId: number }) {
  const { go } = useNav();
  const p = st?.projects?.find((x: any) => x.id === projectId);
  const tasks: Task[] = (st?.tasks ?? []).filter((t: Task) => t.project_id === projectId && !isArchived(t));
  const by = grouped(tasks);
  if (!p) return null;
  const open = GROUPS.filter((g) => g.id !== "finished" && by[g.id].length);
  return (
    <div id="d-lead-project" className="flex flex-col gap-1.5">
      {open.length ? open.map((g) => (
        <div key={g.id} data-group={g.id} className="flex flex-col">
          <div className="flex items-center gap-1.5 font-mono text-[11px] text-muted-foreground"><g.icon className="size-3" />{g.words}<span className="wb-num">{by[g.id].length}</span></div>
          {by[g.id].slice(0, 5).map((t) => (
            <button key={t.id} type="button" data-task={t.id} className="link truncate rounded px-1 py-0.5 text-left text-xs hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" title={tryWords(t) || undefined} onClick={() => go(placeOfRow(t))}>{[t.title, tryWords(t)].filter(Boolean).join(" · ")}</button>
          ))}
        </div>
      )) : <div className="text-xs text-muted-foreground">{`No open task in ${p.name}.`}</div>}
      <button id="d-lead-page" type="button" className="link self-start text-xs text-primary hover:underline" onClick={() => go(place("project", [String(p.id)]))}>{`Open ${p.name}'s page`}</button>
    </div>
  );
}
