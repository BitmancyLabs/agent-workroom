// The page's shell: the frame (#app), the side column, the top bar, a phone's tab bar, the toast strip, and which view
// shows. The frame, side column and top bar are built from the design kit and shadcn/ui (`.kit`); the views, a task and
// the dialogs are still page.css's own parts (`.legacy` islands) and are drawn into the frame here. Every view and
// dialog of the page is drawn from here.
import { useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import { createPortal } from "react-dom";
import {
  Archive, ArchiveRestore, Bot, Building2, Check, ChevronsUpDown, Columns2, FolderGit2, Inbox, LayoutDashboard,
  ListChecks, Menu, MessageSquare, LogOut, Moon, MoreHorizontal, PanelLeftClose, PanelLeftOpen, Plus, Megaphone,
  Settings as SettingsIcon, ShieldCheck, ShieldAlert, ScrollText, Sun, Users, Wand2,
} from "lucide-react";
import {
  Sidebar, SidebarContent, SidebarFooter, SidebarGroup, SidebarGroupAction, SidebarGroupLabel, SidebarHeader,
  SidebarMenu, SidebarMenuAction, SidebarMenuBadge, SidebarMenuButton, SidebarMenuItem, SidebarProvider, useSidebar,
} from "@/components/ui/sidebar";
import {
  DropdownMenu, DropdownMenuContent, DropdownMenuGroup, DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator, DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Button } from "@/components/ui/button";
import { logAction } from "@/components/workbench/log";
import { cn } from "@/lib/utils";
import { reloadSoon, useAppState } from "../lib/appState";
import { asksBeside, goOrBeside, openBeside } from "../lib/beside";
import { NarrowPlace, PHONE_PX, useNarrow } from "@/hooks/use-narrow";
import { needsCount, orgName, useBesideFits, useHere, useNewOrgs, useOrgOfPlace, useWorkspaceOfStep, type Here } from "../lib/here";
import { useMe } from "../lib/me";
import { useOrg } from "../lib/org";
import { queryClient } from "../lib/query";
import { addressOf, along, go, InSight, place, setCovered, useBeside, useRoute, type View } from "../lib/route";
import { otherTheme, setTheme, useDark } from "../lib/theme";
import { isClosed, plural, stageOf } from "../lib/words";
import { clockTime } from "../lib/time";
import { keysAsked, useKeyWords, withKeys } from "../lib/keys";
import { SIDE_KEY, useKeptOpen } from "../lib/panels";
import { usePageKeys } from "./pageKeys";
import { live, type LiveStatus } from "../live";
import { SideView } from "../task/Sides";
import { TaskOrAsk } from "../task/TaskOrAsk";
import { BellPhone, BellRow } from "./Bell";
import { Beside } from "./Beside";
import { Jump, PhoneFind } from "./Jump";
import { OrgMenu, WAITS } from "./OrgMenu";
import { NotWritten } from "./NotWritten";
import { AskName } from "./AskName";
import { pages, type Icon } from "./places";
import { frameClass, pageOf, wantOf } from "./PlaceView";
import { STAGE_DOT } from "./stageDot";
import { ByWorkspace } from "./ByWorkspace";
import { Restarting } from "./Restarting";
import { Updated } from "./Updated";
import { openNews, WhatsNew } from "./WhatsNew";
import { useNoticeWaiting } from "./notify";
import { checkRecord, recordSoon, useVerified } from "../lib/record";
import { Toast } from "./toast";
import { toast } from "../lib/toast";
import { dropWant, want } from "../lib/openTask";
import { byId, popupTakes, takeEscape, useOpen } from "../lib/overlay";
import { api } from "../lib/api";
import { isArchived, setArchived } from "../lib/archive";
import { attemptsOf, placeOfRow, tryWords } from "../lib/attempts";
import { Overview, NeedsView, TasksView } from "../views/Overview";
import { RecordView, SandboxFacts, SandboxView } from "../views/Record";
import { AddProjectDialog, openProjectDialog, ProjectCheckDialog } from "../views/AddProject";
import { ConsentBanner, ConsentDialog } from "../views/Consent";
import { CHAT, newTask } from "../lib/newTask";
import { NewTask } from "../views/NewTask";
import { noProjectYet } from "../views/Projects";
import { placeName } from "../lib/chats";
import { openSettings } from "../lib/openSettings";
import { openSetup } from "../lib/openSetup";
import ProjectPage from "../pages/Project";
import { Fetched, WaitingDialog } from "@/components/app/fetched";
import { LATER, laterPages, type Pages } from "../lib/later";
import { signedIn, signOut } from "./signOut";
import { useRooms } from "../lib/rooms";

type Task = any; // eslint-disable-line @typescript-eslint/no-explicit-any

// The page says when it has read Workroom's state the first time; until then no view is chosen.
let ready = false;
const readyFns = new Set<() => void>();
export function markReady() { ready = true; for (const fn of readyFns) fn(); }
const useReady = () => useSyncExternalStore((fn) => { readyFns.add(fn); return () => readyFns.delete(fn); }, () => ready);

// An element the shell draws, kept once it is there, for the parts that are handed their own frame.
function usePlace(): [HTMLElement | null, (el: HTMLElement | null) => void] {
  const [el, setEl] = useState<HTMLElement | null>(null);
  return [el, setEl];
}

// A dialog of the file that comes later, drawn from the first time it is opened. In place of one that did not load, a panel that says so.
function LaterDialog({ el, children }: { el: HTMLElement | null; children: (pages: Pages) => ReactNode }) {
  const open = useOpen(el);
  const now = useSyncExternalStore(laterPages.listen, laterPages.now);
  const [seen, setSeen] = useState(false);
  if (open && !seen) setSeen(true);
  if (!el || !seen) return null;
  return createPortal(typeof now === "object" ? children(now) : <WaitingDialog id={el.id}><Fetched part={laterPages}>{() => null}</Fetched></WaitingDialog>, el);
}

export function Shell() {
  const st = useAppState();
  const route = useRoute();
  const isReady = useReady();
  const [overview, overviewRef] = usePlace();
  const [task, taskRef] = usePlace();
  const [toast, toastRef] = usePlace();
  const [banner, bannerRef] = usePlace();
  const els = useMemo(() => ({ taskDialog: byId("task-dialog"), projectDialog: byId("project-dialog"), projectCheck: byId("project-check"), consent: byId("consent"),
    settings: byId("settings"), projectSettings: byId("project-settings"), setup: byId("setup") }), []);
  const here = useHere();
  const projectName = here?.nameOf ?? ((id: number) => placeName(st, id));
  useNewOrgs();
  const placed = useOrgOfPlace();
  const openId = route.view === "task" ? route.task : null;
  useNoticeWaiting(st, here, addressOf(route));

  // The record is checked again a few seconds after a step that writes to it.
  useEffect(() => live.listen({ event: (e) => {
    // Steps wait to be written down, or no longer: the Record page, or a task's Record tab, shows it too if it is open.
    if (e.kind === "record_waiting") {
      void checkRecord();
      void queryClient.invalidateQueries({ predicate: ({ queryKey: [of, , part] }) => of === "record-all" || of === "task" && /^record/.test(String(part)) });
    }
    else if (["state", "ask", "answer", "check"].includes(e.kind)) recordSoon();
  } }), []);
  useEffect(() => { if (isReady && route.view === "task") reloadSoon(); }, [isReady, route]);
  const asked = useBeside();
  useEffect(() => { if (want && !wantOf(route) && !(asked && wantOf(asked.route))) dropWant(); }, [route, asked]);
  // The page beside the open task (Beside.tsx), and whether it lies over the conversation: where both have no room.
  const [places, placesRef] = usePlace();
  const isOpen = isReady && placed;
  useWorkspaceOfStep(isOpen);
  const beside = useBesideFits(asked) && isOpen ? asked : null;
  const tight = useNarrow(places);
  const [mainPlace, mainPlaceRef] = usePlace();
  const narrow = useNarrow(mainPlace, PHONE_PX);
  const covers = !!beside && !beside.aside && tight;
  useLayoutEffect(() => { setCovered(covers); }, [covers]);

  // Escape closes the open dialogs, but not "Before you start" or the setup steps, which are closed by their buttons.
  // A menu or a confirm open over a dialog takes its own Escape: it closes, and the dialog under it stays.
  useEffect(() => {
    const esc = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || keysAsked()) return;
      const from = e.target instanceof Element ? e.target : null;
      const open = document.querySelectorAll<HTMLElement>(".overlay:not([hidden]), .setup-screen:not([hidden])");
      // What is open over the page takes it, a task's details over its conversation too: the page beside a task stays.
      if (popupTakes(e)) return takeEscape(e);
      if (open.length || document.querySelector(":popover-open") || [...document.querySelectorAll(".info-open")].some((el) => !el.closest("[inert]"))) takeEscape(e);
      // Words typed in a dialog's search go first (the box takes them out); the next Escape closes the dialog.
      if (from instanceof HTMLInputElement && from.type === "search" && from.value && from.closest(".overlay")) return;
      for (const o of open) if (o.classList.contains("overlay") && o.id !== "consent" && o.id !== "setup") o.hidden = true;
    };
    // Heard before the menus hear it (they close on it), so an open one is still seen as open.
    window.addEventListener("keydown", esc, true);
    return () => window.removeEventListener("keydown", esc, true);
  }, []);

  usePageKeys(here, toast);

  // One view at a time: the address says which. Until the state is read the first time, the Overview's place shows.
  const shows = (v: View) => (isReady ? route.view === v : v === "overview");
  // Three pages are kept drawn while another shows; one that stands beside the task is drawn there, and only there.
  const kept = (v: View) => beside?.route.view !== v;
  const taskWant = wantOf(route);
  // Every page scrolls in the one frame, so another page (or another project's) starts at its top, not as far down as
  // the page before it was left. A place inside a page (a tab, an open agent) leaves the scroll alone.
  const page = pageOf(route);
  useLayoutEffect(() => { byId("main")?.scrollTo({ top: 0 }); }, [page]);
  // The side column stays as it was left in this browser: hidden by its button in the top bar or Ctrl B, it stays
  // hidden after a reload too.
  const [sideOpen, setSideOpen] = useKeptOpen(SIDE_KEY);
  return (
    <SidebarProvider className="min-h-0 flex-1" open={sideOpen} onOpenChange={setSideOpen}>
      <Side st={st} here={here} view={route.view} openId={openId} />
      {/* The width beside the side column is what the pages lay themselves out by (container "main"), not the window's:
          with the column open, a window of 900 px leaves a page about 640. */}
      <div data-slot="sidebar-inset" className="@container/main relative flex min-h-0 min-w-0 flex-1 flex-col bg-background">
        <Top st={st} here={here} projectName={projectName} />
        <Updated now={st?.page_build} />
        <Restarting now={st?.restart} />
        <NotWritten />
        <AskName />
        <div id="consent-banner" ref={bannerRef} className="banner bad legacy" hidden></div>
        {/* The page, and with a task open one more beside it: each is a container "main" of its own, so a page lays itself
            out by the width it has where it stands. */}
        <div id="places" ref={placesRef} className="relative flex min-h-0 flex-1 overflow-hidden">
        <div data-place="main" ref={mainPlaceRef} className="@container/main flex min-h-0 min-w-0 flex-1 flex-col" inert={covers}>
        <NarrowPlace value={narrow}><InSight value={!covers}>
        <main id="main" className={cn(isReady && frameClass(route, narrow))}>
          <section id="view-overview" ref={overviewRef} className="view legacy wb-enter fill-mode-backwards" hidden={!shows("overview")}>{overview && kept("overview") && <Overview el={overview} />}</section>
          <section id="view-needs" className="view kit wb-enter fill-mode-backwards" hidden={!shows("needs")}>{kept("needs") && <NeedsView />}</section>
          <section id="view-tasks" className="view legacy wb-enter fill-mode-backwards" hidden={!shows("tasks")}>{kept("tasks") && <TasksView />}</section>
          {/* These read afresh each time they are opened, so each opening draws them anew. */}
          <section id="view-record" className="view legacy wb-enter fill-mode-backwards" hidden={!shows("record")}>{isReady && route.view === "record" && <RecordView key={route.n} />}</section>
          <section id="view-sandbox" className="view legacy wb-enter fill-mode-backwards" hidden={!shows("sandbox")}>{isReady && route.view === "sandbox" && <SandboxView />}</section>
          {/* The pages built from the kit: styled by its classes, not page.css. */}
          <section id="view-project" className="view kit wb-enter fill-mode-backwards" hidden={!shows("project")}>{isOpen && route.view === "project" && <ProjectPage key={route.n} />}</section>
          <section id="view-side" className="view kit wb-enter fill-mode-backwards" hidden={!shows("side")}>{isOpen && route.view === "side" && <SideView />}</section>
          {LATER.map((v) => (
            <section key={v} id={`view-${v}`} className="view kit wb-enter fill-mode-backwards" hidden={!shows(v)}>{isOpen && route.view === v && <Fetched part={laterPages}>{({ KIT_PAGES }) => { const P = KIT_PAGES[v]; return <P key={route.n} />; }}</Fetched>}</section>
          ))}
          <div id="task" ref={taskRef} className="task-frame view legacy wb-enter fill-mode-backwards" hidden={!shows("task")}>
            {task && isOpen && route.view === "task" && route.task !== null && <TaskOrAsk key={route.task} id={route.task} frame={task} want={taskWant} />}
          </div>
        </main>
        </InSight></NarrowPlace>
        </div>
        {beside && <Beside beside={beside} over={tight} />}
        </div>
        <div id="toast" ref={toastRef} className="legacy" hidden>{toast && <Toast el={toast} />}</div>
        <TabBar here={here} view={route.view} />
      </div>
      {banner && createPortal(<ConsentBanner el={banner} />, banner)}
      {els.taskDialog && createPortal(<NewTask el={els.taskDialog} />, els.taskDialog)}
      {els.projectDialog && createPortal(<AddProjectDialog />, els.projectDialog)}
      {els.projectCheck && createPortal(<ProjectCheckDialog />, els.projectCheck)}
      <LaterDialog el={els.settings}>{({ SettingsDialog }) => <SettingsDialog openSetup={() => openSetup()} />}</LaterDialog>
      <LaterDialog el={els.projectSettings}>{({ ProjectSettingsDialog }) => <ProjectSettingsDialog />}</LaterDialog>
      {els.consent && createPortal(<ConsentDialog />, els.consent)}
      <LaterDialog el={els.setup}>{({ Setup }) => <Setup />}</LaterDialog>
      <WhatsNew />
    </SidebarProvider>
  );
}

