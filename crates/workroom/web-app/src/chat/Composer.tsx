// The task's reply box, on assistant-ui (the composer, its queue, Stop, / and @) with a Lexical input that turns
// @ files and / commands into chips, and the page's one menu (shadcn/ui's DropdownMenu, on Base UI) for the model,
// its thinking, the mode, + and context. @ also offers the person's other tasks: one picked goes as its summary, an
// attachment the server builds. The task view stays the
// source of truth: it hands this box a view of the task and the actions it may take, and draws the conversation.
import { useEffect, useMemo, useRef, useState, type ClipboardEvent } from "react";
import {
  AssistantRuntimeProvider, AttachmentPrimitive, ComposerPrimitive, useAui, useAuiState, useExternalStoreRuntime,
  type AppendMessage, type ExternalThreadQueueAdapter, type ThreadMessageLike, type TriggerItem,
} from "@assistant-ui/react";
import { $isDirectiveNode, LexicalComposerInput } from "@assistant-ui/react-lexical";
import { useLexicalComposerContext } from "@lexical/react/LexicalComposerContext";
import { $dfs } from "@lexical/utils";
import { $getRoot } from "lexical";
import { ListTodo } from "lucide-react";
import { takenOut } from "../lib/keyNotice";
import { chipLetters, filesIn, mended } from "./attach";
import { attachments, body, picked, summaries } from "./attached";
import { Thumb } from "./AttachChips";
import { takeScreenshot } from "./screenshot";
import { MarkChip } from "./MarkChip";
import { markOf, marksIn, mendedMark, setMark } from "./marks";
import { giveBack, onItsWay } from "./drafts";
import { bringBack } from "./lastMessage";
import { joinSpoken, stopDictation } from "./dictation";
import { MicButton } from "./MicButton";
import { formatter } from "./replyRules";
import type { Bridge, Choice, PastTask, Queued, View } from "./boxTypes";
// The types the page and the box's parts share live in their own file (boxTypes.ts), so no two of them import one
// another; the page keeps naming them where it has always named them.
export type { Bridge, Choice, PastTask, Queued, View } from "./boxTypes";
import { Pop, useAtList, useCmdList } from "./ReplyLists";
import { AgentMenu, CtxMenu, EffortMenu, ModeMenu, ModelMenu, PlusMenu } from "./ReplyMenus";
import { useUnsent } from "./useUnsent";

function Chip({ label }: { label: string }) { return <span className="cm-dir">{label}</span>; }
// A task picked under @ leaves no chip in the words: it goes as an attachment. This plugin of the input takes the chip
// the pick put there out again (by the task's number), where the cursor is.
type Unchip = { current: ((id: string) => void) | null };
function TaskUnchip({ to }: { to: Unchip }) {
  const [editor] = useLexicalComposerContext();
  useEffect(() => {
    to.current = (id) => editor.update(() => {
      for (const { node } of $dfs()) if ($isDirectiveNode(node) && node.getDirectiveItem().type === "task" && node.getDirectiveItem().id === id) node.remove();
    });
    return () => { to.current = null; };
  }, [editor, to]);
  return null;
}

// Words put back in the box: reached with the keyboard, the cursor stands after them, where the person goes on writing. A
// press with the mouse puts it where it was pressed.
function CursorLast() {
  const [editor] = useLexicalComposerContext();
  useEffect(() => {
    let pressed = false;
    const press = () => { pressed = true; };
    // A touch that turned into a scroll pressed nothing.
    const scrolled = () => { pressed = false; };
    // Once what gave it the focus is done: words it selected stay selected, and a focus handed back at once is none.
    const focus = () => queueMicrotask(() => {
      if (document.activeElement !== editor.getRootElement()) return;
      off();
      if (!pressed && getSelection()?.isCollapsed) editor.update(() => { $getRoot().selectEnd(); });
    });
    let off = () => {};
    const stop = editor.registerRootListener((root) => {
      off();
      if (!root) return;
      root.addEventListener("pointerdown", press); root.addEventListener("pointercancel", scrolled); root.addEventListener("focus", focus);
      off = () => { root.removeEventListener("pointerdown", press); root.removeEventListener("pointercancel", scrolled); root.removeEventListener("focus", focus); };
    });
    return () => { stop(); off(); };
  }, [editor]);
  return null;
}

