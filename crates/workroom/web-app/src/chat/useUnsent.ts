// What the reply box did not send: kept for its task as it is typed (drafts.ts), put back when the task's page opens
// again, and filled from outside (a message another page sends into it, and words a stopped turn gives back).
import { useEffect, useRef, useState } from "react";
import { useAui, useAuiState } from "@assistant-ui/react";
import { ONLY_MARKS, type Mark } from "../lib/marks";
import { useBarFit } from "./barFit";
import { below, keepFiles, keepWords, openBox, readDraft, type Draft } from "./drafts";
import { fileOf, marksIn, setMark, useMarks } from "./marks";
import type { Bridge, View } from "./boxTypes";

// Words put into the box while the person is somewhere else on the page: the input takes the focus as it draws them, and
// this hands it straight back, so what they type goes on where they were. A press in the box is their own.
function keepFocus(box: HTMLElement | null) {
  const at = document.activeElement as HTMLElement | null;
  if (!box || box.contains(at)) return;
  const handBack = (e: FocusEvent) => { if (at && at !== document.body) at.focus({ preventScroll: true }); else (e.target as HTMLElement).blur(); };
  const off = () => { box.removeEventListener("focusin", handBack); box.removeEventListener("pointerdown", off, true); };
  box.addEventListener("focusin", handBack); box.addEventListener("pointerdown", off, true);
  setTimeout(off, 300);
}

/** Whether the box cannot be seen now: another part of the page lies over it. */
function outOfSight(box: HTMLElement | null): boolean {
  const r = box?.getBoundingClientRect();
  return !!r && !box!.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2));
}

export function useUnsent(taskId: number, textBack: View["textBack"], bridge: Bridge) {
  const aui = useAui();
  // What was not sent is kept for this task as it changes, and put back when its page opens again (drafts.ts). The two
  // effects that keep it stand before the one that puts it back: the empty box of the first drawing is not kept.
  const text = useAuiState((s) => s.composer.text);
  const held = useAuiState((s) => s.composer.attachments);
  const back = useRef({ words: false, files: false });
  const [used, setUsed] = useState(false);
  const root = useRef<HTMLFormElement>(null), bar = useRef<HTMLDivElement>(null);
  useBarFit(bar);
  useEffect(() => { if (back.current.words) keepWords(taskId, text); }, [taskId, text]);
  useEffect(() => { if (back.current.files) keepFiles(taskId, held.flatMap((a) => (a.file ? [a.file] : []))); }, [taskId, held]);
  useEffect(() => {
    const fill = async (d: Draft) => {
      if (d.text) aui.composer().setText(d.text);
      await Promise.allSettled(d.files.map((f) => aui.composer().addAttachment(f)));
    };
    void fill(readDraft(taskId)).then(() => { back.current.files = true; });
    back.current.words = true;
    return openBox(taskId, (d, more, send) => {
      if (more) {
        if (d.text) { keepFocus(root.current); aui.composer().setText(below(aui.composer().getState().text, d.text)); }
        if (d.files.length) void Promise.allSettled(d.files.map((f) => aui.composer().addAttachment(f))).then(() => { if (send) aui.composer().send(); else if (outOfSight(root.current)) bridge.toast("It is in your reply. Nothing is sent until you send it."); });
      } else if (aui.composer().getState().isEmpty) { keepFocus(root.current); void fill(d); }
    });
  }, [taskId, aui, bridge]);
  const putBack = (d: { text: string; marks?: Mark[] }) => {
    // Words that only say that there are marks come with them.
    aui.composer().setText(d.marks?.length && d.text === ONLY_MARKS ? "" : d.text);
    for (const m of d.marks ?? []) void aui.composer().addAttachment(fileOf({ ...m }));
  };
  // The places it replies to, as they stand in the box now; a remark that is changed there is kept like a word typed.
  useMarks();
  const marked = marksIn(held.flatMap((a) => (a.file ? [a.file] : []))).length;
  const hadMarks = useRef(false);
  useEffect(() => { if (marked) hadMarks.current = true; }, [marked]);
  const remarked = (file: File, mark: Mark) => { setMark(file, mark); keepFiles(taskId, held.flatMap((a) => (a.file ? [a.file] : []))); };
  const backed = useRef(0);
  useEffect(() => {
    if (!textBack || textBack.n === backed.current) return;
    backed.current = textBack.n;
    if (aui.composer().getState().isEmpty) putBack(textBack);
  }, [textBack, aui]);
  return { root, bar, text, used, setUsed, putBack, marked, hadMarks, remarked };
}
