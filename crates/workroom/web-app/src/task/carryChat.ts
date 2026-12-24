// Make it a task: a quick chat carried into a new one, with what was said in it and the files its agent made there.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { MAX_ATTACH, MAX_DOC } from "../chat/attach";
import { api } from "../lib/api";
import { bytesOf } from "../lib/download";
import { newTask } from "../lib/newTask";
import { toast } from "../lib/toast";

const TYPES: Record<string, string> = { png: "image/png", jpg: "image/jpeg", jpeg: "image/jpeg", gif: "image/gif", webp: "image/webp" };

/** The chat's files, as many as one message takes, and the names of those that stay behind (`left`): the ones past that
 *  number, too large to attach or not to be read. */
async function filesOfChat(id: number): Promise<{ files: File[]; left: string[] }> {
  const diff: any = await api("GET", `/api/tasks/${id}/diff`).catch(() => null);
  const paths: string[] = (diff?.files ?? []).filter((f: any) => f.status !== "D").map((f: any) => f.path);
  const files: File[] = [];
  const left: string[] = [];
  for (const path of paths) {
    const name = path.split("/").pop()!;
    if (files.length === MAX_ATTACH) { left.push(name); continue; }
    const got: any = await api("GET", `/api/tasks/${id}/file/whole?path=${encodeURIComponent(path)}&at=${diff.head}`).catch(() => null);
    const bytes = got ? bytesOf(got.data) : null;
    if (!bytes || bytes.length > MAX_DOC) left.push(name);
    else files.push(new File([bytes], name, { type: TYPES[name.split(".").pop()!.toLowerCase()] ?? "" }));
  }
  return { files, left };
}

// The New task dialog opens on the person's projects with what was said in the chat, and the chat's files attached.
export async function carryChat(id: number) {
  let c: any;
  try { c = await api("GET", `/api/tasks/${id}/carry`); } catch (e) { toast((e as Error).message, true); return; }
  newTask(undefined, { from: id, title: c.title, prompt: c.prompt, kind: c.kind ?? "", agent: c.agent ?? "", ...(await filesOfChat(id)) });
}
