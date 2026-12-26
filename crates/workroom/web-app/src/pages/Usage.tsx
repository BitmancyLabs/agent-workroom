import { useEffect, useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { BarChart3, ChevronDown, CircleAlert, Gauge, Pencil, Plus, Trash2, Unlock } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { DataTable, EmptyState, ErrorState, LoadingRows, Picker, StatGrid, useConfirm, type Column, type PickOption } from "@/components/workbench";
import { api, at, send } from "@/lib/api";
import { NO_WORKSPACE, orgOfItem, projectsIn, usableWorkspaces, useLookedAt, type LookedAt } from "@/lib/here";
import { budgetAsked, type Begin } from "@/lib/budgets";
import { place, useNav, useRoute } from "@/lib/route";
import { SHOW_ALL, ShowAllLine, WorkspaceChoice } from "@/components/app/workspace-choice";
import { useEveryOrg, useOrg } from "@/lib/org";
import { ScopeLine, useScope, type Scope } from "@/components/app/scope";
import { useAccounts, useBudgets, type Budget, type BudgetStatus as Status } from "@/lib/queries";
import { cn } from "@/lib/utils";
import { Page } from "./Page";
import { ListCard, ProblemNote, RowMenu } from "./accounts-shared";
import { amount, bare, budgetWords, compact, dollars, NOT_KNOWN, PERIOD_WORDS, scopeWords, whole } from "@/lib/figures";
import { StatePill } from "@/components/app/budgets-of";
import { Field, FormDialog, Refusal, Segmented, TextInput } from "@/components/app/form";

// Usage and budgets: what the meter holds, added up (GET /api/usage), and the limits checked before each turn
// (GET /api/budgets). Figures are what the agent programs reported, a running turn's as far as it has come: a turn whose
// use is not known is counted beside the sums, never as 0, and the page says so.

type Row = {
  account?: string; org?: string; model?: string; item?: number; day?: string; title?: string;
  // By project or workspace: which one (null: none of them), its name, and what tells it from another of that name.
  project?: number | null; workspace?: string | null; name?: string; beside?: string;
  turns: number; running: number; cost_usd: number | null; turns_without_cost: number;
  input_tokens: number | null; output_tokens: number | null; cache_read_tokens: number | null; cache_write_tokens: number | null;
  turns_without_tokens: number;
};
/** Why some turns of an account have no tokens, or no cost. */
type NotKnown = { what: "tokens" | "cost"; account: string; why: string; turns: number };
type UsageAnswer = { by: string; since: number; tz?: string | null; usage: Row[]; not_known?: NotKnown[]; note: string };

type Period = "today" | "7" | "30";
type By = "account" | "org" | "workspace" | "project" | "model" | "item" | "day";
const PERIODS: { value: Period; label: string }[] = [{ value: "today", label: "Today" }, { value: "7", label: "7 days" }, { value: "30", label: "30 days" }];
const BY: PickOption[] = [
  { value: "account", label: "By account" }, { value: "org", label: "By organization" },
  { value: "workspace", label: "By workspace", description: "Where each project is now" }, { value: "project", label: "By project" },
  { value: "model", label: "By last model", description: "Each turn under the model of its last answer" },
  { value: "item", label: "By work item" }, { value: "day", label: "By day" },
];
const BY_HEAD: Record<By, string> = { account: "Account", org: "Organization", workspace: "Workspace", project: "Project", model: "Last model", item: "Work item", day: "Day" };
const KEYS = [["budgets"], ["usage"]];
// Where a budget is changed: in the organization the server says it is in, which for one that was removed is the built-in one; one of an account, or of each item, is this computer's.
const orgOfScope = (scope = "") => /^(?:org|workflow|workspace):([^/]+)/.exec(scope)?.[1];
const placeOf = (b: { id: string; org?: string }, what = "", counts?: string) => {
  const org = b.org ?? counts, path = `/api/budgets/${encodeURIComponent(b.id)}${what}`;
  return org ? at(org, path) : path;
};

// The browser's time zone: the server counts the days in it too, so "today" and each day's bar are the person's own
// calendar, not the machine's.
function zoneQuery(): string {
  let zone = "";
  try { zone = Intl.DateTimeFormat().resolvedOptions().timeZone ?? ""; } catch { /* the machine's own, then */ }
  return zone ? `&tz=${encodeURIComponent(zone)}` : "";
}
const dayText = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
/** The days of a period, oldest first, in the browser's calendar, which the server is asked to count in: the first
 *  one is `since`. */
function daysOf(p: Period): string[] {
  const n = p === "today" ? 1 : Number(p);
  const out: string[] = [];
  for (let i = n - 1; i >= 0; i--) { const d = new Date(); d.setDate(d.getDate() - i); out.push(dayText(d)); }
  return out;
}
const tokensOf = (r: Row) => (r.input_tokens === null ? null : (r.input_tokens ?? 0) + (r.output_tokens ?? 0) + (r.cache_read_tokens ?? 0) + (r.cache_write_tokens ?? 0));

/** Beside a sum that some turns are missing from: that they are not known, and that the real use is therefore higher. */
const missingWords = (n: number, sum: number | null) =>
  `${whole(n)} ${n === 1 ? "turn" : "turns"} ${NOT_KNOWN}${sum === null ? "" : ", so more was used"}`;

export default function UsagePage() {
  const [period, setPeriod] = useState<Period>("7");
  const [chosen, setBy] = useState<By>("account");
  const [mine, look] = [useScope(), useLookedAt()];
  // A workspace is the open organization's: every organization's figures are of none, and choosing one goes back to its own.
  const scope = { ...mine, flip: () => { if (!mine.every) look.choose(""); mine.flip(); } };
  const chooseWorkspace = (word: string) => { if (word && mine.every) mine.flip(); look.choose(word); };
  const part = scope.every ? "" : look.word;
  const asked = scope.query + (part ? `&workspace=${encodeURIComponent(part)}` : "");
  // Not before the organization's workspaces are known, or the whole would show first in place of the part.
  const enabled = !!look.whole;
  // Of one organization's part there is nothing to group by organization.
  const spaces = !!look.whole?.workspaces.length;
  const offered = BY.filter((o) => (o.value === "org" ? !scope.many || scope.all : o.value !== "workspace" || spaces));
  const by = offered.some((o) => o.value === chosen) ? chosen : "account";
  const days = useMemo(() => daysOf(period), [period]);
  const since = days[0];
  const zone = useMemo(zoneQuery, []);
  const daily = useQuery<UsageAnswer>({ queryKey: ["usage", "day", since, zone, asked], enabled, refetchOnMount: "always", queryFn: () => api("GET", `/api/usage?by=day&since=${since}${zone}${asked}`) });
  const grouped = useQuery<UsageAnswer>({ queryKey: ["usage", by, since, zone, asked], enabled, refetchOnMount: "always", queryFn: () => api("GET", `/api/usage?by=${by}&since=${since}${zone}${asked}`) });
  const rows = daily.data?.usage ?? [];
  const sum = (f: (r: Row) => number | null) => rows.reduce<number | null>((a, r) => { const v = f(r); return v === null ? a : (a ?? 0) + v; }, null);
  const cost = sum((r) => r.cost_usd), tokens = sum(tokensOf), turns = sum((r) => r.turns) ?? 0;
  const noCost = rows.reduce((a, r) => a + r.turns_without_cost, 0), noTokens = rows.reduce((a, r) => a + r.turns_without_tokens, 0);
  const series = (f: (r: Row) => number | null) => days.map((d) => f(rows.find((r) => r.day === d) ?? ({} as Row)) ?? 0);
  const parts = ([["in", "input_tokens"], ["out", "output_tokens"], ["cache read", "cache_read_tokens"], ["cache written", "cache_write_tokens"]] as const)
    .map(([word, key]) => `${compact(sum((r) => r[key]) ?? 0)} ${word}`).join(" · ");
  const loading = daily.isPending, error = daily.isError ? (daily.error as Error).message : undefined;
  const periodWords = period === "today" ? "today" : `in the last ${period} days`;

  return (
    <Page
      title="Usage and budgets"
      purpose="What your agents have spent, and the limits that stop them before they spend more."
      actions={<Segmented name="period" label="Period" value={period} onChange={setPeriod} options={PERIODS} />}
    >
      <WorkspaceChoice look={{ ...look, word: part }} onChoose={chooseWorkspace} />
      <ScopeLine id="usage-scope" scope={scope} />
      {part ? <ShowAllLine id="usage-part" look={look}>{`Showing only what was used ${look.at}.`}</ShowAllLine> : null}
      {/* The kit's cards go by the window's width; here by the place's, with smaller figures and in two columns or one, so
          that no figure is cut: a card has room for $12,345.67, and a longer one goes on in a second line. */}
      <div className="[&_.wb-num]:whitespace-normal [&_.wb-num]:wrap-anywhere @max-[56rem]/main:[&_.wb-num]:text-3xl @max-[48rem]/main:[&>div]:grid-cols-2 @max-[35rem]/main:[&>div]:grid-cols-1"><StatGrid stats={[
        { label: "Spend", loading, error, value: cost === null ? undefined : dollars(cost), trend: period === "today" ? undefined : series((r) => r.cost_usd),
          detail: turns === 0 ? `No turns ${periodWords}` : noCost ? missingWords(noCost, cost) : "As the programs reported it" },
        { label: "Tokens", loading, error, value: tokens === null ? undefined : compact(tokens), trend: period === "today" ? undefined : series(tokensOf),
          detail: turns === 0 ? `No turns ${periodWords}` : [tokens === null ? "" : parts, noTokens ? missingWords(noTokens, tokens) : ""].filter(Boolean).join(". ") },
        { label: "Turns", loading, error, value: turns === 0 && !loading ? undefined : whole(turns), trend: period === "today" ? undefined : series((r) => r.turns),
          detail: turns === 0 ? `No agent has worked ${part ? `${look.at} ` : ""}yet in this period` : `Of agents ${periodWords}` },
      ]} /></div>

      {period !== "today" && (
        <DayBars days={days} rows={rows} loading={loading} error={error} onRetry={() => void daily.refetch()} look={part ? look : undefined} />
      )}

      <Breakdown by={by} options={offered} setBy={setBy} q={grouped} periodWords={part ? `${look.at} ${periodWords}` : periodWords} />
      <NotKnownList rows={daily.data?.not_known ?? []} />
      <BudgetList scope={scope} look={{ ...look, word: part, at: part ? look.at : "" }} />
    </Page>
  );
}

/** One column per day: spend when any turn reported a cost, else tokens. Each column says its figures on hover and
 *  to a screen reader; the breakdown "By day" is the same numbers as a table. `look`: the workspace the rows are of. */
function DayBars({ days, rows, loading, error, onRetry, look }: { days: string[]; rows: Row[]; loading: boolean; error?: string; onRetry: () => void; look?: LookedAt }) {
  const [hover, setHover] = useState<number | null>(null);
  const byDay = days.map((d) => rows.find((r) => r.day === d));
  const useCost = rows.some((r) => r.cost_usd !== null);
  const val = (r?: Row) => (r ? (useCost ? r.cost_usd ?? 0 : tokensOf(r) ?? 0) : 0);
  const max = Math.max(...byDay.map(val), 0);
  const turns = byDay.reduce((a, r) => a + (r?.turns ?? 0), 0);
  // A day on which turns ran and none said its use is not known; one on which none ran used nothing.
  const fmt = (r?: Row) => {
    const n = !r || !r.turns ? 0 : useCost ? r.cost_usd : tokensOf(r);
    return useCost ? dollars(n) : n === null ? `tokens ${NOT_KNOWN}` : `${whole(n)} tokens`;
  };
  const label = (d: string) => new Date(`${d}T12:00:00`).toLocaleDateString(undefined, { month: "short", day: "numeric" });
  const h = hover !== null ? byDay[hover] : undefined;
  return (
    <ListCard title={useCost ? "Spend by day" : "Tokens by day"}>
      {error ? <ErrorState name="usage-days" body={error} onRetry={onRetry} />
        : loading ? <LoadingRows rows={2} label="Loading the days" />
        : turns === 0 && look ? <EmptyState icon={<BarChart3 className="size-5" />} title={`No usage ${look.at} yet`} body={`No agent has run a turn ${look.at} in these days.`}
            action={<Button variant="outline" className="h-10 rounded-full" onClick={() => look.choose("")}>{SHOW_ALL}</Button>} />
        : turns === 0 ? <EmptyState icon={<BarChart3 className="size-5" />} title="No usage yet" body="Each day’s spend shows here once an agent has run a turn. Start a task, and what its program reports is counted." />
        : max === 0 ? <EmptyState icon={<CircleAlert className="size-5" />} title="Turns ran, with nothing to draw"
            body={`${whole(turns)} ${turns === 1 ? "turn ran" : "turns ran"} in these days. ${useCost ? `The cost their programs reported adds up to ${dollars(0)}` : "What they used is not known: their programs said no cost and no tokens"}, so there is no bar to draw; the turns are counted under Turns.`} />
        : (
          <div className="px-5 pb-4">
            <p className="wb-num flex h-5 justify-between gap-3 text-xs text-muted-foreground" aria-live="polite">
              <span>
              {hover !== null ? <><span className="font-medium text-foreground">{label(days[hover])}</span> · {fmt(h)} · {whole(h?.turns ?? 0)} turns</> : "Point at a day for its figures."}</span>
              <span className="font-mono">Highest {useCost ? dollars(max) : `${whole(max)} tokens`}</span>
            </p>
            <div className="mt-2 flex h-36 items-end gap-0.5 border-b border-border" onMouseLeave={() => setHover(null)}>
              {byDay.map((r, i) => (
                <button key={days[i]} type="button" aria-label={`${label(days[i])}: ${fmt(r)}, ${r?.turns ?? 0} turns`}
                  onMouseEnter={() => setHover(i)} onFocus={() => setHover(i)} onBlur={() => setHover(null)}
                  className="group flex h-full min-w-0 flex-1 items-end justify-center rounded-t focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
                  <span className={cn("block w-full max-w-10 rounded-t-[4px] transition-colors", hover === i ? "bg-primary" : "bg-primary/70")}
                    style={{ height: val(r) > 0 ? `max(${(val(r) / max) * 100}%, 3px)` : 0 }} />
                </button>
              ))}
            </div>
            <div className="mt-1.5 flex justify-between font-mono text-[11px] text-muted-foreground">
              <span>{label(days[0])}</span><span>{label(days[days.length - 1])}</span>
            </div>
          </div>
        )}
    </ListCard>
  );
}

/** What the sums leave out, and why: so that a gap in them is never a riddle. */
function NotKnownList({ rows }: { rows: NotKnown[] }) {
  if (!rows.length) return null;
  return (
    <ListCard id="usage-not-known" title="Not known, and why">
      <p className="-mt-1 px-5 pb-3 text-sm text-muted-foreground">What these turns used is not in the sums above.</p>
      <ul className="divide-y border-t">
        {rows.map((r) => (
          <li key={`${r.what} ${r.account} ${r.why}`} data-what={r.what} data-account={r.account} className="px-5 py-3 text-sm">
            <span className="font-semibold">{`${r.what === "tokens" ? "Tokens" : "Cost"} of ${whole(r.turns)} ${r.turns === 1 ? "turn" : "turns"} of ${r.account}`}</span>
            <span className="block text-muted-foreground [overflow-wrap:anywhere]">{r.why ? r.why[0].toUpperCase() + r.why.slice(1) : "Nothing was said of it."}</span>
          </li>
        ))}
      </ul>
    </ListCard>
  );
}

type Shown = Row & { id: string; name: string; cost: number | null; tokens: number | null; missing: string };
function Breakdown({ by, options, setBy, q, periodWords }: { by: By; options: PickOption[]; setBy: (b: By) => void; q: ReturnType<typeof useQuery<UsageAnswer>>; periodWords: string }) {
  const rows: Shown[] = (q.data?.usage ?? []).map((r) => {
    const key = r[by];
    const name = by === "project" || by === "workspace" ? r.name ?? "" : by === "item" ? `#${key} ${r.title ?? ""}`.trim() : by === "day" ? String(key) : String(key || (by === "model" ? "Not known" : "None"));
    const missing = [r.turns_without_cost ? `cost: ${r.turns_without_cost}` : "", r.turns_without_tokens ? `tokens: ${r.turns_without_tokens}` : "", r.running ? `${r.running} running` : ""].filter(Boolean).join(", ");
    return { ...r, id: r.name === undefined ? String(key ?? name) : `${key ?? ""} ${name} ${r.beside}`, name, cost: r.cost_usd, tokens: tokensOf(r), missing: missing || "—" };
  });
  const columns: Column<Shown>[] = [
    { key: "name", label: BY_HEAD[by], sort: true, mono: by === "day" || by === "model",
      render: (r) => <><span className="block max-w-[16rem] truncate" title={r.name}>{r.name}</span>{r.beside ? <span className="block max-w-[16rem] whitespace-normal break-words text-xs text-muted-foreground">{r.beside}</span> : null}</> },
    { key: "turns", label: "Turns", sort: true, align: "right", render: (r) => whole(r.turns) },
    { key: "cost", label: "Spend", sort: true, align: "right", render: (r) => (r.cost === null ? <span className="text-muted-foreground">{NOT_KNOWN}</span> : dollars(r.cost)) },
    { key: "tokens", label: "Tokens", sort: true, align: "right", render: (r) => (r.tokens === null ? <span className="text-muted-foreground">{NOT_KNOWN}</span> : whole(r.tokens)) },
    { key: "input_tokens", label: "In", align: "right", wide: true, render: (r) => whole(r.input_tokens) },
    { key: "output_tokens", label: "Out", align: "right", wide: true, render: (r) => whole(r.output_tokens) },
    { key: "cache_read_tokens", label: "Cache read", align: "right", wide: true, render: (r) => whole(r.cache_read_tokens) },
    { key: "cache_write_tokens", label: "Cache written", align: "right", wide: true, render: (r) => whole(r.cache_write_tokens) },
    { key: "missing", label: "Turns not known", wide: true, render: (r) => <span className="text-xs text-muted-foreground">{r.missing}</span> },
  ];
  return (
    <div id="usage-breakdown" className="grid gap-3">
      <div className="flex flex-wrap items-center gap-3 px-1">
        <h2 className="mr-auto text-balance font-display text-xl font-bold tracking-tight">Breakdown</h2>
        <Picker name="usage-by" label="Group" variant="chip" options={options} value={by} onChange={(v) => setBy(v as By)} />
      </div>
      <DataTable name="usage" rows={rows} columns={columns} filterOn={["name"]}
        loading={q.isPending} error={q.isError ? (q.error as Error).message : undefined} onRetry={() => void q.refetch()} />
      {!q.isPending && !q.isError && rows.length === 0 && (
        <p className="px-1 text-sm text-muted-foreground">No agent has run a turn {periodWords}, so there is nothing to add up yet.</p>
      )}
      <p className="px-1 text-xs text-muted-foreground">
        {q.data?.note}
        {by === "model" && " Each turn is counted whole under the model of its last answer: a turn whose answers used more than one model (a fallback, a subagent’s) is not split between them."}
      </p>
    </div>
  );
}

// ------------------------------------------------------------------------------------------------- budgets

// With a workspace on show, the budgets that hold its work, in the order a person looks for them: its own, its projects',
// then those that hold other work with it. A workspace of its own and a project outside it count none of it.
const ORDER = ["workspace", "project", "org", "workflow", "account", "item"];
const orderOf = (b: Budget) => ORDER.indexOf(b.scope.split(":")[0]);
function holding(all: Budget[], look: LookedAt): Budget[] {
  if (!look.word) return all;
  const its = (b: Budget) => b.scope.startsWith("workspace:") ? b.scope === `workspace:${look.whole?.id}/${look.word}`
    : b.scope.startsWith("project:") ? !!look.here?.projects.some((p) => p.id === b.project) : (orgOfScope(b.scope) ?? look.whole?.id) === look.whole?.id;
  return all.filter(its).sort((a, b) => orderOf(a) - orderOf(b));
}

function BudgetList({ scope, look }: { scope: Scope; look: LookedAt }) {
  const q = useBudgets({ refetchOnMount: "always" }, scope.query);
  const { orgs } = useOrg();
  const elsewhere = q.data?.elsewhere ?? 0;
  const orgName = (id: string) => orgs.find((o) => o.id === id)?.name ?? id;
  const [editing, setEditing] = useState<{ budget: Budget | null; begin?: Begin } | null>(null);
  const [allowing, setAllowing] = useState<Budget | null>(null);
  const [dialog, confirm] = useConfirm();
  const all = q.data?.budgets ?? [], list = holding(all, look), left = all.length - list.length;
  // A new one starts with the workspace on show, or with what the address asks for (`budgetForm`), which is asked once.
  const add = () => setEditing({ budget: null, begin: look.word && look.word !== NO_WORKSPACE ? { workspace: look.word } : undefined });
  const [route, { replace }] = [useRoute(), useNav()];
  const asked = route.view === "usage" ? route.query.budget : undefined, read = !!look.whole;
  useEffect(() => {
    if (!asked || !read) return;
    const begin = budgetAsked(asked);
    if (begin) setEditing({ budget: null, begin });
    replace(place("usage", [], { ...route.query, budget: null }));
  }, [asked, read]); // eslint-disable-line react-hooks/exhaustive-deps
  const called = (b: Budget) => budgetWords(b, orgName);
  // An organization's own limit in the same measure and period holds what one of its workspaces or projects may use. The
  // same period begins and ends at the same moments: a month in another time zone is another one.
  const above = (b: Budget) => {
    const org = b.gone || !/^(workspace|project):/.test(b.scope) ? undefined : b.org;
    const its = org && all.find((o) => o.scope === `org:${org}` && o.measure === b.measure && o.period === b.period && o.period_start === b.period_start && o.period_end === b.period_end);
    return its ? `${orgName(org)}’s budget of ${amount(its.measure, its.limit)} ${PERIOD_WORDS[its.period]} counts these turns too: whichever is used up first stops the work.` : undefined;
  };
  const remove = async (b: Budget) => {
    const yes = await confirm({ name: "budget-remove", danger: true, yes: "Remove budget", title: `Remove ${called(b)}?`,
      body: "Nothing is checked against it from the next turn on. What the meter counted stays." });
    if (yes) await send(placeOf(b, "/remove"), {}, KEYS);
  };
  return (
    <>
      <ProblemNote problem={q.data?.problem} />
      <ListCard id="budget-list" title="Budgets" count={q.data ? list.length : undefined}
        actions={<Button id="budget-add" className="wb-glow wb-press h-10 rounded-full px-5" onClick={add}><Plus className="size-4" /> Add budget</Button>}>
        <p className="-mt-1 px-5 pb-3 text-sm text-muted-foreground">Each is checked before a turn starts. A turn that has started runs to its end, so a budget can be passed by the turn that crosses it.{elsewhere ? <span id="budgets-elsewhere">{` ${elsewhere} more ${elsewhere === 1 ? "is" : "are"} for other organizations.`}</span> : null}</p>
        {look.word && left > 0 ? <p id="budgets-left-out" className="-mt-2 px-5 pb-3 text-sm text-muted-foreground">{`Showing those that hold the work ${look.at}. ${left} ${left === 1 ? "other is" : "others are"} left out.`}</p> : null}
        {q.isError ? <ErrorState name="budgets" body={(q.error as Error).message} onRetry={() => void q.refetch()} />
          : q.isPending ? <LoadingRows rows={3} label="Loading budgets" />
          : list.length === 0 ? (
            <EmptyState icon={<Gauge className="size-5" />} title={left ? `No budget for the work ${look.at} yet` : "No budget yet"}
              body="Set a limit in dollars, tokens or turns for an organization, one project, an account, a workflow or each work item. Workroom checks it before each turn."
              action={<Button variant="outline" className="h-10 rounded-full" onClick={add}><Plus className="size-4" /> Add budget</Button>} />
          ) : (
            <ul className="divide-y border-t">
              {list.map((b) => (
                <BudgetRow key={b.id} b={b} scope={scopeWords(b.scope, orgName, b)} called={called(b)} above={above(b)}
                  onEdit={() => setEditing({ budget: b })} onAllow={() => setAllowing(b)} onRemove={() => void remove(b)} />
              ))}
            </ul>
          )}
      </ListCard>
      {editing && <BudgetDialog budget={editing.budget} called={editing.budget ? called(editing.budget) : ""} begin={editing.begin} scope={scope} onClose={() => setEditing(null)} />}
      {allowing && <AllowDialog budget={allowing} called={called(allowing)} onClose={() => setAllowing(null)} />}
      {dialog}
    </>
  );
}

/** Used against the limit, with the point where it warns marked on the track. */
function Meter({ s, warnAt, label }: { s: Partial<Status>; warnAt: number; label: string }) {
  const pct = s.percent ?? 0;
  const fill = s.state === "stopped" || s.state === "allowed" ? "bg-wb-s-red" : s.state === "warn" ? "bg-wb-s-amber" : "bg-primary";
  return (
    <div role="meter" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.min(100, pct)} aria-valuetext={`${pct}% used, warns at ${warnAt}%`}
      className="relative h-2 rounded-full bg-muted">
      <div className={cn("h-full rounded-full", fill)} style={{ width: `${Math.min(100, Math.max(pct, pct > 0 ? 1 : 0))}%` }} />
      {warnAt < 100 && <span aria-hidden className="absolute -top-1 h-4 w-0.5 rounded-full bg-foreground/40" style={{ left: `${warnAt}%` }} title={`Warns at ${warnAt}%`} />}
    </div>
  );
}

