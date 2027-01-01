// The one card of what waits on the person: the Overview, Needs you, a task's own folder ask, proposals and held
// messages all draw it. From the top: an icon (the card's only colour), what it is, its project and how long ago; the
// title; where it came from; the text, folded when it is long; and the buttons under a thin line, the main one first.
import { useLayoutEffect, useRef, useState, type ComponentProps, type ComponentType, type FocusEvent, type ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { ago } from "../lib/time";
import { WRITTEN_OUT, writtenOut } from "../lib/unseen";

/** amber: an agent is paused until you answer; red: a failed turn; green: work to finish; blue: a suggested task;
 *  grey: an agent replied. */
export type WaitTone = "amber" | "red" | "green" | "blue" | "grey";
const TONES: Record<WaitTone, string> = {
  amber: "bg-wb-s-amber-bg text-wb-s-amber", red: "bg-wb-s-red-bg text-wb-s-red", green: "bg-wb-s-green-bg text-wb-s-green",
  blue: "bg-wb-s-blue-bg text-wb-s-blue", grey: "bg-muted text-muted-foreground",
};

// One card is at most about 48rem wide, and two side by side twice that.
export const widest = (n: number) => (n <= 1 ? "max-w-3xl" : n === 2 ? "max-w-[97rem]" : "");

/** Cards side by side, as many as fit at about 24rem each. A card takes two rows of the grid, its words and its
 *  buttons, so the buttons of cards side by side are at one height. */
export function CardGrid({ n, className, ...props }: ComponentProps<"div"> & { n: number }) {
  return <div {...props} className={cn("grid min-w-0 grid-cols-[repeat(auto-fit,minmax(min(24rem,100%),1fr))] gap-4", widest(n), className)} />;
}

export function WaitCard({ tone, icon: Icon, kind, project, ts, title, from, children, actions, later, className, ...props }: Omit<ComponentProps<"div">, "title"> & {
  tone: WaitTone; icon: ComponentType<{ className?: string }>; kind: string; project?: string; ts?: number | null;
  title: ReactNode; from?: ReactNode; actions: ReactNode; later?: ReactNode; [data: `data-${string}`]: unknown;
}) {
  return (
    <div {...props} className={cn("need wb-lift row-span-2 grid min-w-0 grid-cols-[minmax(0,1fr)] grid-rows-subgrid gap-0 rounded-2xl border border-border bg-card text-card-foreground", className)}>
      <div className="flex min-w-0 flex-col gap-3 p-5 pb-4 [&_.ask-new]:m-0 [&_.ask-writes]:m-0">
        <div className="flex items-start gap-3">
          <span data-tone={tone} className={cn("grid size-9 flex-none place-items-center rounded-xl", TONES[tone])}><Icon className="size-4.5" /></span>
          <div className="min-w-0 flex-1">
            <div className="need-kind text-sm font-semibold leading-5">{kind}</div>
            {project ? <div className="truncate text-xs text-muted-foreground" title={project}>{project}</div> : null}
          </div>
          {ts ? <span className="age wb-num flex-none text-xs leading-5 text-muted-foreground">{`${ago(ts)} ago`}</span> : null}
        </div>
        <div className="flex min-w-0 flex-col gap-1">
          <h3 className="m-0 text-balance font-display text-base font-semibold leading-snug tracking-tight wrap-anywhere">{typeof title === "string" ? writtenOut(title) : title}</h3>
          {typeof title === "string" ? <SaysOut of={title} /> : null}
          {from ? <div className="text-xs text-muted-foreground wrap-anywhere">{from}</div> : null}
        </div>
        {children}
      </div>
      <div className="need-actions flex flex-wrap items-start gap-1.5 border-0 border-t border-solid border-border px-5 py-3.5">{actions}{later}</div>
    </div>
  );
}

/** Where a card came from: "From the agent on usage data", the task's name a link to it. */
export function FromTask({ who = "the agent", id, title, className }: { who?: string; id: number; title?: string; className?: string }) {
  return <>{`From ${who} on `}<a data-slot="from" href={`#task-${id}`} className={cn("rounded-sm font-medium text-foreground underline decoration-border underline-offset-2 hover:decoration-current focus-visible:outline-2 focus-visible:outline-ring", className)}>{title ? writtenOut(title) : `item ${id}`}</a></>;
}

/** A button of the card's bottom row. The main one is filled; words too long for the card wrap, so none is cut. */
export function CardButton({ main, quiet, className, ...props }: ComponentProps<typeof Button> & { main?: boolean; quiet?: boolean }) {
  return <Button type="button" variant={main ? "default" : quiet ? "ghost" : "outline"} {...props}
    className={cn("wb-press h-auto min-h-10 max-w-full shrink whitespace-normal rounded-full py-1.5 wrap-anywhere", main ? "px-4" : "px-3", className)} />;
}

// Five lines of 20 px show; text up to a line and a half longer than that is shown whole rather than folded for so little.
const LINE = 20, SHOWN = 5, SLACK = 30;
// Text a person reads to decide (a file to be written, an edit) shows up to twelve lines, fewer in a low window, so that
// the card's buttons stay in sight under it.
const tallLines = () => Math.max(SHOWN, Math.min(12, Math.floor((window.innerHeight * 0.28) / LINE)));

/** A card's text: its first lines, fading out, with Show all when there is more. Nothing in it scrolls, and nothing is
 *  ever cut without Show all there to say so. */
export function Fold({ children, className, tall = false }: { children: ReactNode; className?: string; tall?: boolean }) {
  const shown = (tall ? tallLines() : SHOWN) * LINE;
  const box = useRef<HTMLDivElement>(null), words = useRef<HTMLDivElement>(null);
  const [long, setLong] = useState(false);
  const [open, setOpen] = useState(false);
  // Measured again whenever its width or its words change, and when a view that was hidden shows.
  useLayoutEffect(() => {
    const el = words.current;
    if (!el) return;
    const see = () => { if (el.offsetWidth) setLong(el.offsetHeight > shown + SLACK); };
    see();
    const o = new ResizeObserver(see);
    o.observe(el);
    return () => o.disconnect();
  }, [shown]);
  // A link further down, reached with the keyboard, opens the text: the focus is never on something out of sight.
  const reach = (e: FocusEvent) => { if (box.current && e.target.getBoundingClientRect().bottom > box.current.getBoundingClientRect().bottom) setOpen(true); };
  const folded = long && !open;
  return (
    <div className={cn("flex min-w-0 flex-col items-start gap-1", className)}>
      <div ref={box} data-folded={folded || undefined} onFocus={reach} style={folded ? { maxHeight: shown } : undefined} className={cn("w-full min-w-0", folded && (tall ? "overflow-y-clip mask-b-from-70%" : "overflow-y-clip mask-b-from-40%"))}>
        <div ref={words} className="flow-root w-full min-w-0">{children}</div>
      </div>
      {long ? <Button type="button" variant="link" size="sm" className="need-more relative h-7 px-0 after:absolute after:-inset-x-2 after:-inset-y-1.5" aria-expanded={open} onClick={() => setOpen(!open)}>{open ? "Show less" : "Show all"}</Button> : null}
    </div>
  );
}

/** What a card shows of a request: `hidden`, it held characters that don't show, and `text` has them written out. */
export type Shown = { text: string; hidden: boolean };
/** A line of Workroom's own under what it shows, never folded away with it. */
export const Says = ({ children, ...props }: ComponentProps<"p">) => <p {...props} className="mt-1.5 mb-0 text-xs font-medium text-foreground wrap-anywhere">{children}</p>;

/** Under words shown with `writtenOut`: that something in them, `of`, is written out; nothing where nothing is. */
export const SaysOut = ({ of }: { of: string }) =>
  writtenOut(of) === of ? null : <Says data-written-out>{WRITTEN_OUT}</Says>;

/** What an agent asks to run, or the file it asks for: exactly as it is, in a well, folded when long. `cut`: the request
 *  was longer than Workroom keeps to show. */
export function Exactly({ text, hidden, cut, tall }: Shown & { cut?: boolean; tall?: boolean }) {
  return <>
    <div className="min-w-0 rounded-lg border border-solid border-border bg-muted/50 px-3 py-2">
      <Fold tall={tall}><pre data-slot="exactly" className="m-0 whitespace-pre-wrap font-mono text-xs leading-5 wrap-anywhere">{text}</pre></Fold>
    </div>
    {hidden ? <Says data-written-out>{WRITTEN_OUT}</Says> : null}
    {cut ? <Says data-cut>{CUT}</Says> : null}
  </>;
}
export const CUT = "This request is too long to show whole: part of it is not shown here. Deny it and ask for smaller parts if you want to read all of it.";

/** Classes for Markdown in a card: code and tables wrap to the card's width instead of scrolling in a box of their own,
 *  a heading is no larger than the card's title, and lists keep their marks. */
export const MD_IN_CARD = "text-sm leading-5 text-muted-foreground [&_ol]:list-decimal [&_ul]:list-disc [&_:is(h1,h2,h3,h4,h5,h6)]:text-sm [&_:is(h1,h2,h3,h4,h5,h6)]:font-semibold [&_:is(h1,h2,h3,h4,h5,h6)]:text-foreground [&_.md-pre]:overflow-visible [&_.md-pre]:whitespace-pre-wrap [&_.md-pre]:wrap-anywhere [&_.md-pre_code]:wrap-anywhere [&_.md-table]:overflow-visible [&_td]:wrap-anywhere [&_th]:wrap-anywhere";
