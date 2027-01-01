// What an agent writes, shown the way chat programs show it: Markdown (GitHub's kind: bold, code, lists, tables, task
// lists, strike-through) drawn as React elements, never as HTML put into the page. So nothing an agent writes can run a
// script or style the page, and the page's rules (no inline style, scripts only from Workroom) hold.
//
// - HTML in the text shows as the text it is, not as elements.
// - Only http(s) and mailto links are links, and they open in a new tab with no referrer. Any other address (a file
//   path, javascript:, data:) shows as its words.
// - Pictures are not fetched (the page's rules forbid other sites, and a fetch would tell that site the page is open):
//   a picture shows as a link to it, named by its alt text.
// - A single line break is kept as a break, as the text used to show before it was Markdown. In a file, one that is only
//   there because its lines are kept to a width is not: the sentence goes on (`wrapped`).
// - Where a file is shown that points to files beside it (a project's notes), the place that shows it says what opens
//   such a link (`open`); anywhere else it stays words.
// - A wide code block or table scrolls in its own box, so the conversation never scrolls sideways on a phone.
import { createContext, memo, useContext, useMemo, type ReactNode } from "react";
import ReactMarkdown, { type Components } from "react-markdown";
import remarkBreaks from "remark-breaks";
import remarkGfm from "remark-gfm";
import { splitHead } from "./frontMatter";
import { WRITTEN_OUT, writtenOut } from "./unseen";

type Node = {
  type: string; data?: { hName?: string; hProperties?: Record<string, string> }; value?: string; children?: Node[]; url?: string; title?: string | null; alt?: string | null; lang?: string | null; meta?: string | null;
  align?: (string | null)[]; identifier?: string; label?: string | null; position?: { start: { offset?: number; line?: number }; end: { offset?: number; line?: number } };
};

// HTML in the Markdown becomes plain text, so `<div>` in a sentence shows as written instead of vanishing.
function htmlAsText() {
  const walk = (n: Node) => {
    if (n.type === "html") n.type = "text";
    n.children?.forEach(walk);
  };
  return (tree: Node) => walk(tree);
}

// A file's lines are often kept to a width, by an agent or an editor: such a break falls in the middle of a sentence, and
// shown as one it leaves a word or two alone on a line. It is taken for such a one where the next word would not have
// fitted within NARROWEST characters; a break after a short line was meant ("Monday: closed").
const NARROWEST = 60;
function wrapped() {
  return (tree: Node, file: { value: unknown }) => {
    const lines = String(file.value).split(/\r\n|\n|\r/);
    const goesOn = (line: number) => {
      const next = (lines[line + 1] ?? "").replace(/^[\s>]+/, "").split(/\s/)[0] ?? "";
      return (lines[line] ?? "").trimEnd().length + 1 + next.length > NARROWEST;
    };
    // Where the walk stands: a piece of text that was cut in two around an address no longer knows its own place.
    let line = 0;
    const walk = (n: Node) => {
      line = n.position ? (n.position.start.line ?? 1) - 1 : line;
      if (n.type === "text") n.value = n.value?.replace(/[ \t]*(\r\n|\n|\r)[ \t]*/g, (at) => (goesOn(line++) ? " " : at));
      n.children?.forEach(walk);
      line = n.position?.end.line ? n.position.end.line - 1 : line;
    };
    walk(tree);
  };
}

// Where a file's words can be marked and replied to (task/MarkWords.tsx), each piece of it says which lines of the file it
// stands on. `before`: the lines above the text, of the file's head.
function lined(before: number) {
  const say = (n: Node, from = n) => {
    if (from.position) n.data = { ...n.data, hProperties: { ...n.data?.hProperties, "data-lines": `${(from.position.start.line ?? 1) + before}-${(from.position.end.line ?? 1) + before}` } };
  };
  const walk = (n: Node) => {
    if (/^(paragraph|heading|code|tableRow)$/.test(n.type)) say(n);
    // Of code also the line its first one is on: it has a line of signs above it, or none.
    if (n.type === "code" && n.position) {
      const { start, end } = n.position, fenced = (end.line ?? 1) - (start.line ?? 1) >= (n.value ?? "").split("\n").length;
      n.data!.hProperties!["data-first"] = String((start.line ?? 1) + before + (fenced ? 1 : 0));
    }
    // A short item is drawn without a paragraph in it.
    else if (n.type === "listItem" && n.children?.[0]?.type === "paragraph") say(n, n.children[0]);
    // HTML that stands by itself is drawn as its words, in no paragraph: they get a place of their own.
    n.children = n.children?.map((c) => (c.type === "text" && /^(root|blockquote|listItem)$/.test(n.type) ? { type: "paragraph", position: c.position, data: { hName: "span" }, children: [c] } : c));
    n.children?.forEach(walk);
  };
  return (tree: Node) => walk(tree);
}

