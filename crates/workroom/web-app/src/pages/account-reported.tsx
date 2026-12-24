// "What it reports" of a row of Accounts: how much of a plan is used, how a model server answers, or why nothing is known.
import { modelNotListed, roomTooSmall, servingWords, type Account, type Quota, type Way } from "@/lib/accounts";
import { whole } from "@/lib/figures";
import { resetWords, restEnds } from "@/lib/time";
import { cn } from "@/lib/utils";

export function Reported({ a, way }: { a: Account; way: Way }) {
  return (
    <div className="min-w-0 text-xs text-muted-foreground">
      <span className="font-medium text-foreground @min-[62rem]/main:hidden">Reports: </span>
      {a.usage.quotas?.length ? <PlanReport a={a} quotas={a.usage.quotas} /> : way === "key" ? <KeyReport a={a} />
        : way === "server" ? <ServerReport a={a} /> : <SignInReport a={a} />}
    </div>
  );
}

/** A plan's quotas, every one: a limit left out is found out about when a task stops. Numbers that are not new say when they are from, and why there are none newer. */
function PlanReport({ a, quotas }: { a: Account; quotas: Quota[] }) {
  const { as_of, plan_why } = a.usage;
  return (
    <>
      <ul className="space-y-1.5">{quotas.map((q, i) => <QuotaLine key={i} q={q} />)}</ul>
      {as_of !== undefined && (
        <div className={cn("mt-1.5", plan_why && "text-wb-s-amber")} data-as-of={as_of} title={plan_why}>
          As of {restEnds(as_of)}{plan_why ? "; it could not be asked since" : ""}
        </div>
      )}
      {(a.sign_in_method || a.expires) && <div className="mt-1.5"><SignInWords a={a} /></div>}
    </>
  );
}

function SignInWords({ a }: { a: Account }) {
  return <>{a.sign_in_method ? <>Signed in with {a.sign_in_method}. </> : null}{a.expires ? <>Until {new Date(a.expires).toLocaleDateString()}. </> : null}</>;
}

function SignInReport({ a }: { a: Account }) {
  const u = a.usage;
  return u.known ? <span title={u.plan_why}><SignInWords a={a} />It does not say how much of its plan is used.</span> : <Why why={u.why} />;
}

function KeyReport({ a }: { a: Account }) {
  if (a.key?.set && !a.key.usable && a.key.why) return <span className="text-destructive">{a.key.why}</span>;
  return <span title={a.usage.why}>Not asked: what is left of a key is on the provider’s own page. What its turns used is under Usage.</span>;
}

function ServerReport({ a }: { a: Account }) {
  const u = a.usage;
  if (a.wants_password && a.key?.set && !a.key.usable && a.key.why) return <span className="text-destructive">{a.key.why}</span>;
  if (a.wants_password && !a.key?.set) return <span className="acc-password text-wb-s-amber">Its server asks for a password and none is kept: choose Set password in its menu.</span>;
  if (u.password === "refused") return <span className="acc-password text-destructive">The server didn’t accept the password: choose Replace password in its menu.</span>;
  if (u.password === "wanted") return <span className="acc-password text-wb-s-amber">The server asks for a password: choose Edit in its menu and give it one.</span>;
  if (!u.server_answers) return <Why why={u.why} />;
  if (u.ok && u.model_listed === false) return <span className="acc-model-missing text-wb-s-amber">{modelNotListed(a.model, u.models)}</span>;
  const small = roomTooSmall(a.context_tokens, u);
  if (small) return <span className="acc-room-small text-wb-s-amber">{small}</span>;
  const serving = servingWords(u);
  if (serving) return <span className="acc-serving">{serving}</span>;
  return <>Asked <span className="font-mono">/v1/models</span>: it answered {u.status}.</>;
}

const Why = ({ why }: { why?: string }) => <span className="line-clamp-2" title={why}>{why ?? "Nothing reported."}</span>;

function QuotaLine({ q }: { q: Quota }) {
  const pct = q.used_percent ?? (q.used !== undefined && q.limit ? (q.used / q.limit) * 100
    : q.remaining_fraction !== undefined ? (1 - q.remaining_fraction) * 100 : undefined);
  const words = q.unlimited ? "Unlimited" : q.used !== undefined && q.limit !== undefined ? `${whole(q.used)} of ${whole(q.limit)}`
    : pct !== undefined ? `${Math.round(pct)}% used` : q.remaining !== undefined ? `${whole(q.remaining)} left` : "";
  return (
    <li>
      <div className="flex justify-between gap-2"><span className="truncate" title={q.name}>{q.name ?? "Quota"}</span><span className="wb-num shrink-0 text-foreground">{words}</span></div>
      {pct !== undefined && (
        <div className="mt-1 h-1.5 overflow-hidden rounded-full bg-muted" aria-hidden>
          <div className={cn("h-full rounded-full", pct >= 100 ? "bg-wb-s-red" : pct >= 80 ? "bg-wb-s-amber" : "bg-primary")} style={{ width: `${Math.min(100, pct)}%` }} />
        </div>
      )}
      {q.resets !== undefined && <div className="mt-0.5">Starts again {resetWords(q.resets)}</div>}
    </li>
  );
}
