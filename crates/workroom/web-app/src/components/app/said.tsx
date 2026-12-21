import { cn } from "@/lib/utils";
import { plainWhy } from "@/lib/plain";

/** A reason the server gave, as a person reads it: one short line, and the rest of it (with `more`, what a program
 *  printed) folded under "Details". The line never widens or overflows what holds it, at any window width. `max`: the
 *  longest line, for a note of the conversation that is a few sentences of the server's own words on purpose. */
export function Said({ text, more, max, className, id }: { text?: string | null; more?: string | null; max?: number; className?: string; id?: string }) {
  const { head, more: longer } = plainWhy(text, max);
  const extra = String(more ?? "").trim();
  const full = [longer ? String(text ?? "").trim() : "", extra].filter(Boolean).join("\n\n");
  if (!head && !full) return null;
  return (
    <div id={id} className={cn("said", className)}>
      {head ? <span className="said-line">{head}</span> : null}
      {full ? <details className="said-more"><summary>Details</summary><pre className="said-text">{full}</pre></details> : null}
    </div>
  );
}
