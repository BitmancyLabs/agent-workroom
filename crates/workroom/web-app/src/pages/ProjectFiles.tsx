// A project's files, as a Claude project's Context tab holds them: what the person adds for every task to read, and
// what its tasks deliver. The server keeps them outside every work copy (engine/project_files.rs); agents reach them
// with Workroom's own tools. Here the person adds files (the button, or a drop), downloads one and takes one away.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useRef, useState, type DragEvent } from "react";
import { useQuery } from "@tanstack/react-query";
import { Download, FileText, Paperclip, Trash2, Upload } from "lucide-react";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/workbench/empty-state";
import { useConfirm } from "@/components/workbench/confirm";
import { logAction } from "@/components/workbench/log";
import { cn } from "@/lib/utils";
import { act, api } from "../lib/api";
import { saveFile } from "../lib/download";
import { queryClient } from "../lib/query";
import { go } from "../lib/route";
import { useLiveReread } from "../lib/soon";
import { ago } from "../lib/time";
import { filesIn } from "../chat/attach";
import { toast } from "../lib/toast";

const key = (id: number) => ["project-files", id];
const size = (n: number) => (n < 1024 ? `${n} B` : n < 1024 * 1024 ? `${Math.round(n / 1024)} KB` : `${(n / 1024 / 1024).toFixed(1)} MB`);
// A file's bytes as base64, as the server takes them.
const base64Of = (file: File) => new Promise<string>((ok, fail) => {
  const r = new FileReader();
  r.onload = () => ok(String(r.result).replace(/^data:[^,]*,/, ""));
  r.onerror = () => fail(r.error ?? new Error("the file could not be read"));
  r.readAsDataURL(file);
});

type InFolder = { kept: boolean; files: { name: string; bytes: number; ts: number }[]; more: number; cut: boolean };

// What is in the project's own folder now, for a plain folder: the person puts files there with their own programs and
// sees here that every task gets them, and opens on any device what a task brought there.
function FolderFiles({ projectId, path, q }: { projectId: number; path: string; q: { data?: InFolder; error: unknown; isPending: boolean } }) {
  const download = async (name: string) => {
    const f = await act(() => api("GET", `/api/projects/${projectId}/folder-files/${encodeURIComponent(name)}`), null);
    if (f) saveFile(name.split("/").pop()!, f.data);
  };
  const { files = [], more = 0, cut = false } = q.data ?? {};
  return (
    <section id="pp-folder" aria-labelledby="pp-folder-title" className="flex min-w-0 flex-col gap-3 rounded-2xl border bg-card p-5">
      <div className="flex flex-wrap items-center gap-3">
        <h2 id="pp-folder-title" className="font-display text-lg font-bold tracking-tight">In the folder</h2>
        {q.data && !cut ? <span className="font-mono text-xs text-muted-foreground wb-num">{files.length + more}</span> : null}
      </div>
      <p className="text-xs text-muted-foreground">Every task starts with a copy of these. Add or change them in the folder itself, with your own programs: <span className="font-mono wrap-anywhere">{path}</span></p>
      {q.isPending ? <p className="text-xs text-muted-foreground" aria-busy>…</p>
        : q.error ? <p className="text-xs text-destructive">{(q.error as Error).message}</p>
        : cut ? <p className="text-xs text-muted-foreground">This is a big folder, and Workroom stopped looking after a few seconds. Its files are there for every task all the same.</p>
        : !files.length ? <p className="text-sm text-muted-foreground">The folder is empty so far.</p>
        : (
          <ul className="flex flex-col">{files.map((f) => (
            <li key={f.name} data-folder-file={f.name} className="flex min-w-0 items-center gap-3 rounded-xl px-3 py-2 hover:bg-muted">
              <FileText className="size-4 flex-none text-muted-foreground" />
              <span className="min-w-0 flex-1">
                <span className="block truncate text-sm font-medium" title={f.name}>{f.name}</span>
                <span className="block text-xs text-muted-foreground">{size(f.bytes)}</span>
              </span>
              <span className="w-8 flex-none text-right font-mono text-[11px] text-muted-foreground wb-num" title="Since it last changed">{ago(f.ts)}</span>
              <Button type="button" variant="ghost" size="icon" className="pp-folder-download size-8 rounded-full" aria-label={`Download ${f.name}`} title="Download" onClick={() => void download(f.name)}><Download /></Button>
            </li>
          ))}</ul>
        )}
      {more ? <p className="text-xs text-muted-foreground">{`and ${more} more, changed longer ago.`}</p> : null}
    </section>
  );
}

