// Where a budget is set from another page: the address that opens the form under Usage and budgets with a workspace or a
// project of the open organization chosen, and how that page reads it.
import { place } from "./route";

export type Begin = { workspace: string } | { project: number };
export const budgetForm = (of: Begin) => place("usage", [], { budget: "project" in of ? `project-${of.project}` : `workspace-${of.workspace}` });
/** What such an address asks for; null for one that asks for nothing that can be meant. */
export function budgetAsked(word: string | undefined): Begin | null {
  const [, kind, id] = /^(project|workspace)-(.+)$/.exec(word ?? "") ?? [];
  return kind === "workspace" ? { workspace: id } : kind && /^\d+$/.test(id) ? { project: Number(id) } : null;
}
