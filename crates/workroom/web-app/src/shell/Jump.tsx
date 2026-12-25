// Jump: a command menu under the box in the top bar (Ctrl K). Typing narrows a list of tasks (by number, title or
// project) and of things to do or go to, at once; a moment later, below them, come the places where the words were said
// in a conversation. The arrow keys move in it, Enter takes the marked one, Escape closes it. With nothing typed it
// shows the open tasks, newest first, and every command. A phone has the same under the box in its side column.
import { useEffect, useMemo, useRef, useState } from "react";
import {
  BellRing, FolderGit2, FolderPlus, Keyboard, Megaphone, MessageSquare, MessageSquareText, Moon, Plus, Search, Settings as SettingsIcon, Sun, Wand2,
} from "lucide-react";
import { useSidebar } from "@/components/ui/sidebar";
import { logAction } from "@/components/workbench/log";
import { cn } from "@/lib/utils";
import { isArchived } from "../lib/archive";
import { useFound, type Found, type Hit } from "../lib/findSaid";
import type { Here } from "../lib/here";
import { chosen, FIXED, isOff, KEYS, keyWords, useKeyWords, type KeyId } from "../lib/keys";
import { CHAT, newTask } from "../lib/newTask";
import { openNext } from "../lib/nextNeeds";
import { openSettings } from "../lib/openSettings";
import { openPlace } from "../lib/openTask";
import { goOrBeside } from "../lib/beside";
import { go, place, useRoute } from "../lib/route";
import { otherTheme, setTheme, useDark } from "../lib/theme";
import { dateTime, rel } from "../lib/time";
import { attemptOf, placeOfRow, tryWords } from "../lib/attempts";
import { agentName, isClosed, plural, stageOf } from "../lib/words";
import { StatePill } from "../task/pills";
import { openProjectDialog } from "../views/AddProject";
import { openSetup } from "../lib/openSetup";
import { pages, type Icon } from "./places";
import { STAGE_DOT } from "./stageDot";
import { openNews } from "./WhatsNew";

type Task = any; // eslint-disable-line @typescript-eslint/no-explicit-any
const KBD = "rounded border bg-muted px-1.5 font-mono text-[11px] whitespace-nowrap text-muted-foreground";

// Which task a place is in, beside its title: the project, and its number, which tells two tasks of one title apart.
const whereOf = (here: Here | null, hit: Hit) => `${here?.nameOf(hit.project_id) ?? ""} · #${hit.task}`;
// A task's project, with how its attempts stand where it has several, or which attempt it is.
const placeOfTask = (t: Task, project: string) => [project, tryWords(t) || attemptOf(t)?.words].filter(Boolean).join(" · ");
const sayer = (hit: Hit) => (hit.by === "agent" ? agentName(hit.role ?? "", hit.agent) : hit.by === "task" ? "The task’s text" : "You");

// A place where the words were said: the task and where it is, who said it and when, and the words around them with the
// words marked.
function HitRow({ hit, where }: { hit: Hit; where: string }) {
  return <>
    <span className="grid size-7 place-items-center self-start rounded-md bg-muted text-muted-foreground"><MessageSquareText className="size-4" /></span>
    <span className="flex min-w-0 flex-col">
      <b className="truncate font-semibold" title={hit.title}>{hit.title}</b>
      <span data-where className="text-xs text-muted-foreground wrap-anywhere">{where}</span>
      <span className="line-clamp-2 text-xs text-muted-foreground wrap-anywhere"><span className="font-medium text-foreground">{sayer(hit)}: </span>
        {hit.before}<mark className="rounded-sm bg-primary/20 text-foreground">{hit.match}</mark>{hit.after}</span>
    </span>
    <span className="self-start pt-0.5 text-xs whitespace-nowrap text-muted-foreground" title={dateTime(hit.ts)}>{rel(hit.ts)}</span>
  </>;
}

// How the search of the conversations stands, and how many places it found: read out as it changes, so it stands outside
// the list of what can be chosen.
function FoundWords({ found, here }: { found: Found; here: Here | null }) {
  const words = found.state === "looking" ? "Looking…" : found.state === "failed" ? `The conversations could not be searched: ${found.why}`
    : found.state === "found" && !found.hits.length ? `Nobody said it in a conversation${here?.many ? " of this organization" : ""}.`
    : found.state === "found" ? `${plural(found.hits.length, "place")} found in conversations.` : "";
  return <div role="status" data-found={found.state} className={cn("px-2.5 text-xs text-muted-foreground", words && "pb-2 pt-1")}>{words}</div>;
}

