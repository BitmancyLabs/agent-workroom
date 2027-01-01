// Agents, each framed as a person of the organization open in the side column: who it is, how it thinks, what it can
// use, and how it works on its own. An agent is a Markdown file with a short header in the organization's `agents/`
// folder; this page and a text editor change the same file. Below them, the agent programs of this machine with their
// sign-in, which stays each program's own: the page shows the command to run in a terminal on this machine.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useRef, useState } from "react";
import { AlertTriangle, Bot, MessageSquarePlus, Plus, RotateCw, Terminal } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Sheet, SheetContent, SheetDescription, SheetTitle } from "@/components/ui/sheet";
import { AgentAvatar } from "@/components/workbench/agent-avatar";
import { NO_WORKSPACE, useLookedAt } from "../lib/here";
import { EmptyState } from "@/components/workbench/empty-state";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import { logAction } from "@/components/workbench/log";
import { useIsMobile } from "@/hooks/use-mobile";
import { cn } from "@/lib/utils";
import { ForWorkspace, listedFor, LookAtWorkspace, workspaceName } from "@/components/app/who-can-use";
import { CopyText } from "@/components/app/copy";
import { useAppState } from "../lib/appState";
import { useOrgPlace, type Org } from "../lib/org";
import { OtherOrgs } from "./OtherOrgs";
import { checkAgain, useAccounts, useAgentPrograms, useOrgAgents, type NamedAgent } from "../lib/queries";
import { place } from "../lib/route";
import { newTask } from "../lib/newTask";
import { shortLine, useTrackRecords, type Short, type Who } from "../lib/trackRecord";
import { useLiveReread, useReadAnew } from "../lib/soon";
import { PauseBox, PauseButton, PausedGone, PausedStrip, type PauseAsk } from "./AgentPause";
import { AgentRecord, OtherWork } from "./AgentRecord";
import { Page } from "./Page";
import { AgentPanel, noProject, PanelHead, projectOf, ReadyChip, type Choices } from "./AgentPanel";
import { accountOf, kindName, readyOf, type Ready } from "../lib/agentRuns";
import { placeOf, unsaved } from "../lib/agentDraft";

type Agent = NamedAgent;

// ------------------------------------------------------------------ the list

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
