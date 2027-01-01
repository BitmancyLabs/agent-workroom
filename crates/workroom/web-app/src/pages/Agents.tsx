// Agents, each framed as a person of the organization open in the side column: who it is, how it thinks, what it can
// use, and how it works on its own. An agent is a Markdown file with a short header in the organization's `agents/`
// folder; this page and a text editor change the same file. Below them, the agent programs of this machine with their
// sign-in, which stays each program's own: the page shows the command to run in a terminal on this machine.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
  AlertTriangle, Bot, Brain, Check, CircleDashed, Globe, KeyRound, MessageSquare, MessageSquarePlus, Plus, RotateCw, Shield, Terminal, Trash2, Wrench, X,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Sheet, SheetContent, SheetDescription, SheetTitle } from "@/components/ui/sheet";
import { Switch } from "@/components/ui/switch";
import { MarkdownArea } from "@/components/app/markdown-area";
import { AgentAvatar } from "@/components/workbench/agent-avatar";
import { amount, PERIOD_WORDS, scopeWords } from "@/lib/figures";
import { loginOf, loginOptions, preferredLogin, readiness, usableIn, type Account, type Readiness } from "@/lib/accounts";
import { idFrom, lower1 } from "../lib/words";
import { NO_WORKSPACE, projectsIn, useLookedAt } from "../lib/here";
import { useConfirm } from "@/components/workbench/confirm";
import { EmptyState } from "@/components/workbench/empty-state";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import { logAction } from "@/components/workbench/log";
import { Picker, type PickOption } from "@/components/workbench/picker";
import { useIsMobile } from "@/hooks/use-mobile";
import { cn } from "@/lib/utils";
import { NAME_FIRST, Refusal } from "@/components/app/form";
import { canChoose, ForWorkspace, listedFor, LookAtWorkspace, WHO, WhoCanUse, workspaceName } from "@/components/app/who-can-use";
import { CopyText } from "@/components/app/copy";
import { Pill } from "@/components/app/pill";
import { act, api, send } from "../lib/api";
import { useAppState } from "../lib/appState";
import { useOrgPlace, type Org } from "../lib/org";
import { OtherOrgs } from "./OtherOrgs";
import { queryClient } from "../lib/query";
import { againAgents, agentsPath, checkAgain, useAccounts, useAgentPrograms, useBudgets, useOrgAgents, useTools, type NamedAgent } from "../lib/queries";
import { place, useNav } from "../lib/route";
import { toast } from "../lib/toast";
import { CHAT, newTask } from "../lib/newTask";
import { shortLine, useTrackRecords, type Short, type Who } from "../lib/trackRecord";
import { useLiveReread, useReadAnew } from "../lib/soon";
import { LearnedPart } from "./AgentNotes";
import { PauseBox, PauseButton, PausedGone, PausedStrip, type PauseAsk } from "./AgentPause";
import { AgentRecord, OtherWork } from "./AgentRecord";
import { Page } from "./Page";

type Agent = NamedAgent;
type Draft = Omit<Agent, "ok" | "file" | "problem" | "id"> & { id?: string };
// An agent's decision rights, written in its own instructions under these three headings (docs/agents.md).
const RIGHTS = "## Decides alone\n- \n\n## Asks you about\n- \n\n## Never\n- \n";
const RIGHTS_HEAD = /^#{2,3}\s*(Decides alone|Asks you about|Never)\s*$/im;
const BLANK: Draft = { name: "", about: "", kind: "claude", account: "", model: "", effort: "", mode: "", tools: [], instructions: "", messages: "", suggests: "", workspace: "" };
const draftOf = (a: Agent): Draft => ({ id: a.id, name: a.name, about: a.about ?? "", kind: a.kind, account: a.account ?? "", model: a.model ?? "",
  effort: a.effort ?? "", mode: a.mode ?? "", tools: a.tools ?? [], instructions: a.instructions ?? "", messages: a.messages === "both" ? "" : a.messages ?? "",
  suggests: a.suggests === "self" ? "" : a.suggests ?? "", workspace: a.workspace ?? "" });
const same = (a: Draft, b: Draft) => JSON.stringify({ ...a, tools: [...a.tools].sort() }) === JSON.stringify({ ...b, tools: [...b.tools].sort() });

// The words a choice of a named agent may take come from Workroom (GET /api/agents: modes, messages, efforts); the page
// only says them. A word it has no label for is shown as it is.
type Said = Omit<PickOption, "value">;
const MODE_WORDS: Record<string, Said> = {
  ask: { label: "Asks first", description: "Each change and command waits for your answer, as your rules say" },
  "accept-edits": { label: "Edits without asking", description: "Changes files in its own copy without asking; commands still ask" },
  plan: { label: "Plans first", description: "Says what it would do before it changes anything" },
};
// What an agent may do with messages between agents; it only narrows what Settings allows every agent.
const MESSAGE_WORDS: Record<string, Said> = {
  both: { label: "Sends and is messaged", description: "It may message other items’ agents, and they may message it" },
  send: { label: "Sends only", description: "It may message others; no agent messages it, and it cannot ask for an answer" },
  receive: { label: "Is messaged only", description: "Other agents may message it; it sends none" },
  off: { label: "No messages", description: "It is given no message tools" },
};
// Whose notes and skills it may suggest a change of; each suggestion waits for the person.
const SUGGEST_WORDS: Record<string, Said> = {
  off: { label: "Nothing", description: "It has its notes and skills, and suggests no change of them" },
  self: { label: "For itself", description: "It may suggest a change of its own notes and skills" },
  org: { label: "Also for the other agents", description: "For an agent that looks back over finished work: it sees the notes and skills of every agent of its organization" },
};
// What an agent does when its file names none is the menu's empty choice: the first word, unless another is said.
const optionsOf = (words: string[], said: Record<string, Said>, none = words[0]): PickOption[] =>
  words.map((w) => ({ value: w === none ? "" : w, ...(said[w] ?? { label: w }) }));
type Choices = { modes: string[]; messages: string[]; suggests: string[]; efforts: string[] };

// ------------------------------------------------------------------ what the page reads

// Everything that shows an agent is read again; the page waits for its own list before it shows the saved agent.
const again = (org: string) => {
  const mine = againAgents(org);
  void queryClient.invalidateQueries({ queryKey: ["orgs"] });
  void queryClient.invalidateQueries({ queryKey: ["mcp"] });
  void queryClient.invalidateQueries({ queryKey: ["track-record", org] });
  return mine;
};

// The account an agent runs as: the one its file names, or its program's own login (the account named by the kind).
const accountOf = (a: { kind: string; account: string }, accounts: any[]) => accounts.find((x) => x.id === (a.account || a.kind));
const kindName = (kind: string, kinds: any[]) => kinds.find((k) => k.kind === kind)?.name ?? kind;

