// A changed file shown as what it is, beside its diff in Review & finish: Markdown drawn (with the same rules as what an
// agent writes: no HTML, no fetched pictures, only web links), a CSV or TSV file as a table, a picture as it was and as
// it is, a Word document's paragraphs and an Excel workbook's sheets with what was added, taken out or changed marked.
// Read from the commits the diff compares (GET /api/tasks/:id/file), never from the files on disk. A team chat's file is
// shown the same way (GET /api/rooms/:id/file), and so is one of a project's Files tab (GET /api/projects/:id/files/NAME/shown,
// or folder-files), as it is now and with nothing to compare it with.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useMemo } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { MarkdownFile } from "../lib/Markdown";
import { columnName, lineDiff, type Line, rowDiff } from "../lib/compare";
import { toast } from "../lib/toast";
import { MarkCells, type Grid } from "./MarkCells";
import { MarkWords, type Marking } from "./MarkWords";

export type PreviewKind = "markdown" | "table" | "image" | "document" | "sheets";
/** The preview a file gets, by its name; null for one shown as its diff only. */
export function previewOf(path: string): PreviewKind | null {
  const p = path.toLowerCase();
  if (/\.(md|markdown)$/.test(p)) return "markdown";
  if (/\.(csv|tsv)$/.test(p)) return "table";
  if (/\.(png|jpe?g|gif|webp)$/.test(p)) return "image";
  if (/\.doc[xm]$/.test(p)) return "document";
  if (/\.xls[xm]$/.test(p)) return "sheets";
  return null;
}

/** The rows of a CSV (or, with a tab, TSV) text: quoted fields may hold the separator, quotes ("") and line ends. */
export function parseTable(text: string, sep = ","): string[][] {
  const rows: string[][] = [];
  let row: string[] = [], cell = "", quoted = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quoted) {
      if (c === '"' && text[i + 1] === '"') { cell += '"'; i++; } else if (c === '"') quoted = false; else cell += c;
    } else if (c === '"' && cell === "") quoted = true;
    else if (c === sep) { row.push(cell); cell = ""; }
    else if (c === "\n" || c === "\r") {
      if (c === "\r" && text[i + 1] === "\n") i++;
      row.push(cell); rows.push(row); row = []; cell = "";
    } else cell += c;
  }
  if (cell !== "" || row.length) { row.push(cell); rows.push(row); }
  return rows;
}

const ROWS = 500;

/** Whose files they are: a task's (a quick chat's too), or a team chat's. */
export type Whose = { task: number; project?: number } | { room: number };
export const filePlace = (of: Whose) => ("room" in of ? `/api/rooms/${of.room}/file` : `/api/tasks/${of.task}/file`);
/** For a file of a task that changes several projects: the other project it is in. */
export const inProject = (of: Whose) => ("task" in of && of.project ? `&project=${of.project}` : "");

/** A file on a project's Files tab, by where the server has it: `/api/projects/3/folder-files/plan.docx`. */
export type OnTab = { file: string };

function useSide(of: Whose | OnTab, path: string, side: "old" | "new", head: string) {
  const at = "file" in of ? `${of.file}/shown` : `${filePlace(of)}?path=${encodeURIComponent(path)}${"room" in of ? `&at=${head}` : `&side=${side}${inProject(of)}`}`;
  return useQuery({ queryKey: ["task-file", at, side, head], queryFn: () => api("GET", at), enabled: side === "new" || "task" in of });
}

/** The letters above a table's columns, as a spreadsheet has them. */
const Letters = ({ cols }: { cols: number }) => <tr className="dim"><th />{Array.from({ length: cols }, (_, c) => <th key={c}>{columnName(c + 1)}</th>)}</tr>;
/** What makes a table one whose cells can be picked (MarkCells.tsx). */
const gridOf = (marks: Marking | undefined, sheet = "") => (marks
  ? { "data-grid": sheet, ...(marks.replies ? { role: "grid", tabIndex: 0, "aria-multiselectable": true, "aria-label": `${sheet ? `The sheet ${sheet}` : "The table"}. The arrow keys go from cell to cell, Shift takes more of them along, Enter replies to them.` } : {}) } : {});

