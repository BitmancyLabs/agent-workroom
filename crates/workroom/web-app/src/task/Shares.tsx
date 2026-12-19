// Folders shared with a task or a project, read-only (engine/shares.rs). An agent asks for one with ask_for_folder; the
// ask waits as a card in Needs you and in the task's conversation, where the person picks the folder and allows it for
// the task or for every task of the project, or says no. Allowed, the agent sees it at /opt/ref/NAME from its next
// turn, which starts by itself. The person can share a folder unasked from the task's details or the project's settings.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Button } from "@/components/ui/button";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { FolderPick } from "@/components/app/folder-pick";
import { act, api } from "../lib/api";
import { isChatProject } from "../lib/chats";
import { queryClient } from "../lib/query";
import { useLiveReread } from "../lib/soon";
import { ago } from "../lib/time";
import { toast } from "../shell/toast";
import { openTask } from "../shell/Shell";

export const shareAsksOf = (st: any): any[] => st?.shares ?? [];

const again = () => {
  void queryClient.invalidateQueries({ queryKey: ["shares"] });
};

// The folder to share: typed, picked from the person's projects, or found by looking.
function FolderField({ id, value, set, st, skip }: { id: string; value: string; set: (v: string) => void; st: any; skip?: number }) {
  const [browsing, setBrowsing] = useState(false);
  const projects: any[] = (st?.projects ?? []).filter((x: any) => !isChatProject(st, x.id) && x.id !== skip);
  const picked = projects.find((p) => p.path === value);
  return (
    <div className="stack">
      <div className="row">
        <input id={`${id}-folder`} className="share-folder mono grow" aria-label="The folder to share" placeholder="/path/to/folder or ~/folder" value={value}
          spellCheck={false} autoComplete="off" onChange={(e) => set(e.target.value)} />
        <Button size="sm" variant="outline" className="share-browse wb-press h-8 rounded-full px-3" type="button" onClick={() => setBrowsing(!browsing)}>Browse…</Button>
      </div>
      {projects.length ? (
        <Select value={picked ? String(picked.id) : ""} onValueChange={(v: string | null) => { const p = projects.find((x) => String(x.id) === v); if (p) set(p.path); }}>
          <SelectTrigger className="share-project max-w-md" aria-label="One of your projects"><SelectValue placeholder="Or pick one of your projects">{picked?.name ?? "Or pick one of your projects"}</SelectValue></SelectTrigger>
          <SelectContent>{projects.map((x) => <SelectItem key={x.id} value={String(x.id)}>{x.name}</SelectItem>)}</SelectContent>
        </Select>
      ) : null}
      {browsing ? <FolderPick id={`${id}-pick`} words="Share this folder" onCancel={() => setBrowsing(false)} use={(p) => { set(p); setBrowsing(false); }} /> : null}
    </div>
  );
}

export function ShareAskCard({ s, st, here = false }: { s: any; st: any; here?: boolean }) {
  const [folder, setFolder] = useState<string>(s.offered ?? "");
  const [busy, setBusy] = useState(false);
  const [why, setWhy] = useState("");
  const chat = isChatProject(st, s.project_id);
  const from = s.from_title ? `the agent on “${s.from_title}”` : `item ${s.task_id}'s agent`;
  const allow = async (scope: "task" | "project") => {
    setBusy(true); setWhy("");
    try {
      const r: any = await api("POST", `/api/shares/${s.id}/allow`, { folder, for: scope });
      toast(r.told === true ? `Shared at ${r.at}, read-only. The agent goes on with it now.` : `Shared at ${r.at}, read-only.${typeof r.told === "string" ? ` The agent was not told: ${r.told}` : ""}`);
      again();
    } catch (e) { setWhy((e as Error).message); }
    setBusy(false);
  };
  const decline = async () => {
    setBusy(true);
    await act(() => api("POST", `/api/shares/${s.id}/decline`), "Not shared. Tell the agent why in a message if you like.");
    setBusy(false);
  };
  return (
    <div className="need share-ask" data-share={s.id} data-task={s.task_id}>
      <div className="top"><span>{here ? "The agent asks" : `Folder ask #${s.id}`}</span><span className="pill warn tag">asks to read a folder</span><span className="age">{ago(s.ts)}</span></div>
      <h3 className="text-balance">{s.what}</h3>
      {here ? null : <div className="dim small">{`Asked by ${from}${s.project_name ? ` · ${s.project_name}` : ""}`}</div>}
      <p className="msg-text">{s.why}</p>
      {s.guess ? <div className="dim small">{`It thinks it is at ${s.guess}.`}</div> : null}
      <FolderField id={`share-${s.id}`} value={folder} set={(v) => { setFolder(v); setWhy(""); }} st={st} skip={s.project_id} />
      <p className="dim small">The agent sees everything in the folder, read-only, at /opt/ref/… from its next turn, and cannot change anything in it. Its sign-ins and private folders such as ~/.ssh are never shared.</p>
      {why ? <p className="del small" role="alert">{why}</p> : null}
      <div className="row">
        <Button size="sm" className="share-allow-task wb-press h-8 rounded-full px-4" type="button" disabled={busy || !folder.trim()} onClick={() => void allow("task")}>{chat ? "Allow for this chat" : "Allow for this task"}</Button>
        {chat ? null : <Button size="sm" variant="outline" className="share-allow-project wb-press h-8 rounded-full px-4" type="button" disabled={busy || !folder.trim()} onClick={() => void allow("project")}>Allow for the whole project</Button>}
        <Button size="sm" variant="ghost" className="share-decline wb-press h-8 rounded-full px-3" type="button" disabled={busy} onClick={() => void decline()}>Not now</Button>
        {here ? null : <Button size="sm" variant="ghost" className="share-open wb-press h-8 rounded-full px-3" type="button" onClick={() => openTask(s.task_id)}>Open the task</Button>}
      </div>
    </div>
  );
}

