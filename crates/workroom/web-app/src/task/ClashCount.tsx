// How many of a task's files clash with the newest version of its project now, said before the person presses Update or
// Finish (`engine/clash_count.rs`). It only informs: there is nothing to press here.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { useLiveReread } from "../lib/soon";
import { isClosed } from "../lib/words";
import { filesWord } from "./Diff";

/** `newer`: the project has something this task does not. `count` files clash with it; `files` names the first of them,
 *  and `more` says that not every file could be looked at. */
type Clashes = { newer: boolean; count: number; files: string[]; more: boolean };

const NAMED = 5;
// A plain folder's files change with no word to Workroom, and so does a branch the person commits to: looked at again
// each minute while the page is seen.
const AGAIN_MS = 60_000;

/** What is known of it for the task `v` shows; null while there is nothing to bring together. Read again when the
 *  task's work changes, and when another task is finished or its project changes. */
export function useClashes(v: any): Clashes | null {
  const { task } = v;
  const on = !v.chat && !!task.worktree && task.state !== "new" && !isClosed(task);
  const key = ["clash-count", task.id];
  const q = useQuery<Clashes>({ queryKey: [...key, task.head_sha, task.base_sha], enabled: on, staleTime: 0, placeholderData: keepPreviousData,
    refetchInterval: AGAIN_MS, refetchOnWindowFocus: true, retry: false, queryFn: () => api("GET", `/api/tasks/${task.id}/clashes`) });
  useLiveReread([key], (e) => e.kind === "state" && (e.data?.state === "merged" || e.data?.project === task.project_id), { ms: 1000, mode: "throttle" }, on);
  // Nothing the person asked for: when it can't be read, nothing is said.
  return on && q.data?.newer ? q.data : null;
}

/** "3 files", and "none" when what is newer fits. */
export const clashesInShort = (c: Clashes): string => (c.count ? `${c.more ? "at least " : ""}${filesWord(c.count)}` : c.more ? "not known: too many files" : "none");

/** The files by name, and what comes of it; nothing when none clashes. `several`: the task changes other
 *  projects too, and a file there is named with its project. */
export function ClashingFiles({ id, clashes: c, project, several = false, className }: { id: string; clashes: Clashes | null; project: any; several?: boolean; className?: string }) {
  if (!c?.count) return null;
  const named = c.files.slice(0, NAMED), rest = c.count - named.length;
  return (
    <p id={id} className={`m-0 mt-2 text-pretty wrap-anywhere ${className ?? ""}`}>
      <b>{`${clashesInShort(c)} ${c.count === 1 ? "clashes" : "clash"} with ${several ? "the newest files of its projects" : project.history ? "your folder's newest files" : `the newest ${project.base_branch}`}: `}</b>
      {`${named.join(", ")}${rest > 0 ? ` and ${rest} more` : ""}. `}
      {`Both sides changed ${c.count === 1 ? "it, so it has" : "them, so they have"} to be combined, or one version chosen, before this work goes in.`}
    </p>
  );
}
