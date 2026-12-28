// A page or a task, by its route, as its frame draws it: the same parts in the main place (Shell.tsx) and beside a task
// (Beside.tsx). A page lays itself out by the width of the place it is in (the container "main"), never by the window's.
import { memo, useMemo, useState } from "react";
import { cn } from "@/lib/utils";
import { Fetched } from "@/components/app/fetched";
import { LATER, laterPages, type LaterPage } from "../lib/later";
import { want } from "../lib/openTask";
import type { Route } from "../lib/route";
import ProjectPage from "../pages/Project";
import { SideView } from "../task/Sides";
import { TaskOrAsk } from "../task/TaskOrAsk";
import { NeedsView, Overview, TasksView } from "../views/Overview";
import { RecordView, SandboxView } from "../views/Record";

/** How a place fills its frame (page.css). A task, its side questions, and in a `narrow` place an open team chat, fill it: a conversation that
 *  scrolls on its own, with its reply box docked under it. In a wider one an open team chat takes the frame's height under
 *  the page's head (pages/Team.tsx), and an open workflow does for its graph (pages/workflows/Editor.tsx); in a narrow one that
 *  one scrolls as a page. */
export function frameClass(route: Route, narrow: boolean): string {
  const room = route.view === "team" && !!route.path[0], workflow = route.view === "workflows" && !!route.path[1];
  return cn((route.view === "task" || route.view === "side" || (narrow && room)) && "full", !narrow && (room || workflow) && "room");
}
/** The page an address is on: another one starts at its top, a place inside a page (a tab, an open agent) does not. */
export const pageOf = (route: Route) => `${route.view}/${route.view === "task" ? route.task : route.view === "project" || route.view === "team" ? route.path[0] ?? "" : route.view === "attempts" ? route.path.join("/") : ""}`;

/** What was asked for along with the task a route opens (lib/openTask.ts). */
export const wantOf = (route: Route) => (want && route.view === "task" && route.task === want.id ? want : undefined);

const LEGACY = ["overview", "tasks", "record", "sandbox"];
const comesLater = (view: Route["view"]): view is LaterPage => (LATER as readonly string[]).includes(view);

/** The place of a route, drawn beside a task. Its elements have ids of their own: the main place keeps each page's. */
export const PlaceView = memo(function PlaceView({ route }: { route: Route }) {
  const [el, setEl] = useState<HTMLElement | null>(null);
  const asked = useMemo(() => wantOf(route), [route]);
  const view = route.view;
  if (view === "task") {
    return <div id="beside-task" ref={setEl} className="task-frame view legacy wb-enter fill-mode-backwards">{el && <TaskOrAsk key={route.task} id={route.task!} frame={el} want={asked} />}</div>;
  }
  return (
    <section key={view} ref={setEl} id="beside-view" data-view={view} className={cn("view wb-enter fill-mode-backwards", LEGACY.includes(view) ? "legacy" : "kit")}>
      {view === "overview" ? el && <Overview el={el} /> : view === "needs" ? <NeedsView /> : view === "tasks" ? <TasksView />
        : view === "record" ? <RecordView key={route.n} /> : view === "sandbox" ? <SandboxView />
        : view === "project" ? <ProjectPage key={route.n} /> : view === "side" ? <SideView />
        : comesLater(view) ? <Fetched part={laterPages}>{({ KIT_PAGES }) => { const P = KIT_PAGES[view]; return <P key={route.n} />; }}</Fetched> : null}
    </section>
  );
});
