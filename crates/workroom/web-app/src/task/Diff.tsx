// A change's patch, taken apart into its files, and those drawn with their line numbers.
import type { ReactNode } from "react";

// `binary`: git has no lines to count for it (a picture, a Word document, a workbook): no +0 −0 is shown.
// `of`: the other project it is in, of a task that changes several; `id` tells its files from those of the same name there.
export type DiffFile = { id: string; path: string; of?: Other; add: number; del: number; lines: string[]; binary?: boolean };
export type Other = { id: number; name: string };
/** The change in numbers: files, and lines added and taken out. */
export type Size = { files: number; add: number; del: number };
export const filesWord = (n: number) => `${n} file${n === 1 ? "" : "s"}`;

/** A file's name as a person reads it: with its project's before it, where that is not the task's own. */
export const shownPath = (f: Pick<DiffFile, "path" | "of">) => (f.of ? `${f.of.name}: ${f.path}` : f.path);

/** The other projects of a task that changes several, each with its own diff, as `GET /api/tasks/N/diff` gives them. */
type Part = { project_id: number; project: string; into: string; kept?: boolean; head: string; patch: string; cut?: boolean; uncommitted?: number; files: { status: string; path: string }[]; after_finish?: string; after_group?: string };
type Work = { patch?: string; cut?: boolean; files?: unknown[]; also?: Part[] } | null | undefined;
export const partsOf = (diff: Work): Part[] => diff?.also ?? [];
/** Every file of the task's change, those of its own project first. */
export const filesOfWork = (diff: Work): DiffFile[] =>
  [...parsePatch(diff?.patch), ...partsOf(diff).flatMap((p) => parsePatch(p.patch, { id: p.project_id, name: p.project }))];
/** How many files it changes in all, also where a patch is cut for length. */
export const countOfWork = (diff: Work): number => [diff, ...partsOf(diff)].reduce((n, d) => n + (d?.files?.length ?? 0), 0);

export function parsePatch(patch?: string, of?: Other): DiffFile[] {
  const files: DiffFile[] = [];
  let f: DiffFile | null = null;
  for (const line of (patch ?? "").split("\n")) {
    const m = /^diff --git a\/(.*) b\/(.*)$/.exec(line);
    if (m) { f = { id: of ? `${of.id}:${m[2]}` : m[2], path: m[2], of, add: 0, del: 0, lines: [] }; files.push(f); continue; }
    if (!f) continue;
    f.lines.push(line);
    if (line.startsWith("Binary files ")) f.binary = true;
    else if (line.startsWith("+") && !line.startsWith("+++")) f.add++;
    else if (line.startsWith("-") && !line.startsWith("---")) f.del++;
  }
  return files;
}

// One file's diff with its line numbers, old and new; or every file, one after another.
// `file`: the `id` of the one to show. `elementId`: the drawn element's own, where a page shows several.
export function Diff({ files, file, elementId = "diff" }: { files: DiffFile[]; file: string | null; elementId?: string }) {
  if (!files.length) return <div id={elementId} className="diff numbered"><div className="dim nolines">No change on the task's branch yet.</div></div>;
  const rows: ReactNode[] = [];
  const row = (cls: string, a: ReactNode, b: ReactNode, code: string) => <div key={rows.length} className={cls || undefined}><span className="ln">{a}</span><span className="ln">{b}</span><span className="code">{code}</span></div>;
  for (const f of file ? files.filter((x) => x.id === file) : files) {
    if (!file) rows.push(row("file", null, null, shownPath(f)));
    let o = 0, n = 0;
    for (const line of f.lines) {
      const hunk = /^@@ -(\d+)(?:,\d+)? \+(\d+)/.exec(line);
      if (hunk) { o = Number(hunk[1]); n = Number(hunk[2]); rows.push(row("hunk", null, null, line)); continue; }
      if (/^(index |--- |\+\+\+ |new file|deleted file|similarity|rename |old mode|new mode|Binary)/.test(line)) continue;
      if (line.startsWith("+")) rows.push(row("add", null, n++, line));
      else if (line.startsWith("-")) rows.push(row("del", o++, null, line));
      else if (line.startsWith("\\")) rows.push(row("dim", null, null, line));
      else if (line !== "" || o) rows.push(row("", o++, n++, line));
    }
  }
  return <div id={elementId} className="diff numbered">{rows}</div>;
}
