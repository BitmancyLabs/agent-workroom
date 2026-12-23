// A place in a conversation, brought into view and shown for a moment: the message it is in gets a tint, and the words
// that were looked for are marked where the browser can mark words without changing the page (CSS highlights).

/** How long it stays marked; page.css fades the tint over the same time. */
export const SHOWN_MS = 3000;
const MARK = "found-words";

/** Where `words` stand first in what `el` shows, in any letter case, also across bold or a link. Null where the message
 *  is written otherwise than it shows (Markdown's own signs between the words). */
function rangeOf(el: HTMLElement, words: string): Range | null {
  const q = words.trim().toLowerCase();
  const nodes: Text[] = [];
  const walk = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
  while (walk.nextNode()) nodes.push(walk.currentNode as Text);
  const at = q ? nodes.map((n) => n.data).join("").toLowerCase().indexOf(q) : -1;
  if (at < 0) return null;
  const range = document.createRange();
  let before = 0, begun = false;
  for (const n of nodes) {
    const end = before + n.data.length;
    if (!begun && at < end) { range.setStart(n, at - before); begun = true; }
    if (begun && at + q.length <= end) { range.setEnd(n, at + q.length - before); return range; }
    before = end;
  }
  return null;
}

/** Opens what is folded around `node`: a note stands in a group that folds, a long one's rest under "Details". */
function unfold(node: Node) {
  for (let p = node.parentElement; p; p = p.parentElement) if (p instanceof HTMLDetailsElement) p.open = true;
}

/** What scrolls `el`: the conversation, or on a small screen the page it is in. */
function scrollerOf(el: HTMLElement): HTMLElement | null {
  for (let p = el.parentElement; p; p = p.parentElement) {
    if (p.scrollHeight > p.clientHeight + 1 && /auto|scroll/.test(getComputedStyle(p).overflowY)) return p;
  }
  return null;
}

let over: (() => void) | undefined;

export function showPlace(el: HTMLElement, words: string) {
  over?.();
  const range = rangeOf(el, words);
  unfold(el);
  if (range) unfold(range.startContainer);
  // A long message is higher than the window: it is the words that come to the middle, not the message.
  const box = scrollerOf(el);
  if (box) {
    const r = (range ?? el).getBoundingClientRect(), b = box.getBoundingClientRect();
    box.scrollTop += r.top - b.top - (range ? (box.clientHeight - r.height) / 2 : 24);
  }
  // Read out by a screen reader, and where the arrow keys scroll from.
  el.tabIndex = -1;
  el.focus({ preventScroll: true });
  el.classList.add("found-place");
  if (range && "highlights" in CSS) CSS.highlights.set(MARK, new Highlight(range));
  const timer = setTimeout(() => over?.(), SHOWN_MS);
  over = () => {
    clearTimeout(timer);
    el.classList.remove("found-place");
    if ("highlights" in CSS) CSS.highlights.delete(MARK);
    over = undefined;
  };
}
