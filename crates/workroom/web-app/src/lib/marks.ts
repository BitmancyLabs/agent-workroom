// Words the person marked and replies to: in an agent's answer, lines of a task's change, or a place in a document it
// wrote. The server takes them with a
// message beside its files (engine/composer/marks.rs) and writes for the agent where they stand; the page sends the place
// as data and never as a sentence.
import { createContext } from "react";
import { columnName } from "./compare";

/** The first and the last. */
export type Span = [number, number];
/** A file as it was read at `commit`; `project` and its name `of` are said where it is in another project than the task's
 *  own. */
export type InFile = { path: string; project?: number; of?: string; commit: string };
/** Lines of the change, counted in the file as it was before it (`old`) and as it is after it (`new`). */
export type Lines = InFile & { kind: "lines"; old?: Span; new?: Span };
/** Words of a document as it is drawn: the heading above them, and their lines in the file where it is plain text, else
 *  their paragraphs, counted from the first of the document. `gone`: the change took them out. */
export type Passage = InFile & { kind: "passage"; heading?: string; lines?: Span; paragraphs?: Span; gone?: boolean };
/** A block of a table's cells, rows and columns counted from 1, and the sheet of a workbook. */
export type Cells = InFile & { kind: "cells"; sheet?: string; rows: Span; columns: Span };
/** Where marked words stand. */
export type Place = { kind: "answer"; entry: number } | Lines | Passage | Cells;
/** `cut`: the words were longer than is sent. The remark is what the person says about them, and may be empty. */
export type Mark = { at: Place; words: string; cut?: boolean; remark: string };

/** As many places as one message takes, and as many characters as one, or a remark, may have (the server's limits). */
export const MOST_MARKS = 20;
export const MOST_WORDS = 4000;

export function newMark(at: Place, words: string): Mark {
  // Counted in whole characters, as the server counts them.
  const all = words.length > MOST_WORDS ? [...words.slice(0, MOST_WORDS * 2 + 1)] : [];
  return all.length > MOST_WORDS ? { at, words: all.slice(0, MOST_WORDS).join(""), cut: true, remark: "" } : { at, words, remark: "" };
}

const span = (one: string, [from, to]: Span) => (from === to ? `${one} ${from}` : `${one}s ${from} to ${to}`);
/** Cells as a spreadsheet names them: "B4", "B4 to C9". */
export function cellWords({ rows, columns }: Pick<Cells, "rows" | "columns">): string {
  const first = `${columnName(columns[0])}${rows[0]}`, last = `${columnName(columns[1])}${rows[1]}`;
  return first === last ? first : `${first} to ${last}`;
}
/** Where the words stand, for the person: "An answer", "prices.csv, line 4", "costs.xlsx, sheet May, B4 to C9". */
export function placeWords({ at }: Mark): string {
  if (at.kind === "answer") return "An answer";
  const parts = at.kind === "lines" ? [at.new && span("line", at.new), at.old && at.old.join() !== at.new?.join() && `${span("line", at.old)} before the change`]
    : at.kind === "cells" ? [at.sheet !== undefined && `sheet ${at.sheet}`, cellWords(at)]
    : [at.lines && span("line", at.lines), at.paragraphs && span("paragraph", at.paragraphs), at.heading && `under “${at.heading}”`, at.gone && "taken out by the change"];
  return [`${at.of ? `${at.of}: ` : ""}${at.path}`, ...parts].filter(Boolean).join(", ");
}
/** A mark as the server takes it, whatever else was said of it since. */
export const wireOfMark = ({ at, words, cut, remark }: Mark) => ({ mark: { at, words, ...(cut ? { cut } : {}), remark } });
/** What a message that is nothing but marks says; the server writes the same (engine/composer/mod.rs). */
export const ONLY_MARKS = "Look at what I marked.";
/** The words on one line, for a chip. */
export const inShort = (m: Mark) => m.words.replace(/\s+/g, " ").trim().slice(0, 120);

/** Goes to the place of a mark, where the page shows it; none where it cannot. */
export const GoToMark = createContext<((m: Mark) => void) | undefined>(undefined);

/** The small box that asks for a remark, and shows one that was made (task/RemarkBox.tsx). It is in ui-pages.js. */
export type RemarkProps = {
  mark: Mark;
  /** Where on the screen the words stand now; none once they are gone. */
  at: () => DOMRect | undefined;
  onClose: () => void;
  /** For a new one: puts it above the reply box, or sends it now with what is typed there. */
  onAdd?: (remark: string) => void;
  onSend?: (remark: string) => void;
  /** For one that stands above the reply box: its remark as it is written, taking it out, and going to its place. */
  onRemark?: (remark: string) => void;
  onRemove?: () => void;
  onGo?: () => void;
};