type Ready = Pick<Readiness, "tone" | "words" | "why">;
// Words that end as a sentence does, to stand before another.
const sentence = (t: string) => { const x = t.trim(); return `${x.charAt(0).toUpperCase()}${x.slice(1)}${/[.!?]$/.test(x) ? "" : "."}`; };
// How the account an agent runs as stands, in Accounts' words; an account this machine does not list is said so.
function readyOf(a: { kind: string; account: string }, accounts: Account[] | undefined): Ready | null {
  if (!accounts) return null;
  const acct = accountOf(a, accounts);
  if (!acct) return { tone: "muted", words: "Account not known", why: "This machine's settings do not list the account it runs as." };
  return readiness(acct);
}
function ReadyChip({ r, className }: { r: Ready | null; className?: string }) {
  if (!r) return <span role="status" aria-busy="true" className={cn("h-5 w-16 animate-pulse rounded-full bg-muted", className)}><span className="sr-only">Asking whether it is signed in…</span></span>;
  return <Pill tone={r.tone} title={r.why} className={cn("ag-ready", className)} icon={r.tone === "green" ? Check : r.tone === "muted" ? CircleDashed : AlertTriangle}>{r.words}</Pill>;
}

// ------------------------------------------------------------------ the list

// A task started as an agent goes in a project of the agent's organization, and of its workspace where it is for one: the
// first one, as the list has them.
function projectOf(st: any, org: string, workspace = ""): number | undefined {
  return projectsIn(st, org).find((p) => !workspace || p.workspace === workspace)?.id;
}
const noProject = (org: string, orgName: string, its = "") => its ? `Put a project in ${its} first` : org === "default" ? "Add a project first" : `Put a project in ${orgName} first`;

function AgentCard({ org, orgRow, a, record, kinds, accounts, selected, canStart, project, onOpen, onPause, delay }: {
  org: string; orgRow: Org | undefined; a: Agent; record: Short | undefined; kinds: any[]; accounts: any[] | undefined; selected: boolean; canStart: string | null; project: number | undefined; onOpen: () => void; onPause: (ask: PauseAsk) => void; delay: number;
}) {
  const of = { org, id: a.id, name: a.name || a.id };
  const paused = a.pause ? <PausedStrip of={of} p={a.pause} onAgain={() => onPause({ ...of, what: "again" })} /> : null;
  // A row of its own, under the words: beside the name a narrow card would cut it.
  const whose = a.workspace ? <span className="-mt-2 flex min-w-0 basis-full pl-13"><ForWorkspace org={orgRow} id={a.workspace} /></span> : null;
  if (!a.ok) {
    return (
      <div data-agent={a.id} style={{ animationDelay: `${delay}ms` }}
        className={cn("ag-card wb-enter flex min-w-0 flex-wrap items-center gap-3 rounded-2xl border border-destructive/30 bg-card p-3 pr-4", selected && "ring-2 ring-ring")}>
        <button type="button" className="ag-open flex min-w-0 flex-1 items-center gap-3 rounded-xl text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" onClick={onOpen}>
          <span className="grid size-10 flex-none place-items-center rounded-full bg-destructive/10 text-destructive"><AlertTriangle className="size-4" /></span>
          <span className="min-w-0 flex-1">
            <span className="block truncate font-semibold">{a.name || a.id}</span>
            <span className="block truncate text-xs text-muted-foreground">{a.account_gone ? `It runs as the login “${a.account}”, which is gone: open it to pick another` : a.problem}</span>
          </span>
        </button>
        <span className="inline-flex flex-none rounded-full bg-destructive/10 px-2 py-0.5 text-xs font-semibold text-destructive">Can’t be used</span>
        {whose}
        {paused}
      </div>
    );
  }
  const acct = accounts ? accountOf(a, accounts) : undefined;
  const runsOn = [kindName(a.kind, kinds), a.account ? acct?.label ?? a.account : null, a.model || null].filter(Boolean).join(" · ");
  return (
    <div data-agent={a.id} style={{ animationDelay: `${delay}ms` }}
      className={cn("ag-card wb-enter wb-hover-lift group flex min-w-0 flex-wrap items-center gap-3 rounded-2xl border bg-card p-3 pr-2", selected ? "border-primary/50 bg-primary/5" : "wb-lift")}>
      <button type="button" aria-label={`Open ${a.name}`} className="ag-open flex min-w-0 flex-1 items-center gap-3 rounded-xl text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" onClick={onOpen}>
        <AgentAvatar name={a.name} className="size-10 text-xs" />
        <span className="min-w-0 flex-1">
          <span className="ag-title block truncate font-semibold">{a.name}</span>
          <span className="block truncate text-xs text-muted-foreground">{a.about || "No line yet on what it is for"}</span>
          <span className="block truncate font-mono text-[11px] text-muted-foreground">{runsOn}</span>
          {shortLine(record) ? <span className="ag-line block text-xs">{shortLine(record)}</span> : null}
        </span>
      </button>
      <div className="flex flex-none flex-col items-end gap-1.5">
        <ReadyChip r={readyOf(a, accounts)} />
        <span className="flex items-center gap-1">
          {paused ? null : <PauseButton name={a.name} onPress={() => onPause({ ...of, what: "pause" })} />}
          <Button variant="ghost" size="icon-sm" className="ag-task wb-press rounded-full" disabled={!!canStart}
            title={canStart ?? `A new task, started as ${a.name}`} aria-label={`New task as ${a.name}`}
            onClick={() => { logAction("agent.task", { id: a.id }); newTask(project, undefined, a.id); }}>
            <MessageSquarePlus />
          </Button>
        </span>
      </div>
      {whose}
      {paused}
    </div>
  );
}

// ------------------------------------------------------------------ one agent

function Section({ title, hint, icon: Ic, children, id }: { title: string; hint: string; icon: typeof Bot; children: ReactNode; id: string }) {
  return (
    <section id={id} aria-labelledby={`${id}-h`} className="flex flex-col gap-2">
      <div className="flex items-center gap-2 px-1">
        <Ic className="size-4 text-muted-foreground" aria-hidden />
        <h3 id={`${id}-h`} className="text-balance font-display text-base font-bold tracking-tight">{title}</h3>
      </div>
      <p className="px-1 text-xs text-muted-foreground">{hint}</p>
      <div className="flex flex-col divide-y rounded-2xl border bg-background/60">{children}</div>
    </section>
  );
}
function Row({ label, htmlFor, help, children }: { label: string; htmlFor?: string; help?: ReactNode; children: ReactNode }) {
  return (
    <div className="grid gap-1.5 px-4 py-3 @min-[40rem]/main:grid-cols-[9rem_minmax(0,1fr)] @min-[40rem]/main:items-start @min-[40rem]/main:gap-4">
      {htmlFor ? <Label htmlFor={htmlFor} className="pt-2 text-sm font-semibold">{label}</Label> : <span className="pt-2 text-sm font-semibold">{label}</span>}
      <div className="flex min-w-0 flex-col gap-1.5">{children}{help ? <p className="text-xs text-muted-foreground">{help}</p> : null}</div>
    </div>
  );
}
function Fact({ icon: Ic, children }: { icon: typeof Bot; children: ReactNode }) {
  return <li className="flex min-w-0 items-start gap-2 text-sm"><Ic className="mt-0.5 size-4 flex-none text-muted-foreground" aria-hidden /><span className="min-w-0 break-words">{children}</span></li>;
}

