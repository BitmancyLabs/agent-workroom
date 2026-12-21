// What a person reads first of a reason the server gave (why a check could not run, why a push was refused, why a
// workflow stopped): one short sentence. A reason can carry what a program printed (a command, its exit code, a page
// of a tool's words); that is never the line itself, only what "Details" unfolds. The rule holds for reasons kept
// before the server said them shortly too, so an old record reads the same as a new one.

/** The longest a reason's line may be, in characters, before the rest goes under Details. */
export const LINE_MAX = 180;

// Where a program's own words start inside a long reason: a command in backticks, "ended with N", a shell prompt.
const RAW = /(?::\s*`|\s`[^`]+`\s+ended with\b|\bended with -?\d+:|\s\$\s|\n)/;

/** The line of a reason (`head`) and whether there is more of it than that line (`more`). */
export function plainWhy(text: string | null | undefined, max = LINE_MAX): { head: string; more: boolean } {
  const all = String(text ?? "").trim();
  if (!all) return { head: "", more: false };
  // A short reason on one line is its own line, whatever it says.
  if (!all.includes("\n") && all.length <= max) return { head: all, more: false };
  let head = all.split("\n")[0].replace(/\s+/g, " ").trim();
  // A program's words are never the line: the reason up to them is, when there is enough of it to say something.
  const raw = RAW.exec(head);
  if (raw && raw.index >= 20) head = head.slice(0, raw.index);
  if (head.length > max) {
    const part = head.slice(0, max);
    // The end of a clause or sentence within the line, else the last whole word.
    const ends = [". ", "; ", ": ", ", "].map((p) => part.lastIndexOf(p)).filter((i) => i >= 40);
    const at = ends.length ? Math.max(...ends) : part.lastIndexOf(" ");
    head = (at >= 40 ? part.slice(0, at) : part).trimEnd();
  }
  head = head.replace(/[\s:;,(—-]+$/, "");
  const more = head !== all;
  if (more && !/[.!?]$/.test(head)) head += "…";
  return { head, more };
}
