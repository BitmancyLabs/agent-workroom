// Figures as the page writes them: dollars, counts, and a budget's limit, period and scope.

const usd = (n: number) => new Intl.NumberFormat("en-US", {
  style: "currency", currency: "USD", minimumFractionDigits: 2, maximumFractionDigits: n !== 0 && Math.abs(n) < 0.1 ? 4 : 2,
}).format(n);
/** What stands where nobody can say what was used: never a 0, which would say that nothing was. */
export const NOT_KNOWN = "not known";
/** Dollars as reported; what is not known is said, never written as $0. */
export const dollars = (n: number | null | undefined) => (n === null || n === undefined ? NOT_KNOWN : usd(n));
/** A cost beside other facts: nothing when none was reported or it is nothing. */
export const cost = (n?: number | null) => (n ? usd(Number(n)) : "");
/** What a task has cost, from its conversations and turns: "$1.23", "$1.23, and 2 turns not known", "not known", or
 *  nothing where nothing was spent yet. What an account searched for it is in it. A turn or a search that runs and has
 *  said nothing so far is not missing. */
type Spent = { state: string; cost_usd?: number | null }[];
export function taskCost(v: { sessions?: { cost_usd?: number | null }[]; turns?: Spent; searches?: Spent }): string {
  const sum = [...(v.sessions ?? []), ...(v.searches ?? [])].reduce((n, s) => n + (s.cost_usd ?? 0), 0);
  const without = (all: Spent | undefined, one: string, more: string) => {
    const n = (all ?? []).filter((t) => t.cost_usd === null && t.state !== "running").length;
    return n ? [`${n} ${n === 1 ? one : more}`] : [];
  };
  const missing = [...without(v.turns, "turn", "turns"), ...without(v.searches, "search", "searches")];
  if (!missing.length) return cost(sum);
  return sum ? `${usd(sum)}, and ${missing.join(" and ")} ${NOT_KNOWN}` : NOT_KNOWN;
}
/** What stands under a task's cost: what the figure is, and why a turn's is not known (the server's own words, one of
 *  each). `spend` is what `taskCost` says. */
export function costWords(spend: string, reasons: string[]): string {
  const why = [...new Set(reasons.filter(Boolean))].join("; ");
  const some = "What the agent's program reported, not a bill.";
  if (!spend.includes(NOT_KNOWN)) return `${some} With a plan, you pay the plan's price.`;
  if (spend === NOT_KNOWN) return why ? `No cost is known: ${why}.` : "The agent's program did not say what it cost.";
  return `${some} ${why ? `${spend.includes("turn") && spend.includes("search") ? "Some turns and searches are" : spend.includes("turn") ? "Some turns are" : "Some searches are"} not in it: ${why}.` : "It did not say what the other turns cost."}`;
}
export const whole = (n: number | null | undefined) => (n === null || n === undefined ? "—" : new Intl.NumberFormat("en-US").format(n));
export const compact = (n: number) => new Intl.NumberFormat("en-US", { notation: "compact", maximumFractionDigits: 1 }).format(n);

// ------------------------------------------------------------------ budgets

type Measure = "usd" | "tokens" | "turns";
export type Period = "day" | "week" | "month" | "total";
/** A figure without its unit, for "X of Y units". */
export const bare = (m: Measure, n: number | null | undefined) =>
  n === null || n === undefined ? "—" : m === "usd" ? dollars(n) : whole(Math.round(n));
/** A figure with its unit: "$5.00", "20,000 tokens", "12 turns". */
export const amount = (m: Measure, n: number | null | undefined) =>
  n === null || n === undefined ? "—" : m === "usd" ? dollars(n) : m === "tokens" ? `${whole(Math.round(n))} tokens` : `${whole(Math.round(n))} ${Math.round(n) === 1 ? "turn" : "turns"}`;
export const PERIOD_WORDS: Record<Period, string> = { day: "a day", week: "a week", month: "a month", total: "in all" };
/** What a budget counts, as its scope says: "Each work item", "Account Work", "Organization Newsroom". `its`: what the
 *  server calls its account, workflow, workspace or project; one that is gone has no name but what the scope says. */
export function scopeWords(scope: string, orgName: (id: string) => string = (id) => id, its: { name?: string } = {}): string {
  if (scope === "item") return "Each work item";
  const [kind, rest] = [scope.slice(0, scope.indexOf(":")), scope.slice(scope.indexOf(":") + 1)];
  if (kind === "account") return `Account ${its.name || rest}`;
  if (kind === "org") return `Organization ${orgName(rest)}`;
  if (kind === "workflow") return `Workflow ${its.name || rest}`;
  if (kind === "workspace") return `Workspace ${its.name || rest.split("/")[1]}`;
  if (kind === "project") return its.name ? `Project ${its.name}` : `Project in ${rest}`;
  return scope;
}
/** A budget in a sentence, by what it counts and how much: "the budget for the workspace Marketing, $50.00 a month". Of two
 *  that share a name, with what tells it from the other. Its id is for the settings file. */
export function budgetWords(b: { scope: string; measure: Measure; limit: number; period: Period; name?: string; beside?: string; gone?: boolean }, orgName?: (id: string) => string): string {
  const what = scopeWords(b.scope, orgName, b);
  return `the budget for ${b.scope === "item" ? "" : "the "}${what[0].toLowerCase()}${what.slice(1)}${b.beside && !b.gone ? ` (${b.beside})` : ""}, ${amount(b.measure, b.limit)} ${PERIOD_WORDS[b.period]}`;
}