// ------------------------------------------------------------------ the top bar

function Top({ st, here, projectName }: { st: any; here: Here | null; projectName: (id: number) => string }) { // eslint-disable-line @typescript-eslint/no-explicit-any
  return (
    // The blur makes the bar a layer of its own, so the Ctrl K list is only as high as the bar: while the list is open the
    // bar stands over the page, or a conversation is drawn over the list.
    <header id="top" className="kit @container/top relative flex h-13 flex-none items-center gap-2 border-b border-border/70 bg-background/80 px-3 backdrop-blur-md has-[#jump[aria-expanded=true]]:z-50 max-[640px]:pt-[env(safe-area-inset-top)] min-[641px]:px-5">
      <MenuButton />
      <SideButton />
      <Jump st={st} here={here} projectName={projectName} />
      <span className="flex-1"></span>
      <WallButton st={st} />
      <RecordButton />
      <LiveChip />
      <BellPhone />
    </header>
  );
}

// A phone opens the side column from the top bar too.
function MenuButton() {
  const { setOpenMobile } = useSidebar();
  return (
    <Button variant="ghost" size="icon" className="min-[641px]:hidden" aria-label="Open the side column" onClick={() => { logAction("nav.toggle"); setOpenMobile(true); }}>
      <Menu />
    </Button>
  );
}

