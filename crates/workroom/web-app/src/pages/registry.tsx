import type { ComponentType } from "react";
import type { LaterPage } from "../lib/later";
import BoardPage from "./Board";
import WorkflowsPage from "./Workflows";
import TriggersPage from "./Triggers";
import AccountsPage from "./Accounts";
import UsagePage from "./Usage";
import ToolsPage from "./Tools";
import OrgsPage from "./Orgs";
import AgentsPage from "./Agents";
import TeamPage from "./Team";
import GoalsPage from "./Goals";
import AttemptsPage from "./Attempts";

// What a visit does not start with: the pages of the left column's lower parts, the settings dialogs and the
// setup steps. They are one file of their own, ui-pages.js, which the page fetches a moment after it shows
// (lib/later.ts). Each page is a file here, by the address that opens it: a new one goes in this list and in
// LATER there.
export const builtFrom = PAGE_SOURCE;
export { RemarkBox } from "../task/RemarkBox";
export { Setup } from "../views/Setup";
export { ProjectSettingsDialog } from "../views/settings/ProjectSettingsDialog";
export { SettingsDialog } from "../views/settings/SettingsDialog";
export const KIT_PAGES: Record<LaterPage, ComponentType> = {
  board: BoardPage, workflows: WorkflowsPage, triggers: TriggersPage,
  accounts: AccountsPage, usage: UsagePage, tools: ToolsPage, orgs: OrgsPage, agents: AgentsPage, team: TeamPage, goals: GoalsPage,
  // Opened by the row of a piece of work (lib/attempts.ts), not from the side column: a visit does not start with it.
  attempts: AttemptsPage,
};
