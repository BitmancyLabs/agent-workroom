// Start a new task from here: the New task form with what a message of the person's said, for a task that begins with the
// files and the conversation as they were before it. The server says what goes along (engine/from_message.rs).
/* eslint-disable @typescript-eslint/no-explicit-any */
import { createContext } from "react";
import { api } from "../lib/api";
import { bytesOf } from "../lib/download";
import { newTask, type Before } from "../lib/newTask";
import { toast } from "../lib/toast";

/** The task whose messages a new one can begin from: none in a chat, beside a task, or in an attempt. */
export const FromTask = createContext<number | null>(null);

const fileOf = (f: any): File => (f.text != null ? new File([f.text], f.name, { type: "text/plain" }) : new File([bytesOf(f.data)], f.name, { type: f.type ?? "" }));

export async function startFrom(task: number, message: number) {
  let c: any;
  try { c = await api("GET", `/api/tasks/${task}/from/${message}`); } catch (e) { toast((e as Error).message, true); return; }
  const before: Before = { task, message, told: c.told, conversation: c.conversation ?? undefined };
  newTask(c.project, { before, title: c.title, prompt: c.prompt, kind: c.kind ?? "", model: c.model ?? "", agent: c.agent ?? "", files: c.files.map(fileOf), left: c.gone }, undefined, c.goal);
}
