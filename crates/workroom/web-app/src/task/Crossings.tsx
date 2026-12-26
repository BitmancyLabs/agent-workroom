// Messages agents asked to send to another project (engine/messages/crossing.rs): each waits in Needs you and in the
// conversation of the task that asked, until the person has read it and allows it, for the task they pick, or does not.
// A third choice allows this one and every later one in its direction, once the person has read what they give up by it.
// The words are shown as they are, never as Markdown: what is read here is what the other agent is given.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useRef, useState } from "react";
import { MessagesSquare } from "lucide-react";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { cn } from "@/lib/utils";
import { act, api } from "../lib/api";
import { placeName } from "../lib/chats";
import { useHere } from "../lib/here";
import { toast } from "../lib/toast";
import { CardButton, Fold, FromTask, WaitCard } from "./WaitCard";

export const crossingsOf = (st: any): any[] => st?.crossings ?? [];

type Task = { id: number; title: string; lead: boolean };
// `always`: messages go there unasked already; `back`: those from there come so.
type Goal = { project: number; name: string; why: string; tasks: Task[]; always: boolean; back: boolean };

const taskWords = (t: Task) => (t.lead ? "Its coordinator" : `${t.title} (task ${t.id})`);

function Pick({ label, className, value, set, words, empty, options }: {
  label: string; className: string; value: number; set: (v: number) => void; words: string; empty: string; options: { id: number; words: string; off?: boolean }[];
}) {
  return (
    <Select value={value ? String(value) : ""} onValueChange={(v: string | null) => set(Number(v ?? 0))}>
      <SelectTrigger className={cn(className, "w-full min-w-0 border-solid data-[size=default]:h-10 *:data-[slot=select-value]:block *:data-[slot=select-value]:truncate")} aria-label={label} title={words || label}>
        <SelectValue placeholder={empty}>{words || empty}</SelectValue></SelectTrigger>
      <SelectContent className="w-auto min-w-(--anchor-width) max-w-(--available-width)">{options.map((o) => <SelectItem key={o.id} value={String(o.id)} disabled={o.off}>{o.words}</SelectItem>)}</SelectContent>
    </Select>
  );
}

