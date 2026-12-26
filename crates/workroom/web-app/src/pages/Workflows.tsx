import { useEffect, useMemo, useRef, useState } from "react";
import { useQuery, type UseQueryResult } from "@tanstack/react-query";
import { ArrowLeft, Copy, FolderGit2, MoreHorizontal, Plus, Save, Settings2, Trash2, Undo2, Workflow as WorkflowIcon } from "lucide-react";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { Sheet, SheetContent, SheetTitle } from "@/components/ui/sheet";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Textarea } from "@/components/ui/textarea";
import { useConfirm } from "@/components/workbench/confirm";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import { Picker, type PickOption } from "@/components/workbench/picker";
import { useNarrowPlace } from "@/hooks/use-narrow";
import { cn } from "@/lib/utils";
import { api, send } from "../lib/api";
import { Field, FormDialog, NAME_FIRST, Refusal, TextInput } from "@/components/app/form";
import { useAppState } from "../lib/appState";
import { NO_WORKSPACE, projectsIn, usableWorkspaces, useLookedAt, type LookedAt } from "../lib/here";
import { canChoose, ForWorkspace, listedFor, LookAtWorkspace, WHO, WhoCanUse, workspaceName } from "@/components/app/who-can-use";
import { useOrgPlace, type Org } from "../lib/org";
import { OtherOrgs } from "./OtherOrgs";
import { queryClient } from "../lib/query";
import { againAgents, useAccounts, useOrgAgents } from "../lib/queries";
import { preferredLogin, readiness, signedIn, type Account } from "../lib/accounts";
import { lower1 } from "../lib/words";
import { place, useNav, useRoute } from "../lib/route";
import { toast } from "../lib/toast";
import {
  againWorkflows, getsWords, WORKFLOW_KEYS, useWorkflowExamples, saidLine, useProjectsFor, useProjectWorkflows, useWorkflow, useWorkflows, useWorkflowsLive,
  workflowPlace, type Checked, type Listed, type ProjectWorkflow, type WorkflowTab, type WorkflowView,
} from "../lib/workflows";
import {
  apply, blankText, checkPrefill, copyText, DEFAULT_ID, edgesOf, edit, FlowForm, FOLLOWS, freeWord, idleSteps, newId, renamable, runsCheck, STARTS, wordsGone, workflowId,
  type Model, type Op, type Step,
} from "../lib/workflowText";
import { Page } from "./Page";
import { Fetched } from "@/components/app/fetched";
import { later } from "@/lib/later";
import { ErrorBoundary } from "@/components/workbench/error-boundary";
import { GAP_X, GAP_Y, placeMissing, type Positions } from "./workflows/layout";
import { StepPanel, WorkflowPanel } from "./workflows/StepPanel";

// The graph (React Flow, most of its weight) is a file of its own, ui-graph.js, fetched the first time a Graph tab is shown.
const graph = later("ui-graph.js", () => import("./workflows/Graph"));

const enc = encodeURIComponent;
const modelOf = ({ name, about, workspace, start, stop_new_when_waiting, steps }: Model): Model => ({ name, about, workspace, start, stop_new_when_waiting, steps });
type Project = { id: number; name: string; workspace?: string };

function useOrgProjects(org: string): Project[] {
  const st = useAppState();
  return useMemo(() => projectsIn(st, org).map((p: Project) => ({ id: p.id, name: p.name, workspace: p.workspace })), [st, org]);
}

// Which workflow is open, at which step and in which tab, is said by the address (#workflows/ORG/ID?step=S&view=text),
// so a link opens it there and a reload keeps it. Each pick here is written over the address before it.
export default function WorkflowsPage() {
  const { org, orgs, rest, query, placeHere } = useOrgPlace("workflows");
  const o = orgs.find((x) => x.id === org);
  // The workspace looked at stays in the address while one is open. A new workflow starts as that workspace's.
  const look = useLookedAt(), workspace = look.word;
  const looked = workspace === NO_WORKSPACE ? "" : workspace;
  const open = rest[0] ?? null;
  const [making, setMaking] = useState<{ from: string } | null>(null);
  useWorkflowsLive(["workflows", "workflow", "workflow-items", "project-workflows", "prompts", "prompt"]);
  // Also called when an answer comes back (a workflow made, one removed): not once the person is elsewhere.
  const openOne = (id: string | null) => placeHere(org, id ? workflowPlace(org, id, { workspace }) : place("workflows", [], { workspace }));
  return (
    <>
      {open
        ? <Editor key={`${org}/${open}`} org={org} orgRow={o} id={open} onBack={() => openOne(null)} onCopy={(from) => setMaking({ from })} />
        : <List org={org} orgName={o?.name ?? org} orgs={orgs} look={look} asked={query.use ? { id: query.use, project: query.project ?? "" } : null} onAsked={() => openOne(null)} onOpen={openOne} onNew={(from) => setMaking({ from })} />}
      <NewWorkflow org={org} orgRow={o} looked={looked} from={making?.from ?? null} open={making !== null} onClose={() => setMaking(null)} onMade={(id) => { setMaking(null); openOne(id); }} />
    </>
  );
}

// ---------------------------------------------------------------------------------------------------------------
// The list.