function QueueRow({ x, i, n, v, bridge }: { x: Queued; i: number; n: number; v: View; bridge: Bridge }) {
  const [editing, setEditing] = useState(false);
  const [text, setText] = useState(x.text);
  const box = useRef<HTMLTextAreaElement>(null);
  useEffect(() => { if (editing) box.current?.focus(); }, [editing]);
  const save = async () => { if (await bridge.queue(x.id, "edit", { text })) setEditing(false); else setText(takenOut()); };
  if (x.sending) return (
    <div className="qi sending" data-queued="sending" aria-busy="true">
      <span className="n">{i + 1}</span>
      <span className="t" title={x.text}>{x.label}<small> · {x.when}</small></span>
    </div>
  );
  if (editing) return (
    <div className="qi editing" data-queued={x.id}>
      <span className="n">{i + 1}</span>
      <textarea ref={box} className="q-text" rows={2} aria-label="The waiting message" value={text} onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); save(); } if (e.key === "Escape") { e.stopPropagation(); setEditing(false); } }} />
      <button type="button" className="q-save" onClick={save}>Save</button>
      <button type="button" className="q-cancel" onClick={() => setEditing(false)}>Cancel</button>
    </div>
  );
  return (
    <div className="qi" data-queued={x.id} draggable={n > 1}
      onDragStart={(e) => e.dataTransfer.setData("text/x-workroom-queued", String(x.id))}
      onDragOver={(e) => { if (e.dataTransfer.types.includes("text/x-workroom-queued")) { e.preventDefault(); e.stopPropagation(); } }}
      onDrop={(e) => { const id = Number(e.dataTransfer.getData("text/x-workroom-queued")); if (!id) return; e.preventDefault(); e.stopPropagation(); if (id !== x.id) bridge.queue(id, "move", { to: i }); }}>
      <span className="n" title="Its place in the line">{i + 1}</span>
      <span className="t" title={x.text}>{x.label}<small> · {x.when}</small></span>
      {n > 1 ? <button type="button" className="q-up ic" aria-label="Move up" title="Move up" disabled={i === 0} onClick={() => bridge.queue(x.id, "move", { to: i - 1 })}>↑</button> : null}
      {n > 1 ? <button type="button" className="q-down ic" aria-label="Move down" title="Move down" disabled={i === n - 1} onClick={() => bridge.queue(x.id, "move", { to: i + 1 })}>↓</button> : null}
      <button type="button" className="q-now" onClick={() => bridge.queue(x.id, "now")}>Send now</button>
      <button type="button" className="q-edit" onClick={() => { setText(x.text); setEditing(true); }} disabled={v.closed}>Edit</button>
      <button type="button" className="q-drop ic" aria-label="Remove" title="Remove: it is not sent" onClick={() => bridge.queue(x.id, "drop")}>✕</button>
    </div>
  );
}

function SendsNotice({ text, onAside }: { text: string; onAside: () => Promise<void> }) {
  const busy = useRef(false);
  const press = async () => { if (busy.current) return; busy.current = true; try { await onAside(); } finally { busy.current = false; } };
  return (
    <div id="cm-sends" className="flex flex-wrap items-center gap-x-2 gap-y-1 px-2 pb-1 text-xs text-muted-foreground">
      <span className="min-w-0 break-words">{text}</span>
      <button id="cm-aside" type="button" onClick={() => void press()}
        className="kit wb-press min-h-6 max-w-full cursor-pointer rounded text-left text-xs font-medium text-foreground underline decoration-border underline-offset-2 hover:decoration-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring max-[640px]:min-h-10">
        Only a question? Ask on the side
      </button>
    </div>
  );
}