// The file a new agent gets, by its name, as the server names it (agent_files::id_from): "Careful reviewer" is
// careful-reviewer.md, and careful-reviewer-2.md when the organization has that one already.
function fileOf(name: string, taken: string[]): string {
  const stem = idFrom(name) || "agent";
  let id = stem;
  for (let n = 2; taken.includes(id); n++) id = `${stem.slice(0, 36).replace(/-+$/, "")}-${n}`;
  return `${id}.md`;
}

// What the person changed and has not saved, by organization and agent ("" for a new one). Looking something up on another
// page (Accounts, say, to see what a choice is) takes the panel away, and what was changed waits here until it is saved
// or the person closes it. A reload forgets it. Only what they changed is kept: the rest is the agent's file as it is
// when the panel opens again, so an old copy never stands in for a newer file.
const unsaved = new Map<string, Partial<Draft>>();
const placeOf = (org: string, id: string) => `${org}/${id}`;
const sorted = (v: unknown) => JSON.stringify(Array.isArray(v) ? [...v].sort() : v);
const changes = (from: Draft, to: Draft): Partial<Draft> =>
  Object.fromEntries(Object.entries(to).filter(([k, v]) => sorted(v) !== sorted(from[k as keyof Draft])));

function AgentPanel({ org, orgName, orgRow, begun, start, kinds, choices, messagesKnown, justSaved, onClose, onSaved }: {
  // `begun`: the workspace the person looks at alone, which a new agent starts as the one of; "" for none.
  org: string; orgName: string; orgRow: Org | undefined; begun: string; start: Agent | null; kinds: any[]; choices: Choices; messagesKnown: boolean; justSaved: boolean; onClose: () => void; onSaved: (id: string) => void;
}) {
  const { go } = useNav();
  const st = useAppState();
  const programs: any[] = useAgentPrograms({ staleTime: 60_000 }).data?.agents ?? [];
  const accountsQ = useAccounts({ staleTime: 10_000 });
  // Those this organization may use, and the one the agent runs as, whatever may be said of it now.
  const accounts: any[] | undefined = useMemo(() => accountsQ.data?.accounts.filter((a) => usableIn(a, org) || a.id === start?.account), [accountsQ.data, org, start]);
  const toolsQ = useTools({ staleTime: 10_000 });
  const budgetsQ = useBudgets({ staleTime: 10_000 });
  const taken = (useOrgAgents(org).data?.agents ?? []).map((a) => a.id);
  const defaultKind: string | undefined = programs.find((p) => p.default)?.kind;
  // A new agent runs as the person's default login, else the first signed-in one (preferredLogin), until the person
  // picks another. (The account "" of a kind is its default login.) Where that is the default login of agent.kind,
  // this machine's default program below says the same, and answers sooner.
  const preferred = accounts ? preferredLogin(accounts) : undefined;
  const newWork = preferred && !preferred.always_offered ? preferred : undefined;
  const asNewWork = (x: Draft): Draft => (newWork ? { ...x, kind: newWork.kind, account: newWork.default ? "" : newWork.id } : x);
  const blank: Draft = { ...BLANK, workspace: begun };
  const first: Draft = start ? draftOf(start) : newWork ? asNewWork(blank) : { ...blank, kind: defaultKind ?? BLANK.kind };
  const mine = placeOf(org, start?.id ?? "");
  const [d, setD] = useState<Draft>(() => ({ ...first, ...unsaved.get(mine) }));
  // A new agent opened before the accounts have answered starts on this machine's default program. Once they answer it
  // takes the login above, unless the person has already chosen how it thinks.
  const [chose, setChose] = useState(() => { const was = unsaved.get(mine); return !!was && ("kind" in was || "account" in was); });
  useEffect(() => {
    if (start || chose) return;
    if (newWork) { setD((x) => (x.model || x.effort ? x : asNewWork(x))); return; }
    if (!defaultKind) return;
    setD((x) => (x.kind === defaultKind || x.account || x.model || x.effort ? x : { ...x, kind: defaultKind }));
  }, [start, chose, defaultKind, newWork?.id]); // eslint-disable-line react-hooks/exhaustive-deps
  const [busy, setBusy] = useState(false);
  const [missing, setMissing] = useState(false);
  const [why, setWhy] = useState<string | null>(null);
  // The login a broken agent whose login is gone is moved to: one on the same model server first, else new work's.
  const [fixTo, setFixTo] = useState("");
  const [confirmDialog, confirm] = useConfirm();
  const set = <K extends keyof Draft>(k: K, v: Draft[K]) => setD((x) => ({ ...x, [k]: v }));
  const dirty = !same(d, first);
  // The file as the draft last stood on it. When the file changes meanwhile (saved here, or in a text editor), the
  // person's own changes are put on the new one.
  const stoodOn = useRef(first);
  const file = JSON.stringify(first);
  useEffect(() => {
    if (start && file !== JSON.stringify(stoodOn.current)) return;
    const mineOnly = changes(first, d);
    // What a new agent runs as follows the accounts as they answer until the person picks it, or a model of it.
    if (!start) {
      if (chose || d.model || d.effort) Object.assign(mineOnly, { kind: d.kind, account: d.account });
      else { delete mineOnly.kind; delete mineOnly.account; }
    }
    if (Object.keys(mineOnly).length) unsaved.set(mine, mineOnly); else unsaved.delete(mine);
  }, [mine, d, file, chose]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    const was = stoodOn.current;
    if (!start || file === JSON.stringify(was)) return;
    stoodOn.current = first;
    setD((x) => ({ ...first, ...changes(was, x) }));
  }, [file]); // eslint-disable-line react-hooks/exhaustive-deps
  const close = () => { unsaved.delete(mine); onClose(); };

  if (start && !start.ok) {
    const others = (accounts ?? []).filter((x) => x.found);
    const pick = fixTo || (preferredLogin(others)?.id ?? "");
    const mend = async () => {
      const l = accounts && loginOf(pick, accounts);
      if (!l || busy) return;
      setBusy(true);
      const sameKind = l.kind === start.kind;
      const body = { ...draftOf(start), ...l, model: sameKind ? start.model : "", effort: sameKind ? start.effort : "" };
      const r = await act(() => api<{ agent: Agent }>("POST", `${agentsPath(org)}/${start.id}`, body), `${start.name} now runs as ${accounts?.find((x) => x.id === pick)?.label ?? pick}.`);
      setBusy(false);
      if (r) { await again(org); onSaved(r.agent.id); }
    };
    return (
      <div className="flex flex-col gap-4">
        <PanelHead name={start.name || start.id} sub="This agent’s file can’t be used" onClose={close} broken />
        {start.account_gone ? (
          <div id="ag-mend" className="grid gap-3 rounded-2xl border p-4 text-sm">
            <p><span className="font-semibold">It runs as “{start.account}”, which this machine no longer has.</span> Pick the login it runs as now; everything else in it stays as it is.</p>
            {others.length ? (
              <div className="flex flex-wrap items-center gap-2">
                <div id="ag-mend-runs" className="min-w-0 flex-1"><Picker name="agent-mend-runs-as" className="max-w-none" label="Runs as" options={loginOptions(others)} value={pick} onChange={setFixTo} /></div>
                <Button type="button" id="ag-mend-save" className="wb-press h-9 rounded-full px-4" disabled={busy || !pick} onClick={() => void mend()}>{busy ? "Saving…" : "Run as this"}</Button>
              </div>
            ) : <p className="text-muted-foreground">There is no login on this machine yet: add one on Accounts first.</p>}
          </div>
        ) : null}
        {start.account_gone ? null : (
          <div className="rounded-2xl bg-destructive/10 p-4 text-sm" role="note">
            <p className="font-semibold text-destructive">What is wrong</p>
            <p className="mt-1 break-words">{start.problem}</p>
            <p className="mt-3 text-muted-foreground">Mend it in a text editor and it is used again, with no restart. Its file:</p>
            <p className="mt-1 break-all font-mono text-xs">{start.file}</p>
          </div>
        )}
        <AgentRecord org={org} who={{ agent: start.id }} kindName={(k) => kindName(k, kinds)} />
        <LearnedPart kind="note" org={org} agent={start.id} />
        <LearnedPart kind="skill" org={org} agent={start.id} />
        <div className="flex justify-end">
          <RemoveButton org={org} id={start.id} name={start.id} confirm={confirm} onGone={close} />
        </div>
        {confirmDialog}
      </div>
    );
  }

  const prog = programs.find((p) => p.kind === d.kind);
  // What it runs as is one choice: a login of this machine, which brings its program. An account is found by its own
  // name, whatever program it is of, and a program is never picked without a login to run with.
  const runsAs = d.account || d.kind;
  const runsOptions: PickOption[] = accounts ? loginOptions(accounts) : [];
  const needsServer = kinds.find((k) => k.kind === d.kind)?.needs_model_server === true;
  if (!runsOptions.some((o) => o.value === runsAs)) {
    runsOptions.push({ value: runsAs, label: d.account || kindName(d.kind, kinds), group: kindName(d.kind, kinds), icon: KeyRound,
      description: !accounts ? undefined : d.account ? "Not in this machine’s settings" : needsServer ? "Runs only on a model server of yours: pick one of its accounts" : "Not on this machine" });
  }
  const pickRunsAs = (v: string) => {
    const l = accounts && loginOf(v, accounts);
    if (!l) return;
    setChose(true);
    setD((x) => (l.kind === x.kind ? { ...x, account: l.account } : { ...x, ...l, model: "", effort: "" }));
  };
  const acct = accounts ? accountOf(d, accounts) : undefined;
  const ready = acct ? readyOf(d, accounts) : null;
  const runsHelp = accountsQ.isError ? `Accounts didn’t load: ${(accountsQ.error as Error).message}`
    : [`It runs ${kindName(d.kind, kinds)}.`,
      (acct ? !acct.found : prog && !prog.found) ? "It is not installed on this machine: see Agent programs below."
        : ready && ready.tone !== "green" ? sentence(ready.why) : null,
      "Accounts adds another login, key or model server."].filter(Boolean).join(" ");
  const models: { value: string; name: string }[] = prog?.models ?? [];
  const modelOptions: PickOption[] = [{ value: "", label: "The program’s default", description: "Whatever the program picks when no model is named" },
    ...models.filter((m) => m.value !== "").map((m) => ({ value: m.value, label: m.name, description: m.name !== m.value ? m.value : undefined }))];
  // A saved model the program no longer offers: kept as a choice, and said in amber, as a missing model is elsewhere.
  const modelGone = !acct?.model && !!d.model && models.some((m) => m.value !== "") && !models.some((m) => m.value === d.model);
  if (d.model && !modelOptions.some((o) => o.value === d.model)) modelOptions.push({ value: d.model, label: d.model, description: "As its file names it" });
  const efforts: string[] = prog?.efforts?.length ? prog.efforts : choices.efforts;
  const effortOptions: PickOption[] = [{ value: "", label: "The program’s default", description: "No thinking level is named" }, ...efforts.map((e) => ({ value: e, label: e }))];
  if (d.effort && !effortOptions.some((o) => o.value === d.effort)) effortOptions.push({ value: d.effort, label: d.effort, description: "As its file names it" });

  const tools: any[] = toolsQ.data?.tools ?? [];
  const toolPlaces: string[] = tools.filter((t) => (t.every || d.tools.includes(t.id)) && t.place).map((t) => String(t.place).replace(/:443$/, ""));
  const service: string[] = (prog?.network ?? []).map((x: string) => x.replace(/:443$/, ""));
  const budgets = (budgetsQ.data?.budgets ?? []).filter((b) => b.scope === `account:${d.account || d.kind}` || b.scope === `org:${org}` || b.scope === "item");
  const orgNameOf = (id: string) => (id === org ? orgName : id);

  const save = async () => {
    if (busy) return;
    if (!d.name.trim()) { setMissing(true); document.getElementById("ag-name")?.focus(); return; }
    if (start && !dirty) { toast("Nothing has changed."); return; }
    setBusy(true); setWhy(null);
    const base = agentsPath(org);
    const body = { ...(d.workspace !== (start?.workspace ?? "") ? { workspace: d.workspace } : {}), name: d.name.trim(), about: d.about.trim(), kind: d.kind, account: d.account, model: d.model.trim(), effort: d.effort, mode: d.mode, tools: d.tools, instructions: d.instructions,
      ...(messagesKnown ? { messages: d.messages ?? "" } : {}), ...(choices.suggests.length ? { suggests: d.suggests ?? "" } : {}) };
    // Given to one workspace, the answer says how many open tasks elsewhere go on with it.
    const done = start ? `Saved ${body.name}.` : `Added ${body.name} to ${orgName}.`;
    const { r, error } = await send<{ agent: Agent; said?: string }>(start ? `${base}/${start.id}` : base, body, [], (a) => [done, a.said].filter(Boolean).join(" "));
    setBusy(false); setWhy(error);
    if (r) { unsaved.delete(mine); await again(org); onSaved(r.agent.id); }
  };
  const itsWorkspace = start?.workspace ?? "";
  const project = projectOf(st, org, itsWorkspace);

  return (
    <div id="ag-form" className="flex flex-col gap-5">
      <PanelHead name={d.name || (start ? start.name : "New agent")} sub={start ? (d.about || "No line yet on what it is for") : `A new agent of ${orgName}`} onClose={close}
        ready={start ? readyOf(d, accounts) : null}>
        {start ? <>
          <Button type="button" variant="outline" className="ag-chat wb-press h-9 rounded-full" disabled={!start.ok}
            title={start.ok ? `A quick chat with ${start.name}, with no project` : `${start.name} can’t be used as it is`}
            onClick={() => { logAction("agent.chat", { id: start.id }); newTask(CHAT, undefined, start.id); }}>
            <MessageSquare />Chat
          </Button>
          <Button type="button" variant="outline" className="ag-task wb-press h-9 rounded-full" disabled={project === undefined}
            title={project === undefined ? noProject(org, orgName, itsWorkspace && workspaceName(orgRow, itsWorkspace)) : `A new task, started as ${start.name}`}
            onClick={() => newTask(project, undefined, start.id)}>
            <MessageSquarePlus />New task
          </Button>
        </> : null}
      </PanelHead>

      {start ? <AgentRecord org={org} who={{ agent: start.id }} kindName={(k) => kindName(k, kinds)} /> : null}
      {start ? <LearnedPart kind="note" org={org} agent={start.id} /> : null}
      {start ? <LearnedPart kind="skill" org={org} agent={start.id} /> : null}

      {/* The bar of buttons sticks to the bottom only while what it saves is on screen: it is in the form, and its record
          and notes and skills, which it does not save, are above. A field that takes focus is scrolled clear of the bar. */}
      <form className="flex flex-col gap-5 [&_button]:scroll-mb-28 [&_input]:scroll-mb-28 [&_textarea]:scroll-mb-28" aria-label={start ? `${start.name}` : "New agent"} onSubmit={(e) => { e.preventDefault(); void save(); }}>
      <Section id="ag-who" title="Who it is" icon={Bot} hint="What you call it and what it is for: how you pick it for a task, and how its turns are named in the record.">
        <Row label="Name" htmlFor="ag-name">
          <Input id="ag-name" value={d.name} maxLength={60} autoComplete="off" placeholder="e.g. Careful reviewer" aria-invalid={missing || undefined}
            onChange={(e) => { set("name", e.target.value); setMissing(false); }} />
          {missing ? <p role="alert" className="text-xs font-medium text-destructive">{NAME_FIRST}</p> : null}
        </Row>
        <Row label="What it is for" htmlFor="ag-about">
          <Input id="ag-about" value={d.about} maxLength={300} autoComplete="off" placeholder="One line: when to pick this agent" onChange={(e) => set("about", e.target.value)} />
        </Row>
        {canChoose(orgRow, d.workspace ?? "") ? (
          <Row label={WHO}><WhoCanUse name="ag-who-can" org={orgRow} value={d.workspace ?? ""} begun={start ? "" : begun} onChange={(v) => { set("workspace", v); setWhy(null); }} /></Row>
        ) : null}
        <Row label="Its file" help={start ? "A text editor changes the same file; a change made there is not in the record." : "Made when you add it, in the organization’s agents folder."}>
          <span id="ag-file" className="pt-2 font-mono text-xs break-all text-muted-foreground">{start?.file ?? `${orgName}: agents/${fileOf(d.name, taken)}`}</span>
        </Row>
      </Section>

      <Section id="ag-thinks" title="How it thinks" icon={Brain} hint="What it runs as (a login, key or model server of yours, and the program that uses it), and its model and thinking level.">
        <Row label="Runs as" help={runsHelp}>
          <div id="ag-runs" data-kind={d.kind} data-account={d.account}><Picker name="agent-runs-as" className="max-w-none" label="Runs as" options={runsOptions} value={runsAs} onChange={pickRunsAs} /></div>
        </Row>
        <Row label="Model" help={acct?.model ? `This account’s server is always asked for ${acct.model}, whatever is named here.` : models.length ? undefined : "The program has not said which models it offers yet; type one, or leave it to the program."}>
          {models.length
            ? <div id="ag-model"><Picker name="agent-model" className="max-w-none" label="Model" options={modelOptions} value={d.model} onChange={(v) => set("model", v)} /></div>
            : <Input id="ag-model-text" aria-label="Model" className="max-w-md" value={d.model} autoComplete="off" placeholder="The program’s default" onChange={(e) => set("model", e.target.value)} />}
          {modelGone ? <p id="ag-model-missing" className="mt-1.5 flex items-start gap-1.5 text-xs text-wb-s-amber"><AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
            {`${d.model} is not one of the models ${kindName(d.kind, kinds)} offers now, so its tasks may be refused. Pick another, or the program’s default.`}</p> : null}
        </Row>
        <Row label="Thinking">
          <div id="ag-effort"><Picker name="agent-effort" className="max-w-none" label="Thinking" options={effortOptions} value={d.effort} onChange={(v) => set("effort", v)} /></div>
        </Row>
      </Section>

      <Section id="ag-uses" title="What it can use" icon={Wrench} hint="The tools you added on the Tools page. A task started as this agent gets the ones on here, and no other; every call still asks first, as your rules say.">
        {toolsQ.isError ? <ErrorState name="agent-tools" title="Tools didn’t load" body={(toolsQ.error as Error).message} onRetry={() => void toolsQ.refetch()} />
          : !toolsQ.data ? <LoadingRows rows={2} label="Reading the tools" />
          : !tools.length && !d.tools.length ? (
            <div className="flex flex-wrap items-center gap-3 px-4 py-3 text-sm text-muted-foreground">
              <span className="flex-1">You have added no tools yet. Every agent already has Workroom’s own, such as reading and making Word and Excel files. Add one on Tools, then switch it on here.</span>
              <Button type="button" variant="outline" className="h-9 rounded-full" onClick={() => go("tools")}><Wrench />Open Tools</Button>
            </div>
          ) : (
            <ul className="divide-y">
              {[...tools, ...d.tools.filter((id) => !tools.some((t) => t.id === id)).map((id) => ({ id, missing: true }))].map((t: any) => (
                <li key={t.id} data-tool={t.id} data-every={t.every || undefined} className="flex min-w-0 items-center gap-3 px-4 py-2.5">
                  <span className="grid size-8 flex-none place-items-center rounded-lg bg-muted text-muted-foreground">{t.kind === "http" ? <Globe className="size-4" /> : <Terminal className="size-4" />}</span>
                  <label htmlFor={`ag-tool-${t.id}`} className="min-w-0 flex-1 cursor-pointer">
                    <span className="block truncate text-sm font-semibold">{t.name || t.id}</span>
                    <span className="block truncate text-xs text-muted-foreground">
                      {t.missing ? "Not in this machine’s settings: switch it off, or add it on Tools"
                        : t.every ? "For every agent, set on Tools"
                        : t.kind === "http" ? `Remote: adds ${t.place} to its tasks’ network` : `A program, run inside the sandbox: ${t.command}`}
                    </span>
                  </label>
                  <Switch id={`ag-tool-${t.id}`} aria-label={`Give it ${t.name || t.id}`} checked={t.every || d.tools.includes(t.id)} disabled={!!t.every}
                    onCheckedChange={(on: boolean) => set("tools", on ? [...d.tools, t.id] : d.tools.filter((x) => x !== t.id))} />
                </li>
              ))}
            </ul>
          )}
        <ul className="flex flex-col gap-2 px-4 py-3">
          <Fact icon={Shield}>{st?.agent?.sandbox ? `Runs in a ${st.agent.sandbox}, on a copy of the project.` : "Runs in the sandbox, on a copy of the project."}</Fact>
          {acct?.base_url ? <Fact icon={Globe}>Reaches its account’s model server, <span className="font-mono text-xs">{acct.base_url}</span>, and no other place.</Fact> : <>
            {service.length ? <Fact icon={Globe}>Its program talks to <span className="font-mono text-xs">{service.join(", ")}</span>, when your network list lets it.</Fact> : null}
            <Fact icon={Globe}>{toolPlaces.length ? <>Its tasks reach what your network list in Settings allows, and <span className="font-mono text-xs">{toolPlaces.join(", ")}</span> for its remote tools.</> : "Its tasks reach what your network list in Settings allows, and nothing more."}</Fact>
          </>}
        </ul>
      </Section>

      <Section id="ag-own" title="How it works on its own" icon={RotateCw} hint="How a task started as it begins, and what it is told every time. Your rules still decide what it may do; nothing here widens them.">
        <Row label="Starts by">
          <div id="ag-mode"><Picker name="agent-mode" className="max-w-none" label="Starts by" options={optionsOf(choices.modes, MODE_WORDS)} value={d.mode === choices.modes[0] ? "" : d.mode} onChange={(v) => set("mode", v)} /></div>
        </Row>
        {messagesKnown ? (
          <Row label="Messages" help={"With the agents of other items, as Settings allows every agent. Every message is in the record."}>
            <div id="ag-messages"><Picker name="agent-messages" className="max-w-none" label="Messages" options={optionsOf(choices.messages, MESSAGE_WORDS)} value={d.messages ?? ""} onChange={(v) => set("messages", v)} /></div>
          </Row>
        ) : null}
        {choices.suggests.length ? (
          <Row label="Suggests notes and skills" help="Short lessons and longer how-tos, listed above under Notes and Skills. Each suggestion waits for you in Needs you, and nothing changes unless you approve it.">
            <div id="ag-suggests"><Picker name="agent-suggests" className="max-w-none" label="Suggests notes and skills" options={optionsOf(choices.suggests, SUGGEST_WORDS, "self")} value={d.suggests ?? ""} onChange={(v) => set("suggests", v)} /></div>
          </Row>
        ) : null}
        <Row label="Standing instructions" htmlFor="ag-instructions" help="Given to it with every task it starts, after its organization’s notes and before the project’s own.">
          <MarkdownArea id="ag-instructions" rows={6} value={d.instructions} onChange={(e) => set("instructions", e.target.value)}
            placeholder="In your own words, e.g. Look for what a change breaks before what it adds." />
          {/* What it settles by itself, what it asks you about first, and what it never does: three headings in its own
              instructions, which it is told as they are. Offered once, while the instructions have none of them. */}
          {!RIGHTS_HEAD.test(d.instructions) ? (
            <Button id="ag-rights" type="button" variant="outline" size="sm" className="mt-2 h-8 rounded-full"
              title="Adds three headings to its instructions: Decides alone, Asks you about, Never. Fill in a line under each."
              onClick={() => set("instructions", `${d.instructions.trimEnd()}${d.instructions.trim() ? "\n\n" : ""}${RIGHTS}`)}>
              Add what it decides, asks you about and never does
            </Button>
          ) : null}
        </Row>
        <Row label="Limits" help="Budgets are yours, in this machine’s settings; Workroom checks them before each turn and never picks a cheaper model for you.">
          {budgetsQ.isError ? <p className="pt-2 text-sm text-muted-foreground">Budgets didn’t load: {(budgetsQ.error as Error).message}</p>
            : !budgetsQ.data ? <span role="status" aria-busy="true" className="mt-2 h-4 w-48 animate-pulse rounded bg-muted"><span className="sr-only">Reading the budgets…</span></span>
            : budgets.length ? (
              <ul className="flex flex-col gap-1 pt-2">
                {budgets.map((b) => <li key={b.id} data-budget={b.id} className="text-sm"><span className="wb-num font-semibold">{amount(b.measure, b.limit)} {PERIOD_WORDS[b.period]}</span> <span className="text-muted-foreground">for {lower1(scopeWords(b.scope, orgNameOf, b))}</span></li>)}
              </ul>
            ) : (
              <div className="flex flex-wrap items-center gap-2 pt-1 text-sm text-muted-foreground">
                <span>No budget counts its turns.</span>
                <Button type="button" variant="link" className="h-auto p-0" onClick={() => go("usage")}>Set one on Usage and budgets</Button>
              </div>
            )}
        </Row>
      </Section>

      <Refusal id="ag-why" text={why} />
      <div className="wb-float sticky bottom-0 z-10 -mx-1 flex flex-wrap items-center gap-2 rounded-2xl bg-card/95 p-3 backdrop-blur-md">
        {start ? <RemoveButton org={org} id={start.id} name={start.name} confirm={confirm} onGone={close} /> : null}
        <span className="flex-1 text-xs text-muted-foreground">{dirty ? (start ? "Not saved yet." : "Not added yet. It waits here while you look at other pages.") : justSaved ? "Saved." : ""}</span>
        {dirty && start ? <Button type="button" variant="ghost" className="h-9 rounded-full" onClick={() => setD(first)}>Undo changes</Button> : null}
        {!start ? <Button type="button" variant="ghost" className="h-9 rounded-full" onClick={close}>Cancel</Button> : null}
        <Button id="ag-save" type="submit" className="wb-glow wb-press h-9 rounded-full px-5">{busy ? "Saving…" : start ? "Save" : "Add agent"}</Button>
      </div>
      </form>
      {confirmDialog}
    </div>
  );
}

