// Words the person marked and replies to: in an agent's answer, or lines of a task's change. The server takes them with a
// message beside its files (engine/composer/marks.rs) and writes for the agent where they stand; the page sends the place
// as data and never as a sentence.
import { createContext } from "react";

/** Where marked words stand. Lines are counted in the file as it was before the change (`old`) and as it is after it
 *  (`new`), first and last, as they were read at `commit`; `project` and its name `of` are said where the file is in
 *  another project than the task's own. A place in a document (a paragraph, a table's cell) would be one more kind. */
export type Place =
  | { kind: "answer"; entry: number }
  | { kind: "lines"; path: string; project?: number; of?: string; commit: string; old?: [number, number]; new?: [number, number] };
export type Lines = Extract<Place, { kind: "lines" }>;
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

const lineWords = ([from, to]: [number, number]) => (from === to ? `line ${from}` : `lines ${from} to ${to}`);
/** Where the words stand, for the person: "An answer", "prices.csv, line 4". */
export function placeWords({ at }: Mark): string {
  if (at.kind === "answer") return "An answer";
  const old = at.old && at.old.join() !== at.new?.join() ? `${lineWords(at.old)} before the change` : "";
  const lines = [at.new ? lineWords(at.new) : "", old].filter(Boolean).join(", ");
  return `${at.of ? `${at.of}: ` : ""}${at.path}, ${lines}`;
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
