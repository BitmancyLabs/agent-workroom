// What an agent learned, on its panel: its notes, and its skills. Each with its date and the task it came from, to change or
// remove, and the latest changes, each to undo. Each is a file beside the agent's own; a change here is made at once, apart
// from Save. A skill is longer: it shows what it is for, and opens to be read.
import { useId, useLayoutEffect, useRef, useState } from "react";
import { AlertTriangle, BookMarked, ChevronDown, NotebookPen, Pencil, Plus, Trash2, Undo2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import { agentsPath } from "../lib/queries";
import { noteAct, notePath, notesPath, readSkillFile, SKILL_ABOUT, SKILL_TEXT, skillParts, skillSays, useAgentNotes, type AgentNote, type Learned, type NoteChange } from "../lib/agentNotes";
import { takenOut } from "../lib/keyNotice";
import { useOpenTask } from "../lib/openTask";
import { dateTime } from "../lib/time";

const day = (d: string) => new Date(`${d}T12:00:00`).toLocaleDateString(undefined, { dateStyle: "medium" });

function Writing({ label, first, most, save, onDone }: { label: string; first: string; most: number; save: (text: string) => Promise<boolean>; onDone: () => void }) {
  const id = useId();
  const [text, setText] = useState(first);
  const [empty, setEmpty] = useState(false);
  const [busy, setBusy] = useState(false);
  const done = async () => {
    if (!text.trim()) return setEmpty(true);
    setBusy(true);
    const ok = await save(text);
    setBusy(false);
    if (ok) onDone(); else setText(takenOut());
  };
  return (
    <div className="note-writing flex min-w-0 flex-col gap-2">
      <label htmlFor={id} className="text-xs font-semibold text-muted-foreground">{label}</label>
      <Textarea id={id} autoFocus rows={3} maxLength={most} value={text} aria-invalid={empty || undefined} placeholder="One short lesson, in a few sentences"
        onChange={(e) => { setText(e.target.value); setEmpty(false); }} />
      {empty ? <p role="alert" className="text-xs font-medium text-destructive">Write the note first.</p> : null}
      <div className="flex flex-wrap items-center gap-2">
        <Button type="button" className="note-keep wb-press h-9 rounded-full px-4" disabled={busy} onClick={() => void done()}>{busy ? "Saving…" : "Save the note"}</Button>
        <Button type="button" variant="ghost" className="h-9 rounded-full" onClick={onDone}>Cancel</Button>
        <span className="wb-num ml-auto text-xs text-muted-foreground">{`${text.length} of ${most}`}</span>
      </div>
    </div>
  );
}

/** The two fields of what a skill says: what it is for, and its text. For the panel, and for the card of a suggestion. */
export function SkillFields({ says, onChange, autoFocus }: { says: string; onChange: (says: string) => void; autoFocus?: boolean }) {
  const id = useId();
  const { about, text } = skillParts(says) ?? { about: "", text: says };
  return (
    <>
      <label htmlFor={`${id}-about`} className="text-xs font-semibold text-muted-foreground">What it is for, and when to use it</label>
      <Textarea id={`${id}-about`} autoFocus={autoFocus} className="skill-about" rows={2} maxLength={SKILL_ABOUT} value={about} placeholder="One line: it is all the agent is told of it at the start of a task"
        onChange={(e) => onChange(skillSays(e.target.value, text))} />
      <label htmlFor={`${id}-text`} className="text-xs font-semibold text-muted-foreground">The how-to</label>
      <Textarea id={`${id}-text`} className="skill-text" rows={12} maxLength={SKILL_TEXT} value={text} placeholder="The steps, in your own words"
        onChange={(e) => onChange(skillSays(about, e.target.value))} />
    </>
  );
}

const NAME = /^[a-z0-9]+(-[a-z0-9]+)*$/;
/** A skill being written; `named`, one that is there: it keeps its name. `read` reads a whole SKILL.md pasted for a new one. */
function WritingSkill({ named, first, read, save, onDone }: { named?: string; first: string; read?: (file: string) => ReturnType<typeof readSkillFile>; save: (name: string, says: string) => Promise<boolean>; onDone: () => void }) {
  const id = useId();
  const [name, setName] = useState(named ?? "");
  const [says, setSays] = useState(first);
  const [wrong, setWrong] = useState("");
  const [busy, setBusy] = useState(false);
  const done = async () => {
    const p = skillParts(says);
    if (!NAME.test(name)) return setWrong("Give it a name of lower-case letters, digits and single hyphens, such as clean-stock-list.");
    if (!p?.about.trim() || !p.text.trim()) return setWrong("Write what it is for and the how-to first.");
    setBusy(true);
    const ok = await save(name, says);
    setBusy(false);
    if (ok) onDone(); else setSays(takenOut());
  };
  // What came of a pasted SKILL.md; empty before one was, and again once the fields are emptied. `paste` counts both, so
  // that a late answer says nothing of what is gone.
  const [came, setCame] = useState("");
  const paste = useRef(0);
  const anew = () => { paste.current++; setCame(""); };
  // A long how-to makes its field tall, and the page follows the paste to its end: back to what is said of it.
  const line = useRef<HTMLParagraphElement>(null);
  useLayoutEffect(() => { if (came) line.current?.scrollIntoView({ block: "nearest" }); }, [came]);
  const now = useRef("");
  useLayoutEffect(() => { now.current = `${name}\n${says}`; });
  // The paste goes in as plain text first, and stays so where it is no SKILL.md, or where what it is for or the how-to was
  // begun before it, or anything written since. A name typed before it stays: nothing the person wrote is replaced.
  const pasted = (file: string, at: HTMLInputElement | HTMLTextAreaElement) => {
    const over = at.value.slice(at.selectionStart ?? 0, at.selectionEnd ?? 0);
    // Pasted over all there was is pasted into an empty form.
    if (!read || (says.trim() && !(at instanceof HTMLTextAreaElement && over.trim() === says.trim()))) return;
    const cut = file.length > at.maxLength - at.value.length + over.length;
    anew();
    setTimeout(async () => {
      const then = now.current, mine = paste.current;
      const skill = await read(file);
      if (!skill || paste.current !== mine) return;
      if (typeof skill === "string") return setCame(`This could not be read as a SKILL.md: ${skill}. What you pasted stays as plain text${cut ? ", and only its beginning is there: the field could not hold all of it" : ""}.`);
      if (now.current !== then) return;
      setName(name || skill.name); setSays(skill.text); setWrong("");
      setCame(`Filled in from the SKILL.md.${skill.unused.length ? ` Not taken over from its header: ${skill.unused.join(", ")}.` : ""}`);
    }, 0);
  };
  return (
    <div className="note-writing flex min-w-0 flex-col gap-2" onPaste={(e) => pasted(e.clipboardData.getData("text/plain").replace(/\r\n/g, "\n"), e.target as HTMLInputElement)}>
      {read ? <p ref={line} role="status" className="skill-pasted scroll-my-20 text-xs text-muted-foreground wrap-anywhere">{came || "Have a SKILL.md? Paste the whole of it here before you write anything else, and it fills the fields."}</p> : null}
      {named ? <p className="font-mono text-sm font-semibold wrap-anywhere">{named}</p> : <>
        <label htmlFor={id} className="text-xs font-semibold text-muted-foreground">Name</label>
        <Input id={id} autoFocus className="skill-name" value={name} maxLength={64} autoComplete="off" placeholder="clean-stock-list" onChange={(e) => { setName(e.target.value); setWrong(""); if (!says.trim()) anew(); }} />
      </>}
      <SkillFields says={says} autoFocus={!!named} onChange={(v) => { setSays(v); setWrong(""); if (!v.trim()) anew(); }} />
      {wrong ? <p role="alert" className="text-xs font-medium text-destructive">{wrong}</p> : null}
      <div className="flex flex-wrap items-center gap-2">
        <Button type="button" className="note-keep wb-press h-9 rounded-full px-4" disabled={busy} onClick={() => void done()}>{busy ? "Saving…" : "Save the skill"}</Button>
        <Button type="button" variant="ghost" className="h-9 rounded-full" onClick={onDone}>Cancel</Button>
      </div>
    </div>
  );
}

/** A skill closed: its name and what it is for. Opened, its text. One whose file cannot be read shows the file. */
function Skill({ n }: { n: AgentNote }) {
  const p = skillParts(n.says);
  return (
    <Collapsible className="min-w-0">
      <CollapsibleTrigger className="skill-open group flex w-full min-w-0 items-start gap-2 rounded-lg text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
        <span className="min-w-0 flex-1">
          <span className="block font-mono text-sm font-semibold wrap-anywhere">{n.id}</span>
          <span className="skill-for block text-sm leading-5 text-muted-foreground wrap-anywhere">{p?.about ?? "Open it to see its file"}</span>
        </span>
        <ChevronDown className="mt-1 size-4 flex-none text-muted-foreground transition-transform group-data-[panel-open]:rotate-180" aria-hidden />
      </CollapsibleTrigger>
      <CollapsibleContent>
        <p className="note-says mt-2 rounded-lg border border-solid border-border bg-muted/50 px-3 py-2 text-sm leading-5 whitespace-pre-wrap wrap-anywhere">{p?.text ?? n.says}</p>
      </CollapsibleContent>
    </Collapsible>
  );
}

function Note({ n, org, agent, kind, most }: { n: AgentNote; org: string; agent: string; kind: Learned; most: number }) {
  // What it said when Change was pressed (null: it is not being changed). The panel is read again meanwhile: another change
  // that came since is refused by the server, not written over.
  const [was, setWas] = useState<string | null>(null);
  const openTask = useOpenTask();
  const path = notePath(org, agent, kind, n.id);
  if (was !== null && kind === "skill") {
    return <li data-note={n.id} className="px-4 py-3"><WritingSkill named={n.id} first={was} onDone={() => setWas(null)}
      save={(_, text) => noteAct(org, path, { text, was }, "Saved. The agent reads it like this from now on.")} /></li>;
  }
  if (was !== null) {
    return <li data-note={n.id} className="px-4 py-3"><Writing label="The note" first={was} most={most} onDone={() => setWas(null)}
      save={(text) => noteAct(org, path, { text, was }, "Saved. It is told in new tasks.")} /></li>;
  }
  return (
    <li data-note={n.id} data-broken={n.problem ? true : undefined} className="flex min-w-0 flex-col gap-1.5 px-4 py-3">
      {n.problem ? (
        <p role="note" className="note-problem flex items-start gap-1.5 text-xs text-destructive"><AlertTriangle className="mt-0.5 size-3.5 flex-none" aria-hidden />
          <span className="min-w-0 wrap-anywhere"><span className="font-semibold">Not used:</span> {n.problem}. <span className="font-mono">{n.file}</span></span></p>
      ) : null}
      {kind === "skill" ? n.says ? <Skill n={n} /> : null : n.says ? <p className="note-says text-sm leading-5 whitespace-pre-wrap wrap-anywhere">{n.says}</p> : null}
      {n.unused.length ? <p className="note-unused text-xs text-muted-foreground wrap-anywhere">{`Kept as it is, and not used by Workroom: ${n.unused.join(", ")}.`}</p> : null}
      {/* With no name it is the folder itself that cannot be used: there is no note to change. */}
      {n.id ? <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
        <span className="note-from min-w-0 flex-1 basis-40 wrap-anywhere">
          {n.date ? day(n.date) : "No date"}
          {n.task ? <>{" · from "}{n.task_id ? <button type="button" className="note-task text-left text-foreground underline decoration-border underline-offset-2" onClick={() => openTask(n.task_id!)}>{n.task}</button> : n.task}</> : n.problem ? "" : " · written by you"}
        </span>
        <span className="flex flex-none gap-1">
          {/* A skill's file that cannot be read is mended in a text editor: what else is in it could not be kept here. */}
          {kind === "note" || skillParts(n.says) ? <Button type="button" variant="ghost" size="sm" className="note-change h-9 rounded-full" onClick={() => setWas(n.says)}><Pencil />Change</Button> : null}
          <Button type="button" variant="ghost" size="sm" className="note-remove h-9 rounded-full" onClick={() => void noteAct(org, `${path}/remove`, { was: n.says }, "Removed. You can undo it under Latest changes.")}><Trash2 />Remove</Button>
        </span>
      </div> : null}
    </li>
  );
}

function changed(c: NoteChange): string {
  const what = c.was === null ? "Added" : c.is_now === null ? "Removed" : "Changed";
  if (c.how.endsWith(".undo")) return "Undone";
  return c.suggestion ? `${what}, as an agent suggested` : what;
}

const PARTS = {
  note: { id: "ag-notes", title: "Notes", Icon: NotebookPen, of: "characters", none: "No notes yet. When it suggests one, it waits for you in Needs you.",
    hint: "Short lessons it is told in every new task. It can suggest them; only you put them here. A change counts from its next task on." },
  skill: { id: "ag-skills", title: "Skills", Icon: BookMarked, of: "skills", none: "No skills yet. When it suggests one, it waits for you in Needs you.",
    hint: "Longer how-tos. The agent is told what each is for and reads it when it needs it. It can suggest them; only you put them here." },
};

export function LearnedPart({ org, agent, kind }: { org: string; agent: string; kind: Learned }) {
  const { id, title, Icon, of, none, hint } = PARTS[kind];
  const q = useAgentNotes(org, agent, kind);
  const [adding, setAdding] = useState(false);
  const [all, setAll] = useState(false);
  const v = q.data;
  return (
    <section id={id} aria-labelledby={`${id}-h`} className="flex min-w-0 flex-col gap-2">
      <div className="flex items-center gap-2 px-1">
        <Icon className="size-4 text-muted-foreground" aria-hidden />
        <h3 id={`${id}-h`} className="mr-auto font-display text-base font-bold tracking-tight">{title}</h3>
        {v && v.notes.length ? <span className="note-room wb-num text-xs text-muted-foreground">{`${v.length} of ${v.most} ${of}`}</span> : null}
      </div>
      <p className="px-1 text-xs text-muted-foreground">{hint}</p>
      <div className="flex min-w-0 flex-col divide-y rounded-2xl border bg-background/60">
        {q.isError ? <ErrorState name={`agent-${kind}s`} title={`The ${kind}s didn’t load`} body={(q.error as Error).message} onRetry={() => void q.refetch()} />
          : !v ? <LoadingRows rows={2} label={`Reading the ${kind}s`} />
          : <>
            {v.notes.length ? <ul className="flex flex-col divide-y">{v.notes.map((n) => <Note key={n.id} n={n} org={org} agent={agent} kind={kind} most={v.most_note} />)}</ul>
              : adding ? null : <p className="note-none px-4 py-3 text-sm text-muted-foreground">{none}</p>}
            <div className="px-4 py-3">
              {adding && kind === "skill" ? <WritingSkill first="" onDone={() => setAdding(false)} read={(file) => readSkillFile(org, agent, file)} save={(name, text) => noteAct(org, notesPath(org, agent, kind), { name, text }, "Added. The agent is told of it in new tasks.")} />
                : adding ? <Writing label="A new note" first="" most={v.most_note} onDone={() => setAdding(false)} save={(text) => noteAct(org, notesPath(org, agent, kind), { text }, "Added. It is told in new tasks.")} />
                : <Button type="button" variant="outline" className="note-add wb-press h-9 rounded-full" onClick={() => setAdding(true)}><Plus />{`Add a ${kind}`}</Button>}
            </div>
            {v.changes.length ? (
              <div className="note-changes flex min-w-0 flex-col gap-2 px-4 py-3">
                <h4 className="text-sm font-semibold">Latest changes</h4>
                <ul className="flex flex-col gap-4 text-sm">
                  {(all ? v.changes : v.changes.slice(0, 3)).map((c) => (
                    <li key={c.id} data-note-change={c.id} className="flex min-w-0 items-start gap-3">
                      <span className="min-w-0 flex-1">
                        <span className="block text-xs text-muted-foreground"><span className="font-medium text-foreground">{changed(c)}</span>{` · ${dateTime(c.ts)}`}</span>
                        {kind === "skill" ? <span className={`block font-mono wrap-anywhere ${c.is_now === null ? "text-muted-foreground line-through" : ""}`}>{c.note}</span> : <>
                          {c.was !== null && c.is_now !== null ? <span className="block text-muted-foreground line-through whitespace-pre-wrap wrap-anywhere">{c.was}</span> : null}
                          <span className={`block whitespace-pre-wrap wrap-anywhere ${c.is_now === null ? "text-muted-foreground line-through" : ""}`}>{c.is_now ?? c.was}</span>
                        </>}
                      </span>
                      {c.can_undo ? <Button type="button" variant="ghost" size="sm" className="note-undo h-9 flex-none rounded-full"
                        onClick={() => void noteAct(org, `${agentsPath(org)}/${encodeURIComponent(agent)}/note-changes/${c.id}/undo`, {}, "Undone.")}><Undo2 />Undo</Button> : null}
                    </li>
                  ))}
                </ul>
                {v.changes.length > 3 && !all ? <Button type="button" variant="link" className="h-auto self-start p-0" onClick={() => setAll(true)}>{`Show the latest ${v.changes.length}`}</Button> : null}
              </div>
            ) : null}
          </>}
      </div>
    </section>
  );
}
