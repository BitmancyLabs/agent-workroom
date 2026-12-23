// What's new: the changes a person notices, by version, newest first, and where things they knew moved to (GET
// /api/news, from the program's own list). It opens from its notification behind the bell, which Workroom writes once
// after an update, and from the menu beside Settings. Opening it marks that notification read. It never opens by
// itself: one quiet notification is the whole announcement.
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { useQuery } from "@tanstack/react-query";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { EmptyState } from "@/components/workbench/empty-state";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import { logAction } from "@/components/workbench/log";
import { cn } from "@/lib/utils";
import { api } from "../lib/api";
import { newsGroups, type NewsEntry, type NewsGroup, type NewsKind, type NewsVersion } from "../lib/news";
import type { Notice } from "../lib/notices";
import { queryClient } from "../lib/query";
import { go } from "../lib/route";
import { plural } from "../lib/words";
import { NewsNotes } from "./NewsNotes";

type News = { entries: NewsEntry[]; versions: NewsVersion[] };

// Which opening of the window this is, and whether it is open.
let at = { opening: 0, open: false };
const fns = new Set<() => void>();
const set = (v: typeof at) => { at = v; for (const fn of fns) fn(); };
export function openNews() { logAction("news.open"); set({ opening: at.opening + 1, open: true }); }
const close = () => set({ ...at, open: false });

// The list, then its notification marked read: in that order, as the list says what is unseen by the notification
// still being unread.
async function readNews(): Promise<News> {
  const news = await api<News>("GET", "/api/news");
  const lists = queryClient.getQueriesData<{ notices: Notice[] }>({ queryKey: ["notices"] }).flatMap(([, d]) => d?.notices ?? []);
  const ids = [...new Set(lists.filter((n) => n.kind === "news" && !n.read).map((n) => n.id))];
  if (ids.length) void api("POST", "/api/notices/read", { ids }).then(() => queryClient.invalidateQueries({ queryKey: ["notices"] })).catch(() => {});
  return news;
}

const FILTERS: { kind: NewsKind | ""; name: string; count?: (n: number) => string }[] = [
  { kind: "", name: "All" },
  { kind: "new", name: "Features", count: (n) => plural(n, "feature") },
  { kind: "improved", name: "Improved", count: (n) => plural(n, "improvement") },
  { kind: "fixed", name: "Fixed", count: (n) => plural(n, "fix", "fixes") },
];

export function WhatsNew() {
  const now = useSyncExternalStore((fn) => { fns.add(fn); return () => fns.delete(fn); }, () => at);
  return (
    <Dialog open={now.open} onOpenChange={(o: boolean) => { if (!o) close(); }}>
      <DialogContent id="whats-new" className="kit flex h-[calc(100dvh-3rem)] max-w-[calc(100%-1.5rem)] flex-col gap-0 overflow-hidden p-0 sm:h-[calc(100dvh-5.5rem)] sm:max-h-[800px] sm:max-w-[min(860px,calc(100%-3rem))] [&>[data-slot=dialog-close]]:right-3 [&>[data-slot=dialog-close]]:top-4 [&>[data-slot=dialog-close]]:size-10 md:[&>[data-slot=dialog-close]]:right-5">
        <Window key={now.opening} />
      </DialogContent>
    </Dialog>
  );
}

/** Where the line about a newer version goes, under the title. Nothing tells of one yet. */
function UpdateLine() { return null; }

function Window() {
  // Each opening reads the list again: a tab open since before an update would show the old program's list (what it
  // has shows meanwhile).
  const q = useQuery<News>({ queryKey: ["news"], queryFn: readNews, refetchOnMount: "always" });
  const [kind, setKind] = useState<NewsKind | "">("");
  // What was unseen when this window opened, or came in while it is open, stays marked until it closes: the list read
  // again says it is seen. What an earlier opening left in the cache does not count.
  const [marks] = useState(() => new Set<string>());
  if (q.isFetchedAfterMount && !q.isError) for (const e of q.data?.entries ?? []) if (e.unseen) marks.add(e.id);
  const groups = newsGroups(q.data?.entries ?? [], q.data?.versions ?? [])
    .map((g) => ({ ...g, unseen: g.entries.some((e) => marks.has(e.id) && (!kind || e.kind === kind)), entries: g.entries.filter((e) => !kind || e.kind === kind) }))
    .filter((g) => g.entries.length);
  return (
    <>
      <DialogHeader className="flex-none gap-3.5 border-b px-4 pb-3.5 pt-5 md:px-6">
        <DialogTitle className="pr-12 font-display text-2xl font-bold tracking-tight">What’s new</DialogTitle>
        <DialogDescription className="sr-only">The changes you will notice, newest first, and where things you knew have moved.</DialogDescription>
        <div role="group" aria-label="Show" className="flex flex-wrap gap-1.5">
          {FILTERS.map((f) => (
            <Button key={f.name} variant="outline" aria-pressed={kind === f.kind} data-news-filter={f.kind || "all"}
              className={cn("wb-press h-9 rounded-full px-3.5 text-[13px] max-sm:h-11", kind === f.kind
                ? "border-foreground bg-foreground text-background hover:bg-foreground hover:text-background dark:border-foreground dark:bg-foreground dark:hover:bg-foreground"
                : "bg-transparent text-muted-foreground dark:bg-transparent")}
              onClick={() => { logAction("news.filter", { kind: f.kind || "all" }); setKind(f.kind); }}>{f.name}</Button>
          ))}
        </div>
      </DialogHeader>
      <UpdateLine />
      {q.isError ? (
        <ErrorState name="news" title="The list didn’t load" body={(q.error as Error).message} onRetry={() => void q.refetch()} />
      ) : q.isLoading ? (
        <LoadingRows rows={3} label="Reading what is new" className="motion-reduce:[&_*]:animate-none" />
      ) : !groups.length ? (
        <EmptyState title="Nothing here yet" body="Changes of this kind show here once there are some." />
      ) : (
        <Notes key={kind} groups={groups} count={FILTERS.find((f) => f.kind === kind)?.count} />
      )}
    </>
  );
}