// `asked`: a workflow that the address asks to use for a project (`?use=ID&project=N`), or to use no longer: that form opens.
function List({ org, orgName, orgs, look, asked, onAsked, onOpen, onNew }: {
  org: string; orgName: string; orgs: Org[]; look: LookedAt; asked: { id: string; project: string } | null; onAsked: () => void; onOpen: (id: string) => void; onNew: (from: string) => void;
}) {
  const q = useWorkflows(org);
  const projects = useOrgProjects(org);
  const uses = useProjectWorkflows(org, projects);
  const [dialog, confirm] = useConfirm();
  const [using, setUsing] = useState<{ workflow: Listed; project?: string } | null>(null);
  const list = q.data?.workflows ?? [];
  const { shown, left } = listedFor(look, list);
  // Which one new tasks get where the page looks: the workspace's, where it names one that can be used.
  const benches = usableWorkspaces(orgs.find((o) => o.id === org));
  const bench = benches.find((w) => w.id === look.word);
  // The name of a project's workspace, where that one says which workflow its new tasks get.
  const giver = (project: number) => {
    const its = projects.find((p) => p.id === project)?.workspace;
    return benches.find((w) => w.id === its && w.workflow)?.name;
  };
  const isUsual = (w: Listed) => (bench?.workflow ? w.id === bench.workflow && !bench.workflow_problem : w.default);
  const [use, useProject, read] = [asked?.id, asked?.project, !!q.data && !q.isFetching];
  useEffect(() => {
    if (!use || !read) return;
    const workflow = list.find((w) => w.id === use);
    if (workflow) setUsing({ workflow, project: useProject });
    else toast("The workflow this project names is not there any more. Pick another in the list, with “Use for a project…”.", true);
    onAsked();
  }, [use, useProject, read]); // eslint-disable-line react-hooks/exhaustive-deps
  const usedBy = (id: string) => (uses.data ?? []).filter((p) => p.now === id);
  const remove = async (w: Listed) => {
    const yes = await confirm({
      name: "workflow-remove", danger: true, yes: "Remove", title: `Remove ${w.name ?? w.id}?`,
      body: "Its file and where you put its boxes are removed; the record keeps the text. Tasks made on it keep the version they were made with.",
    });
    if (!yes) return;
    await send(`/api/orgs/${enc(org)}/workflows/${enc(w.id)}/remove`, {}, WORKFLOW_KEYS, `Removed ${w.name ?? w.id}.`);
  };
  return (
    <Page
      title="Workflows"
      purpose="The steps work goes through in this organization, written by you. Drag the boxes to arrange them."
      actions={<Button id="wf-new" className="wb-press wb-glow h-10 rounded-full px-4" onClick={() => onNew("")}><Plus />New workflow</Button>}
    >
      {dialog}
      <OtherOrgs id="wf-elsewhere" org={org} orgs={orgs} count={q.data?.elsewhere ?? 0} />
      <LookAtWorkspace id="wf-left-out" look={look} left={left} one="workflow" />
      <section className="overflow-hidden rounded-2xl border bg-card wb-lift" aria-label={`Workflows of ${orgName}`}>
        {q.isLoading ? <LoadingRows rows={3} label="Reading the workflows" />
          : q.isError ? <ErrorState name="workflows" title="The workflows didn’t load" body={(q.error as Error).message} onRetry={() => void q.refetch()} />
          : (
            <ul className="divide-y" id="wf-list">
              {shown.map((w) => (
                <li key={w.id} data-workflow={w.id} className="group flex items-center gap-3 px-4 py-3.5 hover:bg-muted/40 @min-[40rem]/main:px-5">
                  <span aria-hidden className={cn("grid size-9 shrink-0 place-items-center rounded-xl", w.ok ? "bg-primary/10 text-primary" : "bg-destructive/10 text-destructive")}>
                    <WorkflowIcon className="size-4" />
                  </span>
                  <button type="button" className="min-w-0 flex-1 rounded-md text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" onClick={() => onOpen(w.id)}>
                    <span className="flex flex-wrap items-baseline gap-x-2">
                      <span className="truncate font-medium">{w.name ?? w.id}</span>
                      <span className="font-mono text-xs text-muted-foreground">{w.id}</span>
                    </span>
                    <span className="mt-0.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
                      {w.ok ? <span className="wb-num">{w.steps} step{w.steps === 1 ? "" : "s"}</span> : <span className="text-destructive">{w.problem}</span>}
                      <ForWorkspace org={orgs.find((o) => o.id === org)} id={w.workspace} />
                      {w.builtin && <span className="rounded-full bg-muted px-2 py-0.5 font-medium">Built in</span>}
                      {isUsual(w) && <span className="rounded-full bg-primary/10 px-2 py-0.5 font-medium text-primary">New tasks get this</span>}
                      {usedBy(w.id).length > 0 && (
                        <span className="inline-flex min-w-0 items-center gap-1"><FolderGit2 className="size-3.5 shrink-0" />
                          <span className="truncate">{usedBy(w.id).map((p) => p.name).join(", ")}</span></span>
                      )}
                      {w.ok && (w.warnings?.length ?? 0) > 0 && <span className="text-wb-s-amber">{w.warnings!.length} note{w.warnings!.length === 1 ? "" : "s"}</span>}
                    </span>
                  </button>
                  <DropdownMenu>
                    <DropdownMenuTrigger render={<Button variant="ghost" size="icon" className="size-10 shrink-0" aria-label={`More for ${w.name ?? w.id}`} />}>
                      <MoreHorizontal />
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="end" className="w-56">
                      <DropdownMenuItem onClick={() => onOpen(w.id)}><WorkflowIcon />Open</DropdownMenuItem>
                      <DropdownMenuItem disabled={!w.ok} onClick={() => onNew(w.id)}><Copy />Copy</DropdownMenuItem>
                      <DropdownMenuItem disabled={!w.ok || !projects.length} onClick={() => setUsing({ workflow: w })}><FolderGit2 />Use for a project…</DropdownMenuItem>
                      {!w.builtin && <DropdownMenuSeparator />}
                      {!w.builtin && <DropdownMenuItem variant="destructive" onClick={() => void remove(w)}><Trash2 />Remove</DropdownMenuItem>}
                    </DropdownMenuContent>
                  </DropdownMenu>
                </li>
              ))}
            </ul>
          )}
        {q.data && list.length <= 1 && (
          <p className="border-t px-5 py-4 text-sm text-muted-foreground">
            Only the built-in workflow so far. Make one of your own with <span className="font-medium text-foreground">New workflow</span>: a blank one-step start, a copy, or an example such as Build and review (one agent builds, a second reviews, then you decide).
          </p>
        )}
      </section>
      <UseFor org={org} workflow={using?.workflow ?? null} asked={using?.project} uses={uses} giver={giver} onClose={() => setUsing(null)} />
    </Page>
  );
}

