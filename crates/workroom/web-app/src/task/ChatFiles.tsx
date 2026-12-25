// The files a chat's agents made, for a person who works with documents and not with code: open one here, save it on the
// device they sit at, or put files into a project that is a plain folder (engine/chat_files.rs). A team chat shows them in
// a window of its own; a quick chat in its Files tab (Review.tsx), which uses the same window for putting them away.
import { useState } from "react";
import { ChevronLeft, Download, FileText, FolderInput } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { logAction } from "@/components/workbench/log";
import { Field, FormDialog, Refusal, Segmented } from "@/components/app/form";
import { act, api } from "../lib/api";
import { Choose } from "../lib/Choose";
import { saveFile, size } from "../lib/download";
import { useAppState } from "../lib/appState";
import { orgName, projectsIn } from "../lib/here";
import { useOrgs } from "../lib/org";
import { queryClient } from "../lib/query";
import { toast } from "../lib/toast";
import { filePlace, inProject, FilePreview, type Whose } from "./Preview";

export type ChatFile = { path: string; bytes: number };

/** Save one file, whole and as it was at the commit `at` that is on the page, on the device the page is open on. */
export async function saveWhole(of: Whose, path: string, at: string) {
  logAction("chat.file_save", {});
  const f = await act(() => api("GET", `${filePlace(of)}/whole?path=${encodeURIComponent(path)}&at=${at}${inProject(of)}`), null);
  if (f) saveFile(path.split("/").pop()!, f.data);
}

/** The files of a team chat: a list, one opened from it, and the way into a project (`about` is the one the team chat is
 *  about, offered first). `file` is the one that is open. */
export function ChatFiles({ of, org, about, files, more, at, file, setFile, onClose }: {
  of: Whose; org: string; about?: number; files: ChatFile[]; more: number; at: string; file: string | null; setFile: (path: string | null) => void; onClose: () => void;
}) {
  const [putting, setPutting] = useState(false);
  if (putting) return <PutInProject of={of} org={org} about={about} at={at} files={file ? [file] : files.map((f) => f.path)} onClose={() => setPutting(false)} />;
  return (
    <Dialog open onOpenChange={(o) => { if (!o) onClose(); }}>
      <DialogContent id="chat-files" className="kit flex max-h-[calc(100dvh-2rem)] flex-col gap-4 rounded-2xl p-5 sm:max-w-3xl [&_h2]:m-0 [&_p]:m-0">
        <DialogHeader className="pr-8">
          <DialogTitle className="min-w-0 break-words font-display text-xl font-bold tracking-tight">{file ?? "Files of this team chat"}</DialogTitle>
          <DialogDescription>{file ? "As the team left it last." : "What the agents made here, as they left it last. Save one on this device, or put them into a project’s folder."}</DialogDescription>
        </DialogHeader>
        {file ? (
          <div className="min-h-0 flex-1 overflow-y-auto rounded-xl border"><div className="legacy"><FilePreview of={of} path={file} head={at} /></div></div>
        ) : files.length ? (
          <ul id="chat-files-list" className="m-0 flex min-h-0 list-none flex-col overflow-y-auto p-0">{files.map((f) => (
            <li key={f.path} data-chat-file={f.path} className="flex min-w-0 items-center gap-1 rounded-xl hover:bg-muted">
              <button type="button" onClick={() => setFile(f.path)} className="flex min-h-11 min-w-0 flex-1 items-center gap-3 rounded-xl px-3 py-2 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
                <FileText className="size-4 flex-none text-muted-foreground" aria-hidden />
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-sm font-medium" title={f.path}>{f.path}</span>
                  <span className="block text-xs text-muted-foreground">{size(f.bytes)}</span>
                </span>
              </button>
              <Button type="button" variant="ghost" size="icon" className="chat-file-save mr-1 size-9 flex-none rounded-full" aria-label={`Save ${f.path}`} title="Save" onClick={() => void saveWhole(of, f.path, at)}><Download /></Button>
            </li>
          ))}</ul>
        ) : <p className="text-sm text-muted-foreground">No file yet. When an agent writes one, it is here.</p>}
        {more && !file ? <p className="text-xs text-muted-foreground">{`and ${more} more.`}</p> : null}
        <div className="flex flex-wrap items-center justify-end gap-2">
          {file ? <Button id="chat-files-back" type="button" variant="ghost" className="mr-auto h-10 rounded-full px-3" onClick={() => setFile(null)}><ChevronLeft />All files</Button> : null}
          {file ? <Button id="chat-file-save" type="button" variant="outline" className="h-10 rounded-full px-4" onClick={() => void saveWhole(of, file, at)}><Download />Save</Button> : null}
          {files.length ? <Button id="chat-files-put" type="button" className="wb-press h-10 rounded-full px-4" onClick={() => setPutting(true)}><FolderInput />Put in a project…</Button> : null}
        </div>
      </DialogContent>
    </Dialog>
  );
}

