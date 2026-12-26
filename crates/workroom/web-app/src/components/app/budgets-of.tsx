// The budgets that count a workspace or a project, where a person looks at that: its row on the Organizations page, and
// the project's settings. Each with how much of it is used; and the way to set one, which opens the form under Usage and
// budgets with it chosen. A budget is changed there and nowhere else.
import { CircleAlert, CircleCheck, OctagonX, Unlock } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Pill } from "@/components/app/pill";
import { amount, bare, PERIOD_WORDS, scopeWords, whole } from "@/lib/figures";
import { useBudgets, type Budget, type BudgetStatus as Status } from "@/lib/queries";
import { useLiveReread } from "@/lib/soon";
import { cn } from "@/lib/utils";

/** Reads what is used again as the budgets come on show (`on`), and as turns begin and end while they are. Once for a page. */
export const useBudgetsLive = (on = true) => useLiveReread([["budgets"]], (e) => e.kind === "result" || e.kind === "state", { ms: 1000, mode: "throttle", min: 300 }, on);

export function StatePill({ s }: { s: Partial<Status> }) {
  if (s.state === "stopped") return <Pill tone="red" icon={OctagonX}>Stopped</Pill>;
  if (s.state === "allowed") return <Pill tone="amber" icon={Unlock}>{whole(s.allowed_turns_left)} more {s.allowed_turns_left === 1 ? "turn" : "turns"} allowed</Pill>;
  if (s.state === "warn") return <Pill tone="amber" icon={CircleAlert}>Near its limit</Pill>;
  if (s.spent === null) return <Pill icon={CircleAlert}>Not known</Pill>;
  return <Pill tone="green" icon={CircleCheck}>Within limit</Pill>;
}

/** What a workspace that goes does to its budgets, for the question before it goes; empty where it has none. */
export const idleWords = (its: Budget[]) => (!its.length ? "" : ` ${its.length === 1 ? "The budget" : "The budgets"} ${its.map((b) => `for ${b.name} (${amount(b.measure, b.limit)} ${PERIOD_WORDS[b.period]})`).join(", ")} ${its.length === 1 ? "stays under Usage and budgets and counts" : "stay under Usage and budgets and count"} nothing from then on.`);

/** `counts`: which budgets count it. `query`: the organizations asked for, as `useBudgets` has it. `onSet`: none where one
 *  cannot be set for it. `what`: "this project". */
export function BudgetsOf({ what, counts, query = "", orgName, onSet, className }: {
  what: string; counts: (b: Budget) => boolean; query?: string; orgName: (id: string) => string; onSet?: () => void; className?: string;
}) {
  const q = useBudgets({}, query);
  const its = (q.data?.budgets ?? []).filter(counts);
  return (
    <div className={cn("budgets-of grid min-w-0 gap-1 text-xs text-muted-foreground", className)}>
      {q.isError ? <p>{`The budgets didn’t load: ${(q.error as Error).message}`}</p>
        : !q.data ? <span role="status" aria-busy="true" className="h-4 w-40 animate-pulse rounded bg-muted"><span className="sr-only">Reading the budgets…</span></span>
        : its.length ? (
          <ul className="m-0 grid list-none gap-1 p-0" aria-label={`Budgets that count ${what}`}>
            {its.map((b) => (
              <li key={b.id} data-budget={b.id} className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                <span className="min-w-0 break-words"><span className="font-medium text-foreground">{scopeWords(b.scope, orgName, b)}</span>{": "}
                  <span className="wb-num">{b.spent === null || b.spent === undefined ? `what was used is not known, limit ${amount(b.measure, b.limit)}` : `${bare(b.measure, b.spent)} of ${amount(b.measure, b.limit)}`} {PERIOD_WORDS[b.period]}{b.spent === null || b.spent === undefined ? "" : " used"}</span></span>
                {b.state !== "ok" ? <StatePill s={b} /> : null}
              </li>
            ))}
          </ul>
        ) : <p>{`No budget for ${what} yet.`}</p>}
      {onSet ? <Button type="button" variant="link" className="budget-set h-8 justify-self-start px-0 text-xs" aria-label={`Set a budget for ${what}`} onClick={onSet}>Set a budget</Button> : null}
    </div>
  );
}
