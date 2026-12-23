// Two versions of one file: the person and an agent, or two tasks, both changed it. The one dialog that asks which to
// keep, wherever that comes up (Finish, and a line of the conversation), and the lines that offer it and a version that
// was not kept. Which files, and in whose words, is the server's to say (engine/versions.rs).
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useCallback, useRef, useState, type ReactNode } from "react";
import { AlertDialog, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle } from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { Said } from "@/components/app/said";
import { act, api } from "../lib/api";
import { saveFile } from "../lib/download";
import { toast } from "../lib/toast";
import { lineOf } from "../lib/words";
import type { Block } from "./conversation";

export type Pick = "mine" | "agent" | "both";
type Side = { who: string; removed: boolean; changes: string[] | null };
/** `went`: where the text of the file is, when one side took it apart. `came`: new files that came when it was removed,
 *  where it has no text to look for. */
type Version = { file: string; says: string; you: boolean; theirs: Side; ours: Side; second: string | null; went: string[] | null; came: string[] };
/** `under_way`: the choice is for the task's own copy, before a Finish. `agent`: its agent can be asked to make one file,
 *  or to bring a change over. `look`: it can be asked to look where the change to a removed file belongs. */
export type Versions = { versions: Version[]; under_way: boolean; agent: boolean; look: boolean };
/** What the person has the task's agent do instead of choosing. */
export type Agent = "agent" | "look";

// The choices for one file. Where one side removed it there is no second version to keep beside it.
function picksOf(v: Version): [Pick, string][] {
  if (v.second === null) {
    const says = (s: Side) => (s.removed ? "Leave it removed" : "Keep the changed one");
    return [["mine", says(v.theirs)], ["agent", says(v.ours)]];
  }
  return [["mine", v.theirs.who], ["agent", v.ours.who], ["both", "Both"]];
}
// What is chosen at first loses nothing: both, or the version that is still there.
const firstPick = (v: Version): Pick => (v.second !== null ? "both" : v.theirs.removed ? "agent" : "mine");

function Changes({ v }: { v: Version }) {
  const sides = [v.theirs, v.ours].filter((s) => s.changes?.length);
  if (!sides.length) return null;
  return (
    <details className="text-xs text-muted-foreground">
      <summary className="cursor-pointer">What changed in each</summary>
      {sides.map((s) => (
        <div key={s.who} className="mt-1.5">
          <div className="font-medium">{s.who}</div>
          <ul className="list-disc pl-4 break-words">{s.changes!.map((c, i) => <li key={i}>{c}</li>)}</ul>
        </div>
      ))}
    </details>
  );
}

// Files by name, as a person has them in a folder: chapter 2 before chapter 10.
const listed = (files: string[]) => {
  const names = [...files].sort((a, b) => a.localeCompare(b, undefined, { numeric: true }));
  return names.length < 2 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
};

// What a choice about a file that one side removed or took apart means for the other side's change.
function What({ v, pick }: { v: Version; pick: Pick }) {
  const removed = v.theirs.removed || v.ours.removed;
  if (!removed) return v.went ? <Note>{`Part of its text is in ${listed(v.went)} now.`}</Note> : null;
  const kept = !(pick === "mine" ? v.theirs : v.ours).removed;
  return <>
    {v.came.length ? <Note>{`New since then: ${listed(v.came)}. Workroom can't look into this file to see whether it is in one of them.`}</Note> : null}
    <Note>{!kept ? `${v.went ? `Its text is now in ${listed(v.went)}, without this change.` : "The change is then in no file."} It can still be had from the conversation.`
      : v.went ? `Its text is then there twice: here, and in ${listed(v.went)}.` : "The file is then back, with the change in it."}</Note>
  </>;
}
const Note = ({ children }: { children: ReactNode }) => <span className="text-xs text-muted-foreground break-words">{children}</span>;

function wordsOf(ask: Versions): [string, string] {
  const one = ask.versions.length === 1 ? "this file" : "these files";
  if (ask.versions.every((v) => v.second === null && v.went)) {
    return [`One side took ${one} apart, and the other changed ${one === "this file" ? "it" : "them"}`, "The agent can bring the change over to where the text is now. Or choose what to do with it."];
  }
  if (ask.versions.every((v) => v.second === null)) {
    return [`One version of ${one} was removed, and the other changed`, "Choose which to keep. The other can still be had from the conversation."];
  }
  if (ask.versions.every((v) => v.you)) {
    return [`You and the agent both changed ${one}`, "Choose which version to keep. Both keeps yours where it is and saves the agent's beside it."];
  }
  return [`There are two versions of ${one}`, "Choose which to keep. Both keeps the one from the project where it is and saves this task's beside it."];
}

// What its agent can do about them, on the button that has it do that.
function agentWords(ask: Versions): [Agent, string] | null {
  if (ask.agent) return ["agent", ask.versions.every((v) => v.went) ? "Let the agent bring the change over" : "Let the agent combine them"];
  return ask.look ? ["look", "Let the agent look where it belongs"] : null;
}

/** `[dialog, choose]`: render the dialog; `choose(ask)` gives the choice for each file, what its agent is to do about
 *  them, or null for not now. */