function Table({ text, before, sep, marks }: { text: string; before: string | null; sep: string; marks?: Marking }) {
  const rows = useMemo(() => parseTable(text, sep), [text, sep]);
  const grids = useMemo((): Grid[] => [{ rows: rows.slice(0, ROWS + 1) }], [rows]);
  // A row the file had before is plain; a row it did not have is marked as added.
  const had = before === null ? null : new Set(parseTable(before, sep).map((r) => r.join("\u0000")));
  const [head, ...body] = rows;
  if (!head) return <div className="dim small">The file is empty.</div>;
  const cols = grids[0].rows.reduce((n, r) => Math.max(n, r.length), 1), all = Array.from({ length: cols }, (_, c) => c);
  const table = (
    <div className="preview-table">
      <table {...gridOf(marks)}>
        <thead><Letters cols={cols} /><tr data-r={1}><th className="dim">1</th>{all.map((c) => <th key={c} data-c={c + 1}>{head[c] ?? ""}</th>)}</tr></thead>
        <tbody>{body.slice(0, ROWS).map((r, i) => <tr key={i} data-r={i + 2} className={had && !had.has(r.join("\u0000")) ? "add" : undefined}><th className="dim">{i + 2}</th>{all.map((c) => <td key={c} data-c={c + 1}>{r[c] ?? ""}</td>)}</tr>)}</tbody>
      </table>
      {body.length > ROWS ? <div className="dim small">{`The first ${ROWS} of ${body.length} rows.`}</div> : null}
    </div>
  );
  return marks ? <MarkCells marks={marks} grids={grids}>{table}</MarkCells> : table;
}

type Doc = { paragraphs?: string[]; forms?: string[] };
type DocLine = Line & { form: string; n?: number };
/** A document's lines, each with what it is there (`office.rs`): "" a paragraph, h1 a heading, li0 an item, row a table's;
 *  and which of the document's it is now, none for one that was taken out. */
function docLines(now: Doc, was: Doc | null): DocLine[] {
  const after = now.paragraphs ?? [], before = was?.paragraphs ?? [];
  const old = new Map(before.map((text, i) => [text, was?.forms?.[i] ?? ""]));
  let at = 0;
  return (was ? lineDiff(before, after) : after.map((text): Line => ({ text, was: "same" })))
    .map((l) => (l.was === "del" ? { ...l, form: old.get(l.text) ?? "" } : { ...l, form: now.forms?.[at++] ?? "", n: at }));
}

const marked = (l: DocLine) => (l.was === "del" ? <del>{l.text}</del> : l.text);
const lineClass = (l: DocLine, more = "") => [l.was === "same" ? "" : l.was, more].filter(Boolean).join(" ") || undefined;
/** Where a line stands, for one that is marked (MarkWords.tsx). */
const placed = (l: DocLine) => ({ "data-p": l.n ?? "", "data-gone": l.n ? undefined : "" });
function DocumentLine({ l }: { l: DocLine }) {
  const level = /^h(\d)$/.exec(l.form)?.[1];
  if (level) return <p {...placed(l)} role="heading" aria-level={Number(level) + 4} className={lineClass(l, `doc-h doc-h${Math.min(Number(level), 3)}`)}>{marked(l)}</p>;
  const item = /^li(\d)(?: (\d+))?$/.exec(l.form);
  if (item) return <p {...placed(l)} className={lineClass(l, `doc-li doc-li${Math.min(Number(item[1]), 4)}`)}><span className="doc-mark" aria-hidden="true">{item[2] ? `${item[2]}.` : "•"}</span>{marked(l)}</p>;
  return <p {...placed(l)} className={lineClass(l)}>{marked(l)}</p>;
}
function DocumentTable({ rows }: { rows: DocLine[] }) {
  return <div className="preview-table"><table><tbody>{rows.map((r, i) => (
    <tr key={i} {...placed(r)} className={r.was === "same" ? undefined : r.was}>{r.text.split("\t").map((c, j) => <td key={j}>{r.was === "del" ? <del>{c}</del> : c}</td>)}</tr>))}</tbody></table></div>;
}