function PanelHead({ name, sub, onClose, ready, broken, children }: { name: string; sub: string; onClose: () => void; ready?: Ready | null; broken?: boolean; children?: ReactNode }) {
  return (
    <div className="flex min-w-0 flex-wrap items-start gap-3">
      {broken ? <span className="grid size-14 flex-none place-items-center rounded-full bg-destructive/10 text-destructive"><AlertTriangle className="size-6" /></span>
        : <AgentAvatar name={name} className="size-14 text-base" />}
      <div className="min-w-0 flex-1">
        <h2 id="ag-panel-title" className="line-clamp-2 font-display text-2xl font-bold tracking-tight break-words text-balance" title={name}>{name}</h2>
        <p className="line-clamp-2 text-sm text-muted-foreground">{sub}</p>
        {ready ? <ReadyChip r={ready} className="mt-1.5" /> : null}
      </div>
      <div className="flex flex-none items-center gap-2 max-[640px]:w-full max-[640px]:empty:hidden">
        {children}
        <Button type="button" variant="ghost" size="icon" className="ag-close rounded-full max-[640px]:hidden" aria-label="Close" onClick={onClose}><X /></Button>
      </div>
    </div>
  );
}

function RemoveButton({ org, id, name, confirm, onGone }: { org: string; id: string; name: string; confirm: ReturnType<typeof useConfirm>[1]; onGone: () => void }) {
  const remove = async () => {
    const yes = await confirm({ name: "agent-remove", danger: true, yes: "Remove it", no: "Keep it", title: `Remove ${name}?`,
      body: "Its file and its notes are deleted; the record keeps what they said. Tasks already started as it keep its name and instructions as they were, and its track record stays on this page." });
    if (!yes) return;
    const base = agentsPath(org);
    if (await act(() => api("POST", `${base}/${id}/remove`), `Removed ${name}.`)) { void again(org); onGone(); }
  };
  return <Button type="button" variant="ghost" className="ag-remove wb-press h-9 rounded-full text-destructive hover:text-destructive" onClick={() => void remove()}><Trash2 />Remove</Button>;
}