function Box({ v, bridge }: { v: View; bridge: Bridge }) {
  const aui = useAui();
  // What was not sent: kept as it is typed, put back when the task opens again, filled from outside (useUnsent.ts).
  const { root, bar, text, used, setUsed, putBack, marked, hadMarks, remarked } = useUnsent(v.taskId, v.textBack, bridge);
  const [open, setOpen] = useState<string | null>(null);
  const empty = useAuiState((s) => s.composer.isEmpty);
  const attached = useAuiState((s) => s.composer.attachments.length > 0);
  // A task picked under @: its chip leaves the words, and its summary, as the server builds it, joins the attachments.
  const unchip: Unchip = useRef<((id: string) => void) | null>(null);
  const pickTask = async (it: TriggerItem) => {
    unchip.current?.(it.id);
    const s = await bridge.summary(Number(it.id));
    if (!s) return;
    if (aui.composer().getState().attachments.some((a) => a.name === s.name)) return;
    const file = new File([s.text], s.name, { type: "text/markdown" });
    summaries.set(file, Number(it.id));
    aui.composer().addAttachment(file).catch(() => { /* refused: the toast said why */ });
  };
  // The lists behind "@" and "/": what they show for the words typed, and the adapter that asks.
  const at = useAtList(v.plusDisabled, bridge);
  const cmd = useCmdList(v.slash, bridge);
  // Files to attach, from the file chooser or a paste, go through the composer's adapter, which refuses what the agent
  // cannot take (and says why in a toast). The chooser's field stays in the box, not in the + menu: a file chooser
  // takes the window's focus, the menu closes behind it, and a field inside the menu would go with it, and its files
  // with it.
  const picker = useRef<HTMLInputElement>(null);
  const take = (files: File[]) => { for (const f of files) aui.composer().addAttachment(f).catch(() => { /* refused: the toast said why */ }); };
  // A screenshot taken through the browser's own dialog, where the browser allows it; elsewhere a toast says which
  // keys take one and paste it.
  const shot = async () => {
    try { const f = await takeScreenshot(); if (f) take([f]); } catch (e) { bridge.toast((e as Error).message, true); }
  };
  // A paste that holds files (a screenshot, a copied picture) attaches them; one of words alone is left to the input.
  const pasted = (e: ClipboardEvent) => {
    if (v.plusDisabled) return;
    const files = filesIn(e.clipboardData);
    if (!files.length) return;
    e.preventDefault(); e.stopPropagation();
    take(files);
  };
  // "Point at a file": the @ goes into the words, and the input opens its list.
  const point = () => { const t = aui.composer().getState().text; aui.composer().setText(`${t}${t && !/\s$/.test(t) ? " " : ""}@`); };
  const typed = !empty;
  return (
    <ComposerPrimitive.Root ref={root} className="cm-root" onPasteCapture={pasted} onFocusCapture={() => setUsed(true)}
      onKeyDownCapture={(e) => bringBack(e, v.last, !text && !attached, putBack, bridge.toast)}>
      <input ref={picker} id="cm-file" type="file" multiple hidden tabIndex={-1} aria-label="Files or images to attach"
        onChange={(e) => { const files = [...(e.currentTarget.files ?? [])]; e.currentTarget.value = ""; take(files); }} />
      <ComposerPrimitive.AttachmentDropzone className="cm-drop">
        <div id="queue" className="queue-list" aria-live="polite">
          {v.queue.items.length > 1 ? <div className="q-head dim small">{v.queue.head}</div> : null}
          {v.queue.items.map((x, i) => <QueueRow key={x.id} x={x} i={i} n={v.queue.items.length} v={v} bridge={bridge} />)}
        </div>
        <span className="sr-only" role="status">{marked ? `${marked === 1 ? "One place you marked goes" : `${marked} places you marked go`} with this message` : hadMarks.current ? "No marked place goes with this message" : ""}</span>
        <div id="cm-chips" className="cm-chips" hidden={!attached}>
            <ComposerPrimitive.Attachments>
              {({ attachment }) => { const mark = markOf(attachment.file); return mark ? (
                <MarkChip mark={mark} onRemark={(remark) => remarked(attachment.file!, { ...mark, remark })} />
              ) : (
                <AttachmentPrimitive.Root className={attachment.file && picked.get(attachment.file)?.url ? "cm-chip pic" : "cm-chip"} title={attachment.name} data-task={attachment.file ? summaries.get(attachment.file) : undefined}>
                  {attachment.file && picked.get(attachment.file)?.url ? <Thumb url={picked.get(attachment.file)!.url!} name={attachment.name} />
                    : attachment.file && summaries.has(attachment.file) ? <span className="ic" title="A task's summary"><ListTodo className="size-3.5" aria-hidden="true" /></span>
                    : <span className="ic">{chipLetters(attachment.name)}</span>}
                  <span className="nm"><AttachmentPrimitive.Name /></span>
                  <AttachmentPrimitive.Remove aria-label={`Take ${attachment.name} off the message`}>×</AttachmentPrimitive.Remove>
                </AttachmentPrimitive.Root>
              ); }}
            </ComposerPrimitive.Attachments>
        </div>
        {v.sends ? <SendsNotice text={v.sends} onAside={async () => { const t = aui.composer().getState().text; if (await bridge.aside(t) && aui.composer().getState().text === t) aui.composer().setText(""); }} /> : null}
        <ComposerPrimitive.TriggerPopoverRoot>
          <LexicalComposerInput id="followup" className="cm-input" aria-label="Message" placeholder={v.placeholder} formatter={formatter} directiveChip={Chip}
            submitMode={matchMedia("(pointer: coarse)").matches ? "ctrlEnter" : "enter"} cancelOnEscape><TaskUnchip to={unchip} /><CursorLast /></LexicalComposerInput>
          <ComposerPrimitive.TriggerPopover char="/" adapter={cmd.adapter} className="cm-pop">
            <ComposerPrimitive.TriggerPopover.Action formatter={formatter} removeOnExecute={false}
              onExecute={(it) => { if (it.type === "ours") { aui.composer().setText(""); bridge.ours(it.id); } }} />
            <Pop kind="slash" on={used}><ComposerPrimitive.TriggerPopoverItems>{(list) => (list.length ? cmd.list(list) : <div className="empty">No command matches.</div>)}</ComposerPrimitive.TriggerPopoverItems></Pop>
          </ComposerPrimitive.TriggerPopover>
          <ComposerPrimitive.TriggerPopover char="@" adapter={at.adapter} className="cm-pop">
            <ComposerPrimitive.TriggerPopover.Directive formatter={formatter} onInserted={(it) => { if (it.type === "task") void pickTask(it); }} />
            <Pop kind="at" on={used}>
              <ComposerPrimitive.TriggerPopoverItems>
                {(list) => (list.length ? at.list(list) : <>{at.files.why ? <div className="g">{at.files.why}</div> : null}<div className="empty">No file or task matches.</div></>)}
              </ComposerPrimitive.TriggerPopoverItems>
            </Pop>
          </ComposerPrimitive.TriggerPopover>
        </ComposerPrimitive.TriggerPopoverRoot>
        <div className="cm-bar" ref={bar}>
          <PlusMenu plusDisabled={v.plusDisabled} attachSub={v.plus.attachSub} open={open} setOpen={setOpen}
            onFiles={() => picker.current?.click()} onShot={() => void shot()} onPoint={point} />
          <ModeMenu mode={v.mode} modeMenu={v.modeMenu} when={v.when} closed={v.closed} bridge={bridge} open={open} setOpen={setOpen} />
          <span className="grow" />
          {v.ctx ? <CtxMenu ctx={v.ctx} closed={v.closed} bridge={bridge} open={open} setOpen={setOpen} /> : null}
          <AgentMenu agent={v.agent} bridge={bridge} open={open} setOpen={setOpen} />
          <ModelMenu model={v.model} closed={v.closed} modelMenu={v.modelMenu} when={v.when} agentMain={v.agent.main} bridge={bridge} open={open} setOpen={setOpen} />
          {v.effort ? <EffortMenu effort={v.effort} closed={v.closed} efforts={v.modelMenu.efforts} when={v.when} bridge={bridge} open={open} setOpen={setOpen} /> : null}
          {/* Words spoken go into the box, after what is there, to be read over and sent. */}
          <MicButton id="cm-mic" className="cm-tb round" clear=".cm-root" disabled={v.closed}
            onWords={(t) => aui.composer().setText(joinSpoken(aui.composer().getState().text, t))} />
          {v.running && !typed
            ? <ComposerPrimitive.Cancel id="cm-stop" className="cm-send stop" aria-label="Stop the agent" title="Stop the agent (Esc)"><i /></ComposerPrimitive.Cancel>
            : <ComposerPrimitive.Send id="followup-send" className={`cm-send${v.running ? " queue" : ""}`} aria-label="Send" title={v.sendTitle} disabled={v.disabled || !typed}>↑</ComposerPrimitive.Send>}
        </div>
      </ComposerPrimitive.AttachmentDropzone>
    </ComposerPrimitive.Root>
  );
}

