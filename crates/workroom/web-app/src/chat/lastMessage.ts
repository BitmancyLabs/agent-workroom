// The up arrow in an empty reply box: the person's last message in this conversation comes back, to change or send again.
// Any words or files in the box, and the arrow moves the cursor as it always does.
import { isKey } from "../lib/keys";
import type { Mark } from "../lib/marks";

/** What was sent last: its words, the places it replied to, and whether files went with it (they are not kept in the
 *  page). */
export type Sent = { text: string; files: boolean; marks?: Mark[] };

type Said = { kind: string; data?: unknown };
/** The person's last message among a conversation's events; `sending`: those on their way, which are newer. */
export function lastSent(events: Said[], sending: { text: string; attachments: unknown[]; marks?: Mark[] }[]): Sent | null {
  for (const p of [...sending].reverse()) if (p.text.trim()) return { text: p.text, files: p.attachments.length > 0, marks: p.marks };
  for (let i = events.length - 1; i >= 0; i--) {
    const d = events[i].data as { by?: string; role?: string; text?: string; attachments?: unknown[]; marks?: Mark[] } | undefined;
    if (events[i].kind === "prompt" && d?.by === "person" && d.role !== "reviewer" && d.text?.trim()) return { text: d.text, files: !!d.attachments?.length, marks: d.marks };
  }
  return null;
}

/** Hears a key in the box's frame. While messages wait to be sent, the last of them is what the person wrote last: it is
 *  opened to change where it waits, for a copy in the box would send it twice. */
export function bringBack(e: React.KeyboardEvent<HTMLElement>, last: Sent | null | undefined, empty: boolean, put: (last: Sent) => void, say: (words: string) => void) {
  if (!empty || !(e.target as Element).closest(".cm-input") || !isKey("last", e.nativeEvent)) return;
  const waiting = [...e.currentTarget.querySelectorAll("#queue .qi")].at(-1);
  if (!waiting && !last) return;
  e.preventDefault();
  e.stopPropagation();
  if (waiting) {
    // One on its way has no Edit yet; one that is being changed already takes the cursor.
    const open = waiting.querySelector<HTMLElement>(".q-text");
    if (open) open.focus(); else waiting.querySelector<HTMLElement>(".q-edit")?.click();
    return;
  }
  put(last!);
  if (last!.files) say("Your message is back, without its files. Attach them again if they should go along.");
}
