// Folders shared with a task or a project, read-only (engine/shares.rs). An agent asks for one with ask_for_folder; the
// ask waits as a card in Needs you and in the task's conversation, where the person picks the folder and allows it for
// the task or for every task of the project, or says no. Allowed, the agent sees it at /opt/ref/NAME from its next
// turn, which starts by itself. The person can share a folder unasked from the task's details or the project's settings.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { FolderOpen } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { FolderPick } from "@/components/app/folder-pick";
import { cn } from "@/lib/utils";
import { taskIn } from "../lib/attempts";
import { sharesNow } from "../lib/move";
import { LaterMenu } from "./Later";
import { act, api } from "../lib/api";
import { CHAT_WORDS, isChatProject, placeName } from "../lib/chats";
import { useHere } from "../lib/here";
import { queryClient } from "../lib/query";
import { useLiveReread } from "../lib/soon";
import { toast } from "../lib/toast";
import { Markdown } from "../lib/Markdown";
import { writtenOut } from "../lib/unseen";
import { CardButton, Fold, FromTask, MD_IN_CARD, WaitCard } from "./WaitCard";

export const shareAsksOf = sharesNow;

const again = () => {
  void queryClient.invalidateQueries({ queryKey: ["shares"] });
};

// The folder to share: typed, picked from the person's projects, or found by looking.
function FolderField({ id, value, set, st, skip }: { id: string; value: string; set: (v: string) => void; st: any; skip?: number }) {
  const [browsing, setBrowsing] = useState(false);
  const here = useHere();
  // The open organization's: a folder of another one's project is not offered.
  const projects: any[] = (here?.projects ?? []).filter((x: any) => x.id !== skip);
  const picked = projects.find((p) => p.path === value);
  const nameOf = here?.nameOf ?? ((id: number) => placeName(st, id));
  return (
    <div className="stack">
      <div className="flex min-w-0 items-center gap-2">
        <Input id={`${id}-folder`} className="share-folder h-10 flex-1 border-solid font-mono" aria-label="The folder to share" placeholder="/path/to/folder or ~/folder" value={value}
          spellCheck={false} autoComplete="off" onChange={(e) => set(e.target.value)} />
        {/* Over the page, not in the card: the list of folders is long and scrolls. */}
        <Popover open={browsing} onOpenChange={setBrowsing}>
          <PopoverTrigger render={<Button variant="outline" className="share-browse wb-press h-10 rounded-full px-3.5" type="button" />}>Browse…</PopoverTrigger>
          <PopoverContent align="end" className="w-[min(26rem,calc(100vw-1.5rem))]" aria-label="Pick a folder">
            <FolderPick id={`${id}-pick`} words="Share this folder" onCancel={() => setBrowsing(false)} use={(p) => { set(p); setBrowsing(false); }} />
          </PopoverContent>
        </Popover>
      </div>
      {projects.length ? (
        <Select value={picked ? String(picked.id) : ""} onValueChange={(v: string | null) => { const p = projects.find((x) => String(x.id) === v); if (p) set(p.path); }}>
          <SelectTrigger className="share-project max-w-full border-solid data-[size=default]:h-10" aria-label="One of your projects"><SelectValue placeholder="Or pick one of your projects">{picked ? nameOf(picked.id) : "Or pick one of your projects"}</SelectValue></SelectTrigger>
          <SelectContent>{projects.map((x) => <SelectItem key={x.id} value={String(x.id)}>{nameOf(x.id)}</SelectItem>)}</SelectContent>
        </Select>
      ) : null}
    </div>
  );
}

export function ShareAskCard({ s, st, here = false }: { s: any; st: any; here?: boolean }) {
  const [folder, setFolder] = useState<string>(s.offered ?? "");
  const [busy, setBusy] = useState(false);
  const [why, setWhy] = useState("");
  const chat = isChatProject(st, s.project_id);
  // Asked by an agent of a team chat: the team can have it with one answer, and the agent goes on in the team chat.
  const team = !!s.room;
  const asker = taskIn(st, s.task_id);
  const allow = async (scope: "task" | "project" | "team") => {
    setBusy(true); setWhy("");
    try {
      const r: any = await (team ? api("POST", `/api/rooms/${s.room}/shares/${s.id}/allow`, { folder, all: scope === "team" }) : api("POST", `/api/shares/${s.id}/allow`, { folder, for: scope }));
      const not = r.left_out?.length ? ` Not shared with ${r.left_out.join("; ")}.` : "";
      toast((r.told === true ? `Shared at ${r.at}, read-only. The agent goes on with it now.` : `Shared at ${r.at}, read-only.${typeof r.told === "string" ? ` The agent was not told: ${r.told}` : ""}`) + not);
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
    <WaitCard className={cn("share-ask", here && "mt-2 max-w-3xl")} data-share={s.id} data-task={s.task_id} tone="amber" icon={FolderOpen} kind={here ? "The agent asks to read a folder" : "Asks to read a folder"}
      project={team ? "Team chat" : chat ? CHAT_WORDS : s.project_name} ts={s.ts} title={s.what} from={here ? null : <FromTask className="share-open" id={s.task_id} title={s.from_title} />}
      actions={<>
        {team ? <CardButton main className="share-allow-team" disabled={busy || !folder.trim()} onClick={() => void allow("team")}>Allow for the whole team</CardButton> : null}
        <CardButton main={!team} className="share-allow-task" disabled={busy || !folder.trim()} onClick={() => void allow("task")}>{team ? "Only for this agent" : chat ? "Allow for this chat" : "Allow for this task"}</CardButton>
        {chat ? null : <CardButton className="share-allow-project" disabled={busy || !folder.trim()} onClick={() => void allow("project")}>Allow for the whole project</CardButton>}
        <CardButton quiet className="share-decline" disabled={busy} onClick={() => void decline()}>Not now</CardButton>
      </>} later={here || !asker ? null : <LaterMenu task={asker} />}>
      {s.why ? <Fold><Markdown answered className={MD_IN_CARD} text={s.why} /></Fold> : null}
      {s.guess ? <div className="text-xs text-muted-foreground wrap-anywhere">{`It thinks it is at ${writtenOut(s.guess, true)}.`}</div> : null}
      <FolderField id={`share-${s.id}`} value={folder} set={(v) => { setFolder(v); setWhy(""); }} st={st} skip={s.project_id} />
      <div className="text-pretty text-xs text-muted-foreground">The agent sees everything in the folder, read-only, at /opt/ref/… from its next turn, and cannot change anything in it. Its sign-ins and private folders such as ~/.ssh are never shared.</div>
      {why ? <div className="text-xs text-destructive wrap-anywhere" role="alert">{why}</div> : null}
    </WaitCard>
  );
}

export function ShareAskCards({ st, taskId }: { st: any; taskId?: number }) {
  // On the task's own page also while it is put aside.
  const list = taskId === undefined ? shareAsksOf(st) : (st?.shares ?? []).filter((s: any) => s.task_id === taskId);
  return <>{list.map((s: any) => <ShareAskCard key={`s${s.id}`} s={s} st={st} here={taskId !== undefined} />)}</>;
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
          {/* The project its team chat is about: shown to all of the team, and changed there. */}
          {s.by === "room" ? null : <button className="share-remove" type="button" onClick={() => void remove(s)}>Stop sharing</button>}
        </div>
      )) : <div className="dim small">{q.isPending ? "…" : taskId ? "None yet. Its agent can ask for one, or share one here." : "No folders are shared with every task of this project."}</div>}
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