// `asked`: the project it opens at. One that names this workflow is there too where it may not use it any more, to go back.
// `uses`: the projects with what each gets now, which are read first. `giver`: the workspace that gives a project's new tasks
// their workflow where the project names none.
function UseFor({ org, workflow, asked, uses, giver, onClose }: {
  org: string; workflow: Listed | null; asked?: string; uses: UseQueryResult<ProjectWorkflow[]>; giver: (project: number) => string | undefined; onClose: () => void;
}) {
  const [pick, setPick] = useState("");
  const projects = uses.data ?? [];
  const which = useProjectsFor(org, workflow?.id, projects);
  const q = uses.data ? which : uses;
  const may = projects.filter((x) => which.data?.includes(x.id) || (which.data && String(x.id) === asked && x.workflow === workflow?.id));
  const at = may.find((x) => String(x.id) === asked) ?? may[0];
  const first = at ? String(at.id) : "";
  useEffect(() => setPick(first), [workflow, first]);
  const p = may.find((x) => String(x.id) === pick);
  const gives = p && giver(p.id);
  // Named for this project, or none: what it gets without one of its own again.
  const use = async (id: string) => {
    if (!p) return;
    const { r } = await send(`/api/projects/${p.id}/settings`, id ? { key: "workflow", value: id } : { key: "workflow", unset: true }, WORKFLOW_KEYS);
    if (r) onClose();
  };
  return (
    <FormDialog id="wf-use" submitId="wf-use-go" open={workflow !== null} onOpenChange={(o) => !o && onClose()} onSubmit={() => { if (workflow) void use(workflow.id); }}
      title={`Use ${workflow?.name ?? workflow?.id} for a project`} submit="Use it"
      description="New tasks of the project get it. Tasks made before keep the one they were made with."
      extra={p?.workflow ? <Button type="button" variant="ghost" className="mr-auto h-10 rounded-full px-4" onClick={() => void use("")}>{gives ? `Back to ${gives}’s workflow` : "Back to the default"}</Button> : null}>
      {q.isPending ? <LoadingRows rows={1} label="Reading which projects may use it" />
        : q.error ? <ErrorState title="Which projects may use it could not be read" body={(q.error as Error).message} onRetry={() => void q.refetch()} />
        : !may.length ? <p className="text-sm text-muted-foreground">No project here may use it now.</p>
        : <Picker name="wf-use-project" label="Project" value={pick} onChange={setPick}
            options={may.map((x) => ({ value: String(x.id), label: x.name, description: getsWords(x.gets) }))} />}
    </FormDialog>
  );
}


