// An agent's notes on its panel: each with its date and the task it came from, to change or remove, and the latest
// changes, each to undo. A note is a file beside the agent's own; each change here is made at once, apart from Save.
import { useId, useState } from "react";
import { AlertTriangle, NotebookPen, Pencil, Plus, Trash2, Undo2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import { agentsPath } from "../lib/queries";
import { noteAct, notePath, notesPath, useAgentNotes, type AgentNote, type NoteChange } from "../lib/agentNotes";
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

function Note({ n, org, agent, most }: { n: AgentNote; org: string; agent: string; most: number }) {
  const [writing, setWriting] = useState(false);
  const openTask = useOpenTask();
  const path = notePath(org, agent, n.id);
  if (writing) {
    return <li data-note={n.id} className="px-4 py-3"><Writing label="The note" first={n.says} most={most} onDone={() => setWriting(false)}
      save={(text) => noteAct(org, path, { text, was: n.says }, "Saved. It is told in new tasks.")} /></li>;
  }
  return (
    <li data-note={n.id} data-broken={n.problem ? true : undefined} className="flex min-w-0 flex-col gap-1.5 px-4 py-3">
      {n.problem ? (
        <p role="note" className="note-problem flex items-start gap-1.5 text-xs text-destructive"><AlertTriangle className="mt-0.5 size-3.5 flex-none" aria-hidden />
          <span className="min-w-0 wrap-anywhere"><span className="font-semibold">Not used:</span> {n.problem}. <span className="font-mono">{n.file}</span></span></p>
      ) : null}
      {n.says ? <p className="note-says text-sm leading-5 whitespace-pre-wrap wrap-anywhere">{n.says}</p> : null}
      {/* With no name it is the folder itself that cannot be used: there is no note to change. */}
      {n.id ? <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
        <span className="note-from min-w-0 flex-1 basis-40 wrap-anywhere">
          {n.date ? day(n.date) : "No date"}
          {n.task ? <>{" · from "}{n.task_id ? <button type="button" className="note-task text-left text-foreground underline decoration-border underline-offset-2" onClick={() => openTask(n.task_id!)}>{n.task}</button> : n.task}</> : n.problem ? "" : " · written by you"}
        </span>
        <span className="flex flex-none gap-1">
          <Button type="button" variant="ghost" size="sm" className="note-change h-9 rounded-full" onClick={() => setWriting(true)}><Pencil />Change</Button>
          <Button type="button" variant="ghost" size="sm" className="note-remove h-9 rounded-full" onClick={() => void noteAct(org, `${path}/remove`, { was: n.says }, "Removed. You can undo it under Latest changes.")}><Trash2 />Remove</Button>
        </span>
      </div> : null}
    </li>
  );
}

function changed(c: NoteChange): string {
  const what = c.was === null ? "Added" : c.is_now === null ? "Removed" : "Changed";
  if (c.how === "agent_note.undo") return "Undone";
  return c.suggestion ? `${what}, as an agent suggested` : what;
}

export function AgentNotesPart({ org, agent }: { org: string; agent: string }) {
  const q = useAgentNotes(org, agent);
  const [adding, setAdding] = useState(false);
  const [all, setAll] = useState(false);
  const v = q.data;
  return (
    <section id="ag-notes" aria-labelledby="ag-notes-h" className="flex min-w-0 flex-col gap-2">
      <div className="flex items-center gap-2 px-1">
        <NotebookPen className="size-4 text-muted-foreground" aria-hidden />
        <h3 id="ag-notes-h" className="mr-auto font-display text-base font-bold tracking-tight">Notes</h3>
        {v && v.notes.length ? <span className="note-room wb-num text-xs text-muted-foreground">{`${v.length} of ${v.most} characters`}</span> : null}
      </div>
      <p className="px-1 text-xs text-muted-foreground">Short lessons it is told in every new task. It can suggest them; only you put them here. A change counts from its next task on.</p>
      <div className="flex min-w-0 flex-col divide-y rounded-2xl border bg-background/60">
        {q.isError ? <ErrorState name="agent-notes" title="The notes didn’t load" body={(q.error as Error).message} onRetry={() => void q.refetch()} />
          : !v ? <LoadingRows rows={2} label="Reading the notes" />
          : <>
            {v.notes.length ? <ul className="flex flex-col divide-y">{v.notes.map((n) => <Note key={n.id} n={n} org={org} agent={agent} most={v.most_note} />)}</ul>
              : adding ? null : <p className="note-none px-4 py-3 text-sm text-muted-foreground">No notes yet. When it suggests one, it waits for you in Needs you.</p>}
            <div className="px-4 py-3">
              {adding ? <Writing label="A new note" first="" most={v.most_note} onDone={() => setAdding(false)} save={(text) => noteAct(org, notesPath(org, agent), { text }, "Added. It is told in new tasks.")} />
                : <Button type="button" variant="outline" className="note-add wb-press h-9 rounded-full" onClick={() => setAdding(true)}><Plus />Add a note</Button>}
            </div>
            {v.changes.length ? (
              <div className="note-changes flex min-w-0 flex-col gap-2 px-4 py-3">
                <h4 className="text-sm font-semibold">Latest changes</h4>
                <ul className="flex flex-col gap-4 text-sm">
                  {(all ? v.changes : v.changes.slice(0, 3)).map((c) => (
                    <li key={c.id} data-note-change={c.id} className="flex min-w-0 items-start gap-3">
                      <span className="min-w-0 flex-1">
                        <span className="block text-xs text-muted-foreground"><span className="font-medium text-foreground">{changed(c)}</span>{` · ${dateTime(c.ts)}`}</span>
                        {c.was !== null && c.is_now !== null ? <span className="block text-muted-foreground line-through whitespace-pre-wrap wrap-anywhere">{c.was}</span> : null}
                        <span className={`block whitespace-pre-wrap wrap-anywhere ${c.is_now === null ? "text-muted-foreground line-through" : ""}`}>{c.is_now ?? c.was}</span>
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
