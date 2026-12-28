// The one page beside an open task: on its right where there is room for both, over it as a sheet where there is not (a
// narrow window, a phone). It is the same page as in the main place, in a container of its own, so it lays itself out by
// the width it has here. The address says which page it is (lib/route.ts); lib/beside.ts opens, puts aside and closes it.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Maximize2, Minus, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { logAction } from "@/components/workbench/log";
import { useIsMobile } from "@/hooks/use-mobile";
import { NarrowPlace, PHONE_PX, useNarrow } from "@/hooks/use-narrow";
import { cn } from "@/lib/utils";
import { closeBeside, putAside, takeFocus } from "../lib/beside";
import { useHere } from "../lib/here";
import { escapeTaken } from "../lib/overlay";
import { go, InBeside, InSight, useNav, type Beside as Place } from "../lib/route";
import { nameOfPlace } from "./places";
import { frameClass, pageOf, PlaceView } from "./PlaceView";

// How wide the person made it, kept in this browser; until then it takes 45% of the room.
const WIDTH_KEY = "workroom.beside";
const LEAST = 360, STEP = 24, DIVIDER = 8;
/** What the conversation keeps. */
const CONVERSATION = 400;
const readWidth = () => { try { return Number(localStorage.getItem(WIDTH_KEY)) || 0; } catch { return 0; } };
function keepWidth(px: number) {
  try { if (px) localStorage.setItem(WIDTH_KEY, String(px)); else localStorage.removeItem(WIDTH_KEY); } catch { /* kept for this visit only */ }
}

export function Beside({ beside, over }: { beside: Place; over: boolean }) {
  return <InBeside.Provider value={true}><Frame beside={beside} over={over} /></InBeside.Provider>;
}

function Frame({ beside: { where, aside, route }, over }: { beside: Place; over: boolean }) {
  const here = useHere();
  const nav = useNav();
  const phone = useIsMobile();
  const frame = useRef<HTMLElement>(null);
  const [body, setBody] = useState<HTMLDivElement | null>(null);
  const narrow = useNarrow(body, PHONE_PX);
  const [width, setWidth] = useState(readWidth);
  const { icon: Ic, words } = nameOfPlace(route, here);

  const page = pageOf(route);
  useLayoutEffect(() => { body?.scrollTo({ top: 0 }); }, [body, page]);
  // Opened or brought back by the person, it takes the keyboard; put aside, the button that brings it back does.
  useEffect(() => { if (takeFocus()) (aside ? document.getElementById("t-aside") : frame.current)?.focus({ preventScroll: true }); }, [aside, route]);

  // Escape closes it, unless something open over it takes the key, or the person is somewhere else: writing in a reply
  // box, where Escape stops the agent, or in the conversation. In a field with words it first only leaves the field.
  useEffect(() => {
    if (aside) return;
    const esc = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || escapeTaken(e)) return;
      const at = e.target instanceof HTMLElement ? e.target : null;
      const inside = !!at && !!frame.current?.contains(at);
      if (at?.closest(".composer") || (at && !inside && at !== document.body)) return;
      if (inside && ((at instanceof HTMLTextAreaElement || (at instanceof HTMLInputElement && !["checkbox", "radio", "button"].includes(at.type))) ? at.value : at.isContentEditable)) {
        frame.current!.focus({ preventScroll: true });
        return;
      }
      logAction("beside.close");
      closeBeside();
    };
    window.addEventListener("keydown", esc);
    return () => window.removeEventListener("keydown", esc);
  }, [aside]);

  // A link in it opens beside too, also one in a menu or a window of it, which React hears here as well.
  const link = (e: React.MouseEvent) => {
    if (e.defaultPrevented || e.button || e.ctrlKey || e.metaKey || e.shiftKey || e.altKey || !(e.target instanceof Element)) return;
    const a = e.target.closest<HTMLAnchorElement>('a[href^="#"]:not([target])');
    if (!a) return;
    e.preventDefault();
    nav.go(a.getAttribute("href")!.slice(1));
  };

  const act = (id: string, Icon: typeof X, title: string, label: string, does: () => void) => (
    <Button id={`beside-${id}`} variant="ghost" size="icon" className="size-8 flex-none text-muted-foreground max-[640px]:size-10" title={title} aria-label={label}
      onClick={() => { logAction(`beside.${id}`); does(); }}><Icon /></Button>
  );
  return (
    <>
      {over && !aside ? <div data-beside-scrim className="absolute inset-0 z-20 bg-(--scrim)" onClick={() => { logAction("beside.aside"); putAside(); }} /> : null}
      {over || aside ? null : <Divider width={width} setWidth={setWidth} />}
      <section id="beside" data-place="beside" ref={frame} tabIndex={-1} aria-label={`Beside the conversation: ${words}`} inert={aside} onClick={link}
        style={over ? undefined : { width: `clamp(${LEAST}px, ${width ? `${width}px` : "45%"}, calc(100% - ${CONVERSATION + DIVIDER}px))` }}
        // Aside, it stays drawn at its width, out of sight, so that it comes back as it was left.
        className={cn("@container/main flex min-h-0 min-w-0 flex-none flex-col overflow-hidden bg-background outline-none", aside && "invisible",
          over ? "absolute z-20 border border-border shadow-xl" : aside && "absolute inset-y-0 right-0",
          over && (phone ? "inset-x-0 bottom-0 top-3 rounded-t-2xl border-x-0 border-b-0" : "inset-y-0 right-0 w-[min(720px,calc(100%-48px))] border-y-0 border-r-0"))}>
        <header className="kit flex h-11 flex-none items-center gap-1 border-b border-border/70 pl-4 pr-2">
          <Ic className="size-4 flex-none text-muted-foreground" />
          <span id="beside-title" className="ml-1 min-w-0 flex-1 truncate text-sm font-semibold" title={words}>{words}</span>
          {act("full", Maximize2, "Open in full, in place of the conversation", `Open ${words} in full`, () => go(where))}
          {act("aside", Minus, "Put aside: a button above the reply box brings it back", `Put ${words} aside`, putAside)}
          {act("close", X, "Close (Escape)", `Close ${words}`, closeBeside)}
        </header>
        <NarrowPlace value={narrow}><div id="beside-main" ref={setBody} className={frameClass(route, narrow)}><InSight value={!aside}><PlaceView route={route} /></InSight></div></NarrowPlace>
      </section>
    </>
  );
}

