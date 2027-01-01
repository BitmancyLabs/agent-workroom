// A project's memory on its page: the notes its agents keep for later tasks (engine/memory.rs), each file with what it
// says it is, and who last changed it and when. The person opens one to read it whole, formatted (a link to another note
// opens that one), and from there says that it is still true, changes it or takes it away; and can write a note of their
// own. Every agent of the project is told MEMORY.md at the start of each turn.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Brain, Check, ChevronDown, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { useConfirm } from "@/components/workbench/confirm";
import { logAction } from "@/components/workbench/log";
import { Field, FormDialog, TextInput } from "@/components/app/form";
import { MarkdownArea } from "@/components/app/markdown-area";
import { act, api } from "../lib/api";
import { MarkdownFile } from "../lib/Markdown";
import { useOpenTask } from "../lib/openTask";
import { queryClient } from "../lib/query";
import { useLiveReread } from "../lib/soon";
import { ago, rel } from "../lib/time";

const INDEX = "MEMORY.md";
const key = (id: number) => ["memory", id];

/** The note that is open: `made` when the memory has it already, `editing` while its text is being written. */
type Open = { name: string; text: string; made: boolean; editing: boolean; sha256?: string; origin?: Origin } | null;

/** The name of the note a link in a note leads to ("pitfalls.md", "./pitfalls.md#deploys"), as the memory names it. */
function noteIn(href: string): string {
  const path = href.replace(/[?#].*$/, "").replace(/^(\.\/|\/)+/, "");
  try { return decodeURIComponent(path); } catch { return path; }
}

// Another note opened by a link in the one shown: the keyboard goes on in the new one.
const focusIt = (el: HTMLElement | null) => el?.focus({ preventScroll: true });

/** Where a note came from, as Workroom keeps it (engine/note_origins.rs): never from the note's own text. `title` is null
 *  for a task that is not to be named here; `after` is what its agent had read from outside, in words, or "". */
type Origin = { by: "agent" | "person" | ""; task: number | null; title: string | null; ts: number; confirmed_ts: number; old: boolean; after: string; places: string[] };

function From({ o, onLeave }: { o: Origin; onLeave?: () => void }) {
  const openTask = useOpenTask();
  const when = rel(o.ts);
  const by = o.by === "person" ? <>Written by you, {when}</>
    : o.by === "" ? <>Not known who wrote it, last changed {when}</>
    : o.title === null ? <>Written by the agent on task {o.task}, {when}</>
    : <>Written by the agent on <button type="button" className="memory-task text-left text-foreground underline decoration-border underline-offset-2 wrap-anywhere focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        onClick={() => { onLeave?.(); openTask(o.task!); }}>“{o.title}”</button>, {when}</>;
  return (
    <span className="memory-from min-w-0 text-xs text-muted-foreground wrap-anywhere">{by}
      {o.after ? <span className="memory-after">{` · ${o.after}`}</span> : null}
      {o.confirmed_ts ? <span className="memory-confirmed">{` · you said it is still true, ${rel(o.confirmed_ts)}`}</span> : null}
      {o.old ? <span className="memory-old text-wb-s-amber">{" · may be out of date"}</span> : null}
    </span>
  );
}

/** The addresses and services a note's agent had read before it wrote, closed until they are asked for. */
function Places({ places }: { places: string[] }) {
  return (
    <Collapsible className="min-w-0">
      <CollapsibleTrigger id="pp-memory-places" className="group flex min-h-10 items-center gap-1 rounded-lg text-xs text-muted-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
        Details<ChevronDown className="size-3.5 transition-transform group-data-[panel-open]:rotate-180" aria-hidden />
      </CollapsibleTrigger>
      <CollapsibleContent>
        <p className="text-xs text-muted-foreground">What its agent had read by then:</p>
        <ul className="max-h-40 overflow-y-auto text-xs">{places.map((p) => <li key={p} className="wrap-anywhere">{p}</li>)}</ul>
      </CollapsibleContent>
    </Collapsible>
  );
}

export function MemoryCard({ projectId }: { projectId: number }) {
  const q = useQuery<any>({ queryKey: key(projectId), queryFn: () => api("GET", `/api/projects/${projectId}/memory`) });
  useLiveReread([key(projectId)], (e) => e.kind === "state" && e.data?.memory === projectId, { ms: 300, mode: "throttle" });
  const [open, setNote] = useState<Open>(null);
  // Counts what the person did with the dialog: a note whose reading took so long that they have since closed it, opened
  // another or begun to write is not put over that.
  const did = useRef(0);
  const setOpen = (next: Open) => { did.current++; setNote(next); };
  // When Edit was pressed, and the text it opened.
  const edit = useRef({ at: 0, text: "" });
  const [why, setWhy] = useState("");
  const [busy, setBusy] = useState(false);
  const [confirmDialog, confirm] = useConfirm();
  const files: any[] = q.data?.files ?? [];
  const again = () => queryClient.invalidateQueries({ queryKey: key(projectId) });
  const show = async (name: string) => {
    const mine = ++did.current;
    const f = await act(() => api("GET", `/api/projects/${projectId}/memory/${encodeURIComponent(name)}`), null);
    if (f && mine === did.current) { setWhy(""); setOpen({ name, text: f.text, made: true, editing: false, sha256: f.sha256, origin: f.origin }); }
  };
  // The note as it was read: one that an agent changed meanwhile is refused, and the person reads it again.
  const stillTrue = async () => {
    if (!open) return;
    setBusy(true);
    try {
      const v = await api("POST", `/api/projects/${projectId}/memory/confirm`, { name: open.name, sha256: open.sha256 });
      logAction("memory.confirm", { project: projectId });
      setWhy(""); setOpen({ ...open, origin: v.files.find((f: any) => f.name === open.name)?.origin }); void again();
    } catch (e) { setWhy((e as Error).message); } finally { setBusy(false); }
  };
  const beside = (href: string) => {
    const name = noteIn(href);
    return files.some((f) => f.name === name) ? () => void show(name) : undefined;
  };
  const save = async () => {
    if (!open) return;
    if (!open.editing) { edit.current = { at: Date.now(), text: open.text }; setOpen({ ...open, editing: true }); return; }
    // Save stands where Edit stood: the second half of a double press on Edit, with nothing changed, is not a Save.
    if (open.made && open.text === edit.current.text && Date.now() - edit.current.at < 500) return;
    if (!open.name.trim()) { setWhy("Name the note: a file name ending in .md, such as release-steps.md."); return; }
    setBusy(true);
    try {
      await api("POST", `/api/projects/${projectId}/memory`, { name: open.name.trim(), text: open.text });
      logAction("memory.save", { project: projectId });
      setOpen(null); void again();
    } catch (e) { setWhy((e as Error).message); } finally { setBusy(false); }
  };
  const remove = async () => {
    if (!open) return;
    if (!(await confirm({ name: "memory-remove", title: `Take ${open.name} out of the memory?`, body: "Later tasks of this project no longer see it. The record keeps that it was there.", yes: "Take it away", danger: true }))) return;
    if (await act(() => api("POST", `/api/projects/${projectId}/memory/remove`, { name: open.name }), `${open.name} is out of the project's memory.`)) { setOpen(null); void again(); }
  };
  return (
    <section id="pp-memory" className="flex min-w-0 flex-col gap-2 rounded-2xl border bg-card p-4">
      <div className="flex items-center gap-2">
        <Brain className="size-4 text-muted-foreground" /><h2 className="flex-1 text-sm font-semibold">Memory</h2>
        <button type="button" id="pp-memory-new" className="rounded-md px-1.5 py-0.5 text-xs text-primary hover:bg-primary/10 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          onClick={() => { setWhy(""); setOpen({ name: files.some((f) => f.name === INDEX) ? "" : INDEX, text: "", made: false, editing: true }); }}>Add a note</button>
      </div>
      {q.isPending ? <p className="text-xs text-muted-foreground" aria-busy>…</p>
        : q.error ? <p className="text-xs text-destructive">{(q.error as Error).message} <button type="button" className="underline" onClick={() => void q.refetch()}>Try again</button></p>
        : files.length ? (
          <ul className="flex flex-col">{files.map((f) => (
            <li key={f.name}>
              <button type="button" data-memory={f.name} className="pp-memory-file flex w-full min-w-0 flex-col rounded-lg px-2 py-1.5 text-left hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" onClick={() => void show(f.name)}>
                <span className="flex min-w-0 items-baseline gap-2"><span className="truncate font-mono text-xs font-semibold">{f.name}</span><span className="ml-auto flex-none font-mono text-[11px] text-muted-foreground wb-num">{ago(f.ts)}</span></span>
                {f.about ? <span className="truncate text-xs text-muted-foreground">{f.about}</span> : null}
              </button>
              {f.origin ? <div className="px-2 pb-1.5"><From o={f.origin} /></div> : null}
            </li>
          ))}</ul>
        ) : <p className="text-xs text-muted-foreground">Empty. Agents of this project save what a later task should know here (a decision, a pitfall, how you like things done), and every agent is told MEMORY.md each turn. You can write a note too.</p>}
      <FormDialog open={open !== null} onOpenChange={(o) => { if (!o) setOpen(null); }} id="pp-memory-dialog" wide className="sm:max-w-3xl" busy={busy}
        title={open?.made ? open.name : "A note in the project's memory"} submit={open?.editing === false ? "Edit" : "Save"} submitId={open?.editing === false ? "pp-memory-edit" : undefined}
        cancel={open?.editing === false ? "Close" : "Cancel"}
        description={open?.name === INDEX ? "The index: every agent of this project is told it at the start of each turn. Keep it short, and point to the other notes." : "Agents read it when it bears on their work. Point to it from MEMORY.md so they know it is there."}
        extra={open?.made && open.name !== INDEX ? <Button type="button" variant="ghost" id="pp-memory-remove" className="mr-auto h-10 rounded-full px-4 text-destructive" onClick={() => void remove()}><Trash2 />Take it away</Button> : null}
        onSubmit={() => void save()}>
        {open && !open.made ? (
          <Field label="File name" hint="Ending in .md, such as release-steps.md" id="pp-memory-name">
            {(p) => <TextInput {...p} mono value={open.name} autoComplete="off" spellCheck={false} onChange={(e) => { setOpen({ ...open, name: e.target.value }); setWhy(""); }} />}
          </Field>
        ) : null}
        {open && !open.editing && open.origin ? (
          <div id="pp-memory-origin" className="flex min-w-0 flex-col gap-1">
            <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1">
              <div className="min-w-0 flex-1 basis-52"><From o={open.origin} onLeave={() => setOpen(null)} /></div>
              {open.origin.by !== "person" ? <Button type="button" variant="outline" id="pp-memory-true" className="h-10 flex-none rounded-full px-4" disabled={busy} onClick={() => void stillTrue()}><Check />Still true</Button> : null}
            </div>
            {open.origin.places.length ? <Places places={open.origin.places} /> : null}
          </div>
        ) : null}
        {open && !open.editing ? (
          <div key={open.name} ref={focusIt} id="pp-memory-read" role="region" aria-label={`What ${open.name} says`} tabIndex={0}
            className="max-h-[60dvh] min-w-0 overflow-y-auto overscroll-contain rounded-lg text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring">
            {open.text.trim() ? <MarkdownFile answered text={open.text} open={beside} /> : <p className="text-muted-foreground">This note is empty.</p>}
          </div>
        ) : null}
        {open?.editing ? <MarkdownArea file id="pp-memory-text" autoFocus={open.made} aria-label="The note, in Markdown" className="max-h-[60dvh] min-h-64 font-mono text-sm" value={open.text} onChange={(e) => { setOpen({ ...open, text: e.target.value }); setWhy(""); }} /> : null}
        {why ? <p className="text-sm text-destructive" role="alert">{why}</p> : null}
      </FormDialog>
      {confirmDialog}
    </section>
  );
}
