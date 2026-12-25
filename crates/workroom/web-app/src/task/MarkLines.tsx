// The changed lines of a task where they can be replied to: lines are marked with the mouse, by a press on their number, or
// with the arrow keys, and always whole.
/* eslint-disable react-hooks/exhaustive-deps */
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useKeyWords } from "../lib/keys";
import { newMark, type InFile, type Lines, type Mark } from "../lib/marks";
import { DiffRows, rowsOf, type DiffFile, type Row } from "./Diff";
import type { Found } from "./marking";
import { useSelected } from "./marking";
import { ReplyTo } from "./ReplyTo";
import { showPlace } from "./showPlace";
import { toast } from "../lib/toast";

/** The first and the last of the rows picked, by their place in the list, as they were picked: `to` may be above. */
type Pick = { from: number; to: number };

/** The lines from one row to another, of the file the first of them is in. */
function linesIn(rows: Row[], { from, to }: Pick): number[] {
  const file = rows[from]?.file, out: number[] = [];
  for (let i = Math.min(from, to); i <= Math.max(from, to); i++) if (rows[i]?.line && rows[i].file === file) out.push(i);
  return out;
}
const span = (all: (number | null)[]): [number, number] | undefined => {
  const n = all.filter((x): x is number => x !== null);
  return n.length ? [n[0], n[n.length - 1]] : undefined;
};
function markOfLines(rows: Row[], at: number[], commit: string): Mark {
  const f = rows[at[0]].file, all = at.map((i) => rows[i]);
  // Lines that do not follow one another in the file are not shown as if they did.
  const words = at.map((i, n) => `${n && i !== at[n - 1] + 1 ? "…\n" : ""}${rows[i].code}`).join("\n");
  const place: Lines = { kind: "lines", path: f.path, ...(f.of ? { project: f.of.id, of: f.of.name } : {}), commit };
  const old = span(all.map((r) => r.a)), now = span(all.map((r) => r.b));
  return newMark({ ...place, ...(old ? { old } : {}), ...(now ? { new: now } : {}) }, words);
}
/** The row a mark begins at: by its number and its words, else by its words alone, as lines move. */
function rowOf(rows: Row[], id: string, m: Mark, at: Lines): number {
  const first = m.words.split("\n")[0].trimEnd();
  const same = (r: Row) => r.line && r.file.id === id && r.code.trimEnd() === first;
  const there = rows.findIndex((r) => same(r) && (r.a !== null && r.a === at.old?.[0] || r.b !== null && r.b === at.new?.[0]));
  return there >= 0 ? there : first.slice(1).trim() ? rows.findIndex(same) : -1;
}
export const fileIdOf = (at: InFile) => (at.project ? `${at.project}:${at.path}` : at.path);