function BudgetRow({ b, scope, called, above, onEdit, onAllow, onRemove }: { b: Budget; scope: string; called: string; above?: string; onEdit: () => void; onAllow: () => void; onRemove: () => void }) {
  const stopped = b.state === "stopped" || b.state === "allowed" || (b.items ?? []).some((i) => i.state === "stopped" || i.state === "allowed");
  const ends = b.period === "total" ? "No period: all of the meter" : b.period_end_shown ? `Starts again ${b.period_end_shown}` : (b.items?.[0]?.period_end_shown ? `Starts again ${b.items[0].period_end_shown}` : "");
  return (
    <li data-budget={b.id} className="relative grid grid-cols-1 gap-3 px-5 py-4 @min-[46rem]/main:grid-cols-[minmax(0,15rem)_minmax(0,1fr)_auto] @min-[46rem]/main:items-center @min-[46rem]/main:gap-6">
      <div className="min-w-0 pr-10 @min-[46rem]/main:pr-0">
        <div className="truncate font-semibold" title={scope}>{scope}</div>
        {b.beside && !b.gone ? <div className="break-words text-xs text-muted-foreground">{b.beside}</div> : null}
        <div className="mt-0.5 flex flex-wrap gap-x-2 text-xs text-muted-foreground">
          <span className="wb-num">{amount(b.measure, b.limit)} {PERIOD_WORDS[b.period]}</span>
          {b.tz && <><span aria-hidden>·</span><span className="font-mono">{b.tz}</span></>}
        </div>
      </div>
      <div className="min-w-0 space-y-2">
        {b.items ? <ItemMeters b={b} called={called} /> : (
          <>
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="wb-num text-sm">
                {b.spent === null || b.spent === undefined ? <span className="text-muted-foreground">What was used is not known</span>
                  : <><b className="font-display text-base font-bold tracking-tight">{bare(b.measure, b.spent)}</b> <span className="text-muted-foreground">of {amount(b.measure, b.limit)}{b.percent !== null && b.percent !== undefined ? ` · ${b.percent}%` : ""}</span></>}
              </span>
              <StatePill s={b} />
            </div>
            <Meter s={b} warnAt={b.warn_at} label={`Used of ${called}`} />
          </>
        )}
        <div className="flex flex-wrap gap-x-3 text-xs text-muted-foreground">
          <span>Warns at {b.warn_at}%</span>
          {ends && <span>{ends}</span>}
        </div>
        {above && <p data-above className="text-xs text-muted-foreground">{above}</p>}
        {b.problem && <p className="text-xs text-destructive">{b.problem}</p>}
        {b.cannot_measure && <p className="text-xs text-wb-s-amber">It cannot count this account’s turns: {b.cannot_measure}. A budget in turns always can.</p>}
        {(b.unmeasured ?? []).map((u) => (
          <p key={`${u.account}${u.why}`} data-not-known={u.account} className="text-xs text-wb-s-amber">What {whole(u.turns)} {u.turns === 1 ? "turn" : "turns"} of {u.account} used is not known{b.spent == null ? "" : ", so more was used than this shows"}: {u.why}</p>
        ))}
      </div>
      <div className="flex items-center gap-2">
        {stopped && <Button variant="outline" className="wb-press h-10 rounded-full" onClick={onAllow} id={`budget-allow-${b.id}`}><Unlock className="size-4" /> Allow more turns</Button>}
        <div className="absolute right-3 top-3 @min-[46rem]/main:static">
          <RowMenu label={`More for ${called}`} actions={[
            { label: "Edit", icon: Pencil, run: onEdit, id: `budget-edit-${b.id}` },
            // A budget of each item lets turns past it for one item: with no item counted yet, there is none to choose.
            ...(!stopped && !(b.items && !b.items.length) ? [{ label: "Allow more turns", icon: Unlock, run: onAllow, id: `budget-allow-menu-${b.id}` }] : []),
            { label: "Remove", icon: Trash2, run: onRemove, danger: true, id: `budget-remove-${b.id}` },
          ]} />
        </div>
      </div>
    </li>
  );
}

