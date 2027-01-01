// The reply box's attachments: the two maps that keep what was read from each file when it joined the box (a file's
// read form, and the task whose summary a file is), the adapter that reads and refuses, and what the send takes.
import { newId } from "@/components/workbench/id";
import type { AppendMessage, AttachmentAdapter, CompleteAttachment, PendingAttachment } from "@assistant-ui/react";
import { wireOfMark } from "../lib/marks";
import { readAttachment, wireOf, type Picked } from "./attach";
import { markOf } from "./marks";
import type { Bridge } from "./boxTypes";

// ---- attachments: read as attach.ts says (shared with New task). A past task's summary is a text file that names its
// task: the server builds the summary again from the task as the message is taken.
export const picked = new WeakMap<File, Picked>();
export const summaries = new WeakMap<File, number>();
export function attachments(bridge: Bridge): AttachmentAdapter {
  return {
    // Every file comes to `add`, which says what it refuses. assistant-ui reads "*" as any file; "*/*" matches no type
    // at all there (it takes "*" for a kind of file), so it refused every file before `add` saw it, and said nothing.
    accept: "*",
    async add({ file }) {
      const task = summaries.get(file), had = picked.get(file);
      let p: Picked;
      // A place the message replies to (marks.ts) is no file to read.
      if (markOf(file)) return { id: newId(), type: "document", name: file.name, contentType: "", file, status: { type: "requires-action", reason: "composer-send" } } satisfies PendingAttachment;
      // Put back in the box (drafts.ts): as it was read the first time, whatever became of it on the disk since.
      if (had) p = had;
      else if (task != null) p = { name: file.name, text: await file.text(), size: file.size, task };
      else {
        try { p = await readAttachment(file); } catch (e) { const why = (e as Error).message; bridge.toast(why, true); throw e; }
      }
      picked.set(file, p);
      return { id: newId(), type: p.url ? "image" : "document", name: p.name, contentType: file.type, file, status: { type: "requires-action", reason: "composer-send" } } satisfies PendingAttachment;
    },
    async remove() {},
    async send(a: PendingAttachment): Promise<CompleteAttachment> {
      const p = picked.get(a.file);
      return { ...a, status: { type: "complete" }, content: p?.url ? [{ type: "image", image: p.url }] : [{ type: "text", text: p?.text ?? "" }] };
    },
  };
}
// What Workroom's prompt route takes, from what the composer hands over.
export function body(m: AppendMessage): [string, unknown[]] {
  const text = m.content.map((p) => (p.type === "text" ? p.text : "")).join("");
  const files = (m.attachments ?? []).map((a) => {
    const p = a.file ? picked.get(a.file) : undefined, mark = markOf(a.file);
    if (mark) return wireOfMark(mark);
    return p ? wireOf(p) : { name: a.name };
  });
  return [text, files];
}
