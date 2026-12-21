// What changed between two versions of a document's paragraphs or a spreadsheet's rows, for the previews in Review &
// finish: a person who keeps everyday files reads what the agent added, took out or changed, not a diff of the file.

export type Line = { text: string; was: "same" | "add" | "del" };

/** The lines of `after` in order, with those of `before` that are gone put where they were: a longest common
 *  subsequence, so a paragraph added in the middle marks only that paragraph. Past a few million comparisons (two
 *  documents of thousands of paragraphs) it marks by whether each line is in the other version at all. */
export function lineDiff(before: string[], after: string[]): Line[] {
  const n = before.length, m = after.length;
  if (n * m > 4_000_000) {
    const had = new Set(before), has = new Set(after);
    return [...after.map((text): Line => ({ text, was: had.has(text) ? "same" : "add" })),
      ...before.filter((t) => !has.has(t)).map((text): Line => ({ text, was: "del" }))];
  }
  const w = m + 1;
  const len = new Uint32Array((n + 1) * w);
  for (let i = n - 1; i >= 0; i--) {
    for (let j = m - 1; j >= 0; j--) {
      len[i * w + j] = before[i] === after[j] ? len[(i + 1) * w + j + 1] + 1 : Math.max(len[(i + 1) * w + j], len[i * w + j + 1]);
    }
  }
  const out: Line[] = [];
  let i = 0, j = 0;
  while (i < n && j < m) {
    if (before[i] === after[j]) { out.push({ text: after[j], was: "same" }); i++; j++; }
    else if (len[(i + 1) * w + j] >= len[i * w + j + 1]) out.push({ text: before[i++], was: "del" });
    else out.push({ text: after[j++], was: "add" });
  }
  while (i < n) out.push({ text: before[i++], was: "del" });
  while (j < m) out.push({ text: after[j++], was: "add" });
  return out;
}

export type Cell = { text: string; was?: string };
/** A row as shown: its cells, its number in the new version (none for a row taken out), and how it changed. */
export type Row = { cells: Cell[]; n?: number; was: "same" | "add" | "del" | "changed" };

/** A sheet's rows against the same sheet before: rows that match stay plain; where rows were taken out and others put
 *  in their place, they are paired in order as changed rows, each cell that differs saying what it was; the rest are
 *  added or taken out. With no `before` (a new sheet) nothing is marked. */
export function rowDiff(before: string[][] | null, after: string[][]): Row[] {
  const plain = (r: string[]) => r.map((text) => ({ text }));
  if (!before) return after.map((r, i) => ({ cells: plain(r), n: i + 1, was: "same" }));
  const lines = lineDiff(before.map((r) => JSON.stringify(r)), after.map((r) => JSON.stringify(r)));
  const out: Row[] = [];
  let n = 0;
  for (let k = 0; k < lines.length;) {
    if (lines[k].was === "same") { out.push({ cells: plain(JSON.parse(lines[k].text)), n: ++n, was: "same" }); k++; continue; }
    const gone: string[][] = [], put: string[][] = [];
    for (; k < lines.length && lines[k].was !== "same"; k++) (lines[k].was === "del" ? gone : put).push(JSON.parse(lines[k].text));
    const paired = Math.min(gone.length, put.length);
    for (let p = 0; p < paired; p++) {
      const a = gone[p], b = put[p];
      const cells = Array.from({ length: Math.max(a.length, b.length) }, (_, c): Cell =>
        (a[c] ?? "") === (b[c] ?? "") ? { text: b[c] ?? "" } : { text: b[c] ?? "", was: a[c] ?? "" });
      out.push({ cells, n: ++n, was: "changed" });
    }
    for (const r of put.slice(paired)) out.push({ cells: plain(r), n: ++n, was: "add" });
    for (const r of gone.slice(paired)) out.push({ cells: plain(r), was: "del" });
  }
  return out;
}

/** A spreadsheet's column letters: 1 is A, 27 is AA. */
export function columnName(n: number): string {
  let s = "";
  for (; n > 0; n = Math.floor((n - 1) / 26)) s = String.fromCharCode(65 + ((n - 1) % 26)) + s;
  return s;
}