function NewWorkflow({ org, orgRow, looked, from, open, onClose, onMade }: { org: string; orgRow: Org | undefined; looked: string; from: string | null; open: boolean; onClose: () => void; onMade: (id: string) => void }) {
  const q = useWorkflows(org);
  const [name, setName] = useState("");
  const [source, setSource] = useState("");
  const [why, setWhy] = useState("");
  const [busy, setBusy] = useState(false);
  // The command that tests the work, for an example that takes one: what this organization's projects already check
  // with, until the person writes another (null: not touched).
  const [check, setCheck] = useState<string | null>(null);
  // Whose it will be, once the person says so (null: not touched).
  const [whose, setWhose] = useState<string | null>(null);
  // A copy refused because its steps name agents of the workspace it is copied from: that workspace, which it can be for.
  const [instead, setInstead] = useState("");
  const st = useAppState();
  const examples = useWorkflowExamples().data?.examples ?? [];
  const agentsQ = useOrgAgents(org);
  // Read the agents afresh each time: what the example would add depends on them, and one may be made elsewhere.
  useEffect(() => { if (open) { setName(""); setSource(from ?? ""); setWhy(""); setRunsAs(""); setCheck(null); setWhose(null); setInstead(""); void agentsQ.refetch(); } }, [open, from]); // eslint-disable-line react-hooks/exhaustive-deps
  const ids = (q.data?.workflows ?? []).map((w) => w.id);
  // Templates: the built-in board and the examples, each a starting point that writes ordinary files. Then the
  // organization's own workflows, to copy.
  const listed = (q.data?.workflows ?? []).filter((w) => w.ok);
  const builtin = listed.find((w) => w.id === "simple");
  const options: PickOption[] = [
    { value: "", label: "Blank", description: "one step, nothing else" },
    ...(builtin ? [{ value: builtin.id, label: builtin.name ?? builtin.id, description: `${builtin.steps} steps · ${builtin.about ?? ""}`, group: "Templates" }] : []),
    ...examples.map((x) => ({ value: `example:${x.id}`, label: x.name, description: `${x.steps} steps · ${x.about}`, group: "Templates" })),
    ...listed.filter((w) => w.id !== "simple").map((w) => ({ value: w.id, label: `Copy of ${w.name ?? w.id}`, description: `${w.steps} steps`, group: "Your workflows" })),
  ];
  const example = source.startsWith("example:") ? examples.find((x) => `example:${x.id}` === source) : undefined;
  // A copy keeps the schedules of the one it is copied from as comments (copyText): the dialog says so.
  const copying = !!source && !example;
  // The workspace a new one is for: as the person says, else the one the copied workflow is for, else the one looked at.
  const sourceFor = copying ? listed.find((w) => w.id === source)?.workspace ?? "" : "";
  const workspace = whose ?? (sourceFor || looked);
  const sourceQ = useQuery<WorkflowView>({ queryKey: ["workflow", org, source], enabled: open && copying,
    queryFn: () => api("GET", `/api/orgs/${enc(org)}/workflows/${enc(source)}`) });
  const schedules = copying ? sourceQ.data?.workflow?.schedules?.length ?? 0 : 0;
  const projectCheck = checkPrefill(projectsIn(st, org).find((p) => (p.check_command ?? "").trim())?.check_command);
  const checkText = check ?? projectCheck;
  // What choosing the example adds besides the workflow: the agents and prompt files the organization has not got.
  const have = new Set((agentsQ.data?.agents ?? []).map((a) => a.id));
  const newAgents = example ? example.agents.filter((a) => !have.has(a.id)) : [];
  const keptAgents = example ? example.agents.filter((a) => have.has(a.id)) : [];
  // Which login the agents it adds run as: one a task can choose now. An example decides no provider for you; the
  // first ready one is picked, the agent every project runs first.
  const accountsQ = useAccounts({ enabled: !!example && newAgents.length > 0 });
  const loginsOf = (accounts: Account[]) => accounts.filter((a) => a.offered && a.found);
  // Unless the person picks one: their default login, else the first signed-in one, as for a new agent.
  const logins = loginsOf(accountsQ.data?.accounts ?? []);
  const [runsAs, setRunsAs] = useState("");
  const chosen = logins.find((a) => a.id === runsAs) ?? preferredLogin(logins);
  const loginOptions: PickOption[] = logins.map((a) => ({ value: a.id, label: a.label,
    description: `${a.kind_name}, ${lower1(readiness(a).words)}` }));
  // An example names the workflow it makes, unless a name of the person's own is written already: one click makes it.
  const exampleNames = new Set(examples.map((x) => x.name));
  const pick = (to: string) => {
    setSource(to); setInstead(""); setWhy("");
    const x = examples.find((e) => `example:${e.id}` === to);
    if (!name.trim() || exampleNames.has(name.trim())) { setName(x ? x.name : exampleNames.has(name.trim()) ? "" : name); setWhy(""); }
  };
  const make = async (to = workspace) => { setBusy(true); setInstead(""); try { await makeIt(to); } finally { setBusy(false); } };
  // A copy for others than its original: its steps may name agents that are the original's workspace's alone. Workroom reads
  // both texts, and says which steps.
  const cannotBeFor = async (to: string, copyFor: (workspace: string) => string) => {
    const read = (text: string) => api<Checked>("POST", `/api/orgs/${enc(org)}/workflows`, { text, check: true });
    const c = await read(copyFor(to));
    if (c.ok || !(await read(copyFor(sourceFor))).ok) return false;
    const steps = [...new Set((c.problems ?? []).map((p) => p.step).filter(Boolean))].map((id) => `“${sourceQ.data?.workflow?.steps.find((s) => s.id === id)?.name ?? id}”`);
    const its = workspaceName(orgRow, sourceFor), others = to ? workspaceName(orgRow, to) : "the whole organization";
    setWhy(`Not made: ${steps.length === 1 ? "the step" : "the steps"} ${steps.join(", ")} ${steps.length === 1 ? "names an agent" : "name agents"} that only ${its} can use, so the copy cannot be for ${others}. Make it for ${its}, or pick other agents in the original first.`);
    setInstead(sourceFor);
    return true;
  };
  const makeIt = async (to: string) => {
    const n = name.trim().replace(/\s+/g, " ");
    if (!n) { setWhy(NAME_FIRST); return; }
    const id = workflowId(n, ids);
    let text = edit(blankText(id, n), { op: "top", key: "workspace", value: to });
    try {
      if (example) {
        // The agents it adds run as the login chosen here: until the accounts are read there is none to choose, and
        // they would be written as the default login. Made only once the accounts are known.
        let account = chosen;
        if (newAgents.length && !accountsQ.data) {
          const r = await accountsQ.refetch();
          if (!r.data) { setWhy(`Your accounts could not be read, so there is no login for the agents it adds to run as${r.error ? `: ${(r.error as Error).message}` : ""}. Try again.`); return; }
          const ls = loginsOf(r.data.accounts ?? []);
          account = ls.find((a) => a.id === runsAs) ?? preferredLogin(ls);
        }
        const r = await api("POST", `/api/orgs/${enc(org)}/workflow-examples/${enc(example.id)}`, { id, name: n, ...(account && newAgents.length ? { account: account.id } : {}),
          ...(example.takes_check && checkText.trim() ? { check: checkText.trim() } : {}) });
        const made = [...(r.agents ?? []).filter((a: { made: boolean }) => a.made).map((a: { id: string }) => `agent ${a.id}`),
          ...(r.prompts ?? []).filter((p: { made: boolean }) => p.made).map((p: { path: string }) => p.path)];
        toast(made.length ? `Made ${n}, with ${made.join(", ")}.` : `Made ${n}.`);
        againWorkflows();
        void againAgents();
        onMade(id);
        return;
      }
      if (source) {
        const original = (await api("GET", `/api/orgs/${enc(org)}/workflows/${enc(source)}`)).text;
        const copyFor = (ws: string) => copyText(original, id, n, ws);
        if (sourceFor && to !== sourceFor && await cannotBeFor(to, copyFor)) return;
        text = copyFor(to);
      }
      await api("POST", `/api/orgs/${enc(org)}/workflows`, { text });
    } catch (e) { setWhy((e as Error).message); return; }
    toast(`Made ${n}.`);
    againWorkflows();
    onMade(id);
  };
  return (
    <FormDialog id="wf-new-form" submitId="wf-new-make" open={open} onOpenChange={(o) => !o && onClose()} busy={busy} busyText="Making…" onSubmit={() => void make()}
      title="New workflow" submit="Make it"
      description="A file of its own in this organization’s workflows folder. Nothing is added to it but what you start from.">
      <Field id="wf-new-name" label="Name">
        {(p) => <>
          <TextInput {...p} value={name} autoFocus onChange={(e) => { setName(e.target.value); setWhy(""); }} placeholder="Draft and check" />
          {name.trim() && <p className="font-mono text-xs text-muted-foreground">{workflowId(name.trim(), ids)}.yaml</p>}
          {name.trim() && newId(name.trim(), []) === DEFAULT_ID && (
            <p id="wf-new-default" className="text-xs text-muted-foreground">Not default.yaml: that file is what every new task of this organization gets, in each project that names no workflow. To make a workflow the default, name its file default.yaml in the workflows folder.</p>
          )}
        </>}
      </Field>
      <div className="grid gap-1.5">
        <span className="text-sm font-semibold">Start from</span>
        <Picker name="wf-new-from" label="Start from" value={source} onChange={pick} options={options} />
        {example && (
          <p id="wf-new-example" className="text-xs text-muted-foreground">
            {newAgents.length ? `Adds the agents ${newAgents.map((a) => a.name).join(" and ")}` : "Uses your agents"}
            {newAgents.length && keptAgents.length ? `, and uses your ${keptAgents.map((a) => a.name).join(" and ")}` : ""}
            {`. Adds its prompt files where this organization has none of that name (${example.prompts.join(", ")}). All are files you can change afterwards.`}
          </p>
        )}
      </div>
      {example?.takes_check && (
        <Field id="wf-new-check" label="Command that tests the work" optional
          hint={checkText.trim()
            ? "A step of its own runs it after each build. If it passes, the reviewer is shown its output; if it fails, the work goes back to the builder with what it printed."
            : "Optional, and you can add it later. Without one, nothing runs the tests, and the reviewer, which only reads, is shown no test results."}>
          {(p) => <TextInput {...p} name="check" mono value={checkText} placeholder="make test" onChange={(e) => { setCheck(e.target.value); setWhy(""); }} />}
        </Field>
      )}
      {schedules > 0 && (
        <p id="wf-new-schedules" className="text-xs text-muted-foreground">
          {`Its ${schedules === 1 ? "schedule is" : `${schedules} schedules are`} copied as comments, off: each would fire from both files. Take the # off in the copy to fire ${schedules === 1 ? "it" : "them"} from there instead.`}
        </p>
      )}
      {example && newAgents.length > 0 && (
        <div className="grid gap-1.5">
          <span className="text-sm font-semibold">Its agents run as</span>
          {accountsQ.isPending ? <p id="wf-new-accounts-wait" role="status" className="text-xs text-muted-foreground">Asking your accounts… Make it waits for them.</p>
            : accountsQ.isError ? (
              <p id="wf-new-accounts-error" role="alert" className="text-xs text-destructive">
                {`Your accounts could not be read: ${(accountsQ.error as Error).message}. `}
                <button type="button" className="underline underline-offset-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" onClick={() => void accountsQ.refetch()}>Try again</button>
              </p>
            )
            : logins.length ? <Picker name="wf-new-account" label="Its agents run as" value={chosen?.id ?? ""} onChange={setRunsAs} options={loginOptions} />
            : <p className="text-xs text-muted-foreground">No account is offered for tasks yet: its agents run as your default login until you change them.</p>}
          {chosen && !signedIn(chosen) && <p className="text-xs text-muted-foreground">{chosen.label} is not signed in yet. Sign it in on the Accounts page before its first task.</p>}
        </div>
      )}
      {canChoose(orgRow, workspace) && (
        <div className="grid gap-1.5">
          <span className="text-sm font-semibold">{WHO}</span>
          {example ? <p id="wf-new-who-example" className="text-xs text-muted-foreground">The whole organization, as its agents are. You can give it to one workspace afterwards.</p>
            : <WhoCanUse name="wf-new-who" org={orgRow} value={workspace} begun={sourceFor ? "" : looked} onChange={(v) => { setWhose(v); setWhy(""); setInstead(""); }} />}
        </div>
      )}
      <Refusal id="wf-new-why" text={why} />
      {instead && (
        <Button id="wf-new-instead" type="button" variant="outline" className="wb-press h-10 justify-self-start rounded-full" disabled={busy}
          onClick={() => { setWhose(instead); setWhy(""); void make(instead); }}>Make it for {workspaceName(orgRow, instead)}</Button>
      )}
    </FormDialog>
  );
}

