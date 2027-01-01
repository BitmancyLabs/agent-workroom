// A change's patch, taken apart into its files, and those drawn with their line numbers.
import { useMemo, type HTMLAttributes, type ReactNode, type Ref } from "react";
import { WRITTEN_OUT, writtenOut } from "../lib/unseen";

// `binary`: git has no lines to count for it (a picture, a Word document, a workbook): no +0 −0 is shown.
// `of`: the other project it is in, of a task that changes several; `id` tells its files from those of the same name there.
export type DiffFile = { id: string; path: string; of?: Other; add: number; del: number; lines: string[]; binary?: boolean };
export type Other = { id: number; name: string };
/** The change in numbers: files, and lines added and taken out. */
export type Size = { files: number; add: number; del: number };
export const filesWord = (n: number) => `${n} file${n === 1 ? "" : "s"}`;

/** A file's name as a person reads it: with its project's before it, where that is not the task's own. */
export const shownPath = (f: Pick<DiffFile, "path" | "of">) => (f.of ? `${f.of.name}: ${writtenOut(f.path, true)}` : writtenOut(f.path, true));

/** The other projects of a task that changes several, each with its own diff, as `GET /api/tasks/N/diff` gives them. */
type Part = { project_id: number; project: string; into: string; kept?: boolean; head: string; patch: string; cut?: boolean; uncommitted?: number; files: { status: string; path: string }[]; after_finish?: string; after_group?: string };
type Work = { patch?: string; cut?: boolean; files?: unknown[]; also?: Part[] } | null | undefined;
export const partsOf = (diff: Work): Part[] => diff?.also ?? [];
/** Every file of the task's change, those of its own project first. */
export const filesOfWork = (diff: Work): DiffFile[] =>
  [...parsePatch(diff?.patch), ...partsOf(diff).flatMap((p) => parsePatch(p.patch, { id: p.project_id, name: p.project }))];
/** How many files it changes in all, also where a patch is cut for length. */
export const countOfWork = (diff: Work): number => [diff, ...partsOf(diff)].reduce((n, d) => n + (d?.files?.length ?? 0), 0);

// A name with letters that git does not print as they are stands in quotation marks: `"b/caf\303\251.txt"`.
const SIGNS: Record<string, number> = { a: 7, b: 8, t: 9, n: 10, v: 11, f: 12, r: 13 };
function unquoted(name: string): string {
  const bytes: number[] = [];
  for (const [part] of name.matchAll(/\\[0-7]{3}|\\.|[^\\]+/gu)) {
    if (part[0] !== "\\") bytes.push(...new TextEncoder().encode(part));
    else bytes.push(part.length === 4 ? parseInt(part.slice(1), 8) : SIGNS[part[1]] ?? part.charCodeAt(1));
  }
  return new TextDecoder().decode(new Uint8Array(bytes));
}
/** The file a patch's heading names, or none where the line is no heading. Both names in it are the same one: Workroom asks
 *  for no renames. */
function named(line: string): string | null {
  if (!line.startsWith("diff --git ")) return null;
  const both = line.slice(11), half = both.slice((both.length + 1) / 2);
  return half.startsWith('"') ? unquoted(half.slice(3, -1)) : half.slice(2);
}

export function parsePatch(patch?: string, of?: Other): DiffFile[] {
  const files: DiffFile[] = [];
  let f: DiffFile | null = null, inside = false;
  for (const line of (patch ?? "").split("\n")) {
    const path = named(line);
    if (path !== null) { f = { id: of ? `${of.id}:${path}` : path, path, of, add: 0, del: 0, lines: [] }; files.push(f); inside = false; continue; }
    if (!f) continue;
    f.lines.push(line);
    // Before the first lines of the file stands what git says of it: `--- a/x` is a line of the file only after that.
    if (line.startsWith("@@ ")) inside = true;
    else if (!inside) f.binary ||= line.startsWith("Binary files ") || undefined;
    else if (line.startsWith("+")) f.add++;
    else if (line.startsWith("-")) f.del++;
  }
  // The end of the patch's last line is no line of its own.
  if (f?.lines.at(-1) === "") f.lines.pop();
  return files;
}

/** One row of a drawn change: the line's number before (`a`) and after (`b`) the change, and its text with its sign.
 *  `line`: it is a line of the file, not a heading or git's own note. */
export type Row = { cls: string; a: number | null; b: number | null; code: string; line: boolean; file: DiffFile };
/** The rows of one file, or of every file, one after another. `file`: the `id` of the one to show. */
export function rowsOf(files: DiffFile[], file: string | null): Row[] {
  const rows: Row[] = [];
  for (const f of file ? files.filter((x) => x.id === file) : files) {
    const row = (cls: string, a: number | null, b: number | null, code: string) => rows.push({ cls, a, b, code, file: f, line: a !== null || b !== null });
    if (!file) row("file", null, null, shownPath(f));
    let o = 0, n = 0;
    for (const line of f.lines) {
      const hunk = /^@@ -(\d+)(?:,\d+)? \+(\d+)/.exec(line);
      if (hunk) { o = Number(hunk[1]); n = Number(hunk[2]); row("hunk", null, null, line); continue; }
      if (!o && !n && /^(index |--- |\+\+\+ |new file|deleted file|similarity|rename |old mode|new mode|Binary)/.test(line)) continue;
      if (line.startsWith("+")) row("add", null, n++, line);
      else if (line.startsWith("-")) row("del", o++, null, line);
      else if (line.startsWith("\\")) row("dim", null, null, line);
      else if (line !== "" || o) row("", o++, n++, line);
    }
  }
  return rows;
}

// A change with its line numbers, old and new. `id`: the drawn element's own, where a page shows several. `lines`: its
// lines can be marked (MarkLines.tsx), so each has an address, `data-line`, its place in `rows`.
export function DiffRows({ rows, id, lines = false, box, ...rest }: { rows: Row[]; id: string; lines?: boolean; box?: Ref<HTMLDivElement> } & HTMLAttributes<HTMLDivElement>) {
  const drawn = useMemo(() => {
    // A line may end as another system ends its lines: that is no sign within it.
    const shown = rows.map((r) => { const line = r.code.replace(/\r$/, ""); return [writtenOut(line), line]; });
    const hidden = shown.some(([out, line]) => out !== line);
    return [hidden ? <div key="says" className="dim nolines" role="presentation" data-written-out>{WRITTEN_OUT}</div> : null, ...rows.map((r, i) => (
    <div key={i} className={r.cls || undefined} {...(!lines ? {} : r.line ? { "data-line": i, id: `${id}-line-${i}`, role: "option", "aria-selected": false } : { role: "presentation" })}>
      <span className="ln">{r.a}</span><span className="ln">{r.b}</span><span className="code">{shown[i][0]}</span></div>
    ))];
  }, [rows, id, lines]);
  return <div id={id} ref={box} className={`diff numbered${lines ? " lines" : ""}`} {...rest}>{drawn}</div>;
}

/** One file's change, or every file's (`rowsOf`). */
export function Diff({ files, file, elementId = "diff" }: { files: DiffFile[]; file: string | null; elementId?: string }) {
  const rows = useMemo(() => rowsOf(files, file), [files, file]);
  if (!files.length) return <NoChange id={elementId} />;
  return <DiffRows rows={rows} id={elementId} />;
}
export const NoChange = ({ id = "diff" }: { id?: string }) => <div id={id} className="diff numbered"><div className="dim nolines">No change on the task's branch yet.</div></div>;
