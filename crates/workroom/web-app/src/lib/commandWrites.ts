// Which files a shell command writes, as far as its text tells: for the line a card adds to such a command. It says only
// what the text shows. A file that is read, a word in quotes and a sign in a program's own code are not taken for a
// write, and a file for the moment (below /tmp) is not worth a word.

type Word = { text: string; quoted: boolean };
type Command = { words: Word[]; into: string[]; bodies: string[] };

/** The commands of a line, each with its words, the files its output goes to and the texts handed to it (`<<END`). */
function commandsOf(line: string): Command[] {
  const out: Command[] = [];
  let now: Command = { words: [], into: [], bodies: [] };
  let word: Word | null = null;
  let into = false;
  const waiting: { end: string; tabs: boolean; of: Command }[] = [];
  const wordEnds = () => {
    if (!word) return;
    if (into) now.into.push(word.text); else now.words.push(word);
    word = null; into = false;
  };
  const commandEnds = () => { wordEnds(); into = false; if (now.words.length || now.into.length) out.push(now); now = { words: [], into: [], bodies: [] }; };
  const add = (text: string, quoted = false) => { word = { text: (word?.text ?? "") + text, quoted: quoted || !!word?.quoted }; };
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (c === "\\") { if (line[i + 1] !== "\n") add(line[i + 1] ?? ""); i++; }
    else if (c === "'") { const end = line.indexOf("'", i + 1); const to = end < 0 ? line.length : end; add(line.slice(i + 1, to), true); i = to; }
    else if (c === '"') {
      let to = i + 1;
      while (to < line.length && line[to] !== '"') to += line[to] === "\\" ? 2 : 1;
      add(line.slice(i + 1, to), true); i = to;
    } else if (line.startsWith("<<<", i)) { wordEnds(); i += 2; }
    else if (line.startsWith("<<", i)) {
      const mark = /^<<(-?)\s*\\?(['"]?)([\w.-]+)\2/.exec(line.slice(i, i + 200));
      wordEnds();
      if (mark) { waiting.push({ end: mark[3], tabs: mark[1] === "-", of: now }); i += mark[0].length - 1; } else i += 1;
    } else if (c === ">") {
      // `2>` and `&>` go to a file too; `>&1` goes to none.
      const before: Word | null = word;
      if (before && /^(\d+|&)$/.test((before as Word).text) && !(before as Word).quoted) word = null;
      wordEnds();
      if (line[i + 1] === ">" || line[i + 1] === "|") i++;
      if (line[i + 1] === "&") { const to = /^&\s*[\d-]+/.exec(line.slice(i + 1, i + 20)); i += to ? to[0].length : 1; into = !to; } else into = true;
    } else if (c === "\n") {
      const texts = waiting.splice(0);
      commandEnds();
      for (const w of texts) {
        const body: string[] = [];
        while (i + 1 < line.length) {
          const end = line.indexOf("\n", i + 1);
          const one = line.slice(i + 1, end < 0 ? line.length : end);
          i = end < 0 ? line.length : end;
          if ((w.tabs ? one.replace(/^\t+/, "") : one) === w.end) break;
          body.push(one);
        }
        w.of.bodies.push(body.join("\n"));
      }
    } else if (c === "&" && line[i + 1] === ">") { wordEnds(); word = { text: "&", quoted: false }; }
    else if (";|&()".includes(c)) commandEnds();
    else if (/\s/.test(c)) wordEnds();
    else add(c);
  }
  commandEnds();
  return out;
}

const NAMED = String.raw`(['"\`])([^'"\`\n]+)\1`;
const WRITE_MODE = String.raw`\s*,\s*(?:mode\s*=\s*)?['"][rbt]*[wax+]`;
// How a program's own code writes a file: with its name in the code, or without.
const BY_NAME = [String.raw`\bopen\(\s*${NAMED}${WRITE_MODE}`, String.raw`\(\s*${NAMED}\s*\)\.write_(?:text|bytes)\(`,
  String.raw`\bwriteFile(?:Sync)?\(\s*${NAMED}`, String.raw`\.(?:save|to_csv|to_excel)\(\s*${NAMED}`];
const ANY_WRITE = new RegExp(String.raw`\bopen\([^()\n]*${WRITE_MODE}|\.write_(?:text|bytes)\(|\bwriteFile(?:Sync)?\(|\.(?:save|to_csv|to_excel)\(`);
// A file opened somewhere else in the code, unless it is only the program's own output.
const WRITES_ON = /(?<!\bstd(?:out|err)(?:\.buffer)?)\.write\(/;
// What stands before the program that does the work: a loop's words, and programs that start another.
const BEFORE = /^(?:do|then|else|if|elif|while|until|!|\{|sudo|env|time|nice|nohup|command|timeout|xargs|uv|poetry|pipenv|npx|bunx|pnpx|pnpm|npm|yarn|exec|dlx|run|-.*|\w+=.*|\d+[smh]?)$/;
const SHELL = /^(?:ba|da|z)?sh$/;
const RUNS_CODE = /^(?:python[\d.]*|node|nodejs|ts-node|tsx|deno|bun|perl|ruby|php|Rscript|lua[\d.]*|swift|osascript|pwsh)$/;

/** The files a command writes by its text; `more` when it writes one it does not name. Null when it shows no write. */
export function writtenBy(line: string, deep = 0): { files: string[]; more: boolean } | null {
  const files = new Set<string>();
  let more = false;
  const file = (name: string) => {
    if (/^\/dev\/|^&?\d*$|^-$|^(\/tmp|\/var\/tmp|\$\{?TMPDIR\}?)\//.test(name)) return;
    if (/[$`*?{]/.test(name)) more = true; else files.add(name);
  };
  for (const { words, into, bodies } of commandsOf(line)) {
    into.forEach(file);
    const from = words.findIndex((w) => w.quoted || !BEFORE.test(w.text));
    const program = words[from]?.text.split("/").pop() ?? "";
    const rest = words.slice(from + 1);
    const plain = rest.filter((w) => w.quoted || !w.text.startsWith("-")).map((w) => w.text);
    if (program === "tee") plain.forEach(file);
    else if (program === "sed" && rest.some((w) => !w.quoted && /^(-[a-zA-Z]*i|--in-place)/.test(w.text))) {
      // Its first word is what to change, unless that is given with -e.
      plain.slice(rest.some((w) => /^(-e|--expression)/.test(w.text)) ? 0 : 1).filter((w) => !/^s(.).*\1.*\1/.test(w)).forEach(file);
    } else if (SHELL.test(program) && deep < 3) {
      const inner = [...bodies, ...(rest.some((w) => /^-\w*c$/.test(w.text)) ? rest.filter((w) => w.quoted).slice(0, 1).map((w) => w.text) : [])];
      for (const one of inner) { const wrote = writtenBy(one, deep + 1); wrote?.files.forEach((f) => files.add(f)); more = more || !!wrote?.more; }
    } else if (RUNS_CODE.test(program)) {
      for (const code of [...bodies, ...rest.filter((w) => w.quoted).map((w) => w.text)]) {
        const had = files.size;
        for (const how of BY_NAME) for (const m of code.matchAll(new RegExp(how, "g"))) file(m[2]);
        // (One below /tmp is named too, and adds none.)
        if (files.size === had && (ANY_WRITE.test(code) || WRITES_ON.test(code)) && !BY_NAME.some((how) => new RegExp(how).test(code))) more = true;
      }
    }
  }
  return files.size || more ? { files: [...files], more } : null;
}
