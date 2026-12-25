// The places a message replies to, held for it like its files (lib/marks.ts). The reply box and the drafts know a held
// thing as a File, so a mark is an empty one that stands for it here: it goes wherever a file goes.
import { useSyncExternalStore } from "react";
import { inShort, type Mark } from "../lib/marks";

const marks = new WeakMap<File, Mark>();
let n = 0;
const fns = new Set<() => void>();

export const markOf = (file: File | undefined): Mark | undefined => (file ? marks.get(file) : undefined);
export function fileOf(mark: Mark): File {
  const file = new File([], inShort(mark).slice(0, 60) || "marked words");
  marks.set(file, mark);
  return file;
}
export function setMark(file: File, mark: Mark) { marks.set(file, mark); n++; for (const fn of fns) fn(); }
export const marksIn = (files: File[]): Mark[] => files.flatMap((f) => marks.get(f) ?? []);

/** Draws again when a remark was changed. */
export const useMarks = () => useSyncExternalStore((fn) => { fns.add(fn); return () => fns.delete(fn); }, () => n);

/** What a message carries out of what `out` takes out of its words (lib/keyNotice.ts). The server refuses a place with no
 *  words, so one that held nothing but a key keeps a sign that something stood there. */
export const mendedMark = (m: Mark, out: (words: string) => string): Mark => ({ ...m, words: out(m.words).trim() ? out(m.words) : "…", remark: out(m.remark) });