// `run` is what it does, or the address it goes to: that one may open beside the open task too. `key`: the keys that do
// the same, shown at the row's end.
type Cmd = [icon: Icon, words: string, help: string, run: string | (() => void), when?: () => boolean, key?: KeyId];
// To do, then every page of the side column (places.tsx), then what its foot has beside pages.
function commands(st: any, here: Here | null, dark: boolean): Cmd[] { // eslint-disable-line @typescript-eslint/no-explicit-any
  return [
    [Plus, "New task", "A prompt and a project", () => newTask(), () => !!st?.projects?.length, "new"],
    [BellRing, KEYS.next.words, "What has waited longest on you, in any project", () => openNext(here), undefined, "next"],
    [MessageSquare, "New quick chat", "Ask an agent anything, with no project", () => newTask(CHAT)],
    [FolderPlus, "Add a project", "A folder agents work in", () => openProjectDialog()],
    ...pages().map(([view, p]): Cmd => [p.icon, p.words, p.help, view]),
    [SettingsIcon, "Settings", "Rules, network, agent, this browser", () => void openSettings()],
    [Keyboard, "Keyboard", "Every key Workroom has, and changing them", () => void openSettings("keyboard")],
    [dark ? Sun : Moon, dark ? "Switch to light" : "Switch to dark", "How the page looks, its theme: light or dark", () => setTheme(otherTheme())],
    [Wand2, "Run setup again", "The first-run steps", () => openSetup()],
    [Megaphone, "What’s new", "What changed in Workroom", () => openNews()],
  ];
}
// The open organization's alone, as every list.
function matchTasks(here: Here | null, raw: string, projectName: (id: number) => string, openOnly = false): Task[] {
  const q = raw.trim().toLowerCase();
  const n = Number(/^t?(\d+)$/.exec(q)?.[1]);
  // An attempt has no row of its own, and is found by its number.
  const attempt = q ? here?.st.attempts?.find((t: Task) => t.id === n && t.attempt.state === "open" && !here.tasks.some((x) => x.id === n)) : null;
  const all: Task[] = [...(attempt ? [attempt] : []), ...(here?.tasks ?? [])];
  const filtered = q
    ? all.filter((t) => t.id === n || `t${t.id} ${t.title} ${projectName(t.project_id)}`.toLowerCase().includes(q))
    // With nothing typed, the open tasks not archived; typed words find archived ones too.
    : openOnly ? all.filter((t) => !isClosed(t) && !isArchived(t)) : [];
  return filtered.sort((a, b) => Number(b.id === n) - Number(a.id === n) || Number(isClosed(a)) - Number(isClosed(b)) || b.id - a.id);
}
const named = (words: string, q: string) => { const at = words.toLowerCase().indexOf(q); return at === 0 ? 2 : at > 0 ? 1 : 0; };
type Item = { task?: Task; cmd?: Cmd; hit?: Hit };
function jumpResults(st: any, here: Here | null, raw: string, projectName: (id: number) => string, dark: boolean): Item[] { // eslint-disable-line @typescript-eslint/no-explicit-any
  const q = raw.trim().toLowerCase();
  const tasks = matchTasks(here, raw, projectName, true).slice(0, q ? 8 : 6);
  // Typed words find a project too, by its name: its own page opens.
  const projects: Cmd[] = !q ? [] : (here?.projects ?? []).filter((p: any) => p.name.toLowerCase().includes(q)) // eslint-disable-line @typescript-eslint/no-explicit-any
    .slice(0, 4).map((p: any): Cmd => [FolderGit2, p.name, "The project's page: its tasks, its instructions, its coordinator", place("project", [String(p.id)])]); // eslint-disable-line @typescript-eslint/no-explicit-any
  const cmds = [...projects, ...commands(st, here, dark).filter(([, words, help, , when]) => (when?.() ?? true) && (!q || `${words} ${help}`.toLowerCase().includes(q)))
    // A name that begins with the words, then one that has them, then an explanation: "tools" is Tools first.
    .sort((a, b) => (q ? named(b[1], q) - named(a[1], q) : 0))];
  return [...tasks.map((t) => ({ task: t })), ...cmds.map((c) => ({ cmd: c }))];
}
export function Jump({ st, here, projectName }: { st: any; here: Here | null; projectName: (id: number) => string }) { // eslint-disable-line @typescript-eslint/no-explicit-any
  const jumpKeys = useKeyWords("jump");
  const [text, setText] = useState("");
  const [open, setOpen] = useState(false);
  const [at, setAt] = useState(0);
  const onTask = useRoute().view === "task";
  const input = useRef<HTMLInputElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const dark = useDark();
  const now = useMemo(() => jumpResults(st, here, text, projectName, dark), [st, here, text, dark]); // eslint-disable-line react-hooks/exhaustive-deps
  // What was said comes a moment later, below what is there at once: nothing moves under the mark or the mouse.
  const found = useFound(text, here?.id);
  const items = useMemo((): Item[] => [...now, ...found.hits.map((hit) => ({ hit }))], [now, found.hits]);
  const on = Math.max(0, Math.min(at, items.length - 1));
  useEffect(() => { if (open) menu.current?.querySelector(`#jump-${on}`)?.scrollIntoView({ block: "nearest" }); }, [open, on]);
  // With Ctrl or Cmd held, a task or a page opens beside the open task.
  const run = (i: number, e: React.KeyboardEvent | React.MouseEvent) => {
    const it = items[i];
    if (!it) return;
    const to = (where: string) => goOrBeside(e, where);
    setOpen(false); setText(""); setAt(0); input.current?.blur();
    logAction("jump.run", it.task ? { task: it.task.id } : it.hit ? { task: it.hit.task, entry: it.hit.entry } : { command: it.cmd![1] });
    if (it.task) return to(placeOfRow(it.task));
    if (it.hit) return openPlace(it.hit.task, { entry: it.hit.entry, words: it.hit.match }, to);
    const does = it.cmd![3];
    if (typeof does === "string") to(does); else does();
  };
  const keys = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (!open) return setOpen(true);
      const n = items.length; if (!n) return;
      setAt((on + (e.key === "ArrowDown" ? 1 : n - 1)) % n);
    } else if (e.key === "Enter") { e.preventDefault(); run(on, e); }
    else if (e.key === "Escape") { e.stopPropagation(); if (text) { setText(""); setAt(0); } else { setOpen(false); input.current?.blur(); } }
  };
  const row = (it: Item, i: number) => {
    const attrs = { id: `jump-${i}`, key: `jump-${i}`, role: "option", "aria-selected": i === on,
      className: cn("jump-item grid cursor-pointer grid-cols-[28px_minmax(0,1fr)_auto] items-center gap-2 rounded-lg px-2.5 py-2", i === on && "on bg-muted"),
      onMouseDown: (e: React.MouseEvent) => e.preventDefault(), onMouseMove: () => { if (at !== i) setAt(i); }, onClick: (e: React.MouseEvent) => run(i, e) };
    const body = (Ic: Icon, words: string, help: string) => <>
      <span className="grid size-7 place-items-center rounded-md bg-muted text-muted-foreground"><Ic className="size-4" /></span>
      <span className="flex min-w-0 flex-col"><b className="truncate font-semibold">{words}</b><span className="truncate text-xs text-muted-foreground">{help}</span></span>
    </>;
    if (it.task) { const t = it.task; return <div {...attrs} data-task={t.id}>{body(MessageSquare, t.title, placeOfTask(t, projectName(t.project_id)))}<span className="legacy"><StatePill task={t} /></span></div>; }
    if (it.hit) return <div {...attrs} data-said={it.hit.entry} data-task={it.hit.task}><HitRow hit={it.hit} where={whereOf(here, it.hit)} /></div>;
    const [ic, words, help, , , key] = it.cmd!;
    return <div {...attrs} data-command={words}>{body(ic, words, help)}{key && !isOff(key) ? <kbd className={KBD}>{keyWords(chosen(key))}</kbd> : null}</div>;
  };
  const tasks = items.filter((x) => x.task), cmds = items.filter((x) => x.cmd), said = items.filter((x) => x.hit);
  const head = "px-2.5 pb-1 pt-2 font-mono text-[11px] text-muted-foreground";
  return (
    <div className="relative min-w-36 max-w-[420px] flex-1 max-[640px]:hidden">
      <label className="flex h-9 items-center gap-2 rounded-full border bg-card px-3.5 text-muted-foreground transition-colors duration-(--wb-dur-micro) focus-within:border-ring">
        <Search className="size-4 flex-none" />
        <input id="jump" ref={input} type="search" placeholder="Find tasks, pages, what was said" autoComplete="off" spellCheck={false} aria-label="Find tasks, pages and what was said"
          className="min-w-0 flex-1 text-sm text-foreground focus-visible:outline-none placeholder:text-muted-foreground"
          role="combobox" aria-expanded={open} aria-controls="jump-list" aria-autocomplete="list" aria-activedescendant={open && items.length ? `jump-${on}` : undefined}
          value={text} onFocus={() => setOpen(true)} onInput={() => { setAt(0); setOpen(true); }} onBlur={() => setOpen(false)} onChange={(e) => { setText(e.target.value); setAt(0); setOpen(true); }} onKeyDown={keys} />
        {jumpKeys ? <kbd className={cn(KBD, "@max-xl/top:hidden")}>{jumpKeys}</kbd> : null}
      </label>
      <div id="jump-menu" ref={menu} className="wb-float wb-enter absolute left-0 top-[calc(100%+6px)] z-30 max-h-[min(70vh,540px)] w-[min(max(100%,460px),calc(100cqw-4.5rem))] overflow-y-auto rounded-2xl border bg-popover p-1.5 text-sm text-popover-foreground" hidden={!open}>
        {!open ? null : <>
          <div id="jump-list" role="listbox" aria-label="Tasks, commands and what was said">
          {tasks.length ? <div className={head}>{text.trim() ? "Tasks" : "Open tasks"}</div> : null}
          {tasks.map((it) => row(it, items.indexOf(it)))}
          {cmds.length ? <div className={head}>Go to or do</div> : null}
          {cmds.map((it) => row(it, items.indexOf(it)))}
          {now.length ? null : <div className="p-3 text-muted-foreground">{`No task or command matches "${text.trim()}".`}</div>}
          {found.state === "off" ? null : <div className={head}>In conversations</div>}
          {said.map((it) => row(it, items.indexOf(it)))}
          </div>
          <FoundWords found={found} here={here} />
          {onTask ? <div data-jump-beside className="border-t px-2.5 pb-1 pt-2 text-xs text-muted-foreground"><kbd className="font-mono">{keyWords(FIXED.beside.keys)}</kbd> opens a task or a page beside this one</div> : null}
        </>}
      </div>
    </div>
  );
}