// A wider screen hides and shows the side column from the top bar, as Claude's app does; Ctrl B (Cmd B) does the same.
function SideButton() {
  const { open, toggleSidebar } = useSidebar();
  const words = withKeys(`${open ? "Hide" : "Show"} the side column`, useKeyWords("side"));
  return (
    <Button id="side-toggle" variant="ghost" size="icon" className="-ml-1.5 flex-none text-muted-foreground max-[640px]:hidden" aria-label={words} title={words}
      aria-controls="side" aria-expanded={open} onClick={() => { logAction("nav.side", { open: !open }); toggleSidebar(); }}>
      {open ? <PanelLeftClose /> : <PanelLeftOpen />}
    </Button>
  );
}

// The small window under a button of the top bar, put under that button when it opens.
function usePlaced(id: string) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const pop = ref.current;
    if (!pop) return;
    const place = (e: Event) => {
      if ((e as ToggleEvent).newState !== "open") return;
      const r = document.querySelector(`[popovertarget="${id}"]`)!.getBoundingClientRect();
      pop.style.top = `${Math.round(r.bottom + 6)}px`;
      pop.style.left = `${Math.round(Math.max(8, Math.min(r.right - pop.offsetWidth, innerWidth - pop.offsetWidth - 8)))}px`;
    };
    pop.addEventListener("toggle", place);
    return () => pop.removeEventListener("toggle", place);
  }, [id]);
  return ref;
}