export function ProjectFiles({ projectId, folder }: { projectId: number; folder: string | null }) {
  const inFolder = useQuery<InFolder>({ queryKey: ["folder-files", projectId], queryFn: () => api("GET", `/api/projects/${projectId}/folder-files`), enabled: !!folder, refetchOnMount: "always", refetchOnWindowFocus: "always" });
  // What a task brought into the folder is there once its work is kept.
  useLiveReread([["folder-files", projectId]], (e) => !!folder && e.kind === "state" && !!e.data?.state, { ms: 1000, mode: "throttle" });
  const q = useQuery<any>({ queryKey: key(projectId), queryFn: () => api("GET", `/api/projects/${projectId}/files`) });
  useLiveReread([key(projectId)], (e) => e.kind === "state" && e.data?.files === projectId, { ms: 300, mode: "throttle" });
  const [confirmDialog, confirm] = useConfirm();
  const [busy, setBusy] = useState(false);
  const [over, setOver] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const files: any[] = q.data?.files ?? [];
  const most: number = q.data?.max_file ?? 8 * 1024 * 1024;
  const again = () => queryClient.invalidateQueries({ queryKey: key(projectId) });
  const add = async (list: File[]) => {
    if (!list.length) return;
    setBusy(true);
    try {
      let added = 0;
      for (const f of list) {
        if (f.size > most) { toast(`${f.name} is larger than ${size(most)}, the most a project's file may be.`, true); continue; }
        const data = await base64Of(f);
        logAction("project.file_add", { id: projectId });
        if (await act(() => api("POST", `/api/projects/${projectId}/files`, { name: f.name, data }), null)) added++;
      }
      if (added) toast(added === 1 ? "Added: every task of this project can read it." : `${added} files added: every task of this project can read them.`);
    } finally { setBusy(false); await again(); }
  };
  const download = async (name: string) => {
    const f = await act(() => api("GET", `/api/projects/${projectId}/files/${encodeURIComponent(name)}`), null);
    if (f) saveFile(name, f.data);
  };
  const remove = async (name: string) => {
    if (!(await confirm({ name: "file-remove", title: `Take ${name} out of the project's files?`, body: "Tasks of this project no longer see it. The record keeps that it was there.", yes: "Take it away", danger: true }))) return;
    if (await act(() => api("POST", `/api/projects/${projectId}/files/remove`, { name }), null)) await again();
  };
  const onDrop = (e: DragEvent) => { e.preventDefault(); setOver(false); void add(filesIn(e.dataTransfer)); };
  return (<>
    {folder ? <FolderFiles projectId={projectId} path={folder} q={inFolder} /> : null}
    <section id="pp-files" aria-labelledby="pp-files-title" onDragOver={(e) => { e.preventDefault(); setOver(true); }} onDragLeave={() => setOver(false)} onDrop={onDrop}
      className={cn("flex min-w-0 flex-col gap-3 rounded-2xl border bg-card p-5", over && "ring-2 ring-ring")}>
      <div className="flex flex-wrap items-center gap-3">
        <h2 id="pp-files-title" className="font-display text-lg font-bold tracking-tight">{folder ? "More files" : "Files"}</h2>
        <span className="font-mono text-xs text-muted-foreground wb-num">{files.length}</span>
        <span className="grow" />
        <input ref={input} id="pp-files-input" type="file" multiple hidden onChange={(e) => { const l = Array.from(e.target.files ?? []); e.target.value = ""; void add(l); }} />
        <Button id="pp-files-add" variant="outline" size="sm" className="wb-press rounded-full" aria-busy={busy || undefined} onClick={() => input.current?.click()}><Upload />Add files</Button>
      </div>
      <p className="text-xs text-muted-foreground">{folder ? `Files kept outside the folder that every task can read, such as a Word brief or an Excel list, and what tasks hand over. Up to ${size(most)} a file; drop files here to add them.`
        : `Files every task of this project can read, and what its tasks deliver, such as a report. Agents reach them with Workroom's own tools; they are not in any work copy and are never committed. Up to ${size(most)} a file; drop files here to add them.`}</p>
      {q.isPending ? <p className="text-xs text-muted-foreground" aria-busy>…</p>
        : q.error ? <p className="text-xs text-destructive">{(q.error as Error).message}</p>
        : !files.length ? <EmptyState icon={<Paperclip className="size-5" />} title="No file yet" body="Add a brief, a spreadsheet or notes for this project's tasks to read. What a task delivers shows here too." />
        : (
          <ul className="flex flex-col">{files.map((f) => (
            <li key={f.name} data-file={f.name} className="flex min-w-0 items-center gap-3 rounded-xl px-3 py-2 hover:bg-muted">
              <FileText className="size-4 flex-none text-muted-foreground" />
              <span className="min-w-0 flex-1">
                <span className="block truncate text-sm font-medium">{f.name}</span>
                <span className="block truncate text-xs text-muted-foreground">
                  {size(f.bytes)}{" · "}
                  {f.by === "task" ? <button type="button" className="pp-file-task link hover:underline" onClick={() => go(`task-${f.task_id}`)}>{`from ${f.task_title || `task ${f.task_id}`}`}</button> : "added by you"}
                </span>
              </span>
              <span className="w-8 flex-none text-right font-mono text-[11px] text-muted-foreground wb-num">{ago(f.ts)}</span>
              <Button type="button" variant="ghost" size="icon" className="pp-file-download size-8 rounded-full" aria-label={`Download ${f.name}`} title="Download" onClick={() => void download(f.name)}><Download /></Button>
              <Button type="button" variant="ghost" size="icon" className="pp-file-remove size-8 rounded-full text-destructive" aria-label={`Take ${f.name} away`} title="Take it away" onClick={() => void remove(f.name)}><Trash2 /></Button>
            </li>
          ))}</ul>
        )}
      {confirmDialog}
    </section>
  </>);
}