function App({ store, bridge }: { store: Store; bridge: Bridge }) {
  const [v, setV] = useState<View>(store.view!);
  useEffect(() => store.listen(setV), [store]);
  const vRef = useRef(v); vRef.current = v;
  // The box empties as a message goes; a message the page refused comes back into it, to be fixed and sent again.
  const send = async (m: AppendMessage) => {
    stopDictation();
    const [text, a] = body(m), task = vRef.current.taskId;
    const files = (m.attachments ?? []).flatMap((x) => (x.file ? [x.file] : []));
    const over = onItsWay(task, text, marksIn(files));
    let went = false;
    try { went = await bridge.send(text, a); } finally { over(); }
    if (went) return;
    const out = takenOut();
    for (const f of files) { const p = picked.get(f), mark = markOf(f); if (p) picked.set(f, mended(p, out)); if (mark) setMark(f, mendedMark(mark, out)); }
    giveBack(task, { text: out(text), files });
    throw new Error("not sent");
  };
  // Workroom keeps the waiting messages itself: a message sent while the agent works joins its queue there.
  const queue: ExternalThreadQueueAdapter = useMemo(() => {
    const items = v.queue.items.map((x) => ({ id: String(x.id), prompt: x.text, parts: [{ type: "text" as const, text: x.text }] }));
    return {
      items, steerItems: [],
      enqueue: (m) => { void send(m).catch(() => {}); },
      steer: (m) => { void send(m).catch(() => {}); },
      move: (id, p) => { if (p.lane === "steer") void bridge.queue(Number(id), "now"); },
      edit: (id, m) => { void bridge.queue(Number(id), "edit", { text: body(m)[0] }); },
      remove: (id) => { void bridge.queue(Number(id), "drop"); },
    };
  }, [v.queue]);
  const adapter = useMemo(() => attachments(bridge), [bridge]);
  const runtime = useExternalStoreRuntime({
    messages: NONE, isRunning: v.running, isDisabled: v.disabled, convertMessage: (m: ThreadMessageLike) => m,
    onNew: send, onCancel: async () => bridge.stop(), queue, adapters: { attachments: adapter },
  });
  return <AssistantRuntimeProvider runtime={runtime}><Box v={v} bridge={bridge} /></AssistantRuntimeProvider>;
}

// The conversation is drawn by the page; this box holds none of it.
const NONE: ThreadMessageLike[] = [];

class Store {
  view: View | null = null;
  private fns = new Set<(v: View) => void>();
  listen(fn: (v: View) => void) { this.fns.add(fn); return () => { this.fns.delete(fn); }; }
  set(v: View) { this.view = v; for (const fn of this.fns) fn(v); }
}


// The box as a part of a React page: the page hands it the view and the actions, and it keeps the rest. Give it a key
// of the task's id, so nothing typed for one task goes to another.
export function ChatBox({ view, bridge }: { view: View; bridge: Bridge }) {
  const store = useMemo(() => { const s = new Store(); s.view = view; return s; }, []); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => { store.set(view); }, [view, store]);
  return <App store={store} bridge={bridge} />;
}
