// The panel of one named agent: who it is, how it thinks, what it can use, and how it works on its own -- the form that
// saves an agent's file, what is kept of what the person changed while the panel is away, and the mending of an agent
// whose file can't be used. The rules of what stands in the form and what may be picked are in lib/agentDraft.ts and
// lib/agentRuns.ts; the page's cards take ReadyChip, projectOf and noProject from here.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
  AlertTriangle, Bot, Brain, Check, CircleDashed, Globe, MessageSquare, MessageSquarePlus, RotateCw, Shield, Terminal, Trash2, Wrench, X,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { MarkdownArea } from "@/components/app/markdown-area";
import { AgentAvatar } from "@/components/workbench/agent-avatar";
import { amount, PERIOD_WORDS, scopeWords } from "@/lib/figures";
import { loginOf, loginOptions, preferredLogin, usableIn, type Account } from "@/lib/accounts";
import { NAME_FIRST, Refusal } from "@/components/app/form";
import { canChoose, WHO, WhoCanUse, workspaceName } from "@/components/app/who-can-use";
import { Pill } from "@/components/app/pill";
import { Picker, type PickOption } from "@/components/workbench/picker";
import { useConfirm } from "@/components/workbench/confirm";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import { logAction } from "@/components/workbench/log";
import { idFrom, lower1 } from "../lib/words";
import { cn } from "../lib/utils";
import { projectsIn } from "../lib/here";
import { useAppState } from "../lib/appState";
import { act, api, send } from "../lib/api";
import { useNav } from "../lib/route";
import { toast } from "../lib/toast";
import { CHAT, newTask } from "../lib/newTask";
import { queryClient } from "../lib/query";
import { againAgents, agentsPath, useAccounts, useAgentPrograms, useBudgets, useOrgAgents, useTools, type Budget, type NamedAgent } from "../lib/queries";
import { accountOf, kindName, modelGone, modelOptionsOf, effortOptionsOf, pickOf, readyOf, runsHelpOf, runsOptionsOf, type Kind, type Ready } from "../lib/agentRuns";
import { choseBefore, draftOf, firstOf, keptOf, onAccounts, onDefault, opened, placeOf, putOn, RIGHTS, RIGHTS_HEAD, same, saveBody, unsaved, type Draft } from "../lib/agentDraft";
import { LearnedPart } from "./AgentNotes";
import { AgentRecord } from "./AgentRecord";
import type { Org } from "../lib/org";

type Agent = NamedAgent;

// ------------------------------------------------------------------ what the page reads

// Everything that shows an agent is read again; the page waits for its own list before it shows the saved agent.
const again = (org: string) => {
  const mine = againAgents(org);
  void queryClient.invalidateQueries({ queryKey: ["orgs"] });
  void queryClient.invalidateQueries({ queryKey: ["mcp"] });
  void queryClient.invalidateQueries({ queryKey: ["track-record", org] });
  return mine;
};

export function ReadyChip({ r, className }: { r: Ready | null; className?: string }) {
  if (!r) return <span role="status" aria-busy="true" className={cn("h-5 w-16 animate-pulse rounded-full bg-muted", className)}><span className="sr-only">Asking whether it is signed in…</span></span>;
  return <Pill tone={r.tone} title={r.why} className={cn("ag-ready", className)} icon={r.tone === "green" ? Check : r.tone === "muted" ? CircleDashed : AlertTriangle}>{r.words}</Pill>;
}

// A task started as an agent goes in a project of the agent's organization, and of its workspace where it is for one: the
// first one, as the list has them.
export function projectOf(st: any, org: string, workspace = ""): number | undefined {
  return projectsIn(st, org).find((p) => !workspace || p.workspace === workspace)?.id;
}
export const noProject = (org: string, orgName: string, its = "") => its ? `Put a project in ${its} first` : org === "default" ? "Add a project first" : `Put a project in ${orgName} first`;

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
export type Choices = { modes: string[]; messages: string[]; suggests: string[]; efforts: string[] };

// ------------------------------------------------------------------ the form's parts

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

// ------------------------------------------------------------------ the panel

