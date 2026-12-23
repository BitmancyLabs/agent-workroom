// A change's patch, taken apart into its files, and those drawn with their line numbers.
import type { ReactNode } from "react";

// `binary`: git has no lines to count for it (a picture, a Word document, a workbook): no +0 −0 is shown.
export type DiffFile = { path: string; add: number; del: number; lines: string[]; binary?: boolean };
/** The change in numbers: files, and lines added and taken out. */
export type Size = { files: number; add: number; del: number };
export const filesWord = (n: number) => `${n} file${n === 1 ? "" : "s"}`;

export function parsePatch(patch?: string): DiffFile[] {
  const files: DiffFile[] = [];
  let f: DiffFile | null = null;
  for (const line of (patch ?? "").split("\n")) {
    const m = /^diff --git a\/(.*) b\/(.*)$/.exec(line);
    if (m) { f = { path: m[2], add: 0, del: 0, lines: [] }; files.push(f); continue; }
    if (!f) continue;
    f.lines.push(line);
    if (line.startsWith("Binary files ")) f.binary = true;
    else if (line.startsWith("+") && !line.startsWith("+++")) f.add++;
    else if (line.startsWith("-") && !line.startsWith("---")) f.del++;
  }
  return files;
}

// One file's diff with its line numbers, old and new; or every file, one after another.
export function Diff({ files, file, patch }: { files: DiffFile[]; file: string | null; patch?: string }) {
  if (!patch) return <div id="diff" className="diff numbered"><div className="dim nolines">No change on the task's branch yet.</div></div>;
  const rows: ReactNode[] = [];
  const row = (cls: string, a: ReactNode, b: ReactNode, code: string) => <div key={rows.length} className={cls || undefined}><span className="ln">{a}</span><span className="ln">{b}</span><span className="code">{code}</span></div>;
  for (const f of file ? files.filter((x) => x.path === file) : files) {
    if (!file) rows.push(row("file", null, null, f.path));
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
  return <div id="diff" className="diff numbered">{rows}</div>;
}