// ------------------------------------------------------------------ agent programs

function programState(p: any): Ready {
  if (!p.found) return { tone: "red", words: "Not installed", why: "Not found on this machine’s PATH." };
  const s = p.sign_in ?? {};
  if (s.known) return s.signed_in ? { tone: "green", words: "Signed in", why: s.method ?? "" } : { tone: "amber", words: "Not signed in", why: "" };
  if (p.sign_in_file_there === true) return { tone: "muted", words: "Sign-in file there", why: "The program cannot be asked; its sign-in file is there." };
  if (p.sign_in_file_there === false) return { tone: "amber", words: "Not signed in", why: "" };
  return { tone: "muted", words: "Sign-in not known", why: "" };
}

function Programs() {
  const q = useAgentPrograms({ staleTime: 60_000 });
  const programs: any[] = q.data?.agents ?? [];
  const [checking, setChecking] = useState(false);
  const again = async () => { setChecking(true); await checkAgain(); setChecking(false); };
  return (
    <section id="agent-programs" className="flex flex-col gap-3">
      <div className="flex flex-wrap items-end gap-3">
        <div className="min-w-0 flex-1 @max-[40rem]/main:basis-full">
          <h2 className="text-balance font-display text-xl font-bold tracking-tight">Agent programs on this machine</h2>
          <p className="max-w-prose text-sm text-muted-foreground">Each signs in to your own account, in a terminal, with its own command; Workroom never sees or keeps a sign-in.</p>
        </div>
        <Button id="ag-check" variant="outline" className="wb-press h-9 rounded-full" disabled={checking || q.isFetching} onClick={() => void again()}>
          <RotateCw className={cn((checking || q.isFetching) && "motion-safe:animate-spin")} />{checking || q.isFetching ? "Checking…" : "Check again"}
        </Button>
      </div>
      {q.isError ? <div className="rounded-2xl border bg-card"><ErrorState name="agent-programs" title="The programs didn’t answer" body={(q.error as Error).message} onRetry={() => void q.refetch()} /></div>
        : !q.data ? <div className="rounded-2xl border bg-card"><LoadingRows rows={3} label="Asking each program for its version and sign-in" /></div>
        : (
          <div className="grid gap-3 grid-cols-[repeat(auto-fill,minmax(min(100%,20rem),1fr))]">
            {programs.map((p) => {
              const s = programState(p);
              const signIn = p.found && s.tone === "amber" && p.sign_in_command;
              return (
                <div key={p.kind} data-program={p.kind} className="flex min-w-0 flex-col gap-2 rounded-2xl border bg-card p-4">
                  <div className="flex min-w-0 items-center gap-2">
                    <Terminal className="size-4 flex-none text-muted-foreground" aria-hidden />
                    <span className="min-w-0 flex-1 truncate font-semibold">{p.name}</span>
                    <ReadyChip r={s} />
                  </div>
                  {p.found && !p.version && p.version_error
                    ? <p className="ag-start-error text-xs text-destructive">{p.version_error}</p>
                    : <p className="truncate font-mono text-xs text-muted-foreground" title={p.version ?? ""}>{p.found ? (p.version ?? "") : "Not found on this machine’s PATH"}</p>}
                  {p.found && p.version_output ? (
                    <details className="ag-start-output text-xs text-muted-foreground">
                      <summary className="cursor-pointer select-none">What it printed</summary>
                      <pre className="mt-1 max-h-40 overflow-auto whitespace-pre-wrap break-words rounded-md bg-muted p-2 font-mono text-[11px]">{p.version_output}</pre>
                    </details>
                  ) : null}
                  {!p.found ? (p.install ?? []).filter((x: string) => /^(curl|npm|or:)/.test(x)).slice(0, 1).map((x: string) => <CopyText key={x} className="py-0.5" text={x.replace(/^or: /, "")} />) : null}
                  {!p.found && !(p.install ?? []).some((x: string) => /^(curl|npm|or:)/.test(x)) && p.docs ? <a className="text-xs text-primary underline-offset-4 hover:underline" href={p.docs} target="_blank" rel="noreferrer">How to install it</a> : null}
                  {signIn ? <><p className="text-xs text-muted-foreground">Sign in: run this in a terminal on this machine, then check again.</p><CopyText className="py-0.5" text={p.sign_in_command} /></> : null}
                </div>
              );
            })}
          </div>
        )}
    </section>
  );
}