export function useChooseVersions(): [ReactNode, (ask: Versions) => Promise<Record<string, Pick> | Agent | null>] {
  const [ask, setAsk] = useState<Versions | null>(null);
  const [picks, setPicks] = useState<Record<string, Pick>>({});
  const done = useRef<(p: Record<string, Pick> | Agent | null) => void>(() => undefined);
  const choose = useCallback((a: Versions) => new Promise<Record<string, Pick> | Agent | null>((r) => {
    done.current = r; setPicks(Object.fromEntries(a.versions.map((v) => [v.file, firstPick(v)]))); setAsk(a);
  }), []);
  const end = (p: Record<string, Pick> | Agent | null) => { setAsk(null); done.current(p); };
  const agent = ask && agentWords(ask);
  const [title, body] = ask ? wordsOf(ask) : ["", ""];
  const dialog = (
    <AlertDialog open={ask !== null} onOpenChange={(open: boolean) => { if (!open && ask) end(null); }}>
      <AlertDialogContent id="choose-versions" className="max-h-[85dvh] grid-cols-[minmax(0,1fr)] overflow-y-auto data-[size=default]:sm:max-w-lg">
        <AlertDialogHeader>
          <AlertDialogTitle>{title}</AlertDialogTitle>
          <AlertDialogDescription>{body}</AlertDialogDescription>
        </AlertDialogHeader>
        {ask?.versions.map((v) => (
          <div key={v.file} className="flex min-w-0 flex-col gap-1.5" data-file={v.file}>
            <span className="min-w-0 break-words font-medium">{v.file}</span>
            {v.you ? null : <span className="text-sm text-muted-foreground break-words">{v.says}.</span>}
            <div role="group" aria-label={`Which version of ${v.file} to keep`} className="flex flex-wrap gap-1">
              {picksOf(v).map(([k, label]) => (
                <Button key={k} size="sm" variant={picks[v.file] === k ? "default" : "outline"} data-pick={k} aria-pressed={picks[v.file] === k}
                  className="h-auto min-h-8 max-w-full whitespace-normal text-left" onClick={() => setPicks((p) => ({ ...p, [v.file]: k }))}>{label}</Button>
              ))}
            </div>
            {picks[v.file] === "both" && v.second ? <span className="text-xs text-muted-foreground break-words">{`Saved beside it as ${v.second}`}</span> : null}
            <What v={v} pick={picks[v.file]} />
            <Changes v={v} />
          </div>
        ))}
        <AlertDialogFooter className="sm:flex-wrap">
          <Button variant="outline" onClick={() => end(null)}>Not yet</Button>
          {agent ? <Button variant="outline" data-ask-agent={agent[0]} onClick={() => end(agent[0])}>{agent[1]}</Button> : null}
          <Button onClick={() => end(picks)}>{ask?.under_way ? "Keep my choice" : "Keep the work"}</Button>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
  return [dialog, choose];
}

/** Has the task's agent, or the one called `name`, make one of the two versions, or bring a change over: it takes a turn,
 *  and the person finishes after it. */
export async function letAgentCombine(task: number, name?: string | null, look = false) {
  const who = name || "The agent";
  const v: any = await act(() => api("POST", `/api/tasks/${task}/update`, look ? { look } : {}), null);
  if (v) toast(v.task?.state === "working" ? `${who} is ${look ? "looking where the change belongs" : "bringing the two together"}. Finish again when it is done.`
    : lineOf(v.task) || v.task?.starts_after_restart ? `${who} ${look ? "looks where the change belongs" : "brings the two together"} when its turn comes. Finish again when it is done.`
    : "The task has the newest version now. You can finish it.");
}

/** Settles the files the task waits for as the person chose. True when done. */
export async function keepChoice(task: number, choices: Record<string, Pick>): Promise<boolean> {
  return !!(await act(() => api("POST", `/api/tasks/${task}/versions`, { choices }), "Kept as you chose."));
}

// The line that asks which version to keep, with a button that opens the choice until it is made.
export function AskVersions({ b }: { b: Block & { t: "askVersions" } }) {
  const [busy, setBusy] = useState(false);
  const [dialog, choose] = useChooseVersions();
  const go = async () => {
    setBusy(true);
    const ask = await act(() => api<Versions>("GET", `/api/tasks/${b.task}/versions`), null);
    setBusy(false);
    if (!ask) return;
    if (!ask.versions.length) { toast("This was settled already."); return; }
    const picks = await choose(ask);
    if (picks === "agent" || picks === "look") await letAgentCombine(b.task, null, picks === "look");
    else if (picks) await keepChoice(b.task, picks);
  };
  return <div className="event warn ask-versions" data-kind="note">
    <Said text={b.text} max={600} />
    {b.done ? null : <div><button type="button" className="link choose-version" disabled={busy} onClick={() => void go()}>Choose which version to keep</button></div>}
    {dialog}
  </div>;
}

// The line that says what became of two versions, with each that can still be had. It stays that way after Finish.
export function GetVersions({ b }: { b: Block & { t: "versions" } }) {
  const get = async (n: number) => {
    const f = await act(() => api<{ name: string; data: string }>("GET", `/api/tasks/${b.task}/version?note=${b.note}&n=${n}`), null);
    if (f) saveFile(f.name, f.data);
  };
  return <div className="event got-versions" data-kind="note">
    <Said text={b.text} max={600} />
    {b.get.length ? <div className="flex flex-wrap gap-x-4">{b.get.map((g, n) => (
      <button key={n} type="button" className="link get-version" title={`Saves it on this device as ${g.name}`} onClick={() => void get(n)}>{g.says}</button>
    ))}</div> : null}
  </div>;
}