export function AgentPanel({ org, orgName, orgRow, begun, start, kinds, choices, messagesKnown, justSaved, onClose, onSaved }: {
  // `begun`: the workspace the person looks at alone, which a new agent starts as the one of; "" for none.
  org: string; orgName: string; orgRow: Org | undefined; begun: string; start: Agent | null; kinds: Kind[]; choices: Choices; messagesKnown: boolean; justSaved: boolean; onClose: () => void; onSaved: (id: string) => void;
}) {
  const st = useAppState();
  const programs: any[] = useAgentPrograms({ staleTime: 60_000 }).data?.agents ?? [];
  const accountsQ = useAccounts({ staleTime: 10_000 });
  // Those this organization may use, and the one the agent runs as, whatever may be said of it now.
  const accounts: Account[] | undefined = useMemo(() => accountsQ.data?.accounts.filter((a) => usableIn(a, org) || a.id === start?.account), [accountsQ.data, org, start]);
  const toolsQ = useTools({ staleTime: 10_000 });
  const budgetsQ = useBudgets({ staleTime: 10_000 });
  const taken = (useOrgAgents(org).data?.agents ?? []).map((a) => a.id);
  const defaultKind: string | undefined = programs.find((p) => p.default)?.kind;
  // A new agent runs as the person's default login, else the first signed-in one (preferredLogin), until the person
  // picks another. (The account "" of a kind is its default login.) Where that is the default login of agent.kind,
  // this machine's default program below says the same, and answers sooner.
  const preferred = accounts ? preferredLogin(accounts) : undefined;
  const newWork = preferred && !preferred.always_offered ? preferred : undefined;
  const first: Draft = firstOf(start, { begun, defaultKind, newWork });
  const mine = placeOf(org, start?.id ?? "");
  const [d, setD] = useState<Draft>(() => opened(first, unsaved.get(mine)));
  // A new agent opened before the accounts have answered starts on this machine's default program. Once they answer it
  // takes the login above, unless the person has already chosen how it thinks.
  const [chose, setChose] = useState(() => choseBefore(unsaved.get(mine)));
  useEffect(() => {
    if (start || chose) return;
    if (newWork) { setD((x) => onAccounts(x, newWork)); return; }
    if (!defaultKind) return;
    setD((x) => onDefault(x, defaultKind));
  }, [start, chose, defaultKind, newWork?.id]); // eslint-disable-line react-hooks/exhaustive-deps
  const [busy, setBusy] = useState(false);
  const [missing, setMissing] = useState(false);
  const [why, setWhy] = useState<string | null>(null);
  const [confirmDialog, confirm] = useConfirm();
  const set = <K extends keyof Draft>(k: K, v: Draft[K]) => setD((x) => ({ ...x, [k]: v }));
  const dirty = !same(d, first);
  // The file as the draft last stood on it. When the file changes meanwhile (saved here, or in a text editor), the
  // person's own changes are put on the new one.
  const stoodOn = useRef(first);
  const file = JSON.stringify(first);
  useEffect(() => {
    if (start && file !== JSON.stringify(stoodOn.current)) return;
    const mineOnly = keptOf(first, d, { isNew: !start, chose });
    if (Object.keys(mineOnly).length) unsaved.set(mine, mineOnly); else unsaved.delete(mine);
  }, [mine, d, file, chose]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    const was = stoodOn.current;
    if (!start || file === JSON.stringify(was)) return;
    stoodOn.current = first;
    setD((x) => putOn(first, was, x));
  }, [file]); // eslint-disable-line react-hooks/exhaustive-deps
  const close = () => { unsaved.delete(mine); onClose(); };

  if (start && !start.ok) {
    return <BrokenAgentPanel org={org} start={start} kinds={kinds} accounts={accounts} onClose={close} onSaved={onSaved} />;
  }

  const prog = programs.find((p) => p.kind === d.kind);
  const acct = accounts ? accountOf(d, accounts) : undefined;
  const runsHelp = runsHelpOf(d, accounts, prog, kinds, accountsQ.isError ? (accountsQ.error as Error).message : null);
  const budgets = (budgetsQ.data?.budgets ?? []).filter((b) => b.scope === `account:${d.account || d.kind}` || b.scope === `org:${org}` || b.scope === "item");

  const pickRunsAs = (v: string) => {
    const put = pickOf(v, d, accounts);
    if (!put) return;
    setChose(true);
    setD((x) => ({ ...x, ...put }));
  };

  const save = async () => {
    if (busy) return;
    if (!d.name.trim()) { setMissing(true); document.getElementById("ag-name")?.focus(); return; }
    if (start && !dirty) { toast("Nothing has changed."); return; }
    setBusy(true); setWhy(null);
    const base = agentsPath(org);
    const body = saveBody(d, { start, messagesKnown, suggests: choices.suggests });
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
      <WhoSection d={d} set={set} missing={missing} setMissing={setMissing} orgName={orgName} orgRow={orgRow} begun={begun} start={start} taken={taken} whyGone={() => setWhy(null)} />
      <ThinksSection d={d} set={set} onRunsAs={pickRunsAs} prog={prog} accounts={accounts} kinds={kinds} choices={choices} runsHelp={runsHelp} />
      <UsesSection d={d} set={set} prog={prog} acct={acct} sandbox={st?.agent?.sandbox} toolsQ={toolsQ} />
      <OwnSection d={d} set={set} choices={choices} messagesKnown={messagesKnown} budgetsQ={budgetsQ} budgets={budgets} org={org} orgName={orgName} />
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

// The panel of an agent whose file can't be used: what is wrong with it, the login it runs as when that login is gone
// (picked and saved here), and its record, notes and skills.
function BrokenAgentPanel({ org, start, kinds, accounts, onClose, onSaved }: {
  org: string; start: Agent; kinds: Kind[]; accounts: Account[] | undefined; onClose: () => void; onSaved: (id: string) => void;
}) {
  const [busy, setBusy] = useState(false);
  // The login a broken agent whose login is gone is moved to: one on the same model server first, else new work's.
  const [fixTo, setFixTo] = useState("");
  const [confirmDialog, confirm] = useConfirm();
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
      <PanelHead name={start.name || start.id} sub="This agent’s file can’t be used" onClose={onClose} broken />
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
        <RemoveButton org={org} id={start.id} name={start.id} confirm={confirm} onGone={onClose} />
      </div>
      {confirmDialog}
    </div>
  );
}