/** A Word document's text: its headings, lists and tables as such, what the agent added marked, and what it took out
 *  struck through where it was. */
function DocumentView({ now, was }: { now: Doc; was: Doc | null }) {
  const lines = docLines(now, was);
  if (!lines.length) return <div className="dim small">The document has no text.</div>;
  const added = lines.filter((l) => l.was === "add").length, gone = lines.filter((l) => l.was === "del").length;
  return (
    <div className="preview-doc">
      {was ? <div id="doc-summary" className="dim small">{added || gone ? `${added} paragraph${added === 1 ? "" : "s"} added, ${gone} taken out.` : "The text is the same: only how it looks changed."}</div> : null}
      {lines.map((l, i) => {
        if (l.form !== "row") return <DocumentLine key={i} l={l} />;
        if (lines[i - 1]?.form === "row") return null;
        const end = lines.findIndex((r, j) => j > i && r.form !== "row");
        return <DocumentTable key={i} rows={lines.slice(i, end < 0 ? undefined : end)} />;
      })}
    </div>
  );
}

type Sheet = { name: string; rows: string[][]; more_rows: number; hidden?: boolean; unread?: boolean };
/** An Excel workbook's sheets: each a table with the sheet's own row numbers and column letters, a changed cell saying
 *  what it was, an added row marked and a row taken out struck through. */
function SheetsView({ now, was, marks }: { now: Sheet[]; was: Sheet[] | null; marks?: Marking }) {
  const grids = useMemo((): Grid[] => now.filter((s) => s.rows.length).map((s) => ({ sheet: s.name, rows: s.rows })), [now]);
  const gone = was ? was.filter((o) => !now.some((s) => s.name === o.name)) : [];
  if (!now.length && !gone.length) return <div className="dim small">The workbook has no sheets.</div>;
  const sheets = (
    <div className="preview-sheets">
      {now.map((s) => {
        const before = was ? was.find((o) => o.name === s.name) ?? null : null;
        const rows = rowDiff(before?.rows ?? null, s.rows);
        const cols = Math.max(1, ...rows.map((r) => r.cells.length));
        const changed = rows.filter((r) => r.was !== "same").length;
        return (
          <section key={s.name} className="preview-table" data-sheet={s.name}>
            <h5>{s.name} {s.hidden ? <span className="dim small">hidden in Excel </span> : null}<span className="dim small">{was && !before ? "a new sheet" : was ? (changed ? `${changed} row${changed === 1 ? "" : "s"} changed` : "no change") : ""}</span></h5>
            {rows.length ? <table {...gridOf(s.rows.length ? marks : undefined, s.name)}>
              <thead><Letters cols={cols} /></thead>
              <tbody>{rows.map((r, i) => (
                <tr key={i} data-r={r.n} className={r.was === "same" ? undefined : r.was}>
                  <th className="dim">{r.n ?? ""}</th>
                  {Array.from({ length: cols }, (_, c) => {
                    const cell = r.cells[c];
                    if (r.was === "del") return <td key={c}><del>{cell?.text ?? ""}</del></td>;
                    return cell?.was !== undefined ? <td key={c} data-c={c + 1} className="changed">{cell.text}<del className="was">{cell.was || "(empty)"}</del></td>
                      : <td key={c} data-c={c + 1}>{cell?.text ?? ""}</td>;
                  })}
                </tr>))}</tbody>
            </table> : <div className="dim small">{s.unread ? "This sheet could not be read here. Open the file in its own program to see it." : "This sheet is empty."}</div>}
            {s.more_rows ? <div className="dim small">{`And ${s.more_rows} more row${s.more_rows === 1 ? "" : "s"} not shown.`}</div> : null}
          </section>
        );
      })}
      {gone.map((s) => <div key={s.name} className="dim small" data-sheet-gone={s.name}>{`The sheet ${s.name} was taken out.`}</div>)}
    </div>
  );
  return marks ? <MarkCells marks={marks} grids={grids}>{sheets}</MarkCells> : sheets;
}

/** Plain text, each line saying which one it is. */
const linesOf = (text: string) => text.split(/(?<=\n)/).map((line, i) => <span key={i} data-lines={`${i + 1}-${i + 1}`}>{line}</span>);

