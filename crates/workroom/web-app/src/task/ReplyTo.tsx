// "Reply to this": the small button beside words that were just marked, and the box for a remark that it opens. The remark
// goes above the reply box of its task (`addMark`), with the message that is written there, or at once.
import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { createPortal } from "react-dom";
import { Quote } from "lucide-react";
import { Button } from "@/components/ui/button";
import { logAction } from "@/components/workbench/log";
import { Remark } from "@/components/app/remark";
import { addMark } from "../chat/drafts";
import { useKey, useKeyWords, withKeys } from "../lib/keys";
import type { Mark } from "../lib/marks";
import { toast } from "../lib/toast";
import type { Found } from "./marking";

/** `root`: what the words stand in. `open`: opens the box, for a part with keys of its own. `held`: told while words are
 *  marked, so that nothing moves them. */
export function ReplyTo({ task, found, root, open, held }: {
  task: number; found: Found | null; root: RefObject<HTMLElement | null>; open?: RefObject<(() => void) | null>; held?: (on: boolean) => void;
}) {
  const [asked, setAsked] = useState<Found | null>(null);
  const keys = useKeyWords("mark");
  // One box at a time: where another one is open, with words written in it, those come first.
  const begin = () => {
    const other = document.getElementById("remark-words");
    if (other) other.focus(); else if (found && !asked) setAsked(found);
  };
  useKey("mark", begin);
  if (open) open.current = begin;
  const on = !!found || !!asked;
  const tell = useRef(held); tell.current = held;
  useEffect(() => { tell.current?.(on); return () => tell.current?.(false); }, [on]);
  useEffect(() => asked?.show(), [asked]);
  // What the words stand in can go while a remark is written: the agent ends a turn and the file is read anew. The remark
  // is not lost then: it joins the message with its words, once it is known whether the reply box is still there.
  const writing = useRef<Mark | null>(null);
  useEffect(() => { writing.current = null; }, [asked]);
  useEffect(() => () => {
    const mark = writing.current;
    if (mark?.remark) setTimeout(() => { if (addMark(task, mark, false)) toast("What you were writing about those words is in your reply. Nothing is sent until you send it."); });
  }, [task]);
  const go = (remark: string, send: boolean) => {
    if (!asked) return;
    if (!addMark(task, { ...asked.mark, remark: remark.trim() }, send)) return;
    logAction("mark.add", { kind: asked.mark.at.kind, chars: asked.mark.words.length, send });
    setAsked(null);
    asked.clear();
  };
  const label = withKeys("Reply to this", keys);
  return (
    <>
      {found && !asked ? <Beside found={found} root={root}>
        <Button type="button" id="reply-to" size="sm" className="wb-press h-8 rounded-full px-3 shadow-lg pointer-coarse:h-11 pointer-coarse:px-5" title={label} aria-label={label}
          onPointerDown={(e) => e.preventDefault()} onClick={begin}><Quote aria-hidden />Reply to this</Button>
      </Beside> : null}
      {asked ? <Remark mark={asked.mark} at={asked.at} onClose={() => setAsked(null)} onRemark={(r) => { writing.current = { ...asked.mark, remark: r.trim() }; }} onAdd={(r) => go(r, false)} onSend={(r) => go(r, true)} /> : null}
    </>
  );
}

// Just below the end of the words, inside what shows them. On a touch screen the browser has its handles and its own menu
// there: the button stands on the reply box instead, or at the bottom where there is none.
function Beside({ found, root, children }: { found: Found; root: RefObject<HTMLElement | null>; children: React.ReactNode }) {
  const el = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const put = () => {
      const me = el.current, r = found.at(), all = root.current?.getBoundingClientRect();
      if (!me || !all) return;
      const w = me.offsetWidth, h = me.offsetHeight;
      let left: number, top: number;
      if (matchMedia("(pointer: coarse)").matches) {
        const box = root.current!.parentElement?.querySelector(".composer")?.getBoundingClientRect();
        left = (innerWidth - w) / 2;
        top = box && box.top < innerHeight - h ? box.top + 6 : innerHeight - h - 12;
      } else {
        const from = Math.max(all.top, 0), to = Math.min(all.bottom, innerHeight);
        // Scrolled away, the words have no button; it is back with them.
        me.hidden = !r || r.bottom < from || r.top > to;
        if (!r || me.hidden) return;
        left = Math.min(r.right - 16, all.right - w - 8);
        top = Math.min(r.bottom + 6, to - h - 4);
      }
      me.style.left = `${Math.max(8, Math.min(left, innerWidth - w - 8))}px`;
      me.style.top = `${Math.max(8, top)}px`;
    };
    put();
    addEventListener("scroll", put, { capture: true, passive: true }); addEventListener("resize", put);
    return () => { removeEventListener("scroll", put, { capture: true }); removeEventListener("resize", put); };
  }, [found, root]);
  return createPortal(<div ref={el} className="kit fixed z-40">{children}</div>, document.body);
}