/** `replies`: a message can be sent, so lines can be marked. `toLines`: the lines of a mark to bring into view, once. */
export function MarkLines({ task, files, file, commitOf, replies, toLines, onWent }: {
  task: number; files: DiffFile[]; file: string | null; commitOf: (f: DiffFile) => string; replies: boolean; toLines: Mark | null; onWent: () => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  const rows = useMemo(() => rowsOf(files, file), [files, file]);
  const [pick, setPick] = useState<Pick | null>(null);
  useEffect(() => setPick(null), [rows]);
  const selected = useSelected(box, replies, (range) => {
    const at = [...box.current!.querySelectorAll<HTMLElement>("[data-line]")].filter((r) => {
      const code = document.createRange(); code.selectNodeContents(r);
      // Not a line whose edge the marking only touches.
      return range.compareBoundaryPoints(Range.END_TO_START, code) < 0 && range.compareBoundaryPoints(Range.START_TO_END, code) > 0;
    }).map((r) => Number(r.dataset.line));
    return at.length ? { from: at[0], to: at[at.length - 1] } : null;
  });
  useEffect(() => { if (selected) setPick(null); }, [selected]);
  // One thing is marked at a time: words marked elsewhere on the page take the place of lines picked here.
  useEffect(() => {
    const other = () => { if (!getSelection()?.isCollapsed) setPick(null); };
    document.addEventListener("selectionchange", other);
    return () => document.removeEventListener("selectionchange", other);
  }, []);
  const line = (i: number) => box.current?.querySelector<HTMLElement>(`[data-line="${i}"]`);
  const shade = (at: number[]) => {
    for (const i of at) { const el = line(i); el?.classList.add("picked"); el?.setAttribute("aria-selected", "true"); }
    return () => { for (const i of at) { const el = line(i); el?.classList.remove("picked"); el?.setAttribute("aria-selected", "false"); } };
  };
  useLayoutEffect(() => (pick ? shade(linesIn(rows, pick)) : undefined), [pick, rows]);
  const now = selected ?? pick;
  const found = useMemo<Found | null>(() => {
    const at = now ? linesIn(rows, now) : [], commit = at.length ? commitOf(rows[at[0]].file) : "";
    if (!commit) return null;
    return {
      mark: markOfLines(rows, at, commit),
      at: () => {
        const a = line(at[0])?.getBoundingClientRect(), b = line(at[at.length - 1])?.getBoundingClientRect();
        return a && b ? new DOMRect(a.left + 84, a.top, 120, b.bottom - a.top) : undefined;
      },
      show: () => shade(at),
      clear: () => { setPick(null); getSelection()?.removeAllRanges(); },
    };
  }, [now?.from, now?.to, rows]);
  const open = useRef<(() => void) | null>(null);

  // The arrow keys go from line to line, and with Shift take the next one along.
  const move = (by: 1 | -1, further: boolean, end = false) => {
    const all = rows.flatMap((r, i) => (r.line && (!further || !pick || r.file === rows[pick.from].file) ? [i] : []));
    if (!all.length) return;
    const top = box.current!.getBoundingClientRect().top;
    const next = end ? all[by > 0 ? all.length - 1 : 0]
      : pick ? (by > 0 ? all.find((i) => i > pick.to) : all.filter((i) => i < pick.to).at(-1)) ?? pick.to
      : all.find((i) => line(i)!.getBoundingClientRect().top >= top - 1) ?? all[0];
    getSelection()?.removeAllRanges();
    setPick({ from: further && pick ? pick.from : next, to: next });
    line(next)?.scrollIntoView({ block: "nearest" });
  };
  const keyed = (e: React.KeyboardEvent) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const step = { ArrowDown: 1, ArrowUp: -1, End: 1, Home: -1 }[e.key] as 1 | -1 | undefined;
    if (step) move(step, e.shiftKey, e.key === "End" || e.key === "Home");
    else if (e.key === "Enter" && found) open.current?.();
    else if (e.key === "Escape" && pick) { setPick(null); e.stopPropagation(); }
    else return;
    e.preventDefault();
  };
  // A press on a line's number marks it; with Shift, all from the one before.
  const pressed = (e: React.MouseEvent) => {
    const at = (e.target as Element).closest(".ln")?.parentElement?.dataset.line;
    if (at === undefined) { if (getSelection()?.isCollapsed) setPick(null); return; }
    const i = Number(at);
    getSelection()?.removeAllRanges();
    setPick(e.shiftKey && pick && rows[pick.from].file === rows[i].file ? { from: pick.from, to: i } : { from: i, to: i });
  };

  // The place of a mark: as soon as its file is the one drawn. Where the lines are gone, the file alone shows.
  useEffect(() => {
    if (toLines?.at.kind !== "lines" || file !== fileIdOf(toLines.at)) return;
    const el = line(rowOf(rows, file, toLines, toLines.at));
    if (el) showPlace(el, toLines.words.replace(/\n…(?=\n)/g, ""), box.current!);
    else toast("These lines are not in the change any more. This is the file as it is now.");
    onWent();
  }, [toLines, file, rows]);

  const keys = useKeyWords("mark");
  if (!replies) return <DiffRows rows={rows} id="diff" lines box={box} />;
  return (
    <>
      <DiffRows rows={rows} id="diff" lines box={box} tabIndex={0} role="listbox" aria-multiselectable="true"
        aria-label={`The lines of the change. Up and Down go from line to line, Shift takes more of them along, ${keys ? `Enter or ${keys}` : "Enter"} replies to them.`}
        aria-activedescendant={pick ? `diff-line-${pick.to}` : undefined} onKeyDown={keyed} onClick={pressed} />
      <ReplyTo task={task} found={found} root={box} open={open} />
    </>
  );
}
