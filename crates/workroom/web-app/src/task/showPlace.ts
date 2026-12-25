// A place in a conversation, brought into view and shown for a moment: the message it is in gets a tint, and the words
// that were looked for are marked where the browser can mark words without changing the page (CSS highlights).

/** How long it stays marked; page.css fades the tint over the same time. */
export const SHOWN_MS = 3000;
const MARK = "found-words";
/** What the page adds to a text that is shown, and no reader takes for a part of it. */
export const ADDED = ".ln, [aria-hidden=true]";

/** What stands between words, or between the cells of a table where they are written down (`wordsOf`, marking.ts). */
const BETWEEN = /[\s|]+/g;

/** Where `words` stand first in what `el` shows, or after it in `within`: in any letter case, also across bold or a link,
 *  and across paragraphs, lines and a table's cells, however the words are spaced there. Null where the message is written otherwise than
 *  it shows (Markdown's own signs between the words). */
function rangeOf(el: HTMLElement, words: string, within: HTMLElement): Range | null {
  const q = words.toLowerCase().replace(BETWEEN, "");
  // Every character that shows, but for spaces, and where it stands. What the page adds (a line's number) is none of it.
  let text = "";
  const at: [Text, number][] = [];
  const walk = document.createTreeWalker(within, NodeFilter.SHOW_TEXT);
  walk.currentNode = el;
  while (walk.nextNode()) {
    const n = walk.currentNode as Text;
    if (n.parentElement?.closest(ADDED)) continue;
    for (let i = 0; i < n.data.length; i++) {
      const c = n.data[i].toLowerCase();
      if (c.length === 1 && c.trim() && c !== "|") { text += c; at.push([n, i]); }
    }
  }
  const from = q ? text.indexOf(q) : -1;
  if (from < 0) return null;
  const range = document.createRange(), [last, end] = at[from + q.length - 1];
  range.setStart(...at[from]);
  range.setEnd(last, end + 1);
  return range;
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

/** `within`: what the words may go on in after `el`, where they are more than that shows. */
export function showPlace(el: HTMLElement, words: string, within = el) {
  over?.();
  const range = rangeOf(el, words, within);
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