const missingOf = (s: Status) => (s.unmeasured ?? []).reduce((n, u) => n + u.turns, 0);
function ItemMeters({ b, called }: { b: Budget; called: string }) {
  const items = b.items ?? [];
  if (!items.length) return <p className="text-sm text-muted-foreground">No item has used any of it yet. Each item is counted by itself.</p>;
  return (
    <ul className="space-y-2.5">
      {items.slice(0, 4).map((it) => (
        <li key={it.item} className="space-y-1">
          <div className="flex items-center justify-between gap-2 text-sm">
            <span className="wb-num">Item #{it.item} · <span className="text-muted-foreground">{it.spent === null ? NOT_KNOWN : `${bare(b.measure, it.spent)} of ${amount(b.measure, b.limit)}`}{it.spent !== null && missingOf(it) ? `, and ${missingWords(missingOf(it), null)}` : ""}</span></span>
            <StatePill s={it} />
          </div>
          <Meter s={it} warnAt={b.warn_at} label={`Item ${it.item} of ${called}`} />
        </li>
      ))}
      {items.length > 4 && <li className="text-xs text-muted-foreground">and {items.length - 4} more items</li>}
    </ul>
  );
}

// ------------------------------------------------------------------------------------------------- the forms

type ScopeKind = "account" | "org" | "workspace" | "project" | "workflow" | "item";
// `project`: its folder, by which the budget names it.
type BForm = { id: string; scopeKind: ScopeKind; account: string; org: string; workflow: string; workspace: string; project: string; measure: Budget["measure"]; limit: string; period: Budget["period"]; tz: string; warn_at: string };