// The line between the two: dragged with the mouse or a finger, or moved with the arrow keys; a double click gives the
// width back to the page.
function Divider({ width, setWidth }: { width: number; setWidth: (px: number) => void }) {
  const line = useRef<HTMLDivElement>(null);
  const [now, setNow] = useState({ px: LEAST, most: LEAST });
  const most = () => Math.max(LEAST, (line.current?.parentElement?.clientWidth ?? 0) - CONVERSATION - DIVIDER);
  // The page it moves is drawn right after it.
  const besideIt = () => line.current!.nextElementSibling as HTMLElement;
  useLayoutEffect(() => {
    const el = besideIt();
    const look = () => setNow({ px: Math.round(el.offsetWidth), most: most() });
    const ro = new ResizeObserver(look);
    ro.observe(el);
    ro.observe(el.parentElement!);
    look();
    return () => ro.disconnect();
  }, []);
  const to = (px: number) => Math.round(Math.min(most(), Math.max(LEAST, px)));
  const set = (px: number) => { setWidth(px); keepWidth(px); };
  const drag = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button) return;
    e.preventDefault();
    const el = e.currentTarget, right = besideIt().getBoundingClientRect().right, off = el.getBoundingClientRect().right - e.clientX;
    let px = 0;
    el.focus({ preventScroll: true });
    el.setPointerCapture(e.pointerId);
    const move = (m: PointerEvent) => { px = to(right - m.clientX - off); setWidth(px); };
    const end = () => { el.removeEventListener("pointermove", move); el.removeEventListener("lostpointercapture", end); if (px) { keepWidth(px); logAction("beside.width", { px }); } };
    el.addEventListener("pointermove", move);
    el.addEventListener("lostpointercapture", end);
  };
  const keys = (e: React.KeyboardEvent) => {
    const px = { ArrowLeft: now.px + STEP, ArrowRight: now.px - STEP, Home: LEAST, End: now.most }[e.key];
    if (px === undefined) return;
    e.preventDefault();
    set(to(px));
  };
  return (
    <div id="beside-divider" ref={line} role="separator" tabIndex={0} aria-orientation="vertical" aria-label="Width of the page beside the conversation" aria-controls="beside"
      aria-valuemin={LEAST} aria-valuemax={now.most} aria-valuenow={now.px} aria-valuetext={`${now.px} pixels`} title="Drag to make it wider or narrower; double-click for the usual width"
      className="group/divider flex w-2 flex-none cursor-col-resize touch-none justify-center outline-none" onPointerDown={drag} onKeyDown={keys} onDoubleClick={() => { if (width) set(0); }}>
      <span className="w-px bg-border transition-colors duration-(--wb-dur-micro) group-hover/divider:w-0.5 group-hover/divider:bg-ring group-focus-visible/divider:w-1 group-focus-visible/divider:bg-ring group-active/divider:bg-ring" />
    </div>
  );
}
