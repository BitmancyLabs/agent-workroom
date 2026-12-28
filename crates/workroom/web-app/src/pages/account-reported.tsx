// "What it reports" of a row of Accounts: how much of a plan is used, how a model server answers, or why nothing is known.
import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { send } from "@/lib/api";
import { KEYS } from "./account-dialog";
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
      {a.usage.from_turn && <FromTurn said={a.usage.from_turn} />}
      {a.keep && (way === "signin" || a.keep.percent !== null) ? <Keep a={a} keep={a.keep} /> : null}
    </div>
  );
}

/** What a task's turn said of the plan since its program was last asked. It comes from inside the task's sandbox, so it stands
 *  apart from the program's own numbers and says where it is from. */
function FromTurn({ said }: { said: { at: number; quotas: Quota[] } }) {
  return (
    <p className="mt-1.5" data-from-turn title="From a task’s own messages, which its agent could change. Nothing is held back or let go because of it.">
      A task’s turn said at {restEnds(said.at)}: <span className="wb-num text-foreground">{said.quotas.map((q) => `${q.name} ${Math.round(q.used_percent ?? 0)}% used`).join(", ")}</span>
    </p>
  );
}

/** The last percent of each limit of the plan that the person keeps for themselves (agent.keep_for_me): past it, work they did
 *  not ask for waits. A key or a model server says nothing of a plan, so it is offered for a sign-in alone. */
function Keep({ a, keep }: { a: Account; keep: { percent: number | null; reports: boolean } }) {
  const [value, setValue] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const id = `account-keep-${a.id}`;
  const silent = keep.reports ? null : <p className="mt-1 text-wb-s-amber" data-keep-silent>It doesn’t say now how much is used: until it does, nothing new is held back.</p>;
  const save = async (percent: number | null) => {
    if (percent !== null && !(Number.isInteger(percent) && percent >= 1 && percent <= 99)) return setError("A whole number from 1 to 99.");
    setBusy(true);
    const { error } = await send(`/api/accounts/${encodeURIComponent(a.id)}/keep`, { percent }, KEYS);
    setBusy(false);
    setError(error);
    if (!error) setValue(null);
  };
  if (value === null) {
    return (
      <div className="mt-1.5" data-keep={keep.percent ?? "none"}>
        {keep.percent !== null && <>You keep the last <span className="wb-num text-foreground">{keep.percent}%</span> for yourself. </>}
        <button type="button" id={id} className="text-primary underline-offset-2 hover:underline"
          onClick={() => { setError(null); setValue(String(keep.percent ?? "")); }}>{keep.percent !== null ? "Change" : "Keep part of it for me"}</button>
        {keep.percent !== null && silent}
      </div>
    );
  }
  return (
    <form className="mt-2" data-keep-form onSubmit={(e) => { e.preventDefault(); void save(Number(value)); }}>
      <label htmlFor={`${id}-percent`} className="flex items-center gap-1.5 text-foreground">Keep the last
        <Input id={`${id}-percent`} autoFocus inputMode="numeric" autoComplete="off" placeholder="20" value={value} aria-invalid={!!error}
          aria-describedby={`${id}-about`} className="wb-num w-14 text-center" onChange={(e) => { setValue(e.target.value); setError(null); }} />% for me</label>
      <p id={`${id}-about`} className="mt-1">Once more than that is used, work you didn’t ask for (a workflow, a schedule, another agent) waits until the limit resets. What you write or start goes ahead.</p>
      {silent}
      {error && <p role="alert" className="mt-1 text-destructive">{error}</p>}
      <div className="mt-2 flex flex-wrap gap-2">
        <Button type="submit" size="sm" disabled={busy}>Save</Button>
        {keep.percent !== null && <Button type="button" size="sm" variant="outline" disabled={busy} data-keep-clear onClick={() => void save(null)}>Keep nothing</Button>}
        <Button type="button" size="sm" variant="ghost" onClick={() => setValue(null)}>Cancel</Button>
      </div>
    </form>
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
  if (a.wants_password && !a.key?.set) return <span className="acc-password text-wb-s-amber">Its server asks for an API key and none is kept: choose Set key in its menu.</span>;
  if (u.password === "refused") return <span className="acc-password text-destructive">The server didn’t accept the key: choose Replace key in its menu.</span>;
  if (u.password === "wanted") return <span className="acc-password text-wb-s-amber">The server asks for an API key: choose Edit in its menu and give it one.</span>;
  if (!u.server_answers) return <Why why={u.why} />;
  if (u.ok && u.model_listed === false) return <span className="acc-model-missing text-wb-s-amber">{modelNotListed(a.model, u.models)}</span>;
  const small = roomTooSmall(a.context_tokens, u);
  if (small) return <span className="acc-room-small text-wb-s-amber">{small}</span>;
  const serving = servingWords(u, a.context_tokens);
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
