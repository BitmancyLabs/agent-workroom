// A table's cells that can be replied to, one or a block of them, as a spreadsheet marks them: a press or a drag with the
// mouse, a tap and then the handle at its corner by touch, the arrow keys with Shift. A table says which it is
// (`data-grid`, its sheet's name), a row its number (`data-r`) and a cell its column (`data-c`), all from 1.
/* eslint-disable react-hooks/exhaustive-deps */
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { cellWords, newMark, type Cells, type InFile, type Mark, type Span } from "../lib/marks";
import { toast } from "../lib/toast";
import type { Found } from "./marking";
import type { Marking } from "./MarkWords";
import { ReplyTo } from "./ReplyTo";

/** A table: its sheet's name where it is one of a workbook, and its rows as the file has them now. */
export type Grid = { sheet?: string; rows: string[][] };
type Spot = [row: number, column: number];
/** The first cell and the last as they were picked: `to` may be above or to the left. */
type Pick = { grid: number; from: Spot; to: Spot };

type Block = { rows: Span; columns: Span };

const widest = (g: Grid) => Math.max(1, ...g.rows.map((r) => r.length));
function blockOf({ from, to }: Pick): Block {
  return { rows: [Math.min(from[0], to[0]), Math.max(from[0], to[0])], columns: [Math.min(from[1], to[1]), Math.max(from[1], to[1])] };
}
/** A cell on one line. One that holds a | itself has it behind a \, and its own \ doubled, so that the two are told apart. */
function wordsOfCell(text = ""): string {
  const words = text.replace(/\s+/g, " ").trim();
  return (words.includes("|") ? words.replace(/[\\|]/g, "\\$&") : words) || "(empty)";
}
/** The cells as a small table of text: a line for each row, and | between two cells. */
function wordsOfCells(g: Grid, { rows, columns }: Block): string {
  return g.rows.slice(rows[0] - 1, rows[1]).map((r) =>
    Array.from({ length: columns[1] - columns[0] + 1 }, (_, i) => wordsOfCell(r[columns[0] - 1 + i])).join(" | ")).join("\n");
}
const markOfCells = (g: Grid, block: Block, file: InFile): Mark =>
  newMark({ kind: "cells", ...file, ...(g.sheet === undefined ? {} : { sheet: g.sheet }), ...block }, wordsOfCells(g, block));

