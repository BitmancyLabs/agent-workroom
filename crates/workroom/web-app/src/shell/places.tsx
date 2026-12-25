// Every page there is, said once: the side column draws its pages from this list and Ctrl K offers the same ones. A view
// added to lib/route.ts without a line here does not build, so a new page is in both or in neither.
import type { ComponentType } from "react";
import {
  Bot, Building2, Columns3, FolderGit2, Gauge, Inbox, KeyRound, LayoutDashboard, ListChecks, MessagesCircle, MessageSquare, ScrollText, ShieldCheck, SquareSplitHorizontal, Target, Timer, Users, Workflow, Wrench,
} from "lucide-react";
import { titleIn, workOf } from "../lib/attempts";
import type { Here } from "../lib/here";
import type { Route, View } from "../lib/route";

export type Icon = ComponentType<{ className?: string }>;
/** Where the side column has it: in a group of pages, in the menu at its foot (`corner`), or in a part of its own (the
 *  organization switcher, the team chats). */
type Side = "work" | "org" | "connections" | "corner" | "own";
export type Page = { icon: Icon; words: string; help: string; side: Side };
/** The views that are pages: a task, a project and the attempts at one task are opened by their own names, a task's side
 *  questions in the task. */
export type PageView = Exclude<View, "task" | "project" | "side" | "attempts">;

const PAGES: Record<PageView, Page> = {
  overview: { side: "work", icon: LayoutDashboard, words: "Overview", help: "What runs, what waits, what just happened" },
  needs: { side: "work", icon: Inbox, words: "Needs you", help: "Every agent that waits on you" },
  tasks: { side: "work", icon: ListChecks, words: "Tasks", help: "Every task, and the projects' check commands" },
  board: { side: "work", icon: Columns3, words: "Board", help: "A project's tasks by the step they are in" },
  goals: { side: "org", icon: Target, words: "Goals", help: "What the work is for, across projects" },
  agents: { side: "org", icon: Bot, words: "Agents", help: "Your named agents, and each agent program's sign-in" },
  workflows: { side: "org", icon: Workflow, words: "Workflows", help: "The steps tasks go through" },
  triggers: { side: "org", icon: Timer, words: "Schedules and webhooks", help: "Work that starts by the clock, or from outside" },
  accounts: { side: "connections", icon: KeyRound, words: "Accounts", help: "Subscriptions, API keys and model servers" },
  usage: { side: "connections", icon: Gauge, words: "Usage and budgets", help: "What was used, what it cost, and your limits" },
  tools: { side: "connections", icon: Wrench, words: "Tools", help: "What agents can do, and tool servers (MCP)" },
  record: { side: "corner", icon: ScrollText, words: "Record", help: "Every step, and whether it checks out" },
  sandbox: { side: "corner", icon: ShieldCheck, words: "Sandbox", help: "Where agents run and what they reach" },
  orgs: { side: "own", icon: Building2, words: "Organizations", help: "Sets of projects and agents kept apart: add one, or put a project in another" },
  team: { side: "own", icon: Users, words: "Team chats", help: "Talk with several agents in one conversation" },
};

/** What the place a route names is called, and its icon: a page by its name, a task by its title. */
export function nameOfPlace(route: Route, here: Here | null): { icon: Icon; words: string } {
  if (route.view === "task") return { icon: MessageSquare, words: titleIn(here?.st, route.task!) || `Task ${route.task}` };
  if (route.view === "project") return { icon: FolderGit2, words: here?.nameOf(Number(route.path[0])) || "Project" };
  if (route.view === "attempts") return { icon: SquareSplitHorizontal, words: workOf(here?.st, Number(route.path[1]))?.title ?? "Several attempts" };
  if (route.view === "side") return { icon: MessagesCircle, words: "Side questions" };
  return PAGES[route.view];
}

/** The pages in the order of the list; of one part of the side column only, when it is named. */
export const pages = (side?: Side) => (Object.entries(PAGES) as [PageView, Page][]).filter(([, p]) => !side || p.side === side);