// Files that say how a folder or an agent works, not work of their own (`.gitignore`, `.config/…`, `AGENTS.md`): not
// picked unless the person does, since each later agent of the project would go by them.
const isHidden = (path: string) => path.split("/").some((part) => part.startsWith(".") || /^(agents?|claude|gemini|hermes|qwen|crush|soul|warp)(\.\w+)?\.md$/i.test(part));
// How many the server puts at once (AT_ONCE in chat_files.rs).
const AT_ONCE = 200;

type Did = { put: string[]; commit: string | null; taken: string[] };

/** Put files into a project's folder: which ones, which project of the organization the chat is in (any, for a quick
 *  chat: ""), and what to do about files of the same name that are there already. They go in as they were when this
 *  opened. Afterwards it says where they are, and can take them out again. */
export function PutInProject({ of, org, about, at, files: now, onClose }: { of: Whose; org: string; about?: number; at: string; files: string[]; onClose: () => void }) {
  const state: any = useAppState();
  const orgs = useOrgs().data?.orgs ?? [];
  const mine = orgs.find((o) => o.id === org);
  // An agent may go on meanwhile: what is offered and what is put stay what the person saw.
  const [{ files, head }] = useState({ files: now, head: at });
  const folders = (org ? projectsIn(state, org) : state?.projects ?? []).filter((p: any) => p.history && !p.archived_ts);
  const orgOf = (p: any) => { const o = orgs.find((x) => x.id === (p.org || "default")); return o ? orgName(o) : ""; };
  const [picked, setPicked] = useState<string[]>(files.length === 1 ? files : files.filter((f) => !isHidden(f)).slice(0, AT_ONCE));
  const [chosen, setChosen] = useState("");
  const [taken, setTaken] = useState<string[]>([]);
  const [there, setThere] = useState<"beside" | "replace">("beside");
  const [did, setDid] = useState<Did | null>(null);
  const [busy, setBusy] = useState(false);
  const [why, setWhy] = useState("");
  // The one the team chat is about comes first, where it is a plain folder.
  const project = folders.find((p: any) => String(p.id) === chosen) ?? folders.find((p: any) => p.id === about) ?? folders[0];
  // Another choice of files or folder: what was asked about the last one says nothing of it.
  const asAnew = () => { setTaken([]); setWhy(""); };
  const again = () => queryClient.invalidateQueries({ queryKey: ["folder-files", project?.id] });
  const put = async () => {
    if (busy || !project) return;
    if (!picked.length) { setWhy("Pick a file first."); return; }
    if (picked.length > AT_ONCE) { setWhy(`At most ${AT_ONCE} files at once: ${picked.length} are picked.`); return; }
    setBusy(true); setWhy("");
    logAction("chat.files_put", { project: project.id, files: picked.length });
    try {
      const got: Did = await api("POST", `/api/projects/${project.id}/folder-files`, { ...of, head, files: picked, ...(taken.length ? { there, asked: taken } : {}) });
      if (got.taken.length) setTaken(got.taken); else { setDid(got); void again(); }
    } catch (e) { setWhy((e as Error).message); }
    setBusy(false);
  };
  const undo = async () => {
    if (busy || !project || !did) return;
    setBusy(true); setWhy("");
    try {
      await api("POST", `/api/projects/${project.id}/folder-files/undo`, { commit: did.commit });
      toast(`${project.name}’s folder is as it was before.`); void again(); onClose();
    } catch (e) { setWhy((e as Error).message); }
    setBusy(false);
  };
  if (did) {
    return (
      <FormDialog id="put-done" submitId="put-close" open onOpenChange={(o) => { if (!o) onClose(); }} busy={busy} busyText="Done" cancel={null}
        onSubmit={onClose} submit="Done"
        title={did.put.length ? `In ${project?.name}’s folder now` : "Nothing to put there"}
        description={did.put.length ? "Every new task of the project starts with them." : `${project?.name}’s folder has these files already, just as they are here.`}
        extra={did.commit ? <Button id="put-undo" type="button" variant="ghost" className="mr-auto h-10 rounded-full px-4" aria-busy={busy || undefined} onClick={() => void undo()}>Undo</Button> : undefined}>
        {did.put.length ? <ul className="m-0 flex list-none flex-col gap-1 p-0 text-sm">{did.put.map((f) => <li key={f} className="break-words font-medium">{f}</li>)}</ul> : null}
        <Refusal id="put-why" text={why} />
      </FormDialog>
    );
  }
  return (
    <FormDialog id="put-form" submitId="put-go" open onOpenChange={(o) => { if (!o) onClose(); }} busy={busy} busyText="Putting…"
      onSubmit={() => (project ? void put() : onClose())} title="Put files in a project" submit={!project ? "Close" : taken.length ? (there === "replace" ? "Replace them" : "Keep both") : "Put them there"}
      cancel={project ? "Cancel" : null} description="A copy goes into the project’s own folder on this computer. The chat keeps its files.">
      {!project ? (
        <p id="put-none" className="rounded-xl bg-muted px-3 py-2 text-sm">{`${mine && orgs.length > 1 ? `No project of ${orgName(mine)}` : "No project"} is a plain folder. Add one with the + beside Projects, or save the files on your device instead.`}</p>
      ) : (<>
        <Field label="Project">{() => (
          <Choose id="put-project" name="put-project" label="Project" variant="field" value={String(project.id)} onChange={(v) => { setChosen(v); asAnew(); }}
            options={folders.map((p: any) => [String(p.id), p.name, !org && orgs.length > 1 ? `${orgOf(p)}: ${p.path}` : p.path])} />)}
        </Field>
        {files.length > 1 ? (
          <fieldset className="m-0 grid gap-1 border-0 p-0">
            <legend className="mb-1 flex w-full items-center gap-2 text-sm font-semibold">Files <span className="font-mono text-xs font-normal text-muted-foreground">{picked.length} of {files.length}</span>
              <Button id="put-all" type="button" variant="ghost" size="sm" className="ml-auto h-8 rounded-full px-3 text-xs" onClick={() => { setPicked(picked.length ? [] : files); asAnew(); }}>{picked.length ? "Pick none" : "Pick all"}</Button></legend>
            <div className="grid max-h-60 overflow-y-auto">{files.map((f) => (
              <label key={f} className="flex min-h-10 min-w-0 items-center gap-3 rounded-lg px-2 text-sm hover:bg-muted">
                <input type="checkbox" data-put={f} className="size-4 flex-none accent-primary" checked={picked.includes(f)}
                  onChange={(e) => { const on = e.currentTarget.checked; setPicked((p) => (on ? [...p, f] : p.filter((x) => x !== f))); asAnew(); }} />
                <span className="min-w-0 break-words">{f}</span>
              </label>
            ))}</div>
          </fieldset>
        ) : <p className="break-words text-sm font-medium">{files[0]}</p>}
        {taken.length ? (
          <div id="put-taken" role="alert" className="grid gap-2 rounded-xl bg-wb-s-amber-bg px-3 py-3 text-sm">
            <p>{taken.length === 1 ? `The folder has another ${taken[0]} already.` : `The folder has other files of these names already: ${taken.join(", ")}.`}</p>
            <Segmented name="put-there" label="What to do about them" value={there} onChange={setThere} options={[{ value: "beside", label: "Keep both" }, { value: "replace", label: taken.length === 1 ? "Replace it" : "Replace them" }]} />
            <p className="text-xs text-muted-foreground">{there === "beside" ? "The new one goes beside it, with “from the chat” in its name." : "You can undo this right after."}</p>
          </div>
        ) : null}
      </>)}
      <Refusal id="put-why" text={why} />
    </FormDialog>
  );
}