// ------------------------------------------------------------------ the page

export default function AgentsPage() {
  // The agent open in the panel is the address's (#agents/ORG/ID), so a link opens it and a reload keeps it. A new
  // one, not yet a file, has no address of its own.
  const { org, orgs, rest, query, placeHere } = useOrgPlace("agents");
  const orgRow = orgs.find((o) => o.id === org);
  const orgName = orgRow?.name ?? (org === "default" ? "Default" : org);
  const q = useOrgAgents(org, { refetchOnMount: "always" });
  useReadAnew(["org-agents", org]);
  const accounts: any[] | undefined = useAccounts({ staleTime: 10_000 }).data?.accounts;
  const st = useAppState();
  const isMobile = useIsMobile();
  const [ask, setAsk] = useState<PauseAsk | null>(null);
  // While an agent is paused its card says how many turns still run and how much waits, as it is now.
  const anyPaused = !!q.data?.paused_gone?.length || !!q.data?.agents.some((a) => a.pause);
  useLiveReread([["org-agents", org]], (e) => e.kind === "state" || !!e.task_id, { ms: 1000, mode: "throttle" }, anyPaused);
  // What the panel shows: an agent by its id, a new one ("" ), or nothing (null).
  const [making, setMaking] = useState(false);
  const open = making ? "" : rest[0] ?? null;
  // Also called when an answer comes back (an agent saved, one removed): not once the person is elsewhere.
  // The workspace looked at stays in the address while one is open. A new agent starts as that workspace's.
  const look = useLookedAt(), workspace = look.word;
  const looked = workspace === NO_WORKSPACE ? "" : workspace;
  const setOpen = (id: string | null) => { setMaking(id === ""); placeHere(org, id ? place("agents", [org, id], { workspace }) : place("agents", [], { workspace })); };
  const [n, setN] = useState(0);
  const agents: Agent[] = q.data?.agents ?? [];
  const { shown: listed, left } = listedFor(look, agents);
  // The messages choice shows only where Workroom's agents carry the key.
  const messagesKnown = agents.some((a) => a.ok && "messages" in a);
  const kinds: any[] = q.data?.kinds ?? [];
  const choices: Choices = { modes: q.data?.modes ?? [], messages: q.data?.messages ?? [], suggests: q.data?.suggests ?? [], efforts: q.data?.efforts ?? [] };
  const shown = open === null ? null : open === "" ? null : agents.find((a) => a.id === open) ?? null;
  // Or the record of work no agent of the list did: a login's, a removed agent's, or that of older turns
  // (#agents/ORG?login=ID, ?agent=ID&life=N, ?unknown=1).
  const records = useTrackRecords(org).data;
  const work: Who | null = open !== null ? null : query.login ? { login: query.login }
    : query.agent ? { agent: query.agent, ...(query.life ? { life: query.life } : {}) } : query.unknown ? { unknown: "1" } : null;
  const toTop = useRef(true);
  const showWork = (who: Who) => { logAction("agent.work", who); toTop.current = true; setMaking(false); placeHere(org, place("agents", [org], { ...who, workspace })); };
  const panelOpen = work !== null || (open !== null && (open === "" || !!shown));
  const [savedAs, setSavedAs] = useState("");
  const show = (id: string | null) => { logAction("agent.open", { id }); toTop.current = true; setOpen(id); setN((x) => x + 1); setSavedAs(""); };
  // The panel starts again from the file as it is now, and says that it was saved until an agent is opened again.
  const saved = (id: string) => { toTop.current = false; setOpen(id); setN((x) => x + 1); setSavedAs(placeOf(org, id)); };
  const workName = !work ? "" : "unknown" in work ? "Agent not known"
    : "login" in work ? records?.logins.find((l) => l.login === work.login)?.name ?? work.login
      : records?.agents.find((a) => a.agent === work.agent && String(a.life) === work.life)?.name ?? work.agent;
  // A new agent's draft is of the organization it was opened in: another one picked in the side column closes it.
  // One left half written in it is open again, unless the address names another agent or a record.
  useEffect(() => setMaking(!rest[0] && !work && unsaved.has(placeOf(org, ""))), [org]); // eslint-disable-line react-hooks/exhaustive-deps
  // What was opened from a card far down the lists begins above or below what is on screen: bring its top there, once,
  // when the person opens it (or its address does). An agent saved is open already, and the person is where they saved.
  const opened = work ? JSON.stringify(work) : panelOpen ? `${open}/${n}` : "";
  useEffect(() => {
    const el = opened && !isMobile ? document.getElementById("ag-panel") : null;
    if (!el || !toTop.current) return;
    toTop.current = false;
    const top = el.getBoundingClientRect().top;
    if (top < 0 || top > window.innerHeight - 200) el.scrollIntoView({ block: "start" });
  }, [opened, isMobile]);

  const panel = work ? (
    <div key={JSON.stringify(work)} className="flex flex-col gap-5">
      <PanelHead name={workName} onClose={() => setOpen(null)}
        sub={"unknown" in work ? "Older turns of tasks that several agents may have worked on: nothing stored says which one." : "login" in work ? "Tasks started without picking an agent, run as this login" : "This agent is no longer here. Its numbers stay, apart from any newer agent of the same name."} />
      <AgentRecord org={org} who={work} kindName={(k) => kindName(k, kinds)} />
    </div>
  ) : panelOpen ? (
    // Keyed by the organization too: two organizations can each have an agent of the same id, and the panel's draft
    // of one must never be saved into the other.
    <AgentPanel key={`${org}/${open}-${n}`} org={org} orgName={orgName} orgRow={orgRow} begun={looked} start={shown} kinds={kinds} choices={choices} messagesKnown={shown ? shown.ok && "messages" in shown : messagesKnown} justSaved={!!open && savedAs === placeOf(org, open)} onClose={() => setOpen(null)} onSaved={saved} />
  ) : null;

  return (
    <Page title="Agents"
      purpose={<>The agents of <span className="font-semibold text-foreground">{orgName}</span>. Each one is a program with its account, model, tools and standing instructions chosen once, and a name. Your rules still decide what any of them may do.</>}
      actions={<Button id="ag-new" className="wb-glow wb-press h-9 rounded-full px-4" onClick={() => show("")}><Plus />New agent</Button>}>
      <OtherOrgs id="ag-elsewhere" org={org} orgs={orgs} count={(o) => o.agents.length} />
      <LookAtWorkspace id="ag-left-out" look={look} left={left} one="agent" />
      <div className={cn("grid items-start gap-5", panelOpen && !isMobile && "@min-[48rem]/main:grid-cols-[minmax(17rem,22rem)_minmax(0,1fr)] @min-[48rem]/main:grid-rows-[auto_1fr]")}>
        <div id="named-agents" className="flex min-w-0 flex-col gap-3">
          {q.isError ? <div className="rounded-2xl border bg-card"><ErrorState name="agents" title="The agents didn’t load" body={(q.error as Error).message} onRetry={() => void q.refetch()} /></div>
            : !q.data ? <div className="rounded-2xl border bg-card"><LoadingRows rows={3} label="Reading the agents" /></div>
            : !listed.length ? (
              <div className="rounded-2xl border bg-card">
                <EmptyState icon={<Bot className="size-5" />} title={looked ? `No agents for ${workspaceName(orgRow, looked)} yet` : left ? "No agents for the whole organization yet" : `No agents in ${orgName} yet`}
                  body="Make one for each way you like work done: a careful reviewer, a quick fixer, a writer that plans first. Each is a file you can also edit by hand."
                  action={<Button className="wb-press h-9 rounded-full" onClick={() => show("")}><Plus />New agent</Button>} />
              </div>
            ) : (
              <div className={cn("grid gap-3", !(panelOpen && !isMobile) && "grid-cols-[repeat(auto-fill,minmax(min(100%,20rem),1fr))]")}>
                {listed.map((a, i) => {
                  const project = projectOf(st, org, a.workspace);
                  const canStart = project === undefined ? noProject(org, orgName, a.workspace && workspaceName(orgRow, a.workspace)) : null;
                  return <AgentCard key={a.id} org={org} orgRow={orgRow} onPause={setAsk} a={a} record={records?.agents.find((r) => r.current && r.agent === a.id)} kinds={kinds} accounts={accounts} selected={open === a.id} canStart={canStart} project={project} delay={Math.min(i, 8) * 30} onOpen={() => show(a.id)} />;
                })}
              </div>
            )}
          <PausedGone org={org} gone={q.data?.paused_gone ?? []} onAgain={setAsk} />
        </div>
        {/* In one column what is open comes right after the agents; beside them, it is as tall as both lists. */}
        {panel && !isMobile ? <div id="ag-panel" className="wb-enter min-w-0 scroll-mt-4 rounded-2xl border bg-card p-5 wb-lift @min-[48rem]/main:col-start-2 @min-[48rem]/main:row-span-2 @min-[48rem]/main:row-start-1">{panel}</div> : null}
        <div className="flex min-w-0 flex-col gap-3 empty:hidden">
          <OtherWork org={org} open={work} onOpen={showWork} alone={!(panelOpen && !isMobile)} />
        </div>
      </div>
      {isMobile ? (
        <Sheet open={panelOpen} onOpenChange={(o: boolean) => { if (!o) { if (!work) unsaved.delete(placeOf(org, open ?? "")); setOpen(null); } }}>
          <SheetContent side="right" className="kit w-full overflow-y-auto p-4 pt-12 data-[side=right]:w-full data-[side=right]:sm:max-w-none">
            <SheetTitle className="sr-only">{work ? workName : shown?.name ?? "New agent"}</SheetTitle>
            <SheetDescription className="sr-only">{work ? "How the work went." : "How it has done, who it is, how it thinks, what it can use, and how it works on its own."}</SheetDescription>
            <div id="ag-panel">{panel}</div>
          </SheetContent>
        </Sheet>
      ) : null}
      <Programs />
      <PauseBox ask={ask} onClose={() => setAsk(null)} />
    </Page>
  );
}