function formOf(b: Budget | null, org: string): BForm {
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
const scopeOf = (f: BForm) => (f.scopeKind === "item" ? "item" : f.scopeKind === "account" ? `account:${f.account}` : f.scopeKind === "org" ? `org:${f.org}` : f.scopeKind === "project" ? `project:${f.project}` : f.scopeKind === "workspace" ? `workspace:${f.org}/${f.workspace}` : `workflow:${f.org}/${f.workflow}`);
const bodyOf = (f: BForm) => ({ scope: scopeOf(f), measure: f.measure, limit: f.limit.trim(), period: f.period, tz: f.tz.trim(), warn_at: f.warn_at.trim() });

// `scope`: the organizations and accounts it can count are the page's, the open one's unless all are shown.
// `begin`: what a new one starts with. `called`: one that is there, in words.
function BudgetDialog({ budget, called, begin, scope, onClose }: { budget: Budget | null; called: string; begin?: Begin; scope: Scope; onClose: () => void }) {
  const editing = budget !== null;
  const { id: org, orgs: every } = useOrg();
  // The one it was opened in, also when another is opened meanwhile.
  const [opened] = useState(org);
  const start = useMemo(() => {
    const f = formOf(budget, opened);
    if (!begin) return f;
    return "workspace" in begin ? { ...f, scopeKind: "workspace" as const, workspace: begin.workspace }
      : { ...f, scopeKind: "project" as const, project: projectsIn(scope.st, opened).find((p) => p.id === begin.project)?.path ?? "" };
  }, [budget, opened, begin]); // eslint-disable-line react-hooks/exhaustive-deps
  const [f, setF] = useState<BForm>(start);
  const [tried, setTried] = useState(false);
  const [busy, setBusy] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  const set = <K extends keyof BForm>(k: K, v: BForm[K]) => setF((s) => ({ ...s, [k]: v }));
  const accounts = useAccounts({}, scope.every);
  // What the chosen account's program can be counted in: a measure it never reports is not offered first.
  const budgets = useBudgets().data;
  const cannot = budgets?.cannot?.[f.scopeKind === "account" ? f.account : ""] ?? null;
  const accountName = (accounts.data?.accounts ?? []).find((a) => a.id === f.account)?.label ?? f.account;
  const pickAccount = (id: string) => setF((s) => {
    const c = budgets?.cannot?.[id];
    // Dollars is the form's first choice; for an account that can never be counted in them, turns are.
    const measure = !editing && s.measure === "usd" && c?.usd_refused ? "turns" : s.measure;
    return { ...s, account: id, measure };
  });
  // One that counts an organization stays with it: another organization's is a budget of its own.
  const its = budget?.org;
  const orgs = every.filter((o) => (its ? o.id === its : scope.shows(o.id) || o.id === f.org));
  // What it counts now is a choice too when it is gone, in the organization that had it.
  const goneOf = (now: string, there: PickOption[]): PickOption[] =>
    (now && !there.some((o) => o.value === now) ? [...there, { value: now, label: now, description: "It is not there, or cannot be used" }] : there);
  const orgOptions = goneOf(its ? start.org : "", orgs.map((o) => ({ value: o.id, label: o.name, description: o.id })));
  const workflows = useQuery<{ workflows: { id: string; name: string }[] }>({
    queryKey: ["budget-workflows", f.org], enabled: f.scopeKind === "workflow" && !!f.org,
    queryFn: () => api("GET", `/api/orgs/${encodeURIComponent(f.org)}/workflows`),
  });
  // Its workspaces and projects, by name. Those of an organization that is not open are read where all are shown.
  const everyOrg = useEveryOrg(scope.every).data?.orgs;
  const spacesOf = (id: string) => usableWorkspaces((scope.every ? everyOrg : every)?.find((o) => o.id === id));
  const gone = (kind: ScopeKind, id: string, there: PickOption[]): PickOption[] =>
    goneOf(start.scopeKind === kind && start.org === f.org ? id : "", there);
  const spaces = gone("workspace", start.workspace, spacesOf(f.org).map((w) => ({ value: w.id, label: w.name ?? w.id, description: w.about || undefined })));
  const listed = projectsIn(scope.st, f.org) as { id: number; name: string; path: string }[];
  const projects = gone("project", start.project, listed.map((p) => ({ value: p.path, label: p.name, description: listed.some((o) => o.id !== p.id && o.name === p.name) ? p.path : undefined })));
  const kinds: { value: ScopeKind; label: string }[] = [{ value: "account", label: "An account" }, { value: "org", label: "An organization" },
    ...(f.scopeKind === "workspace" || orgs.some((o) => spacesOf(o.id).length) ? [{ value: "workspace" as const, label: "A workspace" }] : []),
    { value: "project", label: "A project" }, { value: "workflow", label: "A workflow" }, { value: "item", label: "Each item" }];
  const missing: Partial<Record<keyof BForm, string>> = {};
  if (tried) {
    if (f.scopeKind === "account" && !f.account) missing.account = "Choose the account it counts.";
    if (f.scopeKind === "workflow" && !f.workflow) missing.workflow = "Choose the workflow it counts.";
    if (f.scopeKind === "workspace" && !f.workspace) missing.workspace = "Choose the workspace it counts.";
    if (f.scopeKind === "project" && !f.project) missing.project = "Choose the project it counts.";
    if (!f.limit.trim()) missing.limit = "Say how much: a number above 0.";
  }
  const save = async () => {
    setTried(true); setRefused(null);
    const f2 = f;
    if (!f2.limit.trim() || (f2.scopeKind === "account" && !f2.account) || (f2.scopeKind === "workflow" && !f2.workflow)
      || (f2.scopeKind === "workspace" && !f2.workspace) || (f2.scopeKind === "project" && !f2.project)) return;
    setBusy(true);
    const body: Record<string, string> = bodyOf(f2);
    let res;
    if (editing) {
      const before = bodyOf(start) as Record<string, string>;
      const changed = Object.fromEntries(Object.entries(body).filter(([k, v]) => v !== before[k]));
      if (!Object.keys(changed).length) { setBusy(false); onClose(); return; }
      res = await send(placeOf(budget, "", f2.scopeKind === "account" || f2.scopeKind === "item" ? undefined : f2.org), changed, KEYS);
    } else {
      res = await send(at(f2.org || org, "/api/budgets"), Object.fromEntries(Object.entries({ id: f2.id.trim(), ...body }).filter(([, v]) => v !== "")), KEYS);
    }
    setBusy(false);
    if (res.r) onClose(); else setRefused(res.error);
  };
  const unit = f.measure === "usd" ? "US dollars" : f.measure === "tokens" ? "tokens" : "turns";
  return (
    <FormDialog id="budget-form" open onOpenChange={(o) => !o && onClose()} busy={busy} onSubmit={() => void save()} wide
      title={editing ? `Edit ${called}` : "Add budget"} submit={editing ? "Save" : "Add budget"}
      description="A limit on what agents use. It is checked before each turn it counts, from the next one; a running turn is never ended for it.">
      <div className="grid gap-2">
        <span className="text-sm font-semibold">What it counts</span>
        <Segmented name="scope" label="What it counts" value={f.scopeKind} onChange={(v) => set("scopeKind", v)}
          options={kinds} />
        {f.scopeKind === "account" && (
          <Choice label="Account" error={missing.account}>
            <Picker name="budget-account" label="Account" placeholder="Choose an account" value={f.account} onChange={pickAccount} className="h-10 max-w-none"
              options={(accounts.data?.accounts ?? []).filter((a) => scope.offers(a.orgs) || a.id === f.account).map((a) => ({ value: a.id, label: a.label, description: `${a.id} · ${a.kind_name}` }))} />
          </Choice>
        )}
        {(f.scopeKind === "org" || f.scopeKind === "workflow" || ((f.scopeKind === "workspace" || f.scopeKind === "project") && orgOptions.length > 1)) && (
          <Choice label="Organization">
            <Picker name="budget-org" label="Organization" value={f.org} onChange={(v) => setF((s) => ({ ...s, org: v, workflow: "", workspace: "", project: "" }))} className="h-10 max-w-none"
              options={orgOptions} />
          </Choice>
        )}
        {f.scopeKind === "workflow" && (
          <Choice label="Workflow" error={missing.workflow}>
            <Picker name="budget-workflow" label="Workflow" placeholder={workflows.isPending ? "Loading…" : "Choose a workflow"} value={f.workflow} onChange={(v) => set("workflow", v)} className="h-10 max-w-none"
              options={workflows.isPending ? [] : gone("workflow", start.workflow, (workflows.data?.workflows ?? []).map((w) => ({ value: w.id, label: w.name, description: w.id })))} />
          </Choice>
        )}
        {f.scopeKind === "workspace" && (
          <Choice label="Workspace" error={missing.workspace}>
            <Picker name="budget-workspace" label="Workspace" placeholder="Choose a workspace" value={f.workspace} onChange={(v) => set("workspace", v)} className="h-10 max-w-none" options={spaces} />
            <p className="text-xs text-muted-foreground">It counts the projects that are in the workspace now. One you put in later brings what its tasks made in this organization have used in the period.</p>
          </Choice>
        )}
        {f.scopeKind === "project" && (
          <Choice label="Project" error={missing.project}>
            <Picker name="budget-project" label="Project" placeholder="Choose a project" value={f.project} onChange={(v) => set("project", v)} className="h-10 max-w-none" options={projects} />
          </Choice>
        )}
        {f.scopeKind === "item" && <p className="text-xs text-muted-foreground">The limit holds for every work item, and each is counted by itself.</p>}
      </div>
      <div className="grid gap-2">
        <span className="text-sm font-semibold">Measured in</span>
        <Segmented name="measure" label="Measured in" value={f.measure} onChange={(v) => set("measure", v)}
          options={[{ value: "usd", label: "Dollars" }, { value: "tokens", label: "Tokens" }, { value: "turns", label: "Turns" }]} />
        <p className="text-xs text-muted-foreground">{f.measure === "usd" ? "The cost the program reported; Claude Code’s is its own estimate. A program that reports none is not counted." : f.measure === "tokens" ? "In, out and cache, as the program reported them." : "Turns of an agent, whatever they used: always countable."}</p>
        {cannot && (f.measure === "usd" || f.measure === "tokens") && cannot[f.measure] && (
          <p id="budget-cannot" data-refused={String(!!cannot[`${f.measure}_refused` as "usd_refused" | "tokens_refused"])} className="text-xs text-wb-s-amber">
            {cannot[`${f.measure}_refused` as "usd_refused" | "tokens_refused"]
              ? `${accountName} cannot be counted in ${f.measure === "usd" ? "dollars" : "tokens"}: ${cannot[f.measure]}. Count its turns${f.measure === "usd" && !cannot.tokens ? " or tokens" : ""} instead.`
              : `${accountName} may not report ${f.measure === "usd" ? "a cost" : "tokens"}: ${cannot[f.measure]}. A budget in turns always counts.`}
          </p>
        )}
      </div>
      <div className="grid gap-4 sm:grid-cols-2">
        <Field label="Limit" error={missing.limit} hint={`In ${unit}${f.measure === "usd" ? "" : ", a whole number"}.`}>
          {(p) => <TextInput {...p} name="limit" mono inputMode="decimal" placeholder={f.measure === "usd" ? "50" : f.measure === "tokens" ? "2000000" : "100"} value={f.limit} onChange={(e) => set("limit", e.target.value)} />}
        </Field>
        <Field label="Warn at" optional hint="A percent of the limit; 80 when left empty.">
          {(p) => <TextInput {...p} name="warn_at" mono inputMode="numeric" placeholder="80" value={f.warn_at} onChange={(e) => set("warn_at", e.target.value)} />}
        </Field>
      </div>
      <div className="grid gap-2">
        <span className="text-sm font-semibold">Period</span>
        <Segmented name="period" label="Period" value={f.period} onChange={(v) => set("period", v)}
          options={[{ value: "day", label: "Day" }, { value: "week", label: "Week" }, { value: "month", label: "Month" }, { value: "total", label: "All time" }]} />
      </div>
      {f.period !== "total" && (
        <Field label="Time zone" optional hint="Where its days start at midnight, such as Europe/Berlin or UTC. Left empty, this machine’s own.">
          {(p) => <TextInput {...p} name="tz" mono autoComplete="off" spellCheck={false} placeholder="UTC" value={f.tz} onChange={(e) => set("tz", e.target.value)} />}
        </Field>
      )}
      <Collapsible>
        <CollapsibleTrigger id="budget-more" className="group flex min-h-10 items-center gap-1.5 rounded text-sm font-medium focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
          More <ChevronDown className="size-4 text-muted-foreground transition-transform group-data-[panel-open]:rotate-180" aria-hidden />
        </CollapsibleTrigger>
        <CollapsibleContent className="grid gap-4 pt-2">
          <Field label="Id" optional={!editing} hint={<>Its name in the settings file and in <span className="font-mono">workroom usage</span>. {editing ? "It stays as it is." : "Lower-case letters, digits and dashes; left empty, Workroom makes one."}</>}>
            {(p) => <TextInput {...p} name="id" mono autoComplete="off" spellCheck={false} readOnly={editing} className="read-only:bg-muted" value={f.id} onChange={(e) => set("id", e.target.value)} />}
          </Field>
        </CollapsibleContent>
      </Collapsible>
      <Refusal text={refused} />
    </FormDialog>
  );
}

function Choice({ label, error, children }: { label: string; error?: string; children: React.ReactNode }) {
  return (
    <div className="grid gap-1.5">
      <span className="text-xs font-medium text-muted-foreground">{label}</span>
      {children}
      {error && <p role="alert" className="text-xs font-medium text-destructive">{error}</p>}
    </div>
  );
}

function AllowDialog({ budget, called, onClose }: { budget: Budget; called: string; onClose: () => void }) {
  const stuck = (budget.items ?? []).filter((i) => i.state === "stopped" || i.state === "allowed");
  const [turns, setTurns] = useState("3");
  const [item, setItem] = useState(stuck[0] ? String(stuck[0].item) : "");
  const [busy, setBusy] = useState(false);
  const [tried, setTried] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  const n = Number(turns);
  const bad = !/^\d+$/.test(turns.trim()) || n < 1 || n > 1000;
  // A budget of each item lets turns past it for one item, which the person chooses: no item is not item 0.
  const noItem = !!budget.items && !item;
  const save = async () => {
    setRefused(null); setTried(true);
    if (bad || noItem) return;
    setBusy(true);
    // A budget that counts each item is this computer's; what is let past it is one item, in that item's organization.
    const org = budget.items && orgOfItem(Number(item)), path = placeOf(budget, "/allow");
    const { r, error } = await send(org ? at(org, path) : path, budget.items ? { turns: n, item: Number(item) } : { turns: n }, KEYS);
    setBusy(false);
    if (r) onClose(); else setRefused(error);
  };
  return (
    <FormDialog id="allow-form" open onOpenChange={(o) => !o && onClose()} busy={busy} onSubmit={() => void save()} submit="Allow"
      title="Allow more turns" description={`Let a few more turns start past ${called}, in the period it is in now. It is written to the record. To change the limit itself, edit the budget.`}>
      {budget.items && (
        <Choice label="For which item" error={tried && noItem ? (budget.items.length ? "Choose the item to let past it." : "No item has used any of it in this period, so there is none to let past it.") : undefined}>
          <Picker name="allow-item" label="Item" placeholder="Choose an item" value={item} onChange={setItem} className="h-10 max-w-none"
            options={budget.items.map((i) => ({ value: String(i.item), label: `Item #${i.item}`, description: `${amount(budget.measure, i.spent)} used` }))} />
        </Choice>
      )}
      <Field label="Turns" error={bad ? "A whole number from 1 to 1000." : null} hint="Then run the item's step again. Send your message again only if it is back in the box.">
        {(p) => <TextInput {...p} name="turns" mono inputMode="numeric" value={turns} onChange={(e) => setTurns(e.target.value)} />}
      </Field>
      <Refusal text={refused} />
    </FormDialog>
  );
}