// Where the top bar is narrow, a chip keeps its icon and puts its words where a screen reader still reads them (WORDS).
const CHIP = "wb-press inline-flex h-8 flex-none items-center gap-1.5 rounded-full border px-3 font-mono text-[11.5px] whitespace-nowrap transition-colors duration-(--wb-dur-micro) hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring max-[640px]:hidden";
const WORDS = "@max-3xl/top:sr-only";
const POP = "wb-float m-0 w-[min(380px,calc(100vw-16px))] rounded-2xl border bg-popover p-4 text-popover-foreground text-sm [inset:auto] fixed";

// Where agents run, in a few words, with the detail in its popover.
function wallWords(st: any) { // eslint-disable-line @typescript-eslint/no-explicit-any
  const a = st?.agent, net = a?.network ?? [];
  const fenced = !!a?.sandbox && a.sandbox !== "not fenced" && !a.some_open;
  if (a?.some_open) return { fenced, words: "Sandbox off for some work" };
  return { fenced, words: !a ? "Sandbox" : `${fenced ? "Sandboxed" : "Not sandboxed"}, ${net.length ? `reaches ${net.length} place${net.length === 1 ? "" : "s"}` : "no network"}` };
}
function WallButton({ st }: { st: any }) { // eslint-disable-line @typescript-eslint/no-explicit-any
  const pop = usePlaced("wall-pop");
  const { fenced, words } = wallWords(st);
  const Ic = !st || fenced ? ShieldCheck : ShieldAlert;
  return (
    <>
      <button id="agent-line" className={cn(CHIP, !st || fenced ? "border-border text-muted-foreground" : "border-wb-s-red/40 bg-wb-s-red-bg text-wb-s-red")} type="button" popoverTarget="wall-pop" aria-haspopup="dialog" title={words}>
        {st ? <Ic className="size-3.5" /> : null}<span className={cn(st && WORDS)}>{words}</span>
      </button>
      <div id="wall-pop" className={POP} popover="auto" aria-label="Where agents run" ref={pop}>
        <h4 className="mb-2 font-display text-base font-bold tracking-tight">Where agents run</h4>
        {st ? <div className="legacy"><SandboxFacts /></div> : null}
        <div className="mt-3 flex justify-end">
          <Button variant="outline" onClick={() => { pop.current?.hidePopover(); go("sandbox"); }}>Open the Sandbox page</Button>
        </div>
      </div>
    </>
  );
}

export function recordWords(q: ReturnType<typeof useVerified>) {
  if (q.isError) return { ok: false, words: "Record cannot be read" };
  if (!q.data) return { ok: null, words: "Record" };
  const waiting = q.data.waiting;
  if (q.data.ok && waiting) return waiting.only_in_memory ? { ok: false, words: "Steps are not being written down" }
    : { ok: null, words: `${plural(waiting.steps, "step")} still to be written down` };
  return { ok: q.data.ok, words: q.data.ok ? "Record verified" : "Record does not check out" };
}
function RecordButton() {
  const pop = usePlaced("record-pop");
  const q = useVerified();
  const v = q.data;
  const { ok, words } = recordWords(q);
  return (
    <>
      <button id="record-pill" className={cn(CHIP, ok === null ? "border-border text-muted-foreground" : ok ? "border-wb-s-green/30 bg-wb-s-green-bg text-wb-s-green" : "border-wb-s-red/40 bg-wb-s-red-bg text-wb-s-red")}
        type="button" popoverTarget="record-pop" aria-haspopup="dialog" title={words}>{ok === null ? <ScrollText className="size-3.5" /> : ok ? <Check className="size-3.5" /> : <ShieldAlert className="size-3.5" />}<span className={cn(ok !== null && WORDS)}>{words}</span></button>
      <div id="record-pop" className={POP} popover="auto" aria-label="The record" ref={pop}>
        <h4 className="mb-2 font-display text-base font-bold tracking-tight">The record of every step</h4>
        <p className="text-muted-foreground">{q.isError ? `It cannot be read: ${(q.error as Error).message}` : !v ? "Not checked yet."
          : v.ok ? `${v.entries} entries, each chained to the one before${v.anchored ? `, all ${v.anchored} matched against the second copy` : ""}. It checks out.`
          : `It does NOT check out: ${(v.problems ?? []).map((p) => p.problem).join("; ")}`}</p>
        {v?.waiting ? <p className="rec-waiting mt-2">{v.waiting.words}</p> : null}
        {v?.checked_ts ? <p className="mt-1 font-mono text-xs text-muted-foreground">{`Last checked ${clockTime(v.checked_ts)}.`}</p> : null}
        <div className="mt-3 flex flex-wrap justify-end gap-2">
          <Button variant="outline" className="rec-check" onClick={() => void checkRecord(true)}>Check it all again</Button>
          <Button className="rec-open wb-glow" onClick={() => { pop.current?.hidePopover(); go("record"); }}>Open the record</Button>
        </div>
      </div>
    </>
  );
}

function LiveChip() {
  const [s, setS] = useState<LiveStatus>("offline");
  useEffect(() => live.listen({ status: (x) => { if (x !== "connecting") setS(x); } }), []);
  return (
    <span id="live" className={cn("inline-flex flex-none items-center gap-1.5 font-mono text-[11px]", s === "live" ? "on text-wb-s-green" : "off text-wb-s-red")} title="The live connection to Workroom">
      <span className={cn("size-2 rounded-full", s === "live" ? "wb-live bg-wb-s-green" : "bg-wb-s-red")}></span><span className="min-[641px]:@max-3xl/top:sr-only">{s}</span>
    </span>
  );
}

// ------------------------------------------------------------------ the side column and a phone's tab bar

