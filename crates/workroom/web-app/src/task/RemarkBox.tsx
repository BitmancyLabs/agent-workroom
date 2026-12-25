// The small box beside marked words: what the person says about them, which may be nothing. It stands at the words and
// goes with them as the page scrolls; on a touch screen it stands at the top, where no keyboard comes over it.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { MOST_WORDS, placeWords, type RemarkProps } from "../lib/marks";

const TOUCH = "(pointer: coarse), (max-width: 640px)";

export function RemarkBox({ mark, at, onClose, onAdd, onSend, onRemark, onRemove, onGo }: RemarkProps) {
  const box = useRef<HTMLDivElement>(null), field = useRef<HTMLTextAreaElement>(null);
  const [remark, setRemark] = useState(mark.remark);
  const done = () => (onAdd ? onAdd(remark) : onClose());
  const place = useRef(at); place.current = at;
  useLayoutEffect(() => {
    const el = box.current!;
    const put = () => {
      const touch = matchMedia(TOUCH).matches, r = touch ? undefined : place.current();
      el.dataset.at = touch ? "top" : "words";
      if (touch) { el.style.left = el.style.top = ""; return; }
      if (!r) return;
      const w = el.offsetWidth, h = el.offsetHeight, below = r.bottom + 8;
      el.style.left = `${Math.max(8, Math.min(r.left, innerWidth - w - 8))}px`;
      el.style.top = `${Math.max(8, below + h <= innerHeight - 8 ? below : Math.min(r.top - h - 8, innerHeight - h - 8))}px`;
    };
    put();
    const size = new ResizeObserver(put); size.observe(el);
    addEventListener("scroll", put, { capture: true, passive: true }); addEventListener("resize", put);
    return () => { size.disconnect(); removeEventListener("scroll", put, { capture: true }); removeEventListener("resize", put); };
  }, []);
  // The keyboard goes back to where it was; words that were written are not lost by a press beside the box.
  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    field.current!.focus({ preventScroll: true });
    const inside = box.current!;
    return () => { if (before?.isConnected && (inside.contains(document.activeElement) || document.activeElement === document.body)) before.focus({ preventScroll: true }); };
  }, []);
  const kept = !!onAdd && !!remark.trim();
  useEffect(() => {
    const beside = (e: PointerEvent) => { if (!kept && !box.current?.contains(e.target as Node)) onClose(); };
    document.addEventListener("pointerdown", beside, true);
    return () => document.removeEventListener("pointerdown", beside, true);
  });
  const words = <>{mark.words}{mark.cut ? <span className="text-muted-foreground">{" … (cut here)"}</span> : null}</>;
  const said = `block max-h-28 w-full overflow-y-auto border-l-2 border-primary pl-2.5 text-left text-[13px] whitespace-pre-wrap wrap-anywhere ${mark.at.kind === "lines" ? "font-mono text-xs" : ""}`;
  return (
    <div ref={box} id="remark" role="dialog" aria-label={onAdd ? "Reply to this" : "A place you reply to"} data-slot="remark-content" data-open=""
      className="kit wb-lift fixed z-50 grid w-80 gap-2.5 rounded-2xl bg-popover p-3 text-sm text-popover-foreground data-[at=top]:inset-x-2 data-[at=top]:top-[calc(env(safe-area-inset-top)+8px)] data-[at=top]:w-auto"
      onKeyDown={(e) => { if (e.key === "Escape") { e.stopPropagation(); e.preventDefault(); onClose(); } }}>
      {onGo ? <button type="button" data-go="" title="Go to the place" onClick={onGo} className={`${said} rounded-none border-y-0 border-r-0 bg-transparent py-0 hover:underline focus-visible:outline-2 focus-visible:outline-ring`}>{words}</button>
        : <blockquote className={`${said} m-0`}>{words}</blockquote>}
      <span className="text-xs text-muted-foreground wrap-anywhere">{placeWords(mark)}</span>
      <Textarea ref={field} id="remark-words" rows={2} maxLength={MOST_WORDS} value={remark} className="max-h-40 border-solid" aria-label="What you say about these words"
        placeholder="What about it? This may stay empty."
        onChange={(e) => { setRemark(e.target.value); onRemark?.(e.target.value); }}
        onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing && !matchMedia("(pointer: coarse)").matches) { e.preventDefault(); done(); } }} />
      <div className="flex items-center justify-end gap-2">
        {onRemove ? <Button type="button" id="remark-remove" variant="ghost" size="sm" className="mr-auto h-9 rounded-full px-3 pointer-coarse:h-10" onClick={onRemove}>Take it out</Button>
          : <Button type="button" id="remark-close" variant="ghost" size="sm" className="mr-auto h-9 rounded-full px-3 pointer-coarse:h-10" onClick={onClose}>Cancel</Button>}
        {onSend ? <Button type="button" id="remark-send" variant="outline" size="sm" title="Send it now, with what is typed in the reply box" className="wb-press h-9 rounded-full px-4 pointer-coarse:h-10" onClick={() => onSend(remark)}>Send</Button> : null}
        <Button type="button" id="remark-add" size="sm" title={onAdd ? "It goes with your next message" : undefined} className="wb-press h-9 rounded-full px-4 pointer-coarse:h-10" onClick={done}>{onAdd ? "Add" : "Done"}</Button>
      </div>
    </div>
  );
}