export function ShareAskCards({ st, taskId }: { st: any; taskId?: number }) {
  const list = shareAsksOf(st).filter((s) => taskId === undefined || s.task_id === taskId);
  return <>{list.map((s) => <ShareAskCard key={`s${s.id}`} s={s} st={st} here={taskId !== undefined} />)}</>;
}

// The folders shared with a task (its own and its project's) or with a project, each with Stop sharing, and a way to
// share another.
export function SharedFolders({ id, taskId, projectId, st }: { id: string; taskId?: number; projectId?: number; st: any }) {
  const key = ["shares", taskId ? `t${taskId}` : `p${projectId}`];
  const q = useQuery<{ shares: any[] }>({ queryKey: key, queryFn: () => api("GET", taskId ? `/api/tasks/${taskId}/shares` : `/api/projects/${projectId}/shares`) });
  useLiveReread([key], (e) => e.kind === "state" && !!e.data?.share, { ms: 300, mode: "throttle" });
  const [adding, setAdding] = useState(false);
  const [folder, setFolder] = useState("");
  const [why, setWhy] = useState("");
  const list = q.data?.shares ?? [];
  const add = async () => {
    setWhy("");
    try {
      const r: any = await api("POST", "/api/shares", taskId ? { task_id: taskId, folder } : { project_id: projectId, folder });
      toast(`Shared at ${r.at}, read-only, from the next turn.`);
      setFolder(""); setAdding(false); again();
    } catch (e) { setWhy((e as Error).message); }
  };
  const remove = async (s: any) => {
    if (await act(() => api("POST", `/api/shares/${s.id}/remove`), "Not shared any more, from the next turn.")) again();
  };
  return (
    <div id={id} className="shared-folders stack">
      {list.length ? list.map((s) => (
        <div key={s.id} className="row shared-row" data-share={s.id} data-scope={s.scope}>
          <span className="mono grow truncate" title={s.folder}>{s.at}</span>
          <span className="dim small truncate" title={s.folder}>{`${s.what ? `${s.what} · ` : ""}${s.folder}${taskId && s.scope === "project" ? " · every task" : ""}${s.there ? "" : " · gone"}`}</span>
          <button className="share-remove" type="button" onClick={() => void remove(s)}>Stop sharing</button>
        </div>
      )) : <div className="dim small">{q.isPending ? "…" : taskId ? "No folders are shared with this task. Its agent can ask for one, or share one here." : "No folders are shared with every task of this project."}</div>}
      {adding ? (
        <>
          <FolderField id={`${id}-new`} value={folder} set={(v) => { setFolder(v); setWhy(""); }} st={st} skip={projectId} />
          <div className="row"><span className="grow" /><button type="button" onClick={() => setAdding(false)}>Cancel</button>
            <button type="button" className="primary share-add" disabled={!folder.trim()} onClick={() => void add()}>Share read-only</button></div>
        </>
      ) : <div className="row"><button type="button" className="share-new" onClick={() => setAdding(true)}>Share a folder…</button></div>}
      {why ? <p className="del small" role="alert">{why}</p> : null}
    </div>
  );
}