// What a row of the side column does: a click goes there; with Ctrl or Cmd held, as with Ctrl Enter from the keyboard, it
// opens beside the open task. `first`: what else it does, closing a phone's column among it.
function row(where: string, first: () => void) {
  const to = (e: React.MouseEvent | React.KeyboardEvent) => { first(); goOrBeside(e, where); };
  return { onClick: to, onKeyDown: (e: React.KeyboardEvent) => { if (e.key === "Enter" && asksBeside(e)) { e.preventDefault(); to(e); } } };
}
// With a task open, each other row has a small button too that opens it beside: shown on hover and focus, and always
// where there is no mouse. The row then leaves it (and Archive) room, so no title runs under them.
const ROOM = "group-hover/menu-item:pr-15! group-focus-within/menu-item:pr-15! [@media(hover:none)]:pr-15! max-[640px]:pr-19!";
// The kit's small button at a row's end, 24 px instead of its 20, in the same place: what fits the lowest row (28 px).
const SMALL = "w-6 right-0.5 peer-data-[size=default]/menu-button:top-1 peer-data-[size=sm]/menu-button:top-0.5";
function OpenBeside({ where, words, className }: { where: string; words: string; className?: string }) {
  const { setOpenMobile } = useSidebar();
  const route = useRoute();
  if (route.view !== "task" || where === `task-${route.task}`) return null;
  return (
    <SidebarMenuAction showOnHover className={cn("open-beside [@media(hover:none)]:opacity-100", SMALL, className)} data-beside={where} title={`Open ${words} beside the conversation (Ctrl click)`} aria-label={`Open ${words} beside`}
      onClick={() => { logAction("beside.open", { where }); setOpenMobile(false); openBeside(where); }}><Columns2 /></SidebarMenuAction>
  );
}

// A place in the side column. On a phone, going there also closes the column.
type Count = { count?: number | string; countId?: string; warn?: boolean };
function NavItem({ view, now, icon: Ic, words, count, countId, warn }: { view: View; now: View; icon: Icon; words: string } & Count) {
  const { setOpenMobile } = useSidebar();
  return (
    // Its count sits on the button's row, over the button's own background when it is the open view: meant so.
    <SidebarMenuItem data-may-overlap>
      <SidebarMenuButton isActive={view === now} data-view={view} className={cn("nav-item h-9", view === now && "on")}
        {...row(view, () => { logAction("nav.open", { id: view }); setOpenMobile(false); })}>
        <Ic className={cn(view === now && "text-primary")} /><span>{words}</span>
      </SidebarMenuButton>
      <OpenBeside where={view} words={words} className={cn("top-1.5!", count !== undefined && "right-9.5")} />
      {count !== undefined && <SidebarMenuBadge id={countId} hidden={warn && !count}
        className={cn("font-mono text-[11px] wb-num", warn && "rounded-full bg-wb-s-amber-bg px-1.5 text-wb-s-amber")}>{String(count)}</SidebarMenuBadge>}
    </SidebarMenuItem>
  );
}
// The pages of one part of the column, from the list that Ctrl K offers too (places.tsx).
function NavItems({ side, now, counts = {} }: { side: "work" | "org" | "connections"; now: View; counts?: Partial<Record<View, Count>> }) {
  return <>{pages(side).map(([view, p]) => <NavItem key={view} view={view} now={now} icon={p.icon} words={p.words} {...counts[view]} />)}</>;
}
function TaskLink({ t, openId }: { t: Task; openId: number | null }) {
  const { setOpenMobile } = useSidebar();
  const archived = isArchived(t);
  // The row of all attempts at one piece of work: how they stand under its title, and open while their page or one of
  // them is.
  const route = useRoute(), words = tryWords(t);
  const open = t.id === openId || attemptsOf(t).some((a) => a.task === openId) || (!!words && addressOf(route) === placeOfRow(t));
  return (
    <SidebarMenuItem>
      <SidebarMenuButton size="sm" isActive={open} className={cn("tnav pl-3", !words && "pr-7", openId !== null && !open && ROOM, open && "open", archived && "archived text-muted-foreground", words && "h-auto! py-1")} data-task={t.id}
        {...row(placeOfRow(t), () => { logAction("nav.task", { id: t.id }); setOpenMobile(false); })}>
        <span className={cn("dot size-1.5 flex-none rounded-full", STAGE_DOT[stageOf(t)])}></span>{words
          ? <span className="flex min-w-0 flex-col"><span className="t truncate">{t.title}</span><span data-attempts className="text-xs text-muted-foreground whitespace-normal">{words}</span></span>
          : <span className="t truncate">{t.title}</span>}
        {t.messages_held ? <span className="held-mark ml-auto flex-none rounded-full bg-wb-s-amber-bg px-1.5 font-mono text-[10px] text-wb-s-amber wb-num" title="Messages between agents held for you">{`${t.messages_held} held`}</span> : null}
      </SidebarMenuButton>
      <OpenBeside where={placeOfRow(t)} words={t.title} className={words ? undefined : "right-7.5 max-[640px]:right-10.5"} />
      {/* Archive, as in Claude Code: shown on hover or focus, it only takes the task or quick chat out of this list.
          Attempts are archived one by one, each on its page: here it would put away one of them and leave the row. */}
      {!words && <SidebarMenuAction showOnHover className={cn("tarchive", SMALL)} data-task={t.id} title={archived ? `Unarchive ${t.title}` : `Archive ${t.title}`}
        aria-label={archived ? `Unarchive ${t.title}` : `Archive ${t.title}`} onClick={() => void setArchived(t.id, !archived)}>
        {archived ? <ArchiveRestore /> : <Archive />}
      </SidebarMenuAction>}
    </SidebarMenuItem>
  );
}