export function CrossingCard({ c, st, inTask = false }: { c: any; st: any; inTask?: boolean }) {
  const here = useHere();
  // The guess is taken once: what the person sees picked does not change under them.
  const [project, setProject] = useState<number>(c.project_id ?? 0);
  const [task, setTask] = useState<number>(c.to_task ?? 0);
  const [busy, setBusy] = useState(false);
  const [why, setWhy] = useState("");
  // The person pressed "Always allow" and reads what it means. The focus goes to the safe button, and back; the second half
  // of a double click confirms nothing.
  const [sure, setSure] = useState(false);
  const back = useRef<HTMLButtonElement>(null), always = useRef<HTMLButtonElement>(null), was = useRef(false);
  useEffect(() => {
    if (sure !== was.current) (sure ? back : always).current?.focus();
    was.current = sure;
  }, [sure]);
  const goals: Goal[] = c.to ?? [];
  const goal = goals.find((g) => g.project === project);
  const to = goal?.tasks.find((t) => t.id === task);
  const nameOf = here?.nameOf ?? ((id: number) => placeName(st, id));
  // Workspaces are named where there is more than one.
  const named = (id: number, name: string) => {
    const space = (here?.workspaces.length ?? 0) > 1 ? here?.workspaceOf(here.projects.find((p) => p.id === id)) : undefined;
    return space ? `${name} · ${space.name || space.id}` : name;
  };
  const pickProject = (id: number) => {
    const tasks = goals.find((g) => g.project === id)?.tasks ?? [];
    setProject(id); setWhy(""); setSure(false);
    setTask((tasks.find((t) => t.lead) ?? (tasks.length === 1 ? tasks[0] : undefined))?.id ?? 0);
  };
  const allow = async (how: "allow" | "always") => {
    setBusy(true); setWhy("");
    try {
      const r: any = await api("POST", `/api/crossings/${c.id}/${how}`, { project_id: project, task });
      toast(`${how === "always" ? "Always allowed from now on" : "Allowed"}: ${r.said || "the message is on its way"}.`);
    } catch (e) { setWhy((e as Error).message); setSure(false); }
    setBusy(false);
  };
  const refuse = async () => {
    setBusy(true);
    await act(() => api("POST", `/api/crossings/${c.id}/refuse`), "Not allowed: nobody gets it. Its agent is told at its next turn.");
    setBusy(false);
  };
  const from = named(c.from_project, nameOf(c.from_project)), there = goal ? named(goal.project, goal.name) : "";
  const notes = [
    c.asks_why ? `${goal?.always ? `Messages from ${from} to ${there} are always allowed` : `Some messages from ${from} are always allowed`}, but this one waits for you. When it was sent: ${c.asks_why}.` : "",
    c.hint,
    goal?.why ? `Nothing goes to that project now: ${goal.why}.` : "",
    c.from_ended ? "The task it comes from has ended: an answer cannot reach it." : "",
    c.from_project_name ? `The other agent will be told this project's name, “${c.from_project_name}”, and that you let the message be passed on.` : "",
  ].filter(Boolean);
  return (
    <WaitCard className={cn("crossing", inTask && "mt-2 max-w-3xl")} data-crossing={c.id} data-task={c.from_task} tone="amber" icon={MessagesSquare} kind="Message to another project"
      project={from} ts={c.ts} title={c.reply_to ? "An answer to an agent of another project" : `For the project it calls “${c.project_named}”`}
      from={<><FromTask className="crossing-open" who={c.from_name || "an agent"} id={c.from_task} title={c.from_title} />{c.needs_reply ? " · asks for an answer" : ""}</>}
      actions={sure ? <>
        <CardButton ref={back} main className="crossing-always-no" disabled={busy} onClick={() => setSure(false)}>Go back</CardButton>
        <CardButton className="crossing-always-yes" disabled={busy || !to || !!c.why} onClick={(e) => { if (e.detail < 2) void allow("always"); }}>Yes, always allow</CardButton>
      </> : <>
        <CardButton main className="crossing-allow" disabled={busy || !to || !!c.why} onClick={() => void allow("allow")}>Allow</CardButton>
        <CardButton className="crossing-refuse" disabled={busy} onClick={() => void refuse()}>Don’t allow</CardButton>
        {goal && to && !goal.always && !c.why ? <CardButton ref={always} className="crossing-always" disabled={busy} onClick={() => setSure(true)}>{`Always allow from ${from} to ${there}`}</CardButton> : null}
      </>}>
      {/* No joined signs: the page's font would show an arrow for "-->". */}
      <Fold tall><div className="msg-text whitespace-pre-wrap text-sm leading-5 text-foreground wrap-anywhere [font-variant-ligatures:none] [font-feature-settings:'calt'_0]">{c.text}</div></Fold>
      <div className="flex min-w-0 flex-col gap-1.5">
        <span className="text-xs font-medium text-muted-foreground" aria-hidden>Where it goes</span>
        <Pick label="The project it goes to" className="crossing-project" value={goal ? project : 0} set={pickProject} empty="Choose a project" words={goal ? named(goal.project, goal.name) : ""}
          options={goals.map((g) => ({ id: g.project, words: `${named(g.project, g.name)}${g.why ? ` (${g.why})` : ""}`, off: !!g.why }))} />
        {goal && !goal.why ? <Pick label="The task whose agent gets it" className="crossing-task" value={to ? task : 0} set={(id) => { setTask(id); setWhy(""); }} empty="Choose whose agent gets it" words={to ? taskWords(to) : ""}
          options={goal.tasks.map((t) => ({ id: t.id, words: taskWords(t) }))} /> : null}
      </div>
      {c.why ? <div className="crossing-stopped text-xs text-destructive wrap-anywhere">{c.why}</div> : null}
      {notes.map((n) => <div key={n} className="text-pretty text-xs text-muted-foreground wrap-anywhere">{n}</div>)}
      {sure ? <div className="crossing-sure text-pretty text-sm text-foreground wrap-anywhere" role="status">
        {`From now on, messages from ${from} to ${there} go without being shown to you first, also when the agent that writes one has read web pages or other text from outside, while messages from ${there} to ${from} ${goal?.back ? "are always allowed already" : "still ask you"}. You can stop it in the settings of either project.`}
      </div> : null}
      {why ? <div className="crossing-error text-xs text-destructive wrap-anywhere" role="alert">{why}</div> : null}
    </WaitCard>
  );
}

export function CrossingCards({ st, taskId }: { st: any; taskId?: number }) {
  const list = crossingsOf(st).filter((c) => taskId === undefined || c.from_task === taskId);
  return <>{list.map((c) => <CrossingCard key={`x${c.id}`} c={c} st={st} inTask={taskId !== undefined} />)}</>;
}