/** The list of versions and days, and their notes: beside each other, or the list as a row above in a narrow window. */
function Notes({ groups, count }: { groups: (NewsGroup & { unseen: boolean })[]; count?: (n: number) => string }) {
  const notes = useRef<HTMLDivElement>(null);
  const rail = useRef<HTMLElement>(null);
  const [here, setHere] = useState(groups[0].key);
  // Where the last press in the list left the notes: until they are scrolled from there, the one pressed is the
  // marked one, also when it is too near the end to come to the top.
  const pressed = useRef(-1);
  const sections = () => [...(notes.current?.querySelectorAll<HTMLElement>("[data-news-group]") ?? [])];
  const spy = () => {
    const el = notes.current;
    if (!el || el.scrollTop === pressed.current) return;
    pressed.current = -1;
    const all = sections();
    const end = el.scrollTop > 0 && el.scrollTop + el.clientHeight >= el.scrollHeight - 1;
    const on = end ? all.at(-1) : all.filter((s) => s.offsetTop <= el.scrollTop + 60).at(-1);
    setHere((on ?? all[0]).dataset.newsGroup!);
  };
  // The list read again may bring a version or take one away.
  const keys = groups.map((g) => g.key).join();
  useEffect(spy, [keys]);
  useEffect(() => { rail.current?.querySelector("[aria-current]")?.scrollIntoView({ block: "nearest", inline: "center" }); }, [here]);
  const goTo = (key: string) => {
    logAction("news.jump", { to: key });
    const el = notes.current, to = sections().find((s) => s.dataset.newsGroup === key);
    if (!el || !to) return;
    el.scrollTop = to.offsetTop;
    pressed.current = el.scrollTop;
    setHere(key);
    to.querySelector<HTMLElement>("h3")?.focus({ preventScroll: true });
  };
  // Each head once, over what follows it: the months, and "Before versions".
  const heads: { head: string; of: typeof groups }[] = [];
  for (const g of groups) if (heads.at(-1)?.head === g.head) heads.at(-1)!.of.push(g); else heads.push({ head: g.head, of: [g] });
  return (
    <div className="flex min-h-0 flex-1 flex-col md:flex-row">
      <nav ref={rail} aria-label="Versions and days" className="flex flex-none gap-0.5 overflow-auto border-b px-3 py-2 [scrollbar-color:var(--border)_transparent] [scrollbar-width:none] md:[scrollbar-width:thin] md:w-44 md:flex-col md:border-b-0 md:border-r md:pb-5 md:pt-4">
        {heads.map((h) => (
          <div key={h.of[0].key} role="group" aria-label={h.head} className="flex flex-none items-center gap-0.5 md:flex-col md:items-stretch">
            <span aria-hidden className="whitespace-nowrap px-2.5 text-xs font-semibold text-wb-muted md:px-3 md:pb-1.5 md:pt-2.5">{h.head}</span>
            {h.of.map((g) => (
              <button key={g.key} type="button" aria-current={g.key === here || undefined} data-news-jump={g.key} onClick={() => goTo(g.key)}
                className={cn("flex h-11 flex-none items-center gap-2 whitespace-nowrap rounded-md px-3 text-left text-sm tabular-nums outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring md:h-9",
                  g.key === here ? "bg-muted font-semibold" : "font-medium hover:bg-muted/50")}>
                <span className="flex-1">{g.short}</span>
                {g.unseen && <span role="img" aria-label="New since you last looked" className="size-[7px] rounded-full bg-primary" />}
              </button>
            ))}
          </div>
        ))}
      </nav>
      <div ref={notes} onScroll={spy} role="region" aria-label="Changes" tabIndex={0}
        className="relative min-h-0 min-w-0 flex-1 overflow-y-auto overscroll-contain px-4 [scrollbar-color:var(--border)_transparent] [scrollbar-width:thin] pb-10 pt-1 outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring md:px-6">
        {groups.map((g) => (
          <section key={g.key} data-news-group={g.key} className="border-b pb-6 pt-5 last:border-b-0">
            <NewsNotes name={g.name} date={g.date} entries={g.entries} unseen={g.unseen} count={count?.(g.entries.length)}
              onOpen={(e) => { logAction("news.go", { id: e.id }); close(); go(e.open); }} />
          </section>
        ))}
      </div>
    </div>
  );
}