// The line that shows or hides archived rows under a project or under Quick chats.
function ArchivedTasks({ tasks, openId, project }: { tasks: Task[]; openId: number | null; project?: number }) {
  const [showArchived, setShowArchived] = useState(false);
  if (!tasks.length) return null;
  return (
    <>
      <SidebarMenuItem>
        <SidebarMenuButton size="sm" className="archived-toggle pl-3 text-xs text-muted-foreground" data-project={project} aria-expanded={showArchived}
          onClick={() => setShowArchived((v) => !v)}>
          <Archive className="size-3.5" /><span>{showArchived ? "Hide archived" : `Archived (${tasks.length})`}</span>
        </SidebarMenuButton>
      </SidebarMenuItem>
      {showArchived && tasks.map((t) => <TaskLink key={t.id} t={t} openId={openId} />)}
    </>
  );
}

// A project's tasks in the side column: those not archived, then the three newest that have ended, then a line that shows
// or hides the archived ones. Archiving the task that is open takes it out of the list at once too, as Claude Code does
// and as the note says ("It left the list"); the task stays open where it is.
function ProjectTasks({ tasks, projectId, openId }: { tasks: Task[]; projectId: number; openId: number | null }) {
  const shown = (t: Task) => !isArchived(t);
  return (
    <>
      {tasks.filter((t) => !isClosed(t) && shown(t)).map((t) => <TaskLink key={t.id} t={t} openId={openId} />)}
      {tasks.filter((t) => isClosed(t) && shown(t)).slice(0, 3).map((t) => <TaskLink key={t.id} t={t} openId={openId} />)}
      <ArchivedTasks tasks={tasks.filter((t) => !shown(t))} openId={openId} project={projectId} />
    </>
  );
}

// A project's coordinator, at the top of its project: its conversation, named as what it is.
function LeadLink({ t, openId }: { t: Task; openId: number | null }) {
  const { setOpenMobile } = useSidebar();
  return (
    <SidebarMenuItem>
      <SidebarMenuButton size="sm" isActive={t.id === openId} className={cn("tnav lead-link pl-3", t.id === openId && "open")} data-task={t.id} data-lead={t.lead_of}
        {...row(`task-${t.id}`, () => { logAction("nav.task", { id: t.id }); setOpenMobile(false); })}>
        <Bot className="size-3.5 flex-none text-muted-foreground" /><span className="t truncate">Coordinator</span>
        {t.state === "working" ? <span className="dot ml-auto size-1.5 flex-none rounded-full bg-wb-bright wb-live" title="It is working"></span> : null}
      </SidebarMenuButton>
      <OpenBeside where={`task-${t.id}`} words="Coordinator" />
    </SidebarMenuItem>
  );
}

// The organization this browser looks at, and the others to switch to, with a mark where something waits on the person
// in one of them. With only one there is nothing to switch, and it is not there (Settings says how to add another).
function OrgSwitcher({ here }: { here: Here | null }) {
  const { org, orgs } = useOrg();
  if (orgs.length < 2) return null;
  const waiting = here?.waitingElsewhere ?? 0;
  return (
    <DropdownMenu>
      <DropdownMenuTrigger id="org-switch" className="wb-press mt-3 flex w-full items-center gap-2 rounded-xl border bg-background/60 px-2.5 py-2 text-left text-sm transition-colors duration-(--wb-dur-micro) hover:bg-background focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
        <span className="grid size-6 flex-none place-items-center rounded-md bg-primary/10 text-primary"><Building2 className="size-3.5" /></span>
        <span className="min-w-0 flex-1 leading-tight">
          <span className="block font-mono text-[10.5px] text-muted-foreground">Organization</span>
          <span className="block truncate font-semibold">{org ? orgName(org) : "Default"}</span>
        </span>
        {waiting ? <span id="org-waiting" className={WAITS} title={`${waiting} in other organizations ${waiting === 1 ? "waits" : "wait"} on you`}><span className="sr-only">Waiting in other organizations: </span>{waiting}</span> : null}
        <ChevronsUpDown className="size-4 text-muted-foreground" />
      </DropdownMenuTrigger>
      <OrgMenu manage="orgs-open" />
    </DropdownMenu>
  );
}

