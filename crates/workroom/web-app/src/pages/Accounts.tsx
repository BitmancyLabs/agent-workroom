import { useEffect, useState } from "react";
import { Download, ExternalLink, KeyRound, Lock, LogIn, Pencil, Plus, RefreshCw, RotateCw, ShieldCheck, ShieldOff, Terminal, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { AgentAvatar, EmptyState, ErrorState, LoadingRows, useConfirm } from "@/components/workbench";
import { live } from "@/live";
import { checkAgain, turnSaid, useAccounts, useAgentPrograms, useAgentsOf, type NamedAgent as Named } from "@/lib/queries";
import { contextWords, readiness, runNewWorkAs, serverAddress, wayOf, type Account, type Way } from "@/lib/accounts";
import { cn } from "@/lib/utils";
import { Page } from "./Page";
import { ListCard, ProblemNote, RowMenu } from "./accounts-shared";
import { AccountDialog, KEYS, KeyDialog, RemoveDialog, WAY, type AccountUser } from "./account-dialog";
import { Reported } from "./account-reported";
import { ConsentNote } from "@/components/app/consent";
import { Pill } from "@/components/app/pill";
import { ScopeLine, useScope, type Scope } from "@/components/app/scope";
import { useHere } from "@/lib/here";
import { CopyText } from "@/components/app/copy";
import { api, send } from "@/lib/api";
import { useLiveReread } from "@/lib/soon";
import { useProgramRun, type What } from "./program-run";

// Accounts: the logins, API keys and model servers agents run as (GET /api/accounts). A sign-in is the person's own: the
// program's own sign-in runs, in a terminal of Workroom's or of the person's (the page shows the command), and the page
// never asks for a password. A key goes to /key and is never shown
// back: only whether one is set, for which place, and its last four characters.

type NamedAgent = Pick<Named, "id" | "name" | "kind" | "account"> & { org: string };

export default function AccountsPage() {
  const scope = useScope();
  const q = useAccounts({ refetchOnMount: "always" }, scope.every);
  // A program was asked what it offers, or a plan account's turn ended: read the list once.
  useLiveReread([["accounts"]], (e) => e.kind === "agent_offer" || e.kind === "plan_turn_ended", { ms: 300, mode: "debounce" });
  useEffect(() => live.listen({ event: (e) => { if (e.kind === "plan_numbers" && e.data?.agent) turnSaid(e.data.agent, e.data.from_turn); } }), []);
  const programs = useAgentPrograms();
  const agents = useNamedAgents(scope);
  const [dialog, confirm] = useConfirm();
  const [editing, setEditing] = useState<{ account: Account | null } | null>(null);
  // The form starts from what is here (which program, and whether new work needs the new account), so one asked for before
  // the page knows that opens as soon as it does. An answer that failed is not waited for.
  const known = (!!q.data || q.isError) && (!!programs.data || programs.isError);
  const opening = !!editing && !known;
  const [keyFor, setKeyFor] = useState<Account | null>(null);
  const [checking, setChecking] = useState(false);
  const again = async () => { setChecking(true); await checkAgain(); setChecking(false); };
  // A program's own sign-in, update or install, running in Workroom's terminal and shown in a dialog.
  const { runFor, runDialog } = useProgramRun();

  const all = q.data?.accounts ?? [];
  // One that only other organizations may use is theirs: here it is counted, not named (`elsewhere`).
  const shown = all.filter((a) => !(a.default && !a.found));
  const missing = all.filter((a) => a.default && !a.found);
  const groups = (["signin", "key", "server"] as Way[]).map((w) => ({ way: w, rows: shown.filter((a) => wayOf(a) === w) })).filter((g) => g.rows.length);
  const users = (a: Account) => agents.filter((n) => n.account === a.id || (a.default && !n.account && n.kind === a.kind));

  const [removing, setRemoving] = useState<{ account: Account; users: AccountUser[] } | null>(null);
  const remove = async (a: Account) => {
    // What runs as it is asked first: those are moved to another login in a dialog of their own, never left broken.
    let users: AccountUser[] = [];
    try { users = (await api<{ users: AccountUser[] }>("GET", `/api/accounts/${encodeURIComponent(a.id)}/users`)).users; } catch { users = []; }
    if (users.length) { setRemoving({ account: a, users }); return; }
    const yes = await confirm({
      name: "account-remove", danger: true, yes: "Remove account", title: `Remove ${a.label}?`,
      body: "It is taken out of the settings file and out of agent.kinds. Its login folder and the sign-in in it are left as they are; a key kept for it is removed from this machine. A task made to run as it does not run until the account is back.",
    });
    if (yes) await send(`/api/accounts/${encodeURIComponent(a.id)}/remove`, {}, KEYS);
  };
  const removeKey = async (a: Account) => {
    const yes = await confirm({
      name: "account-key-remove", danger: true, yes: "Remove key", title: `Remove the key of ${a.label}?`,
      body: "Its tasks get no key from their next connection on. To end the key itself, revoke it where it was made.",
    });
    if (yes) await send(`/api/accounts/${encodeURIComponent(a.id)}/key/remove`, {}, KEYS);
  };

  return (
    <Page
      title="Accounts"
      purpose="The logins, API keys and model servers your agents run as, and how much of each is used."
      actions={<Button id="account-add" className="wb-glow wb-press h-10 rounded-full px-5" onClick={() => setEditing({ account: null })}>{opening ? "Opening…" : <><Plus className="size-4" /> Add account</>}</Button>}
    >
      <ConsentNote needed={q.data?.consent_needed} />
      <ProblemNote problem={q.data?.problem} />
      {q.data && <ScopeLine id="accounts-scope" scope={scope} more={scope.all ? undefined : q.data.elsewhere ?? 0} />}
      <ListCard id="account-list" title="Your accounts" count={q.data ? shown.length : undefined}
        actions={q.data ? (
          <Button id="account-check" variant="outline" className="wb-press h-9 rounded-full" disabled={checking}
            title="Ask every program and server again now: what is shown is what each said a few minutes ago at most, or says when it is from"
            onClick={() => void again()}>
            <RotateCw className={cn(checking && "motion-safe:animate-spin")} />{checking ? "Checking…" : "Check again"}
          </Button>
        ) : undefined}>
        {q.isError ? <ErrorState name="accounts" body={(q.error as Error).message} onRetry={() => void q.refetch()} />
          : q.isPending ? <LoadingRows label="Asking each program for its sign-in" />
          : shown.length === 0 ? (
            <EmptyState icon={<KeyRound className="size-5" />} title="No account yet"
              body="Add a sign-in you already have, an API key, or a model server of your own. Agents run as one of them."
              action={<Button variant="outline" className="h-10 rounded-full" onClick={() => setEditing({ account: null })}><Plus className="size-4" /> Add account</Button>} />
          ) : (
            <div>
              {/* A table where the page beside the side column is at least 62rem wide (four fixed columns, their gaps
                  and room for the name), and one row under another where it is narrower: by the page's width, not the
                  window's, which also counts the side column. */}
              <div className="hidden grid-cols-[minmax(0,1fr)_11rem_minmax(0,15rem)_7.5rem_2.5rem] gap-4 border-b px-5 pb-2 text-xs font-medium uppercase tracking-wide text-muted-foreground @min-[62rem]/main:grid">
                <span>Account</span><span>State</span><span>What it reports</span><span>Used by</span><span className="sr-only">Actions</span>
              </div>
              {groups.map((g) => (
                <div key={g.way} role="group" aria-label={WAY[g.way].words}>
                  <div className="flex items-center gap-2 bg-muted/40 px-5 py-1.5 font-mono text-[11px] uppercase tracking-wide text-muted-foreground">
                    {(() => { const I = WAY[g.way].icon; return <I className="size-3.5" />; })()}{WAY[g.way].words}
                  </div>
                  <ul className="divide-y">
                    {byServer(g.rows).map((rows) => {
                      const row = (a: Account, shared?: Shared) => (
                        <AccountRow key={a.id} a={a} users={users(a)} scope={scope} shared={shared}
                          onEdit={() => setEditing({ account: a })} onRemove={() => void remove(a)}
                          onKey={() => setKeyFor(a)} onRemoveKey={() => void removeKey(a)} onRun={(what) => void runFor(a, what)} />
                      );
                      return rows.length === 1 ? row(rows[0]) : <ServerGroup key={`server:${rows[0].base_url}`} rows={rows} row={row} />;
                    })}
                  </ul>
                </div>
              ))}
            </div>
          )}
        {missing.length > 0 && (
          <div id="account-missing" className="grid gap-2 border-t px-5 py-3 text-xs text-muted-foreground">
            <p>Not on this machine. Install one and its own login shows here.</p>
            <ul className="flex flex-wrap gap-2">
              {missing.map((a) => (
                <li key={a.id} data-missing={a.kind} className="flex items-center gap-2 rounded-full border py-1 pl-3 pr-1">
                  <span className="font-medium text-foreground">{a.kind_name}</span>
                  {a.install_line ? (
                    <Button type="button" variant="ghost" id={`account-install-${a.kind}`} className="h-7 rounded-full px-2.5 text-xs" title={a.install_line}
                      onClick={() => void runFor(a, "install")}><Download className="size-3.5" />Install</Button>
                  ) : a.install_docs ? (
                    <a href={a.install_docs} target="_blank" rel="noopener noreferrer" className="inline-flex h-7 items-center gap-1 rounded-full px-2.5 text-primary hover:bg-muted">
                      <ExternalLink className="size-3.5" />How to install</a>
                  ) : null}
                </li>
              ))}
            </ul>
          </div>
        )}
      </ListCard>
      {editing && known && (
        <AccountDialog account={editing.account} programs={programs.data?.agents ?? []} current={all.find((a) => a.new_work_default)} onClose={() => setEditing(null)} />
      )}
      {keyFor && <KeyDialog account={keyFor} onClose={() => setKeyFor(null)} />}
      {removing && <RemoveDialog account={removing.account} users={removing.users} accounts={all} onClose={() => setRemoving(null)} />}
      {runDialog}
      {dialog}
    </Page>
  );
}

/** The named agents of the organizations shown, with the account each runs as: who uses an account. */
function useNamedAgents(scope: Scope) {
  const here = useHere();
  return useAgentsOf((here?.orgs ?? []).map((o) => o.id).filter((id) => scope.every || id === here?.id), { refetchOnMount: "always" });
}

/** The accounts of a list, in its order, with those on one model server together: several programs can run on one server
 *  (Claude Code and Pi on the same local model, say), each an account of its own, and side by side they read as the
 *  same account twice, one of them left over. A key or a sign-in is alone in its group. */
function byServer(rows: Account[]): Account[][] {
  const out: Account[][] = [];
  for (const a of rows) {
    const same = wayOf(a) === "server" && a.base_url ? out.find((g) => wayOf(g[0]) === "server" && g[0].base_url === a.base_url) : undefined;
    if (same) same.push(a); else out.push([a]);
  }
  return out;
}

/** What the model server's heading already says for every account under it, so a row does not say it again. */
type Shared = { server: boolean; model: boolean };

/** One model server and, under it, each program that runs on it: one account each, with its own switch, default and
 *  agents. The heading says the server once, and its model and context where every program uses the same. */
function ServerGroup({ rows, row }: { rows: Account[]; row: (a: Account, shared: Shared) => React.ReactNode }) {
  const first = rows[0];
  const oneModel = rows.every((a) => a.model === first.model && a.context_tokens === first.context_tokens);
  const bits = [serverAddress(rows.find((a) => a.runs_on) ?? first), ...(oneModel ? [first.model, first.context_tokens ? contextWords(first.context_tokens) : null] : [])].filter(Boolean) as string[];
  const Icon = WAY.server.icon;
  const programs = [...new Set(rows.map((a) => a.kind_name))];
  return (
    <li data-server={first.base_url} className="py-1">
      <div className="flex min-w-0 items-start gap-3 px-5 pt-3">
        <span className="grid size-10 shrink-0 place-items-center rounded-xl bg-primary/10 text-primary"><Icon className="size-4" /></span>
        <div className="min-w-0">
          <div className="font-semibold">One model server, {rows.length} programs on it</div>
          <div className="mt-0.5 break-words font-mono text-xs text-muted-foreground">{bits.join(" · ")}</div>
          <p className="mt-1 text-xs text-muted-foreground" data-server-note>
            {`${programs.length > 1 ? `${programs.slice(0, -1).join(", ")} and ${programs[programs.length - 1]}` : programs[0]} each run on it as an account of their own. None of them is a copy or left over: pick the one whose program an agent should run.`}
          </p>
        </div>
      </div>
      <ul className="ml-10 border-l @min-[62rem]/main:ml-[2.6rem]">
        {rows.map((a) => row(a, { server: true, model: oneModel }))}
      </ul>
    </li>
  );
}

function AccountRow({ a, users, scope, shared, onEdit, onRemove, onKey, onRemoveKey, onRun }: {
  a: Account; users: NamedAgent[]; scope: Scope; shared?: Shared; onEdit: () => void; onRemove: () => void; onKey: () => void; onRemoveKey: () => void; onRun: (what: What) => void;
}) {
  const way = wayOf(a);
  // Under its server's heading, a row is the program that runs there.
  const Icon = shared ? Terminal : WAY[way].icon;
  const actions = [
    ...(way === "signin" && a.can_sign_in ? [{ label: a.signed_in === "yes" ? "Sign in again" : "Sign in", icon: LogIn, run: () => onRun("sign_in"), id: `account-signin-menu-${a.id}` }] : []),
    // A program is updated once for every account of it: from its own login's row.
    ...(a.default && a.can_update ? [{ label: `Update ${a.kind_name}`, icon: RefreshCw, run: () => onRun("update"), id: `account-update-${a.id}` }] : []),
    ...(!a.default ? [{ label: "Edit", icon: Pencil, run: onEdit, id: `account-edit-${a.id}` }] : []),
    ...(a.wants_password ? [{ label: a.key?.set ? "Replace key" : "Set key", icon: Lock, run: onKey, id: `account-key-${a.id}` }] : []),
    ...(way === "key" ? [{ label: a.key?.set ? "Replace key" : "Set key", icon: ShieldCheck, run: onKey, id: `account-key-${a.id}` }] : []),
    ...(way === "key" && a.key?.set ? [{ label: "Remove key", icon: ShieldOff, run: onRemoveKey, danger: true, id: `account-key-remove-${a.id}` }] : []),
    ...(!a.default ? [{ label: "Remove", icon: Trash2, run: onRemove, danger: true, id: `account-remove-${a.id}` }] : []),
  ];
  const needsSignIn = way === "signin" && a.found && a.signed_in !== "yes" && !a.sign_in_hidden && a.sign_in_command;
  return (
    <li data-account={a.id} className="relative grid grid-cols-1 gap-3 px-5 py-4 @min-[62rem]/main:grid-cols-[minmax(0,1fr)_11rem_minmax(0,15rem)_7.5rem_2.5rem] @min-[62rem]/main:items-center @min-[62rem]/main:gap-4">
      <div className="flex min-w-0 items-start gap-3 pr-10 @min-[62rem]/main:pr-0">
        <span className="grid size-10 shrink-0 place-items-center rounded-xl bg-primary/10 text-primary"><Icon className="size-4" /></span>
        <div className="min-w-0">
          <div className="flex min-w-0 items-center gap-2">
            <span className="truncate font-semibold" title={a.label}>{a.label}</span>
            {a.default && <span className="shrink-0 rounded-full bg-muted px-2 py-0.5 text-[11px] text-muted-foreground">Its own login</span>}
          </div>
          <div className="mt-0.5 flex min-w-0 flex-wrap gap-x-2 text-xs text-muted-foreground">
            <span className="font-mono">{a.id}</span>
            {!a.default && <><span aria-hidden>·</span><span>{a.kind_name}</span></>}
            {a.version && <><span aria-hidden>·</span><span className="truncate" title={a.program ?? undefined}>{a.version}</span></>}
          </div>
          <Detail a={a} way={way} shared={shared} />
        </div>
      </div>
      <div className="flex flex-wrap items-center gap-2 @min-[62rem]/main:grid @min-[62rem]/main:justify-items-start @min-[62rem]/main:gap-1.5"><StateBadge a={a} /><Offered a={a} /></div>
      <Reported a={a} way={way} />
      <UsedBy users={users} elsewhere={scope.every ? 0 : a.used_elsewhere ?? 0} />
      {actions.length > 0 ? (
        <div className="absolute right-3 top-3 @min-[62rem]/main:static"><RowMenu label={`More for ${a.label}`} actions={actions} /></div>
      ) : <span className="hidden @min-[62rem]/main:block" />}
      {needsSignIn && (
        <div className="flex flex-wrap items-center gap-2 @min-[62rem]/main:col-span-5">
          {a.can_sign_in && (
            <Button type="button" id={`account-signin-${a.id}`} className="wb-press h-9 rounded-full px-4" onClick={() => onRun("sign_in")}>
              <LogIn className="size-4" />Sign in here
            </Button>
          )}
          <span className="text-xs text-muted-foreground">{a.can_sign_in ? "or in a terminal on this machine:" : "Sign it in from a terminal on the machine Workroom runs on:"}</span>
          <CopyText text={a.sign_in_command!} className="min-w-0 max-w-xl flex-1" />
          <p className="w-full text-xs text-muted-foreground">The program’s own sign-in runs; Workroom never sees your password.</p>
        </div>
      )}
    </li>
  );
}

/** Whether a new task can choose it: a switch that puts it in agent.kinds or takes it out. The default login (the login of
 *  the default login's program, agent.kind) is offered always; new work runs as it only when agent.default names no
 *  other account, else only a task or a project that chooses it does. One a project's own settings run is offered there
 *  whatever the switch says, and is labelled so; an ACP agent's login has no switch. An offered account that cannot run
 *  a turn yet says why beside "Offered", so offering is never read as ready. A task already made keeps its account
 *  either way. */
function Offered({ a }: { a: Account }) {
  const [busy, setBusy] = useState(false);
  const r = readiness(a);
  const notReady = r.tone !== "green" ? <span data-offered-note>{`, though ${r.words.toLowerCase()}`}</span> : null;
  if (a.always_offered) {
    return (
      <div className="grid gap-1">
        <span className="text-xs text-muted-foreground" data-offered="always"
          title="The login of the default login's program (Settings: Default login's program). A task can always choose it.">
          {a.new_work_default ? "Default login, offered always" : "Default login: runs only where a task or project chooses it"}
        </span>
        <NewWork a={a} />
      </div>
    );
  }
  // A project's own agent (its agent.kind) or its own agent.kinds runs it: agent.kinds does not name it.
  const byProject = a.offered && a.in_agent_kinds === false;
  const projectWords = <span className="text-xs text-muted-foreground" data-offered="project">A project’s own settings run it: offered there</span>;
  if (a.offer_switch === false) {
    return <div className="grid gap-1">{a.in_agent_kinds ? <span className="text-xs text-muted-foreground" data-offered="kinds">Offered for new tasks (agent.kinds names it)</span>
      : a.offered && projectWords}<NewWork a={a} /></div>;
  }
  const id = `account-offer-${a.id}`;
  const on = a.in_agent_kinds ?? a.offered;
  const flip = async (on: boolean) => {
    setBusy(true);
    await send(`/api/accounts/${encodeURIComponent(a.id)}/offer`, { offer: on }, KEYS);
    setBusy(false);
  };
  return (
    <div className="grid gap-1">
    <label htmlFor={id} className="flex items-center gap-2 text-xs text-muted-foreground" data-offered={on ? "yes" : "no"}
      title="Whether New task offers it in every project. Offering one asks you again in “Before you start” before an agent starts.">
      <Switch id={id} checked={on} disabled={busy} onCheckedChange={(v: boolean) => void flip(v)} />
      <span>Offered for new tasks{on ? notReady : null}</span>
    </label>
    {byProject && projectWords}
    <NewWork a={a} />
    </div>
  );
}

/** What new work runs as when nobody chooses: a task, a quick chat, a webhook's or a schedule's item, a new agent.
 *  One account is it; an offered one can be made it. The default login is it when agent.default names no other. */
function NewWork({ a }: { a: Account }) {
  const [busy, setBusy] = useState(false);
  if (a.new_work_default) return <span className="text-xs font-medium text-primary" data-new-work="yes" title="A task, quick chat or item that names no agent runs as it">New work runs as it</span>;
  if (!a.offered && !a.always_offered) return null;
  const use = async () => { setBusy(true); await runNewWorkAs(a); setBusy(false); };
  return <button type="button" id={`account-default-${a.id}`} className="w-fit text-xs text-primary underline-offset-2 hover:underline disabled:opacity-50" disabled={busy}
    data-new-work="no" title="A task, quick chat or item that names no agent runs as it from now on" onClick={() => void use()}>Use for new work</button>;
}

/** Where the account reaches, in one mono line: its login folder, its server and model, or its provider. */
function Detail({ a, way, shared }: { a: Account; way: Way; shared?: Shared }) {
  const bits: string[] = [];
  if (way === "signin" && a.login_dir) bits.push(a.login_dir);
  if (way === "server" && a.base_url && !shared?.server) bits.push(serverAddress(a));
  if (way === "key") bits.push(a.api_name ?? a.base_url ?? "");
  if (a.model && !shared?.model) bits.push(a.model);
  if (a.context_tokens && !shared?.model) bits.push(contextWords(a.context_tokens));
  if (!bits.length) return null;
  // A folder's long path is cut; a server's computer, address, model and size are each worth reading whole.
  return <div className={cn("mt-1 font-mono text-xs text-muted-foreground", way === "server" ? "break-words" : "truncate")} title={bits.join(" · ")}>{bits.join(" · ")}</div>;
}

function StateBadge({ a }: { a: Account }) {
  const r = readiness(a);
  return <>
    <Pill tone={r.tone} icon={r.icon} title={r.why || undefined}>{r.words}</Pill>
    {a.launcher ? <p className="mt-1 text-xs text-pretty break-words text-muted-foreground" data-launcher>{r.why}</p> : null}
  </>;
}

/** Who runs as it. Of agents of other organizations only how many, so nobody takes an account for unused. */
function UsedBy({ users, elsewhere }: { users: NamedAgent[]; elsewhere: number }) {
  const more = elsewhere ? <span data-elsewhere={elsewhere} className="text-xs text-muted-foreground">{`${users.length ? "and " : ""}${elsewhere} in other organizations`}</span> : null;
  if (!users.length && more) return <div className="text-xs text-muted-foreground"><span className="font-medium text-foreground @min-[62rem]/main:hidden">Used by: </span>{more}</div>;
  if (!users.length) return <div className="text-xs text-muted-foreground"><span className="font-medium text-foreground @min-[62rem]/main:hidden">Used by: </span>No named agent</div>;
  const names = users.map((u) => (u.org === "default" ? u.name : `${u.name} (${u.org})`));
  return (
    <div className="flex min-w-0 flex-wrap items-center gap-x-2" title={names.join(", ")}>
      <span className="sr-only">Used by {names.join(", ")}</span>
      <span className="text-xs font-medium text-foreground @min-[62rem]/main:hidden" aria-hidden>Used by:</span>
      <span className="flex -space-x-1.5" aria-hidden>{users.slice(0, 3).map((u) => <AgentAvatar key={`${u.org}/${u.id}`} name={u.name} className="ring-2 ring-card" />)}</span>
      {users.length > 3 ? <span className="wb-num text-xs text-muted-foreground" aria-hidden>+{users.length - 3}</span>
        : users.length === 1 ? <span className="truncate text-xs text-muted-foreground" aria-hidden>{names[0]}</span> : null}
      {more}
    </div>
  );
}
