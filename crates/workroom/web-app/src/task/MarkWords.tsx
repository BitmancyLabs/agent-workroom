// Words of a document as it is drawn (Preview.tsx) that can be replied to: marked with the mouse or a finger, or a
// paragraph at a time with the arrow keys. A piece of it, a paragraph, a heading, a row or a line, says where it stands:
// `data-lines`, its lines in a file of plain text, or `data-p`, which paragraph of a Word document it is. One that the
// change took out has `data-gone`.
import { useEffect, useRef, type ReactNode } from "react";
import { useKeyWords } from "../lib/keys";
import type { InFile, Mark, Passage, Span } from "../lib/marks";
import { toast } from "../lib/toast";
import { foundIn, partIn, useSelected, wordsOf, type Found } from "./marking";
import { ReplyTo } from "./ReplyTo";
import { ADDED, showPlace } from "./showPlace";

/** A file whose places can be replied to: the task the reply goes to, whether it takes one now, and the place of a mark to
 *  bring into view, once. */
export type Marking = { task: number; file: InFile; replies: boolean; to: Mark | null; onWent: () => void };

const PIECE = "[data-lines], [data-p]", GONE = "[data-gone]";
/** The texts of the pieces, in order: of all of them, or of what a range takes in. */
function textsIn(root: HTMLElement, range?: Range): { piece: HTMLElement; text: Text }[] {
  const out: { piece: HTMLElement; text: Text }[] = [];
  const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  while (walk.nextNode()) {
    const text = walk.currentNode as Text, piece = text.parentElement?.closest<HTMLElement>(PIECE);
    if (!piece || !root.contains(piece) || text.parentElement!.closest(ADDED) || range && !range.intersectsNode(text)) continue;
    const { data } = text;
    if (data.slice(range && text === range.startContainer ? range.startOffset : 0, range && text === range.endContainer ? range.endOffset : data.length).trim()) out.push({ piece, text });
  }
  return out;
}
const isHeading = (el: HTMLElement) => /^H\d$/.test(el.nodeName) || el.getAttribute("role") === "heading";
const spanOf = (pieces: HTMLElement[], of: "lines" | "p", part?: Range): Span | undefined => {
  const all = pieces.flatMap((p) => (part && of === "lines" && p.dataset.first ? linesOfCode(p, part) : p.dataset[of] ? p.dataset[of].split("-").map(Number) : []));
  return all.length ? [Math.min(...all), Math.max(...all)] : undefined;
};

/** The lines a range takes in of a piece of code, whose own lines are those of the file. */
function linesOfCode(piece: HTMLElement, part: Range): Span {
  const line = (node: Node, offset: number) => {
    const before = document.createRange();
    before.selectNodeContents(piece); before.setEnd(node, offset);
    return Number(piece.dataset.first) + before.toString().split("\n").length - 1;
  };
  const all = (piece.textContent ?? "").trimEnd().split("\n").length;
  const from = piece.contains(part.startContainer) ? line(part.startContainer, part.startOffset) : 0;
  const to = piece.contains(part.endContainer) ? line(part.endContainer, part.endOffset) : Infinity;
  const first = Math.max(from, Number(piece.dataset.first));
  // Marked to the very end of a line, its line end may be in it.
  const over = to > first && part.toString().endsWith("\n") ? 1 : 0;
  return [first, Math.min(to - over, Number(piece.dataset.first) + all - 1)];
}

function wordsFound(root: HTMLElement, range: Range, file: InFile): Found | null {
  const part = partIn(root, range), texts = part.collapsed ? [] : textsIn(root, part);
  if (!texts.length) return null;
  const outside = (n: Node) => !(n instanceof Element ? n : n.parentElement)?.closest(PIECE);
  const last = texts[texts.length - 1].text;
  if (outside(part.startContainer)) part.setStart(texts[0].text, 0);
  if (outside(part.endContainer)) part.setEnd(last, last.length);
  const all = [...new Set(texts.map((t) => t.piece))], stay = all.filter((p) => !p.matches(GONE));
  // What was taken out can be replied to by itself; among what is there now it is not of the words.
  const gone = !stay.length, pieces = gone ? all : stay;
  const words = wordsOf(part, gone ? ADDED : `${ADDED}, ${GONE}`);
  if (!words.trim()) return null;
  const headings = [...root.querySelectorAll<HTMLElement>(PIECE)].filter((p) => isHeading(p) && !p.matches(GONE));
  const above = isHeading(pieces[0]) ? undefined : headings.filter((h) => h.compareDocumentPosition(pieces[0]) & Node.DOCUMENT_POSITION_FOLLOWING).at(-1);
  const heading = above?.textContent?.replace(/\s+/g, " ").trim(), lines = spanOf(pieces, "lines", part), paragraphs = spanOf(pieces, "p");
  // Cut between two whole characters: half of one is refused by the server, with the message it goes with.
  const at: Passage = { kind: "passage", ...file, ...(heading ? { heading: [...heading].slice(0, 200).join("") } : {}), ...(lines ? { lines } : {}), ...(paragraphs ? { paragraphs } : {}), ...(gone ? { gone } : {}) };
  return foundIn(root, part, at, words);
}