// The side column: what to do first (a new task, a quick chat), where to go, the quick chats and every task under its
// project, with a dot for where each stands; Settings and the rest at the bottom left. On a phone it is a sheet.
function Side({ st, here, view, openId }: { st: any; here: Here | null; view: View; openId: number | null }) { // eslint-disable-line @typescript-eslint/no-explicit-any
  const { setOpenMobile, isMobile } = useSidebar();
  const needs = needsCount(here);
  // The open organization's. An archived project leaves the column with its tasks; the search and the Tasks list still
  // find it.
  const projects: any[] = (here?.projects ?? []).filter((p: any) => !(p.archived_ts > 0)); // eslint-disable-line @typescript-eslint/no-explicit-any
  const tasks: Task[] = here?.tasks ?? [];
  // A team chat's agents speak in quick chats of their own: those are the team chat's, listed with it, not here.
  // A project's coordinator talks in a quick chat of its own: that one is listed under its project, not here.
  const everyChat = tasks.filter((t) => t.chat && !t.room && !t.lead_of);
  const chats = everyChat.filter((t) => !isArchived(t)).slice(0, 8);
  const close = () => setOpenMobile(false);
  // The project whose own page is open, to mark it in the list.
  const route = useRoute();
  const projectOpen = view === "project" ? Number(route.path[0] ?? 0) : 0;
  return (
    <Sidebar id="side" className="border-r-0">
      {/* The landmark is in the column, not the column itself: on a phone that is a sheet, a dialog. */}
      <nav aria-label="Side column" className="kit flex h-full min-h-0 flex-col">
        <SidebarHeader className="px-3 pb-1 pt-4">
          <div className="flex items-center gap-2.5 px-1">
            <span className="wb-glow grid size-8 place-items-center rounded-lg bg-primary text-primary-foreground"><Logo /></span>
            <div className="leading-tight">
              <div className="font-display text-lg font-bold tracking-tight">Workroom</div>
              <div className="font-mono text-[11px] text-muted-foreground">{st ? `version ${st.version}` : "connecting…"}</div>
            </div>
          </div>
          <OrgSwitcher here={here} />
          {isMobile && <PhoneFind here={here} />}
          <div className="flex gap-2 pt-3">
            <Button id="task-new" className="wb-glow wb-press h-9 flex-1 rounded-full" title={withKeys("New task", useKeyWords("new"))} onClick={() => { close(); newTask(); }}><Plus />New task</Button>
            <Button id="chat-new" variant="outline" className="wb-press h-9 rounded-full" title="New quick chat, with no project" aria-label="New quick chat" onClick={() => { close(); newTask(CHAT); }}><MessageSquare />Chat</Button>
          </div>
        </SidebarHeader>
        <SidebarContent className="px-1">
          <SidebarGroup>
            <SidebarGroupLabel className="font-mono text-[11px]">Work</SidebarGroupLabel>
            <SidebarMenu className="nav">
              <NavItems side="work" now={view} counts={{ needs: { count: needs, countId: "needs-count", warn: true }, tasks: { count: here ? tasks.length : "", countId: "tasks-count" } }} />
            </SidebarMenu>
          </SidebarGroup>
          <SidebarGroup>
            <SidebarGroupLabel id="side-org-label" className="font-mono text-[11px]">{!here ? "" : here.many ? "Organization" : "How work runs"}</SidebarGroupLabel>
            <SidebarMenu>
              <NavItems side="org" now={view} />
            </SidebarMenu>
          </SidebarGroup>
          <SidebarGroup>
            <SidebarGroupLabel className="font-mono text-[11px]">Connections</SidebarGroupLabel>
            <SidebarMenu>
              <NavItems side="connections" now={view} />
            </SidebarMenu>
          </SidebarGroup>
          <SidebarGroup id="chats">
            <SidebarGroupLabel className="font-mono text-[11px]">Quick chats</SidebarGroupLabel>
            <SidebarMenu>
              {everyChat.length ? (
                <>
                  {chats.map((t) => <TaskLink key={t.id} t={t} openId={openId} />)}
                  <ArchivedTasks tasks={everyChat.filter(isArchived)} openId={openId} />
                </>
              ) : <li className="px-2 py-1 text-xs text-muted-foreground">None yet. Chat starts one.</li>}
            </SidebarMenu>
          </SidebarGroup>
          <TeamChats view={view} close={close} />
          <SidebarGroup>
            <SidebarGroupLabel className="font-mono text-[11px]">Projects</SidebarGroupLabel>
            <SidebarGroupAction id="project-new" title="Add a project" aria-label="Add a project" onClick={() => { close(); openProjectDialog(); }}><Plus /></SidebarGroupAction>
            <div id="projects" className="flex flex-col gap-2">
              {!here ? null : projects.length ? <ByWorkspace here={here} projects={projects}>{(p) => (
                <div className="project" data-project={p.id} key={p.id}>
                  <div className={cn("pname group/p flex items-center gap-1 rounded-md pr-1 text-[13px] font-semibold", projectOpen === p.id && "bg-sidebar-accent text-sidebar-accent-foreground")}>
                    {/* The project's name opens its own page: its tasks by where they stand, its box, what every task starts with. */}
                    <button type="button" className="project-open wb-press flex min-w-0 flex-1 items-center gap-2 rounded-md px-2 py-1 text-left hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                      title={`${p.name}: its page (${p.path})`} aria-current={projectOpen === p.id ? "page" : undefined} data-project={p.id}
                      {...row(place("project", [String(p.id)]), () => { logAction("nav.project", { id: p.id }); close(); })}>
                      <FolderGit2 className="size-4 flex-none text-muted-foreground" /><span className="min-w-0 flex-1 truncate">{p.name}</span>
                      {p.paused_ts > 0 ? <span className="project-paused flex-none font-mono text-[10px] font-normal text-muted-foreground">paused</span> : null}
                    </button>
                    <button className="add grid size-6 place-items-center rounded-md text-muted-foreground opacity-60 transition-opacity duration-(--wb-dur-micro) hover:bg-muted hover:text-foreground hover:opacity-100 focus-visible:opacity-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" type="button"
                      title={`New task in ${p.name}`} aria-label={`New task in ${p.name}`} onClick={() => { close(); newTask(p.id); }}><Plus className="size-3.5" /></button>
                  </div>
                  <SidebarMenu>
                    {p.lead_on === 1 ? tasks.filter((t) => t.id === p.lead_task && t.lead_of === p.id).map((t) => <LeadLink key={t.id} t={t} openId={openId} />) : null}
                    <ProjectTasks tasks={tasks.filter((t) => t.project_id === p.id)} projectId={p.id} openId={openId} />
                  </SidebarMenu>
                </div>
              )}</ByWorkspace> : <div className="empty-note px-2 text-xs text-muted-foreground">{here.projects.length ? "Every project here is archived. Tasks lists them." : `${noProjectYet(here)}. The + beside Projects adds one.`}</div>}
            </div>
          </SidebarGroup>
        </SidebarContent>
        <SidebarFooter className="gap-0.5 border-t border-border/60 p-2">
          <BellRow />
          <Corner view={view} />
        </SidebarFooter>
      </nav>
    </Sidebar>
  );
}

