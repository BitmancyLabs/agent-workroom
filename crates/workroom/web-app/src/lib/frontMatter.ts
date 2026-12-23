// The head some Markdown files begin with: `name: value` lines between two lines of three dashes. Markdown itself does
// not know it and would draw it as a rule and one large heading, so it is taken off and shown as what it is: a list of
// names and values. The values are plain words, not Markdown: `src/**/*.ts` is a value too.
export type Head = { head: [name: string, value: string][]; body: string };

const HEAD = /^\uFEFF?---[ \t]*\r?\n([\s\S]*?)\r?\n---[ \t]*(?:\r?\n|$)/;
const NAME = /^["']?[\p{L}_][\p{L}\p{N} ._-]*["']?$/u;
// A value written on the lines below its name: `>` runs them together, `|` keeps them as they are.
const BELOW = /^([>|])[+-]?[1-9]?[+-]?$/;

/** The head and what follows it. Text whose first lines are not such a head comes back whole, as the body. No words are
 *  left out: a line that is no `name: value` of its own (a list, a folded value) stays with the name above it, and a
 *  comment before the first name stands without one. */
export function splitHead(text: string): Head {
  const m = HEAD.exec(text);
  const head: Head["head"] = [];
  let named = false, folds = false;
  for (const raw of m?.[1].split(/\r?\n/) ?? []) {
    const line = raw.trim(), pair = /^\s/.test(raw) ? null : pairIn(line);
    if (pair) {
      const below = BELOW.exec(pair[1]);
      folds = below?.[1] === ">";
      head.push([pair[0], below ? "" : unquoted(pair[1])]);
      named = true;
    } else if (!line) continue;
    else if (named) { const last = head[head.length - 1]; last[1] += `${last[1] ? (folds ? " " : "\n") : ""}${line}`; }
    else if (line.startsWith("#")) head.push(["", line]);
    else return { head: [], body: text };
  }
  return m && named ? { head, body: text.slice(m[0].length) } : { head: [], body: text };
}

function pairIn(line: string): [string, string] | null {
  const at = line.indexOf(":");
  if (at < 1 || !/^\s?$/.test(line.charAt(at + 1)) || !NAME.test(line.slice(0, at))) return null;
  return [unquoted(line.slice(0, at)), line.slice(at + 1).trim()];
}

/** Without the quotes around the whole of it: `"a" and "b"` has none. */
function unquoted(v: string): string {
  const q = v.charAt(0);
  return v.length > 1 && (q === '"' || q === "'") && v.indexOf(q, 1) === v.length - 1 ? v.slice(1, -1) : v;
}