// On a phone, where the top bar has no room for the jump box: find a task by its words, or by what was said in it.
export function PhoneFind({ here }: { here: Here | null }) {
  const { setOpenMobile } = useSidebar();
  const [find, setFind] = useState("");
  const q = find.trim();
  const nameOf = here?.nameOf ?? (() => "");
  const found = useFound(find, here?.id);
  const close = () => { setFind(""); setOpenMobile(false); };
  const hits = q ? matchTasks(here, q, nameOf).slice(0, 8) : [];
  return (
    <div className="pt-3">
      <label className="flex h-10 items-center gap-2 rounded-full border bg-background px-3.5 text-muted-foreground focus-within:border-ring">
        <Search className="size-4 flex-none" />
        <input id="more-find" type="search" placeholder="Find tasks, what was said" autoComplete="off" spellCheck={false} aria-label="Find tasks and what was said"
          className="min-w-0 flex-1 text-foreground focus-visible:outline-none placeholder:text-muted-foreground" value={find} onChange={(e) => setFind(e.target.value)} />
      </label>
      {q ? <div id="more-found" className="mt-2 flex flex-col gap-0.5">
        {hits.length ? hits.map((t) => (
          <button key={t.id} type="button" data-task={t.id} className="flex items-center gap-2 rounded-lg px-2 py-2 text-left text-sm hover:bg-muted"
            onClick={() => { logAction("find.task", { id: t.id }); close(); go(placeOfRow(t)); }}>
            <span className={cn("size-1.5 flex-none rounded-full", STAGE_DOT[stageOf(t)])}></span><span className="min-w-0 flex-1 truncate">{t.title}</span>
            <span className="truncate text-xs text-muted-foreground">{placeOfTask(t, nameOf(t.project_id))}</span>
          </button>
        )) : <div className="px-2 py-2 text-sm text-muted-foreground">{`No task matches "${find.trim()}".`}</div>}
        {found.state === "off" ? null : <div className="px-2.5 pb-1 pt-2 font-mono text-[11px] text-muted-foreground">In conversations</div>}
        {found.hits.map((hit) => (
          <button key={`${hit.task}-${hit.entry}`} type="button" data-said={hit.entry} data-task={hit.task} className="grid grid-cols-[28px_minmax(0,1fr)_auto] items-center gap-2 rounded-lg px-2 py-2 text-left text-sm hover:bg-muted"
            onClick={() => { logAction("find.said", { task: hit.task, entry: hit.entry }); close(); openPlace(hit.task, { entry: hit.entry, words: hit.match }); }}>
            <HitRow hit={hit} where={whereOf(here, hit)} />
          </button>
        ))}
        <FoundWords found={found} here={here} />
      </div> : null}
    </div>
  );
}