export function MarkCells({ marks, grids, children }: { marks: Marking; grids: Grid[]; children: ReactNode }) {
  const root = useRef<HTMLDivElement>(null), open = useRef<(() => void) | null>(null);
  const { file, replies, to, onWent } = marks;
  const [pick, setPick] = useState<Pick | null>(null);
  const tables = () => [...(root.current?.querySelectorAll<HTMLTableElement>("table[data-grid]") ?? [])];
  const cell = (grid: number, [r, c]: Spot) => tables()[grid]?.querySelector<HTMLElement>(`tr[data-r="${r}"] > [data-c="${c}"]`) ?? null;
  /** The cell of the file that `el` is in; none for a number, a letter, or a row that was taken out. */
  const spotOf = (el: Element | null | undefined): { grid: number; at: Spot } | null => {
    const td = el?.closest<HTMLElement>("[data-c]"), row = td?.closest<HTMLElement>("tr[data-r]"), grid = tables().indexOf(td?.closest("table") as HTMLTableElement);
    return td && row && grid >= 0 ? { grid, at: [Number(row.dataset.r), Number(td.dataset.c)] } : null;
  };

  const shade = (p: Pick) => {
    const { rows, columns } = blockOf(p), table = tables()[p.grid], on: HTMLElement[] = [];
    for (const row of table?.querySelectorAll<HTMLElement>("tr[data-r]") ?? []) {
      const r = Number(row.dataset.r);
      if (r >= rows[0] && r <= rows[1]) for (const td of row.querySelectorAll<HTMLElement>("[data-c]")) if (Number(td.dataset.c) >= columns[0] && Number(td.dataset.c) <= columns[1]) on.push(td);
    }
    for (const td of on) { td.classList.add("picked"); td.setAttribute("aria-selected", "true"); }
    // A screen reader follows the cell that was reached last.
    const last = cell(p.grid, p.to);
    if (last) { last.id = "picked-cell"; table.setAttribute("aria-activedescendant", last.id); }
    return () => {
      for (const td of on) { td.classList.remove("picked"); td.removeAttribute("aria-selected"); }
      last?.removeAttribute("id"); table?.removeAttribute("aria-activedescendant");
    };
  };
  useLayoutEffect(() => (pick ? shade(pick) : undefined), [pick]);
  // One thing is marked at a time: words marked elsewhere on the page take the place of cells picked here.
  useEffect(() => {
    const other = () => { const s = getSelection(); if (s && !s.isCollapsed && !root.current?.contains(s.anchorNode)) setPick(null); };
    document.addEventListener("selectionchange", other);
    return () => document.removeEventListener("selectionchange", other);
  }, []);
  const found = useMemo<Found | null>(() => {
    if (!pick) return null;
    const { rows, columns } = blockOf(pick);
    return {
      mark: markOfCells(grids[pick.grid], { rows, columns }, file),
      at: () => {
        const a = cell(pick.grid, [rows[0], columns[0]])?.getBoundingClientRect(), z = cell(pick.grid, [rows[1], columns[1]])?.getBoundingClientRect();
        return a && z ? new DOMRect(a.left, a.top, z.right - a.left, z.bottom - a.top) : undefined;
      },
      show: () => shade(pick),
      clear: () => { setPick(null); getSelection()?.removeAllRanges(); },
    };
  }, [pick]);

  // -------------------------------------------------------------------------------------------------- mouse and touch
  // While the mouse picks, no button comes under it.
  const [picking, setPicking] = useState(false);
  const dragged = useRef<Pick | null>(null), touched = useRef(false);
  const extend = (from: Pick, el: Element | null | undefined) => {
    const spot = spotOf(el);
    if (spot?.grid === from.grid) setPick((p) => (p && p.grid === from.grid && p.to.join() === spot.at.join() ? p : { ...from, to: spot.at }));
  };
  const pressed = (e: React.PointerEvent) => {
    touched.current = e.pointerType !== "mouse";
    if (touched.current || e.button) return;
    const spot = spotOf(e.target as Element);
    if (!spot) return setPick(null);
    const on = e.shiftKey && pick?.grid === spot.grid ? { ...pick, to: spot.at } : { grid: spot.grid, from: spot.at, to: spot.at };
    if (e.shiftKey) e.preventDefault();
    getSelection()?.removeAllRanges();
    setPick(on);
    dragged.current = on;
    setPicking(true);
  };
  useEffect(() => {
    // Within one cell the mouse marks its text, to copy it; from the next cell on, it takes whole cells.
    const moved = (e: PointerEvent) => {
      const from = dragged.current;
      if (!from) return;
      if (spotOf(e.target as Element)?.at.join() !== from.from.join() || root.current?.classList.contains("picking")) {
        root.current?.classList.add("picking");
        getSelection()?.removeAllRanges();
        extend(from, e.target as Element);
      }
    };
    const off = () => { dragged.current = null; setPicking(false); root.current?.classList.remove("picking"); };
    document.addEventListener("pointermove", moved); document.addEventListener("pointerup", off); document.addEventListener("pointercancel", off);
    return () => { document.removeEventListener("pointermove", moved); document.removeEventListener("pointerup", off); document.removeEventListener("pointercancel", off); };
  }, []);
  // A tap picks one cell, and takes the picking off it again. A finger that moves scrolls.
  const tapped = (e: React.MouseEvent) => {
    if (!touched.current || (e.target as Element).closest(".cell-grip")) return;
    const spot = spotOf(e.target as Element);
    const again = spot && pick && !blockOf(pick).rows.some((r) => r !== spot.at[0]) && !blockOf(pick).columns.some((c) => c !== spot.at[1]) && pick.grid === spot.grid;
    setPick(spot && !again ? { grid: spot.grid, from: spot.at, to: spot.at } : null);
  };
  // The handle stays in the cell it was taken in until it is let go: moved to another one it would be made anew, and lose
  // the finger that holds it.
  const [held, setHeld] = useState<{ cell: HTMLElement; from: Pick } | null>(null);
  const block = pick && blockOf(pick), corner = block && cell(pick.grid, [block.rows[1], block.columns[1]]);
  const pulled = (e: React.PointerEvent) => {
    if (held) extend(held.from, document.elementsFromPoint(e.clientX, e.clientY).find((el) => !el.closest(".cell-grip")));
  };
  const grip = pick && block && corner && (held || touched.current || matchMedia("(pointer: coarse)").matches) ? createPortal(
    <span className="cell-grip" aria-hidden="true" onPointerMove={pulled} onPointerUp={(e) => { pulled(e); setHeld(null); }} onPointerCancel={() => setHeld(null)}
      onPointerDown={(e) => {
        e.stopPropagation(); e.preventDefault();
        e.currentTarget.setPointerCapture(e.pointerId);
        setHeld({ cell: corner, from: { grid: pick.grid, from: [block.rows[0], block.columns[0]], to: [block.rows[1], block.columns[1]] } });
      }} />, held?.cell ?? corner) : null;

  // ---------------------------------------------------------------------------------------------------------- the keys
  const keyed = (e: React.KeyboardEvent) => {
    const table = (e.target as Element).closest("table"), grid = tables().indexOf(table as HTMLTableElement);
    if (grid < 0 || e.ctrlKey || e.metaKey || e.altKey) return;
    const step = ({ ArrowDown: [1, 0], ArrowUp: [-1, 0], ArrowRight: [0, 1], ArrowLeft: [0, -1] } as Record<string, Spot>)[e.key];
    if (step) {
      const on = pick?.grid === grid ? pick : null, g = grids[grid], keep = (n: number, most: number) => Math.max(1, Math.min(most, n));
      const next: Spot = on ? [keep(on.to[0] + step[0], g.rows.length), keep(on.to[1] + step[1], widest(g))] : [1, 1];
      if (!cell(grid, next)) return;
      getSelection()?.removeAllRanges();
      setPick({ grid, from: on && e.shiftKey ? on.from : next, to: next });
      cell(grid, next)!.scrollIntoView({ block: "nearest", inline: "nearest" });
    } else if (e.key === "Enter" && found) open.current?.();
    else if (e.key === "Escape" && pick) { setPick(null); e.stopPropagation(); }
    else return;
    e.preventDefault();
  };
  // Copied as a spreadsheet does, with a tab between two cells.
  const copied = (e: React.ClipboardEvent) => {
    if (!pick || !getSelection()?.isCollapsed) return;
    const { rows, columns } = blockOf(pick);
    e.clipboardData.setData("text/plain", grids[pick.grid].rows.slice(rows[0] - 1, rows[1]).map((r) => Array.from({ length: columns[1] - columns[0] + 1 }, (_, i) => r[columns[0] - 1 + i] ?? "").join("\t")).join("\n"));
    e.preventDefault();
  };

  // The place of a mark: the cells it named, and a word where they say something else by now.
  useEffect(() => {
    if (to?.at.kind !== "cells") return;
    const at: Cells = to.at, grid = grids.findIndex((g) => g.sheet === at.sheet), g = grids[grid];
    const from: Spot = [at.rows[0], at.columns[0]], last: Spot = g && [Math.min(at.rows[1], g.rows.length), Math.min(at.columns[1], widest(g))], el = g && cell(grid, from);
    if (!el) toast(`${cellWords(at)} is not in the file any more. This is the file as it is now.`);
    else {
      setPick({ grid, from, to: last });
      el.scrollIntoView({ block: "center", inline: "center" });
      tables()[grid].focus({ preventScroll: true });
      if (newMark(at, wordsOfCells(g, at)).words !== to.words) toast("These cells have changed since you marked them. This is the file as it is now.");
    }
    onWent();
  }, [to]);

  if (!replies) return <div ref={root}>{children}</div>;
  return (
    <>
      <div ref={root} className="markable" onPointerDown={pressed} onClick={tapped} onKeyDown={keyed} onCopy={copied}>{children}</div>
      {grip}
      <ReplyTo task={marks.task} found={picking ? null : found} root={root} open={open} />
    </>
  );
}
