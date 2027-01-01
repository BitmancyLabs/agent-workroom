// Characters that are there and that nobody sees, or that change the order in which the others are read. What a person
// says yes to, or reads before a yes, shows them written out by name (`<U+202E>`): none is dropped in silence.

/** From and to, both included. The server has the same list (`unseen`, unseen.rs; a test there compares them). */
const UNSEEN = [
  [0x0, 0x8], [0xb, 0x1f], [0x7f, 0x9f], [0xad, 0xad], [0x34f, 0x34f], [0x61c, 0x61c], [0x115f, 0x1160], [0x17b4, 0x17b5],
  [0x180b, 0x180f], [0x200b, 0x200f], [0x2028, 0x202e], [0x2060, 0x206f], [0x2800, 0x2800], [0x3164, 0x3164],
  [0xfe00, 0xfe0f], [0xfeff, 0xfeff], [0xffa0, 0xffa0], [0xfff0, 0xfffb], [0x1d173, 0x1d17a], [0xe0000, 0xe0fff],
];
const named = (n: number) => `\\u{${n.toString(16)}}`;
const ANY = new RegExp(`[${UNSEEN.map(([from, to]) => `${named(from)}-${named(to)}`).join("")}]`, "gu");

/** Said where something was written out. */
export const WRITTEN_OUT = "This holds characters that don't show; they are written out here.";

/** The text with each such character written out. The joiners that some scripts are written with, and the one that makes a
 *  sign a picture, are part of the letter before them (a joiner also where that picture sign stands between), and a line may end with two characters.
 *  `exact`: a command or a path, where the joiners and such a line end are written out too. */
export function writtenOut(text: string, exact = false): string {
  return text.replace(ANY, (c, at: number) => {
    const seen = c === "\ufe0f" ? joined(text, at) || KEY.test(text.slice(Math.max(0, at - 1), at + 2))
      : exact ? false
      : c === "\r" ? text[at + 1] === "\n"
      : (c === "\u200c" || c === "\u200d") && joined(text, text[at - 1] === "\ufe0f" && joined(text, at - 1) ? at - 1 : at);
    return seen ? c : `<U+${c.codePointAt(0)!.toString(16).toUpperCase().padStart(4, "0")}>`;
  });
}
/** A digit in a box is the digit, the picture sign and the box. */
const KEY = /^[0-9#*]\ufe0f\u20e3$/;
/** Whether a letter that shows, and that is not ASCII, stands before that place. */
function joined(text: string, at: number): boolean {
  const before = [...text.slice(Math.max(0, at - 2), at)].at(-1) ?? " ";
  return before > "\u007f" && before.search(ANY) < 0;
}