// For a card the person answers: Markdown leaves some of what was written out of sight (where a link leads, a note no
// one refers to, words after a code block's language, cells past a table's last column), and a yes is given to all of it.
// So those are put beside the words they belong to, and a character that doesn't show is written out. `opens`: where the
// person can open what a link leads to, its address is not put beside it.
function nothingHidden(opens?: OpenBeside) {
  const text = (value: string): Node => ({ type: "text", value });
  return (tree: Node, file: { value: unknown }) => {
    const source = String(file.value);
    const written = (n: Node) => source.slice(n.position?.start.offset ?? 0, n.position?.end.offset ?? 0);
    const seen = (n: Node): Node[] => {
      if (n.type === "definition" || n.type === "footnoteDefinition") return [{ type: "paragraph", children: [text(written(n))] }];
      if (n.type === "footnoteReference") return [text(written(n))];
      n.children = n.children?.flatMap(seen);
      if (n.type === "link" || n.type === "image") {
        const words = n.type === "image" ? "" : (n.children ?? []).map((c) => c.value ?? "").join("");
        const plain = !n.title && (opens?.(n.url ?? "") || words === n.url || `mailto:${words}` === n.url || `http://${words}` === n.url);
        return plain ? [n] : [n, text(` (${n.url}${n.title ? ` "${n.title}"` : ""})`)];
      }
      if (n.type === "code" && (n.meta || !/^[\w+#.-]{0,12}$/.test(n.lang ?? ""))) return [{ type: "paragraph", children: [text([n.lang, n.meta].filter(Boolean).join(" "))] }, n];
      if (n.type === "table") {
        const widest = Math.max(...(n.children ?? []).map((r) => r.children?.length ?? 0));
        n.align = Array.from({ length: widest }, (_, i) => n.align?.[i] ?? null);
      }
      return [n];
    };
    tree.children = tree.children?.flatMap(seen);
    let hidden = false;
    const out = (text: string) => { const written = writtenOut(text); hidden ||= written !== text; return written; };
    const write = (n: Node) => {
      if (n.value) n.value = out(n.value);
      if (n.alt) n.alt = out(n.alt);
      n.children?.forEach(write);
    };
    write(tree);
    if (hidden) tree.children?.unshift({ type: "paragraph", data: { hProperties: { "data-written-out": "" } }, children: [text(WRITTEN_OUT)] });
  };
}

const OPEN = /^(https?:|mailto:)/i;
const linkable = (href: string | null | undefined) => !!href && OPEN.test(href.trim());

/** What opens a link to a file beside the one shown, or undefined where it leads nowhere here. */
export type OpenBeside = (href: string) => (() => void) | undefined;
const Beside = createContext<OpenBeside | undefined>(undefined);

function Anchor({ href, children }: { href?: string; children?: ReactNode }) {
  const open = useContext(Beside);
  if (linkable(href)) return <a href={href} target="_blank" rel="noopener noreferrer nofollow">{children}</a>;
  const go = href ? open?.(href) : undefined;
  return go ? <button type="button" data-slot="md-beside" className="md-beside" onClick={go}>{children}</button> : <span className="md-nolink">{children}</span>;
}

const parts: Components = {
  a: ({ href, children }) => <Anchor href={href}>{children}</Anchor>,
  img: ({ src, alt }) => {
    const words = alt || "picture";
    return typeof src === "string" && linkable(src)
      ? <a className="md-img" href={src} target="_blank" rel="noopener noreferrer nofollow">{`[${words}]`}</a>
      : <span className="md-img">{`[${words}]`}</span>;
  },
  table: ({ children }) => <div className="md-table"><table>{children}</table></div>,
  pre: ({ children }) => <pre className="md-pre">{children}</pre>,
  input: ({ checked }) => <input type="checkbox" checked={!!checked} disabled readOnly aria-label={checked ? "Done" : "Not done"} />,
};

// Keep every address as written: `parts.a` decides what may be a link.
const keep = (url: string) => url;

const PLUGINS = [remarkGfm, remarkBreaks, htmlAsText];
const ALL_SEEN = [remarkGfm, remarkBreaks, htmlAsText, () => nothingHidden()];
const OF_A_FILE = [remarkGfm, wrapped, remarkBreaks, htmlAsText];

/** `answered`: the text is on a card that waits for the person's answer, so nothing of it may be out of sight.
 *  `file`: it stands in a file, whose lines may be kept to a width. `before`: each piece says its lines in that file, which
 *  has so many above this text. Both `answered` and `file`: a file that is read before a yes. */
export const Markdown = memo(function Markdown({ text, className, id, answered, file, before }: { text: string; className?: string; id?: string; answered?: boolean; file?: boolean; before?: number }) {
  const open = useContext(Beside);
  const ofFile = useMemo(() => (answered ? [...OF_A_FILE, () => nothingHidden(open)] : before === undefined ? OF_A_FILE : [...OF_A_FILE, () => lined(before)]), [before, answered, open]);
  return (
    <div className={`md${className ? ` ${className}` : ""}`} id={id}>
      <ReactMarkdown remarkPlugins={file ? ofFile : answered ? ALL_SEEN : PLUGINS} components={parts} urlTransform={keep}>{text}</ReactMarkdown>
    </div>
  );
});

/** A Markdown file read whole: the names and values it begins with, when it has such a head, as a quiet list, then its
 *  text. `open` is what a link to a file beside it does; `typed` says that it is no file but text typed into a box, whose
 *  every line break shows; `lines`, that each piece says which lines of the file it stands on; `answered`, that the person
 *  reads it before they say yes to it, so nothing of it may be out of sight. */
export function MarkdownFile({ text, className, id, open, typed, lines, answered }: { text: string; className?: string; id?: string; open?: OpenBeside; typed?: boolean; lines?: boolean; answered?: boolean }) {
  const { head, body } = splitHead(text);
  const shown = (words: string) => (answered ? writtenOut(words) : words);
  const hides = answered && head.some((h) => writtenOut(h.join("\n")) !== h.join("\n"));
  const above = lines ? text.slice(0, text.length - body.length).split("\n").length - 1 : undefined;
  return (
    <div id={id} className={className}>
      {head.length ? <dl className="md-head" data-lines={above ? `1-${above}` : undefined}>{head.map(([name, value], i) => <div key={i}>{name ? <dt>{shown(name)}</dt> : null}<dd>{shown(value)}</dd></div>)}</dl> : null}
      {hides ? <p data-written-out="">{WRITTEN_OUT}</p> : null}
      <Beside value={open}><Markdown text={body} file={!typed} before={above} answered={answered} /></Beside>
    </div>
  );
}