// The team chats, newest first, with a dot on one where an agent is answering; + makes a new one.
function TeamChats({ view, close }: { view: View; close: () => void }) {
  const here = useHere();
  const list = useRooms().data?.rooms ?? [];
  const rooms = here ? list.filter((r) => here.holdsOrg(r.org)) : [];
  const route = useRoute();
  const open = view === "team" ? Number(route.path[0] ?? 0) : 0;
  return (
    <SidebarGroup id="team-chats">
      <SidebarGroupLabel className="font-mono text-[11px]">Team chats</SidebarGroupLabel>
      <SidebarGroupAction id="team-new-side" title="New team chat" aria-label="New team chat" onClick={() => { close(); go(place("team", [], { new: "1" })); }}><Plus /></SidebarGroupAction>
      <SidebarMenu>
        {rooms.length ? rooms.slice(0, 6).map((r) => (
          <SidebarMenuItem key={r.id}>
            <SidebarMenuButton isActive={r.id === open} data-room={r.id} {...row(place("team", [String(r.id)]), close)}>
              <Users className="size-4" /><span className="truncate">{r.name}</span>
              {r.busy ? <span className="wb-live ml-auto size-2 flex-none rounded-full bg-primary" aria-label="An agent is answering" /> : null}
            </SidebarMenuButton>
            <OpenBeside where={place("team", [String(r.id)])} words={r.name} />
          </SidebarMenuItem>
        )) : (
          <SidebarMenuItem>
            <SidebarMenuButton isActive={view === "team"} onClick={() => { close(); go("team"); }} className="text-muted-foreground">
              <Users className="size-4" /><span className="truncate">Talk with several agents</span>
            </SidebarMenuButton>
          </SidebarMenuItem>
        )}
      </SidebarMenu>
    </SidebarGroup>
  );
}

// The bottom-left corner: Settings, where it is easy to find, and a menu of the rest (the record, the sandbox, light
// or dark, the setup steps, Sign out), headed by the person's name when they have said it.
function Corner({ view }: { view: View }) {
  const { setOpenMobile } = useSidebar();
  const dark = useDark();
  const name = useMe()?.name;
  const to = (v: View) => (e: React.MouseEvent) => { logAction("nav.open", { id: v }); setOpenMobile(false); goOrBeside(e, v); };
  return (
    <div className="flex items-center gap-1">
      <button id="settings-open" type="button" title="The settings file: see and change it"
        className="wb-press flex h-9 flex-1 items-center gap-2 rounded-lg px-2 text-sm font-medium transition-colors duration-(--wb-dur-micro) hover:bg-background focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        onClick={() => { logAction("account.settings"); setOpenMobile(false); void openSettings(); }}>
        <SettingsIcon className="size-4 text-muted-foreground" />Settings
      </button>
      <DropdownMenu>
        <DropdownMenuTrigger id="corner-more" aria-label="More" className="grid size-9 place-items-center rounded-lg text-muted-foreground hover:bg-background hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
          <MoreHorizontal className="size-4" />
        </DropdownMenuTrigger>
        <DropdownMenuContent side="top" align="end" className="w-56">
          {name ? <><DropdownMenuGroup><DropdownMenuLabel id="corner-name" dir="auto" title={name} className="truncate text-sm font-semibold text-foreground">{name}</DropdownMenuLabel></DropdownMenuGroup><DropdownMenuSeparator /></> : null}
          {pages("corner").map(([v, { icon: Ic, words }]) => (
            <DropdownMenuItem key={v} data-view={v} onClick={to(v)}><Ic className="size-4" />{words}{view === v ? <Check className="ml-auto size-4 text-primary" /> : null}</DropdownMenuItem>
          ))}
          <DropdownMenuSeparator />
          <DropdownMenuItem id="theme-toggle" onClick={() => { const next = otherTheme(); logAction("theme.toggle", { to: next }); setTheme(next); }}>
            {dark ? <Sun className="size-4" /> : <Moon className="size-4" />}{dark ? "Light" : "Dark"}
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => { logAction("account.setup"); setOpenMobile(false); openSetup(); }}><Wand2 className="size-4" />Run setup again</DropdownMenuItem>
          <DropdownMenuItem id="news-open" onClick={() => { setOpenMobile(false); openNews(); }}><Megaphone className="size-4" />What’s new</DropdownMenuItem>
          {signedIn() ? <>
            <DropdownMenuSeparator />
            <DropdownMenuItem id="sign-out" onClick={() => { logAction("page.sign_out"); void signOut(); }}><LogOut className="size-4" />Sign out</DropdownMenuItem>
          </> : null}
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  );
}

function Logo() {
  return (
    <svg viewBox="0 0 24 24" className="size-4" fill="none" stroke="currentColor" strokeWidth={2.2} strokeLinecap="round" aria-hidden="true">
      <path d="M12 3v4M12 17v4M3 12h4M17 12h4" /><circle cx="12" cy="12" r="4" />
    </svg>
  );
}

// A phone's tab bar: what needs you, the Overview, a new task, the tasks, and More, which opens the side column.
function TabBar({ here, view }: { here: Here | null; view: View }) {
  const { setOpenMobile, openMobile } = useSidebar();
  const needs = needsCount(here);
  const tab = (v: View, Ic: Icon, words: string, extra?: ReactNode) =>
    <button className={v === view ? "on" : ""} data-view={v} type="button" onClick={() => { logAction("tab.open", { id: v }); go(along(v)); }}><Ic className="size-5" />{words}{extra}</button>;
  return (
    <nav id="tabbar" className="legacy" aria-label="Workroom on a phone">
      {tab("needs", Inbox, "Needs you", <span id="tab-needs-n" className="count warn" hidden={!needs}>{String(needs)}</span>)}
      {tab("overview", LayoutDashboard, "Overview")}
      <button id="tab-new" className="tab-new" type="button" onClick={() => newTask()}><Plus className="size-5" />New task</button>
      {tab("tasks", ListChecks, "Tasks")}
      <button id="tab-more" className={!["needs", "overview", "tasks", "task"].includes(view) || openMobile ? "on" : ""} type="button" aria-haspopup="dialog"
        onClick={() => { logAction("tab.more"); setOpenMobile(true); }}><MoreHorizontal className="size-5" />More</button>
    </nav>
  );
}
