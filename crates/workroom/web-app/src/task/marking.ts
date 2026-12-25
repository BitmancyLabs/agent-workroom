// Marking words with the mouse, a finger or the keyboard: what the browser has marked, read once the hand is off it.
import { useEffect, useRef, useState, type RefObject } from "react";
import { newMark, type Mark, type Place } from "../lib/marks";
import { ADDED } from "./showPlace";

/** What is marked now: the mark it would make, where it stands on the screen, and how it stays visible while its remark is
 *  written (the browser takes its own marking away as the keyboard goes to the box). */
export type Found = { mark: Mark; at: () => DOMRect | undefined; show: () => () => void; clear: () => void };

/** What `read` makes of the words marked in `root`: none while there are none, or while they are still being marked. */
export function useSelected<T>(root: RefObject<HTMLElement | null>, on: boolean, read: (range: Range) => T | null): T | null {
  const [found, setFound] = useState<T | null>(null);
  const now = useRef(read); now.current = read;
  useEffect(() => {
    if (!on) { setFound(null); return; }
    let down = false, timer = 0;
    const look = () => {
      const s = getSelection(), range = s && s.rangeCount && !s.isCollapsed ? s.getRangeAt(0) : null;
      setFound(range && root.current && range.intersectsNode(root.current) ? now.current(range.cloneRange()) : null);
    };
    const soon = (ms: number) => { clearTimeout(timer); timer = window.setTimeout(look, ms); };
    const press = () => { down = true; };
    const off = () => { if (down) { down = false; soon(0); } };
    // A finger moves the ends of what it marked without pressing the page: it is over once they rest.
    const changed = () => { if (!down) soon(getSelection()?.isCollapsed ? 0 : 150); };
    document.addEventListener("pointerdown", press, true);
    document.addEventListener("pointerup", off, true); document.addEventListener("pointercancel", off, true);
    document.addEventListener("selectionchange", changed);
    return () => {
      clearTimeout(timer);
      document.removeEventListener("pointerdown", press, true);
      document.removeEventListener("pointerup", off, true); document.removeEventListener("pointercancel", off, true);
      document.removeEventListener("selectionchange", changed);
    };
  }, [root, on]);
  return found;
}

const BLOCK = "p, li, pre, blockquote, h1, h2, h3, h4, h5, h6, td, th, tr, dt, dd, div";
const CELL = /^T[DH]$/;
/** The words of a range as they are read: a line for each paragraph, list row, row of a table and line of code. What the
 *  page adds to a text is not of it, nor what is in `skip`. */
export function wordsOf(range: Range, skip = ADDED): string {
  const top = range.commonAncestorContainer;
  const walk = document.createTreeWalker(top, NodeFilter.SHOW_ALL);
  let out = "", block: Element | null | undefined;
  for (let node: Node | null = top; node; node = walk.nextNode()) {
    if (!range.intersectsNode(node)) continue;
    if (node.nodeName === "BR") { out = `${out.trimEnd()}\n`; continue; }
    if (node.nodeType !== Node.TEXT_NODE || node.parentElement?.closest(skip)) continue;
    const { data } = node as Text;
    let text = data.slice(node === range.startContainer ? range.startOffset : 0, node === range.endContainer ? range.endOffset : data.length);
    const at = node.parentElement?.closest(BLOCK), code = !!node.parentElement?.closest("pre");
    if (!code) text = text.replace(/\s+/g, " ");
    // Between two blocks stand line ends that nobody sees.
    if (!text || (!code && text === " " && (at !== block || /(^|\n)$/.test(out)))) continue;
    if (block !== undefined && at !== block && !out.endsWith("\n")) {
      const sameRow = at && block && CELL.test(at.nodeName) && CELL.test(block.nodeName) && at.parentNode === block.parentNode;
      out = `${out.trimEnd()}${sameRow ? " | " : "\n"}`;
    }
    block = at;
    out += code || !/(^|\n)$/.test(out) ? text : text.trimStart();
  }
  return out.replace(/^\n+|\s+$/g, "");
}

const MARKED = "marked-words";
/** The part of a range that is in `el`. */
export function partIn(el: HTMLElement, range: Range): Range {
  const part = range.cloneRange(), all = document.createRange();
  all.selectNodeContents(el);
  if (part.compareBoundaryPoints(Range.START_TO_START, all) < 0) part.setStart(all.startContainer, all.startOffset);
  if (part.compareBoundaryPoints(Range.END_TO_END, all) > 0) part.setEnd(all.endContainer, all.endOffset);
  return part;
}
/** Words of `el` as what is marked now. */
export const foundIn = (el: HTMLElement, part: Range, at: Place, words: string): Found => ({
  mark: newMark(at, words),
  at: () => (el.isConnected ? [...part.getClientRects()].filter((r) => r.width).at(-1) : undefined),
  show: () => {
    if (!("highlights" in CSS)) return () => {};
    CSS.highlights.set(MARKED, new Highlight(part));
    return () => { CSS.highlights.delete(MARKED); };
  },
  clear: () => getSelection()?.removeAllRanges(),
});

/** The words marked in an agent's answer; those of the first one, where the marking goes on over the next. */
export function wordsMarked(root: HTMLElement, range: Range): Found | null {
  for (const el of root.querySelectorAll<HTMLElement>("[data-kind=say][data-entry]")) {
    if (!range.intersectsNode(el)) continue;
    const part = partIn(el, range), words = part.collapsed ? "" : wordsOf(part);
    if (words.trim()) return foundIn(el, part, { kind: "answer", entry: Number(el.dataset.entry) }, words);
  }
  return null;
}