// ---------------------------------------------------------------------------------------------------------------
// One workflow: the graph, the step being changed, and the text.

function Editor({ org, orgRow, id, onBack, onCopy }: { org: string; orgRow: Org | undefined; id: string; onBack: () => void; onCopy: (from: string) => void }) {
  const q = useWorkflow(org, id);
  const agentsQ = useOrgAgents(org);
  const mobile = useNarrowPlace();
  const [dialog, confirm] = useConfirm();
  const [draft, setDraftText] = useState<string | null>(null);
  // The version of the file the draft was made from: Save is refused (409) when the file is not that one any more,
  // also after the page read someone else's save live.
  const [from, setFrom] = useState<string | null>(null);
  const [checked, setChecked] = useState<Checked | null>(null);
  const [positions, setPositions] = useState<Positions>({});
  // The step picked and the tab are the address's (`?step=`, `?view=text`): each change is written there.
  const at = useRoute().query;
  const { getRoute, replace } = useNav();
  const sel = at.step ?? null;
  const tab: WorkflowTab = at.view === "text" ? "text" : "graph";
  const keep = (p: { step?: string | null; tab?: WorkflowTab }) => {
    const now = getRoute().query;
    replace(workflowPlace(org, id, { workspace: now.workspace, step: "step" in p ? p.step : now.step, tab: p.tab ?? (now.view === "text" ? "text" : "graph") }));
  };
  const setSel = (step: string | null) => keep({ step });
  const setTab = (t: WorkflowTab) => keep({ tab: t });
  const [details, setDetails] = useState(false);
  // A step picked, however it was, takes the place of the workflow's own panel, which does not come back after it.
  useEffect(() => { if (sel) setDetails(false); }, [sel]);
  const [saving, setSaving] = useState(false);
  // Why it was not saved, until something is changed again.
  const [why, setWhy] = useState<string | null>(null);
  // Another workflow that has to go to the workspace in the same save, as the refusal says: the two make tasks on each other.
  const [pair, setPair] = useState("");
  const v = q.data;
  const setDraft = (t: string | null) => { setDraftText(t); setWhy(null); setPair(""); setFrom(t === null ? null : (f) => f ?? v?.sha ?? null); };
  const text = draft ?? v?.text ?? "";
  const dirty = draft !== null && draft !== v?.text;
  // The steps as last read: the program's reading of the file, each change made here applied at once, and the
  // program's reading of the changed text when it comes back.
  const [own, setOwn] = useState<Model | null>(null);
  const base = useMemo<Model | null>(() => (v?.workflow ? modelOf(v.workflow) : null), [v]);
  const model = (dirty ? own : null) ?? base;
  const readOnly = !!v?.builtin;
  // The same lists until the steps change: the graph works out its arrows again for new ones.
  const steps = useMemo<Step[]>(() => model?.steps ?? [], [model]);
  const edges = useMemo(() => edgesOf(steps), [steps]);

  // Where the person put the boxes, read once; afterwards the page's own copy is what is drawn and saved.
  const placedOnce = useRef(false);
  useEffect(() => {
    if (v && !placedOnce.current) { placedOnce.current = true; setPositions(v.layout?.positions ?? {}); }
  }, [v]);

  // A text that was changed here is checked by the program as it is typed: what it says is wrong shows before Save.
  // A reading that comes back after the text changed again is of a text that is gone: it is dropped, or it would put
  // back the steps as they were before the later change (and a step added next could take an id already used).
  useEffect(() => {
    if (!dirty) { setChecked(null); return; }
    let current = true;
    const t = setTimeout(() => {
      api<Checked>("POST", `/api/orgs/${enc(org)}/workflows`, { text, check: true }).then((c) => {
        if (!current) return;
        setChecked(c);
        if (c.ok && c.workflow) setOwn(modelOf(c.workflow));
      }, (e: Error) => { if (current) setChecked({ ok: false, problems: [{ line: 0, step: "", text: e.message }] }); });
    }, 350);
    return () => { current = false; clearTimeout(t); };
  }, [text, dirty, org]);
  // A step picked that is not in the steps any more (removed here or in the text, or a link to one that is gone) is
  // not left in the address.
  useEffect(() => {
    if (model && sel && !model.steps.some((s) => s.id === sel)) setSel(null);
  }, [model, sel]); // eslint-disable-line react-hooks/exhaustive-deps
  const problems = dirty ? checked?.problems ?? [] : v?.problems ?? [];
  const warnings = dirty ? checked?.warnings ?? [] : v?.warnings ?? [];

  // Box positions are saved a moment after a drag ends; they change nothing but the drawing.
  const layoutTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const saveLayout = (p: Positions) => api("POST", `/api/orgs/${enc(org)}/workflows/${enc(id)}/layout`, { positions: p });
  const moved = (p: Positions) => {
    setPositions(p);
    clearTimeout(layoutTimer.current);
    layoutTimer.current = setTimeout(() => {
      saveLayout(p).catch((e: Error) => toast(`Where the boxes are was not saved: ${e.message}`, true));
    }, 400);
  };

  // One change, or several made as one (a new step's name and the id it gives, an agent and the actions that start
  // it): all of them or none.
  const change = (o: Op | Op[]) => {
    if (readOnly || !model) return false;
    const asked = Array.isArray(o) ? o : [o];
    const ops = [...asked, ...wordsGone(asked.reduce((m, x) => apply(m, x), model))];
    try { setDraft(ops.reduce((t, x) => edit(t, x), text)); setOwn(ops.reduce((m, x) => apply(m, x), model)); return true; }
    catch (e) { toast(e instanceof FlowForm ? `Not changed here: ${e.message}.` : (e as Error).message, true); return false; }
  };
  // `other`: the pair's second workflow, given along. What is asked before a save was asked at the one that was refused.
  const save = async (other = "") => {
    if (!v) return;
    // A step with an agent or a prompt that nothing starts does nothing when an item comes in. It is the person's
    // workflow, so it is saved if they say so; they are told first, by the step.
    const idle = idleSteps(model?.steps ?? []);
    if (!other && idle.length && !(await confirm({
      name: "workflow-idle-agents", yes: "Save anyway", no: "Go back",
      title: idle.length === 1 ? `${idle[0].name || idle[0].id} never starts its agent` : `${idle.length} steps never start their agent`,
      body: <span id="wf-idle-save">{`${idle.map((s) => s.name || s.id).join(", ")}: nothing starts ${idle.length === 1 ? "its" : "their"} agent when an item comes in, so the item waits there until you write to it. To start it, pick the step and turn on “Start … when an item comes in”.`}</span>,
    }))) return;
    setSaving(true);
    const { r, error, can } = await send(`/api/orgs/${enc(org)}/workflows/${enc(id)}`, { text, base_sha: from ?? v.sha, ...(other ? { with: other } : {}) }, WORKFLOW_KEYS);
    setWhy(error); setPair(String(can?.with ?? ""));
    if (r) {
      await saveLayout(positions).catch(() => {});
      await queryClient.refetchQueries({ queryKey: ["workflow", org, id] });
      setDraft(null); setOwn(null);
    }
    setSaving(false);
  };
  const back = async () => {
    if (dirty && !(await confirm({ name: "workflow-leave", title: "Leave without saving?", body: "What you changed here is not in the file yet.", yes: "Leave", danger: true }))) return;
    onBack();
  };
  const removeWorkflow = async () => {
    if (!(await confirm({ name: "workflow-remove", danger: true, yes: "Remove", title: `Remove ${v?.name ?? id}?`,
      body: "Its file and where you put its boxes are removed; the record keeps the text. Tasks made on it keep the version they were made with." }))) return;
    const { r } = await send(`/api/orgs/${enc(org)}/workflows/${enc(id)}/remove`, {}, WORKFLOW_KEYS, "Removed.");
    if (r) onBack();
  };

  if (q.isLoading) return <Page title="Workflow" purpose="Reading the file…"><div className="rounded-2xl border bg-card"><LoadingRows rows={4} label="Reading the workflow" /></div></Page>;
  if (q.isError || !v) {
    return (
      <Page title="Workflow" purpose="One workflow of this organization.">
        <div className="rounded-2xl border bg-card"><ErrorState name="workflow" title="This workflow didn’t load" body={(q.error as Error)?.message} onRetry={() => void q.refetch()}
          action={<Button variant="ghost" onClick={onBack}><ArrowLeft />All workflows</Button>} /></div>
      </Page>
    );
  }

  const start = model?.start ?? "";
  // One that is for a workspace says so: a workflow of others that names it is refused, and the step says why.
  const agents: PickOption[] = (agentsQ.data?.agents ?? []).map((a) => ({ value: a.id, label: a.name || a.id,
    description: a.workspace ? `Only in ${workspaceName(orgRow, a.workspace)}${a.about ? `. ${a.about}` : ""}` : a.about || a.id }));
  const agentNames = Object.fromEntries(agents.map((a) => [a.value, a.label]));
  const step = steps.find((s) => s.id === sel) ?? null;
  const addOne = () => {
    const sid = newId("New step", steps.map((s) => s.id));
    // Under the step that is picked, or beside the others; never on top of a box.
    const placed = placeMissing(steps, edges, start, positions);
    const all = Object.values(placed);
    const at = sel && placed[sel] ? { x: placed[sel].x, y: placed[sel].y + GAP_Y } : { x: all.length ? Math.max(...all.map((p) => p.x)) + GAP_X : 0, y: 0 };
    while (all.some((p) => Math.abs(p.x - at.x) < GAP_X * 0.8 && Math.abs(p.y - at.y) < GAP_Y * 0.6)) at.x += GAP_X;
    setPositions({ ...placed, [sid]: at });
    change({ op: "add", step: sid, name: "New step", category: "active" });
    setSel(sid);
    setTab("graph");
  };
  const connect = (from: string, to: string) => {
    const s = steps.find((x) => x.id === from);
    const word = freeWord(Object.keys(s?.outcomes ?? {}));
    change({ op: "outcome", step: from, word, to });
    setSel(from);
  };
  const dropStep = async (s: typeof steps[number]) => {
    const into = edges.filter((e) => e.to === s.id && e.from !== s.id).length;
    if (!(await confirm({ name: "step-remove", danger: true, yes: "Remove", title: `Remove the step ${s.name || s.id}?`,
      body: into ? `${into} arrow${into === 1 ? "" : "s"} into it ${into === 1 ? "goes" : "go"} too. Nothing is saved until you press Save.` : "Nothing is saved until you press Save." }))) return;
    change({ op: "remove", step: s.id });
    setSel(null);
  };

  // A name given to a step the file was not saved with gives it its id too (Add step's new-step becomes planning).
  const saved = (v.workflow?.steps ?? []).map((s) => s.id);
  const named = (s: Step, n: string) => {
    if (!renamable(s, s.name, saved)) { change({ op: "key", step: s.id, key: "name", value: n }); return; }
    const to = newId(n, steps.filter((x) => x.id !== s.id).map((x) => x.id));
    if (to === s.id) { change({ op: "key", step: s.id, key: "name", value: n }); return; }
    if (!change([{ op: "key", step: s.id, key: "name", value: n }, { op: "rename-step", step: s.id, to }])) return;
    if (positions[s.id]) { const { [s.id]: at, ...rest } = positions; setPositions({ ...rest, [to]: at }); }
    setSel(to);
  };
  // An agent or a prompt given to a step that has no actions yet: the agent starts when an item comes in and its
  // outcome is followed, which is what a box with an agent and arrows out of it is drawn to do. The switches in the
  // panel show it, and turn either off.
  const keyed = (s: Step, k: string, val: string | number | boolean | string[] | undefined) => {
    const set: Op = { op: "key", step: s.id, key: k, value: val };
    const first = (k === "agent" || k === "prompt") && !!val && !Object.keys(s.on ?? {}).length;
    // Only a step that reads has the check beside its agent.
    if (k === "access" && val !== "read" && s.beside) { change([set, { op: "key", step: s.id, key: "beside", value: undefined }]); return; }
    change(first ? [set, { op: "action", step: s.id, ...STARTS, on: true }, { op: "action", step: s.id, ...FOLLOWS, on: true }] : set);
  };

  const problemsWords = `${problems.length} problem${problems.length === 1 ? "" : "s"}`;
  const showDetails = () => { setSel(null); setDetails(true); };
  // Closed from inside, the panel leaves the keyboard at the button that opens it, not nowhere. That goes first: a field
  // that is left keeps what was typed in it.
  const closePanel = () => { document.getElementById("wf-details")?.focus(); setSel(null); setDetails(false); };
  const panelOpen = tab === "graph" && (step !== null || details);
  const panel = step ? (
    <StepPanel
      org={org} workflow={id} step={step} steps={steps} start={start} agents={agents} readOnly={readOnly}
      problems={problems.filter((p) => p.step === step.id)}
      warnings={runsCheck(step) ? warnings.filter((p) => p.step === step.id) : []}
      onName={(n) => n && named(step, n)}
      onKey={(k, val) => keyed(step, k, val as string | number | boolean | string[] | undefined)}
      onAction={(a, on) => change({ op: "action", step: step.id, ...a, on })}
      onAgain={(trigger, at, on) => change({ op: "again", step: step.id, trigger, at, on })}
      onStart={() => change({ op: "top", key: "start", value: step.id })}
      onOutcome={(w, to) => change({ op: "outcome", step: step.id, word: w, to })}
      onRename={(w, to) => {
        // The program's rule for a word of a workflow (workflows.rs, word_ok), said in its words.
        if (!/^[a-z][a-z0-9-]*$/.test(to) || to.length > 40) { toast("An outcome word is a lower-case letter, then lower-case letters, digits and dashes, 40 at most.", true); return; }
        if (to !== w && step.outcomes && to in step.outcomes) { toast(`This step has the word ${to} already.`, true); return; }
        const settles = step.stop_rest_on?.includes(w) ? step.stop_rest_on.map((x) => (x === w ? to : x)) : null;
        change([{ op: "rename-outcome", step: step.id, word: w, to }, ...(settles ? [{ op: "key", step: step.id, key: "stop_rest_on", value: settles } as Op] : [])]);
      }}
      onDrop={(w) => change({ op: "drop-outcome", step: step.id, word: w })}
      onAddOutcome={() => {
        const other = steps.find((s) => s.id !== step.id) ?? step;
        change({ op: "outcome", step: step.id, word: freeWord(Object.keys(step.outcomes ?? {})), to: other.id });
      }}
      onRemove={() => void dropStep(step)}
      onClose={closePanel}
    />
  ) : (
    // The built-in one and default.yaml are what every project may get, so neither is one workspace's.
    <WorkflowPanel who={model && !readOnly && id !== DEFAULT_ID ? { org: orgRow, value: model.workspace ?? "" } : null} name={model?.name ?? v.name ?? id} about={model?.about ?? ""} start={start} stopNew={model?.stop_new_when_waiting} steps={steps}
      readOnly={readOnly || !model} problems={problems} warnings={warnings} onTop={(k, val) => change({ op: "top", key: k as "name", value: val })} />
  );

  return (
    <Page
      wide fill={!mobile}
      title={<span className="flex min-w-0 items-center gap-2"><span className="truncate">{model?.name || v.name || id}</span></span>}
      purpose={readOnly
        ? "The built-in workflow: it is not changed. Copy it to make one of your own."
        : "Steps are boxes and outcomes are arrows. Drag the boxes anywhere; they stay where you put them."}
      actions={
        <div className="flex flex-wrap items-center gap-2">
          <Button variant="ghost" className="h-10 rounded-full" onClick={() => void back()}><ArrowLeft />All workflows</Button>
          {dirty && <Button variant="outline" className="wb-press h-10 rounded-full" onClick={() => { setDraft(null); setOwn(null); }}><Undo2 />Discard</Button>}
          {!readOnly && (
            <Button id="wf-save" variant={dirty ? "default" : "outline"} className={cn("wb-press h-10 rounded-full px-4", dirty && "wb-glow")} disabled={!dirty || saving} onClick={() => void save()}>
              <Save />{saving ? "Saving…" : dirty ? "Save" : "Saved"}
            </Button>
          )}
          <DropdownMenu>
            <DropdownMenuTrigger render={<Button variant="ghost" size="icon" className="size-10" aria-label="More for this workflow" />}><MoreHorizontal /></DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-48">
              <DropdownMenuItem disabled={!v.ok} onClick={() => onCopy(id)}><Copy />Copy</DropdownMenuItem>
              {!readOnly && <DropdownMenuItem variant="destructive" onClick={() => void removeWorkflow()}><Trash2 />Remove</DropdownMenuItem>}
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
      }
    >
      {dialog}
      <div className="flex flex-wrap items-center gap-2">
        <Tabs value={tab} onValueChange={(t) => setTab(t as WorkflowTab)}>
          <TabsList>
            <TabsTrigger value="graph" id="wf-tab-graph" className="px-3">Graph</TabsTrigger>
            <TabsTrigger value="text" id="wf-tab-text" className="px-3">Text</TabsTrigger>
          </TabsList>
        </Tabs>
        <span className="font-mono text-xs text-muted-foreground">{id}.yaml</span>
        {dirty && <span className="rounded-full bg-wb-s-amber/10 px-2 py-0.5 text-xs font-medium text-foreground">Not saved</span>}
        {problems.length > 0 && (tab === "graph" ? (
          // What they are stands in the workflow's panel; the Text tab says them itself.
          <Button id="wf-problems" variant="ghost" size="sm" className="rounded-full bg-destructive/10 px-3 text-xs text-destructive wb-num hover:bg-destructive/20 hover:text-destructive" onClick={showDetails}>{problemsWords}</Button>
        ) : <span className="rounded-full bg-destructive/10 px-2 py-0.5 text-xs font-medium text-destructive wb-num">{problemsWords}</span>)}
        <span className="ml-auto flex gap-2">
          {tab === "graph" && (
            <Button id="wf-details" variant="outline" className="h-10 rounded-full" aria-expanded={panelOpen && !step} onClick={() => { if (step || !details) showDetails(); else setDetails(false); }}>
              <Settings2 />Details{warnings.length > 0 && <span className="wb-num rounded-full bg-wb-s-amber/10 px-1.5 text-xs">{warnings.length}<span className="sr-only"> note{warnings.length === 1 ? "" : "s"}</span></span>}
            </Button>
          )}
          {!readOnly && model && <Button id="wf-add-step" variant="outline" className="wb-press h-10 rounded-full" onClick={addOne}><Plus />Add step</Button>}
        </span>
      </div>
      <Refusal id="wf-why" text={why} />
      {pair && (
        <Button id="wf-both" type="button" variant="outline" className="wb-press h-10 self-start rounded-full px-4" disabled={saving} onClick={() => void save(pair)}>
          Give both to {workspaceName(orgRow, model?.workspace ?? "")}</Button>
      )}
      {tab === "graph" ? (
        // The graph takes all the room the page has. The panel is there only while a step is picked or Details is open:
        // beside the graph where there is room for both, over its right side in a narrower page.
        <div className={cn("relative flex gap-4", !mobile && "min-h-[380px] flex-1")}>
          <div className={cn("relative min-w-0 flex-1 overflow-hidden rounded-2xl border bg-card wb-lift", mobile && "h-[62dvh] min-h-[380px]")} id="wf-graph">
            {model ? (
              <ErrorBoundary name="graph" resetKeys={[id]}>
                <Fetched part={graph}>{({ Graph }) => (
                  <Graph org={org} id={id} steps={steps} edges={edges} start={start} positions={positions} agents={agentNames} selected={sel} readOnly={readOnly}
                    onSelect={(s) => { setSel(s); if (!s) setDetails(false); }} onMoved={moved} onConnect={connect} onEdgeClick={(from) => setSel(from)} />
                )}</Fetched>
              </ErrorBoundary>
            ) : (
              <ErrorState name="workflow-text" title="The text cannot be drawn" body={problems.length ? `${saidLine(problems[0])}. Mend it in the Text tab.` : "Mend it in the Text tab."} action={<Button variant="outline" onClick={() => setTab("text")}>Open the text</Button>} />
            )}
          </div>
          {!mobile && panelOpen && (
            <aside
              onKeyDown={(e) => { if (e.key === "Escape" && !e.defaultPrevented && e.currentTarget.contains(e.target as globalThis.Node)) { e.preventDefault(); closePanel(); } }}
              className="absolute inset-y-3 right-3 w-80 max-w-[62%] overflow-y-auto rounded-2xl border bg-card p-5 wb-lift @min-[56rem]/main:static @min-[56rem]/main:shrink-0" aria-label={step ? "Step details" : "Workflow details"} id="wf-panel">{panel}</aside>
          )}
        </div>
      ) : (
        <TextTab text={text} readOnly={readOnly} problems={problems.map(saidLine)} onChange={(t) => setDraft(t)} />
      )}
      {mobile && (
        <Sheet open={panelOpen} onOpenChange={(o: boolean) => { if (!o) { setSel(null); setDetails(false); } }}>
          <SheetContent side="bottom" className="max-h-[82dvh] overflow-y-auto rounded-t-2xl p-5" showCloseButton={!step}>
            <SheetTitle className="sr-only">{step ? `Step ${step.name}` : "This workflow"}</SheetTitle>
            {panel}
          </SheetContent>
        </Sheet>
      )}
    </Page>
  );
}

function TextTab({ text, readOnly, problems, onChange }: { text: string; readOnly: boolean; problems: string[]; onChange: (t: string) => void }) {
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      {problems.length > 0 && (
        <ul role="alert" className="grid gap-1 rounded-xl bg-destructive/10 p-3 text-sm text-destructive">
          {problems.map((p, i) => <li key={i}>{p}</li>)}
        </ul>
      )}
      <Textarea
        id="wf-text" aria-label="The workflow's file" spellCheck={false} readOnly={readOnly} value={text}
        onChange={(e) => onChange(e.target.value)}
        className={cn("min-h-[320px] resize-y rounded-2xl bg-card p-4 font-mono text-xs leading-relaxed wb-lift", useNarrowPlace() ? "h-[62dvh]" : "flex-1")}
      />
      <p className="text-xs text-muted-foreground">
        This is the file itself{readOnly ? "" : ": what you change here is what Save writes, comments and all"}. The format is in docs/workflows.md.
      </p>
    </div>
  );
}