/** `head` says which state of the file it is: another one is read afresh. */
// `id`: its own where a page shows several. `marks`: its words or cells can be marked and replied to.
export function FilePreview({ of, path, head, id = "preview", marks }: { of: Whose | OnTab; path: string; head: string; id?: string; marks?: Marking }) {
  const named = previewOf(path);
  const alone = !("task" in of);
  const now = useSide(of, path, "new", head);
  const was = useSide(of, path, "old", head);
  const pending = now.isPending || (!alone && was.isPending);
  // A picture has no words, and neither has a file that is gone or that cannot be shown.
  const markable = !pending && ["text", "document", "sheets"].includes((now.data as any)?.kind) ? marks : undefined;
  const to = marks?.to;
  useEffect(() => {
    if (!to || pending || markable) return;
    toast("These words cannot be shown any more. This is the file as it is now.");
    marks!.onWent();
  }, [to, pending, markable]); // eslint-disable-line react-hooks/exhaustive-deps
  if (pending) return <div id={id} className="preview dim small" aria-busy="true">Reading the file…</div>;
  if (now.error) return <div id={id} className="preview bad small">{(now.error as Error).message}</div>;
  const n: any = now.data, o: any = alone ? { kind: "missing" } : was.data;
  if (alone && n.kind === "missing") return <div id={id} className="preview dim small">This file is not here any more.</div>;
  const gone = n.kind === "missing";
  const fresh = o?.kind === "missing";
  const note = gone ? "This file is removed by the task's work; as it was:" : fresh && !alone ? "A new file." : null;
  const shown = gone ? o : n;
  // A text file named like a picture is shown as its words: the server looked at its bytes, not only at its name.
  const kind = named === "image" && shown.kind === "text" ? null : named;
  const words = (drawn: React.ReactNode) => (markable ? <MarkWords key={head} marks={markable}>{drawn}</MarkWords> : drawn);
  let body: React.ReactNode;
  if (shown.kind === "too_large") body = <div className="dim small">{`Too large to show here (over ${Math.round(shown.max / 1048576)} MB)${alone ? ". Save it to open it in its own program." : ": see the diff."}`}</div>;
  else if (shown.kind === "binary") body = <div className="dim small">{alone ? "This kind of file is not shown here. Save it to open it in its own program." : "Not a text file: see the diff."}</div>;
  else if (shown.kind === "unreadable") body = <div className="dim small">{`This file could not be read here${shown.why ? `: ${shown.why}` : ""}. Open it in its own program to see it.`}</div>;
  else if (kind === "document") body = words(<DocumentView now={shown} was={gone || fresh || o?.kind !== "document" ? null : o} />);
  else if (kind === "sheets") body = <SheetsView key={head} marks={markable} now={shown.sheets ?? []} was={gone || fresh || o?.kind !== "sheets" ? null : o.sheets} />;
  else if (kind === "image") {
    const img = (x: any, label: string) => x?.kind === "image" ? <figure><img src={`data:${x.type};base64,${x.data}`} alt={`${path}, ${label}`} /><figcaption className="dim small">{label}</figcaption></figure> : null;
    body = <div className="preview-images">{gone ? img(o, "as it was") : <>{fresh ? null : img(o, "before")}{img(n, alone ? path : fresh ? "new" : "after")}</>}</div>;
  } else if (kind === "table") body = <Table key={head} marks={markable} text={shown.text ?? ""} before={gone || fresh || o?.kind !== "text" ? null : o.text} sep={/\.tsv$/i.test(path) ? "\t" : ","} />;
  else if (kind === null) body = words(<pre className="m-0 whitespace-pre-wrap wrap-anywhere">{markable ? linesOf(shown.text ?? "") : shown.text ?? ""}</pre>);
  else body = words(<div className="say md-say preview-md"><MarkdownFile text={shown.text ?? ""} lines={!!markable} /></div>);
  return (
    <div id={id} className="preview" data-preview={kind ?? ""}>
      {note ? <div className="dim small">{note}</div> : null}
      {shown.cut ? <div className="dim small">Only the first megabyte is shown.</div> : null}
      {body}
    </div>
  );
}
