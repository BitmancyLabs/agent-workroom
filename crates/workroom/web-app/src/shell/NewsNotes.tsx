// The notes of one version (or one day): its name, its date and how many changes, then each change on a thin line with
// its kind. It knows nothing of the window it is in, so whatever has a version's entries can show them.
import { useId, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { ArrowRight, ChevronDown, MoveRight } from "lucide-react";
import { Button } from "@/components/ui/button";
import { logAction } from "@/components/workbench/log";
import { cn } from "@/lib/utils";
import { newsOrder, type NewsEntry, type NewsKind } from "../lib/news";
import { plural } from "../lib/words";

const LOOK: Record<NewsKind, { word: string; pill: string; dot: string }> = {
  new: { word: "Feature", pill: "bg-wb-s-blue-bg text-wb-s-blue", dot: "bg-wb-s-blue" },
  improved: { word: "Improved", pill: "bg-wb-s-purple-bg text-wb-s-purple", dot: "bg-wb-s-purple" },
  fixed: { word: "Fixed", pill: "bg-wb-s-amber-bg text-wb-s-amber", dot: "bg-wb-s-amber" },
};

/** `count` says how many there are in other words than "3 changes"; `onOpen` goes to an entry's place, and with none
 *  there is no Open it (the notes of a version not here yet lead nowhere). */
export function NewsNotes({ name, date, entries, unseen, count, onOpen }: {
  name: string; date?: string; entries: NewsEntry[]; unseen?: boolean; count?: string; onOpen?: (e: NewsEntry) => void;
}) {
  const [all, setAll] = useState(false);
  const list = useRef<HTMLUListElement>(null);
  const { lead, rest, few } = newsOrder(entries);
  const small = all ? rest : few;
  const rows = [...lead, ...small];
  const more = () => {
    logAction("news.more", { name });
    const next = rest.find((e) => !few.includes(e));
    flushSync(() => setAll(true));
    // The button is gone: the focus goes to the first change it brought.
    list.current?.querySelector<HTMLElement>(`[data-news="${next?.id}"] button`)?.focus();
  };
  return (
    <>
      <div className="mb-4 flex flex-wrap items-baseline gap-x-3 gap-y-1">
        <h3 tabIndex={-1} className="rounded-sm font-display text-lg/6 font-bold tracking-tight outline-none focus-visible:ring-2 focus-visible:ring-ring">{name}</h3>
        <span className="text-sm text-muted-foreground" data-news-count>{date && `${date} · `}{count ?? plural(entries.length, "change")}</span>
        {unseen && <span className="text-[13px] font-semibold text-wb-s-blue" data-news-unseen>New since you last looked</span>}
      </div>
      <ul ref={list}>
        {rows.map((e, i) => <Change key={e.id} e={e} full={i < lead.length} label={rows[i - 1]?.kind !== e.kind} onOpen={onOpen} />)}
      </ul>
      {small.length < rest.length && (
        <Button variant="outline" className="wb-press bg-transparent ml-[22px] mt-2.5 h-9 px-3.5 sm:ml-[116px]" data-news-more onClick={more}>
          Show {rest.length - small.length} more
        </Button>
      )}
    </>
  );
}

function Change({ e, full, label, onOpen }: { e: NewsEntry; full: boolean; label: boolean; onOpen?: (e: NewsEntry) => void }) {
  const [open, setOpen] = useState(false);
  const words = useId();
  const look = LOOK[e.kind];
  return (
    <li data-news={e.id} className={cn("flex flex-col sm:flex-row", label && !full && "mt-1.5 first:mt-0")}>
      <span className={cn("flex-none sm:w-[94px]", full ? "sm:pt-px" : "sm:pt-[5px]", !label && "max-sm:sr-only")}>
        <span className={label ? cn("inline-block rounded-full px-2.5 py-0.5 text-xs/[18px] font-semibold", look.pill) : "sr-only"} data-news-kind={label ? e.kind : undefined}>{look.word}</span>
      </span>
      <div className="flex min-w-0 flex-1 gap-3.5">
        <span aria-hidden className={cn("flex w-2 flex-none flex-col items-center gap-[5px]", full ? "pt-[9px]" : "pt-[13px] max-sm:pt-[19px]")}>
          <span className={cn("size-[7px] flex-none rounded-full", look.dot)} />
          <span className="w-px flex-1 bg-border" />
        </span>
        <div className={cn("min-w-0 flex-1", full ? "pb-5" : open && "pb-3")}>
          {full ? <h4 className="text-base font-semibold text-pretty">{e.title}</h4> : (
            <h4>
              <button type="button" aria-expanded={open} aria-controls={open ? words : undefined}
                onClick={() => { logAction("news.words", { id: e.id, open: !open }); setOpen(!open); }}
                className="flex w-full items-start gap-2 rounded-sm py-1.5 max-sm:py-3 text-left text-sm/5 font-medium outline-none hover:text-wb-s-blue focus-visible:ring-2 focus-visible:ring-ring">
                <span className="min-w-0 flex-1">{e.title}</span>
                <ChevronDown aria-hidden className={cn("mt-0.5 size-4 flex-none text-muted-foreground", open && "rotate-180")} />
              </button>
            </h4>
          )}
          {(full || open) && (
            <div id={words} className="mt-1 flex flex-col items-start gap-2.5">
              <p className="text-sm/[21px] text-pretty text-muted-foreground">{e.body}</p>
              {e.moved.length > 0 && (
                <div className="w-full rounded-lg bg-muted px-3 py-2.5" data-moved>
                  <p className="mb-1.5 text-xs font-semibold text-muted-foreground">Where things moved</p>
                  <ul className="flex flex-col gap-1.5">
                    {e.moved.map((m) => (
                      <li key={m.was} className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-sm">
                        <span className="text-muted-foreground">{m.was}</span>
                        <MoveRight className="size-3.5 flex-none text-muted-foreground" aria-label="moved to" />
                        <span className="font-semibold">{m.now}</span>
                      </li>
                    ))}
                  </ul>
                </div>
              )}
              {e.open && onOpen && (
                <Button variant="outline" className="wb-press h-9 bg-transparent px-3" data-news-open={e.open} onClick={() => onOpen(e)}>
                  Open it<ArrowRight className="size-3.5" />
                </Button>
              )}
            </div>
          )}
        </div>
      </div>
    </li>
  );
}
