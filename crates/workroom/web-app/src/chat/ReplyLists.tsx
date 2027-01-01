// The lists the reply box opens behind "@" and "/": what each shows for the words typed after it, and the popover they
// stand in. The rules of what they find are in replyRules.ts; the call of the server's file search stays with the "@"
// list, and the answer that belongs to the words asked stands beside it.
import { useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { ComposerPrimitive, type TriggerAdapter, type TriggerItem, unstable_useTriggerPopoverScopeContext as usePopover } from "@assistant-ui/react";
import { ListTodo } from "lucide-react";
import { StatePill } from "../task/pills";
import { atFound, filesHead, slashFound, tasksHead } from "./replyRules";
import type { Bridge, PastTask, View } from "./boxTypes";

// `on` is false until the person is in the box: words put back in it that end in a / or @ open no list by themselves.
export function Pop({ kind, on, head, children }: { kind: string; on: boolean; head?: ReactNode; children: ReactNode }) {
  const { open } = usePopover();
  return open && on ? <PopList kind={kind} head={head}>{children}</PopList> : null;
}
function PopList({ kind, head, children }: { kind: string; head?: ReactNode; children: ReactNode }) {
  // A / or @ list: no taller than the room above the box, so on a short screen it does not run off the top.
  // assistant-ui draws a closed list's children too (its behaviour lives there), so the list itself shows only when open.
  const el = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const box = el.current?.closest(".composer");
    if (el.current && box) el.current.style.maxHeight = `${Math.max(120, Math.min(460, Math.round(box.getBoundingClientRect().top) - 12))}px`;
  });
  return <div ref={el} id="cm-menu" data-menu={kind} className="cm-menu trig">{head}{children}</div>;
}

const items = (list: readonly TriggerItem[], ico: (it: TriggerItem) => string, attr: string, from = 0) => list.map((it, i) => (
  <ComposerPrimitive.TriggerPopoverItem key={`${it.type}:${it.id}`} item={it} index={from + i} className="o" {...{ [attr]: it.id }}>
    <span className="ico">{ico(it)}</span><div>{it.label}{it.description ? <small>{it.description}</small> : null}</div>
  </ComposerPrimitive.TriggerPopoverItem>
));

// The list behind "@": the words it was asked, the answer that belongs to them, and the tasks they stand for.
export function useAtList(plusDisabled: boolean, bridge: Bridge) {
  const [files, setFiles] = useState<{ q: string; list: { path: string; changed?: boolean }[]; why?: string }>({ q: "\u0000", list: [] });
  const asked = useRef("\u0000");
  // The tasks the list shows now, by number, for the rows to draw them.
  const pastTasks = useRef(new Map<string, PastTask>());
  const adapter: TriggerAdapter = useMemo(() => ({
    categories: () => [],
    categoryItems: () => [],
    search: (q: string) => {
      if (asked.current !== q) {
        asked.current = q;
        bridge.files(q).then((r) => { if (asked.current === q) setFiles({ q, list: r?.files ?? [], why: r?.why }); });
      }
      const { items: found, tasks } = atFound(q, files.list, plusDisabled ? [] : bridge.tasks(q), plusDisabled);
      pastTasks.current = new Map(tasks.map((t) => [String(t.id), t]));
      return found;
    },
  }), [files, bridge, plusDisabled]);
  // A task under @: its title, then its project and where it stands, as the page's lists show them.
  const taskRows = (list: readonly TriggerItem[], from: number) => list.map((it, i) => {
    const t = pastTasks.current.get(it.id);
    return (
      <ComposerPrimitive.TriggerPopoverItem key={`task:${it.id}`} item={it} index={from + i} className="o" data-task={it.id}>
        <span className="ico"><ListTodo className="size-3.5" aria-hidden="true" /></span>
        <div className="min-w-0 flex-1">
          <span className="block truncate">{it.label}</span>
          <small className="flex min-w-0 items-center gap-1.5"><span className="truncate">{it.description}</span>{t ? <StatePill task={t.task} /> : null}</small>
        </div>
      </ComposerPrimitive.TriggerPopoverItem>
    );
  });
  const list = (shown: readonly TriggerItem[]) => {
    const found = shown.filter((x) => x.type === "file"), tasks = shown.filter((x) => x.type === "task");
    return (
      <>
        {tasks.length ? <><div className="g">{tasksHead(asked.current)} · their summary goes with your message</div>{taskRows(tasks, 0)}<hr /></> : null}
        <div className="g">{filesHead(files.q, files.why)}</div>
        {found.length ? items(found, (it) => (it.id.endsWith("/") ? "▤" : (it.id.split(".").pop() ?? "").slice(0, 3)), "data-path", tasks.length) : <div className="empty">No file matches.</div>}
      </>
    );
  };
  return { adapter, files, list };
}

// The list behind "/": Workroom's own commands first, then the agent's.
export function useCmdList(slash: View["slash"], bridge: Bridge) {
  const adapter: TriggerAdapter = useMemo(() => ({
    categories: () => [],
    categoryItems: () => [],
    search: (q: string) => slashFound(slash, q, bridge.usable),
  }), [slash, bridge]);
  const list = (shown: readonly TriggerItem[]) => {
    const ours = shown.filter((x) => x.type === "ours"), theirs = shown.filter((x) => x.type !== "ours");
    return (
      <>
        {ours.length ? <div className="g">Workroom</div> : null}
        {items(ours, () => "/", "data-cmd")}
        {theirs.length ? <>{ours.length ? <hr /> : null}<div className="g">{slash.theirsHead}</div></> : null}
        {items(theirs, () => "/", "data-cmd")}
      </>
    );
  };
  return { adapter, list };
}
