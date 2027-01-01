// What a budget's form works out: what a budget says as a form and back, what is missing in it, and what a measure can
// not count. Nothing is drawn here: BudgetDialog in Usage.tsx draws it.
import type { PickOption } from "@/components/workbench";
import type { Begin } from "@/lib/budgets";
import type { Budget, Cannot } from "@/lib/queries";

export const orgOfScope = (scope = "") => /^(?:org|workflow|workspace):([^/]+)/.exec(scope)?.[1];

export type ScopeKind = "account" | "org" | "workspace" | "project" | "workflow" | "item";
// `project`: its folder, by which the budget names it.
export type BForm = { id: string; scopeKind: ScopeKind; account: string; org: string; workflow: string; workspace: string; project: string; measure: Budget["measure"]; limit: string; period: Budget["period"]; tz: string; warn_at: string };

export function formOf(b: Budget | null, org: string): BForm {
  const f: BForm = { id: "", scopeKind: "account", account: "", org, workflow: "", workspace: "", project: "", measure: "usd", limit: "", period: "month", tz: "", warn_at: "80" };
  if (!b) return f;
  const [kind, rest] = b.scope === "item" ? ["item", ""] : [b.scope.slice(0, b.scope.indexOf(":")), b.scope.slice(b.scope.indexOf(":") + 1)];
  const sk = kind as ScopeKind;
  return {
    ...f, id: b.id, scopeKind: sk, measure: b.measure, period: b.period, limit: String(b.limit), tz: b.tz ?? "", warn_at: String(b.warn_at),
    account: sk === "account" ? rest : "", org: orgOfScope(b.scope) ?? b.org ?? org,
    workspace: sk === "workspace" ? rest.split("/")[1] : "", project: sk === "project" ? rest : "",
    workflow: sk === "workflow" ? rest.split("/").slice(1).join("/") : "",
  };
}
/** What the form starts with: the budget that is changed, or a new one with what it was asked to `begin` with. */
export function startOf(b: Budget | null, org: string, begin: Begin | undefined, projects: { id: number; path: string }[]): BForm {
  const f = formOf(b, org);
  if (!begin) return f;
  return "workspace" in begin ? { ...f, scopeKind: "workspace", workspace: begin.workspace }
    : { ...f, scopeKind: "project", project: projects.find((p) => p.id === begin.project)?.path ?? "" };
}

const scopeOf = (f: BForm) => (f.scopeKind === "item" ? "item" : f.scopeKind === "account" ? `account:${f.account}` : f.scopeKind === "org" ? `org:${f.org}` : f.scopeKind === "project" ? `project:${f.project}` : f.scopeKind === "workspace" ? `workspace:${f.org}/${f.workspace}` : `workflow:${f.org}/${f.workflow}`);
const bodyOf = (f: BForm): Record<string, string> => ({ scope: scopeOf(f), measure: f.measure, limit: f.limit.trim(), period: f.period, tz: f.tz.trim(), warn_at: f.warn_at.trim() });
/** What is sent for a new budget: what was filled in. */
export const newOf = (f: BForm) => Object.fromEntries(Object.entries({ id: f.id.trim(), ...bodyOf(f) }).filter(([, v]) => v !== ""));
/** What is sent for one that is there: what is not as it was; null when nothing is. */
export function changedOf(start: BForm, f: BForm): Record<string, string> | null {
  const before = bodyOf(start), changed = Object.entries(bodyOf(f)).filter(([k, v]) => v !== before[k]);
  return changed.length ? Object.fromEntries(changed) : null;
}

export function missingIn(f: BForm): Partial<Record<keyof BForm, string>> {
  const missing: Partial<Record<keyof BForm, string>> = {};
  if (f.scopeKind === "account" && !f.account) missing.account = "Choose the account it counts.";
  if (f.scopeKind === "workflow" && !f.workflow) missing.workflow = "Choose the workflow it counts.";
  if (f.scopeKind === "workspace" && !f.workspace) missing.workspace = "Choose the workspace it counts.";
  if (f.scopeKind === "project" && !f.project) missing.project = "Choose the project it counts.";
  if (!f.limit.trim()) missing.limit = "Say how much: a number above 0.";
  return missing;
}

// What it counts now is a choice too when it is gone, in the organization that had it.
export const withGone = (now: string, there: PickOption[]): PickOption[] =>
  (now && !there.some((o) => o.value === now) ? [...there, { value: now, label: now, description: "It is not there, or cannot be used" }] : there);

/** The form once an account was picked. Dollars is a new form's first choice; for an account that can never be counted in
 *  them, turns are. */
export const withAccount = (f: BForm, account: string, cannot: Cannot | undefined, editing: boolean): BForm =>
  ({ ...f, account, measure: !editing && f.measure === "usd" && cannot?.usd_refused ? "turns" : f.measure });

export const measureHint = (m: Budget["measure"]) => (m === "usd" ? "The cost the program reported; Claude Code’s is its own estimate. A program that reports none is not counted."
  : m === "tokens" ? "In, out and cache, as the program reported them." : "Turns of an agent, whatever they used: always countable.");
/** Why the account's turns cannot, or may not, be counted in the measure; null where they can. */
export function cannotWords(m: Budget["measure"], cannot: Cannot | null, account: string): { refused: boolean; words: string } | null {
  if (!cannot || m === "turns" || !cannot[m]) return null;
  const refused = !!(m === "usd" ? cannot.usd_refused : cannot.tokens_refused);
  return { refused, words: refused
    ? `${account} cannot be counted in ${m === "usd" ? "dollars" : "tokens"}: ${cannot[m]}. Count its turns${m === "usd" && !cannot.tokens ? " or tokens" : ""} instead.`
    : `${account} may not report ${m === "usd" ? "a cost" : "tokens"}: ${cannot[m]}. A budget in turns always counts.` };
}