const plain = (words: string) => words.replace(/[\s|]+/g, "").toLowerCase();
/** The piece a mark begins in: where it stood, else the first with its words, as they move. */
function pieceOf(root: HTMLElement, m: Mark, at: Passage): HTMLElement | undefined {
  const first = plain(m.words.split("\n").find((l) => plain(l)) ?? ""), pieces = [...new Set(textsIn(root).map((t) => t.piece))];
  const same = pieces.filter((p) => first && plain(p.textContent ?? "").includes(first));
  const stood = (at.lines ?? at.paragraphs)?.[0] ?? 0;
  return same.find((p) => { const its = spanOf([p], at.lines ? "lines" : "p"); return its && its[0] <= stood && stood <= its[1]; }) ?? same[0];
}

export function MarkWords({ marks, children }: { marks: Marking; children: ReactNode }) {
  const root = useRef<HTMLDivElement>(null), open = useRef<(() => void) | null>(null);
  const { file, replies, to, onWent } = marks;
  const found = useSelected(root, replies, (range) => wordsFound(root.current!, range, file));
  useEffect(() => {
    if (to?.at.kind !== "passage") return;
    const el = pieceOf(root.current!, to, to.at);
    if (el) showPlace(el, to.words, root.current!);
    else toast("These words are not in the file any more. This is the file as it is now.");
    onWent();
  }, [to]); // eslint-disable-line react-hooks/exhaustive-deps

  // The arrow keys mark piece after piece, and with Shift take the next one along. It is the browser's own marking, which
  // a screen reader reads out.
  const move = (by: 1 | -1, further: boolean, end: boolean) => {
    const texts = textsIn(root.current!), pieces = [...new Set(texts.map((t) => t.piece))];
    if (!pieces.length) return;
    const s = getSelection()!, now = s.rangeCount && !s.isCollapsed ? textsIn(root.current!, s.getRangeAt(0)).map((t) => pieces.indexOf(t.piece)) : [];
    const up = now.length > 0 && s.focusNode === s.getRangeAt(0).startContainer && s.focusOffset === s.getRangeAt(0).startOffset;
    const from = up ? now[now.length - 1] : now[0], at = up ? now[0] : now[now.length - 1];
    const top = Math.max(0, root.current!.parentElement!.getBoundingClientRect().top);
    const next = end ? (by > 0 ? pieces.length - 1 : 0)
      : now.length ? Math.max(0, Math.min(pieces.length - 1, at + by))
      : Math.max(0, pieces.findIndex((p) => p.getBoundingClientRect().top >= top - 1));
    const first = further && now.length ? from : next, back = next < first;
    const own = (i: number) => texts.filter((t) => t.piece === pieces[i]).map((t) => t.text);
    const a = own(first), z = own(next), startOf = (t: Text[]) => [t[0], 0] as const, endOf = (t: Text[]) => [t[t.length - 1], t[t.length - 1].length] as const;
    s.setBaseAndExtent(...(back ? endOf(a) : startOf(a)), ...(back ? startOf(z) : endOf(z)));
    pieces[next].scrollIntoView({ block: "nearest" });
  };
  const keyed = (e: React.KeyboardEvent) => {
    if (e.ctrlKey || e.metaKey || e.altKey || (e.target as Element).closest("a, button")) return;
    const step = { ArrowDown: 1, ArrowUp: -1, End: 1, Home: -1 }[e.key] as 1 | -1 | undefined;
    if (step) move(step, e.shiftKey, e.key === "End" || e.key === "Home");
    else if (e.key === "Enter" && found) open.current?.();
    else if (e.key === "Escape" && found) { found.clear(); e.stopPropagation(); }
    else return;
    e.preventDefault();
  };
  const keys = useKeyWords("mark");
  if (!replies) return <div ref={root}>{children}</div>;
  return (
    <>
      <div ref={root} className="markable" tabIndex={0} role="group" onKeyDown={keyed}
        aria-label={`The file. Up and Down mark one paragraph after another, Shift takes more of them along, ${keys ? `Enter or ${keys}` : "Enter"} replies to them.`}>{children}</div>
      <ReplyTo task={marks.task} found={found} root={root} open={open} />
    </>
  );
}