// ------------------------------------------------------------------ the four sections

function WhoSection({ d, set, missing, setMissing, orgName, orgRow, begun, start, taken, whyGone }: {
  d: Draft; set: <K extends keyof Draft>(k: K, v: Draft[K]) => void; missing: boolean; setMissing: (v: boolean) => void;
  orgName: string; orgRow: Org | undefined; begun: string; start: Agent | null; taken: string[]; whyGone: () => void;
}) {
  return (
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
        <Row label={WHO}><WhoCanUse name="ag-who-can" org={orgRow} value={d.workspace ?? ""} begun={start ? "" : begun} onChange={(v) => { set("workspace", v); whyGone(); }} /></Row>
      ) : null}
      <Row label="Its file" help={start ? "A text editor changes the same file; a change made there is not in the record." : "Made when you add it, in the organization’s agents folder."}>
        <span id="ag-file" className="pt-2 font-mono text-xs break-all text-muted-foreground">{start?.file ?? `${orgName}: agents/${fileOf(d.name, taken)}`}</span>
      </Row>
    </Section>
  );
}

function ThinksSection({ d, set, onRunsAs, prog, accounts, kinds, choices, runsHelp }: {
  d: Draft; set: <K extends keyof Draft>(k: K, v: Draft[K]) => void; onRunsAs: (v: string) => void;
  prog: any; accounts: Account[] | undefined; kinds: Kind[]; choices: Choices; runsHelp: string;
}) {
  // What it runs as is one choice: a login of this machine, which brings its program. An account is found by its own
  // name, whatever program it is of, and a program is never picked without a login to run with.
  const runsAs = d.account || d.kind;
  const runsOptions = runsOptionsOf(d, accounts, kinds);
  const acct = accounts ? accountOf(d, accounts) : undefined;
  const models: { value: string; name: string }[] = prog?.models ?? [];
  const modelOptions = modelOptionsOf(d.model, prog);
  // A saved model the program no longer offers: kept as a choice, and said in amber, as a missing model is elsewhere.
  const gone = modelGone(d.model, acct, prog);
  const effortOptions = effortOptionsOf(d.effort, prog, choices.efforts);
  return (
    <Section id="ag-thinks" title="How it thinks" icon={Brain} hint="What it runs as (a login, key or model server of yours, and the program that uses it), and its model and thinking level.">
      <Row label="Runs as" help={runsHelp}>
        <div id="ag-runs" data-kind={d.kind} data-account={d.account}><Picker name="agent-runs-as" className="max-w-none" label="Runs as" options={runsOptions} value={runsAs} onChange={onRunsAs} /></div>
      </Row>
      <Row label="Model" help={acct?.model ? `This account’s server is always asked for ${acct.model}, whatever is named here.` : models.length ? undefined : "The program has not said which models it offers yet; type one, or leave it to the program."}>
        {models.length
          ? <div id="ag-model"><Picker name="agent-model" className="max-w-none" label="Model" options={modelOptions} value={d.model} onChange={(v) => set("model", v)} /></div>
          : <Input id="ag-model-text" aria-label="Model" className="max-w-md" value={d.model} autoComplete="off" placeholder="The program’s default" onChange={(e) => set("model", e.target.value)} />}
        {gone ? <p id="ag-model-missing" className="mt-1.5 flex items-start gap-1.5 text-xs text-wb-s-amber"><AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
          {`${d.model} is not one of the models ${kindName(d.kind, kinds)} offers now, so its tasks may be refused. Pick another, or the program’s default.`}</p> : null}
      </Row>
      <Row label="Thinking">
        <div id="ag-effort"><Picker name="agent-effort" className="max-w-none" label="Thinking" options={effortOptions} value={d.effort} onChange={(v) => set("effort", v)} /></div>
      </Row>
    </Section>
  );
}

function UsesSection({ d, set, prog, acct, sandbox, toolsQ }: {
  d: Draft; set: <K extends keyof Draft>(k: K, v: Draft[K]) => void; prog: any; acct: Account | undefined; sandbox: string | null | undefined; toolsQ: ReturnType<typeof useTools>;
}) {
  const { go } = useNav();
  const tools: any[] = toolsQ.data?.tools ?? [];
  const toolPlaces: string[] = tools.filter((t) => (t.every || d.tools.includes(t.id)) && t.place).map((t) => String(t.place).replace(/:443$/, ""));
  const service: string[] = (prog?.network ?? []).map((x: string) => x.replace(/:443$/, ""));
  return (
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
        <Fact icon={Shield}>{sandbox ? `Runs in a ${sandbox}, on a copy of the project.` : "Runs in the sandbox, on a copy of the project."}</Fact>
        {acct?.base_url ? <Fact icon={Globe}>Reaches its account’s model server, <span className="font-mono text-xs">{acct.base_url}</span>, and no other place.</Fact> : <>
          {service.length ? <Fact icon={Globe}>Its program talks to <span className="font-mono text-xs">{service.join(", ")}</span>, when your network list lets it.</Fact> : null}
          <Fact icon={Globe}>{toolPlaces.length ? <>Its tasks reach what your network list in Settings allows, and <span className="font-mono text-xs">{toolPlaces.join(", ")}</span> for its remote tools.</> : "Its tasks reach what your network list in Settings allows, and nothing more."}</Fact>
        </>}
      </ul>
    </Section>
  );
}

function OwnSection({ d, set, choices, messagesKnown, budgetsQ, budgets, org, orgName }: {
  d: Draft; set: <K extends keyof Draft>(k: K, v: Draft[K]) => void; choices: Choices; messagesKnown: boolean; budgetsQ: ReturnType<typeof useBudgets>; budgets: Budget[]; org: string; orgName: string;
}) {
  const { go } = useNav();
  const orgNameOf = (id: string) => (id === org ? orgName : id);
  return (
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
  );
}

// ------------------------------------------------------------------ the head and the remove

export function PanelHead({ name, sub, onClose, ready, broken, children }: { name: string; sub: string; onClose: () => void; ready?: Ready | null; broken?: boolean; children?: ReactNode }) {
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
