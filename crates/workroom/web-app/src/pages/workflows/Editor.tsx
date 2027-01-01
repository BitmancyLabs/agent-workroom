import { useEffect, useState } from "react";
import type { ReactNode } from "react";
import { ArrowLeft, Copy, MoreHorizontal, Plus, Save, Settings2, Trash2, Undo2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { Sheet, SheetContent, SheetTitle } from "@/components/ui/sheet";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Textarea } from "@/components/ui/textarea";
import { useConfirm } from "@/components/workbench/confirm";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import type { PickOption } from "@/components/workbench/picker";
import { ErrorBoundary } from "@/components/workbench/error-boundary";
import { useNarrowPlace } from "@/hooks/use-narrow";
import { cn } from "@/lib/utils";
import { later } from "@/lib/later";
import { Fetched } from "@/components/app/fetched";
import { Refusal } from "@/components/app/form";
import { workspaceName } from "@/components/app/who-can-use";
import { send } from "../../lib/api";
import type { Org } from "../../lib/org";
import { useOrgAgents } from "../../lib/queries";
import { useNav, useRoute } from "../../lib/route";
import { toast } from "../../lib/toast";
import { saidLine, useWorkflow, WORKFLOW_KEYS, workflowPlace, type Said, type WorkflowTab, type WorkflowView } from "../../lib/workflows";
import { DEFAULT_ID, FOLLOWS, freeWord, newId, renamable, runsCheck, STARTS, type Edge, type Model, type Op, type Step } from "../../lib/workflowText";
import { Page } from "../Page";
import type { Positions } from "./layout";
import { StepPanel } from "./StepPanel";
import { WorkflowPanel } from "./WorkflowPanel";
import { useDraft } from "./useDraft";
import { usePositions } from "./usePositions";

// The graph (React Flow, most of its weight) is a file of its own, ui-graph.js, fetched the first time a Graph tab is shown.
const graph = later("ui-graph.js", () => import("./Graph"));
const enc = encodeURIComponent;

// One workflow: the graph, the step being changed, and the text.
export function Editor({ org, orgRow, id, onBack, onCopy }: { org: string; orgRow: Org | undefined; id: string; onBack: () => void; onCopy: (from: string) => void }) {
  const q = useWorkflow(org, id);
  const agentsQ = useOrgAgents(org);
  const mobile = useNarrowPlace();
  const [dialog, confirm] = useConfirm();
  const v = q.data;
  const draft = useDraft(org, id, v, confirm);
  const box = usePositions(org, id, v);
  const { text, dirty, model, steps, edges, readOnly, problems, warnings, saving, why, pair, setDraft, change, discard } = draft;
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
  // A step picked that is not in the steps any more (removed here or in the text, or a link to one that is gone) is
  // not left in the address.
  useEffect(() => {
    if (model && sel && !model.steps.some((s) => s.id === sel)) setSel(null);
  }, [model, sel]); // eslint-disable-line react-hooks/exhaustive-deps

  const save = (other = "") => draft.save(() => box.saveLayout(box.positions).catch(() => {}), other);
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
    box.placeNew(sid, steps, edges, start, sel);
    change({ op: "add", step: sid, name: "New step", category: "active" });
    setSel(sid);
    setTab("graph");
  };
  const connect = (from: string, to: string) => {
    const s = steps.find((x) => x.id === from);
    change({ op: "outcome", step: from, word: freeWord(Object.keys(s?.outcomes ?? {})), to });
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
    box.renameStep(s.id, to);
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

  const showDetails = () => { setSel(null); setDetails(true); };
  // Closed from inside, the panel leaves the keyboard at the button that opens it, not nowhere. That goes first: a field
  // that is left keeps what was typed in it.
  const closePanel = () => { document.getElementById("wf-details")?.focus(); setSel(null); setDetails(false); };
  const panelOpen = tab === "graph" && (step !== null || details);
  const panel = (
    <EditorPanel org={org} orgRow={orgRow} id={id} v={v} model={model} step={step} steps={steps} start={start} agents={agents}
      readOnly={readOnly} problems={problems} warnings={warnings} onName={named} onKey={keyed} change={change} onRemove={dropStep} onClose={closePanel} />
  );

  return (
    <Page
      wide fill={!mobile}
      title={<span className="flex min-w-0 items-center gap-2"><span className="truncate">{model?.name || v.name || id}</span></span>}
      purpose={readOnly
        ? "The built-in workflow: it is not changed. Copy it to make one of your own."
        : "Steps are boxes and outcomes are arrows. Drag the boxes anywhere; they stay where you put them."}
      actions={<EditorActions readOnly={readOnly} dirty={dirty} saving={saving} ok={v.ok} onBack={back} onDiscard={discard} onSave={() => void save()} onCopy={() => onCopy(id)} onRemove={removeWorkflow} />}
    >
      {dialog}
      <EditorToolbar id={id} tab={tab} dirty={dirty} readOnly={readOnly} hasModel={!!model} problems={problems} warnings={warnings}
        panelOpen={panelOpen} hasStep={!!step} details={details} onTab={setTab} onDetails={showDetails} onCloseDetails={() => setDetails(false)} onAdd={addOne} />
      <Refusal id="wf-why" text={why} />
      {pair && (
        <Button id="wf-both" type="button" variant="outline" className="wb-press h-10 self-start rounded-full px-4" disabled={saving} onClick={() => void save(pair)}>
          Give both to {workspaceName(orgRow, model?.workspace ?? "")}</Button>
      )}
      {tab === "graph" ? (
        <EditorGraph org={org} id={id} model={model} steps={steps} edges={edges} start={start} positions={box.positions} agentNames={agentNames}
          sel={sel} readOnly={readOnly} mobile={mobile} panelOpen={panelOpen} hasStep={!!step} problems={problems} panel={panel}
          onSelect={(s) => { setSel(s); if (!s) setDetails(false); }} onMoved={box.moved} onConnect={connect} onEdgeClick={(from) => setSel(from)}
          onTextTab={() => setTab("text")} onClosePanel={closePanel} />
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

function EditorActions({ readOnly, dirty, saving, ok, onBack, onDiscard, onSave, onCopy, onRemove }: {
  readOnly: boolean; dirty: boolean; saving: boolean; ok: boolean;
  onBack: () => Promise<void>; onDiscard: () => void; onSave: () => void; onCopy: () => void; onRemove: () => Promise<void>;
}) {
  return (
    <div className="flex flex-wrap items-center gap-2">
      <Button variant="ghost" className="h-10 rounded-full" onClick={() => void onBack()}><ArrowLeft />All workflows</Button>
      {dirty && <Button variant="outline" className="wb-press h-10 rounded-full" onClick={onDiscard}><Undo2 />Discard</Button>}
      {!readOnly && (
        <Button id="wf-save" variant={dirty ? "default" : "outline"} className={cn("wb-press h-10 rounded-full px-4", dirty && "wb-glow")} disabled={!dirty || saving} onClick={onSave}>
          <Save />{saving ? "Saving…" : dirty ? "Save" : "Saved"}
        </Button>
      )}
      <DropdownMenu>
        <DropdownMenuTrigger render={<Button variant="ghost" size="icon" className="size-10" aria-label="More for this workflow" />}><MoreHorizontal /></DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="w-48">
          <DropdownMenuItem disabled={!ok} onClick={onCopy}><Copy />Copy</DropdownMenuItem>
          {!readOnly && <DropdownMenuItem variant="destructive" onClick={() => void onRemove()}><Trash2 />Remove</DropdownMenuItem>}
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  );
}

function EditorToolbar({ id, tab, dirty, readOnly, hasModel, problems, warnings, panelOpen, hasStep, details, onTab, onDetails, onCloseDetails, onAdd }: {
  id: string; tab: WorkflowTab; dirty: boolean; readOnly: boolean; hasModel: boolean; problems: Said[]; warnings: Said[];
  panelOpen: boolean; hasStep: boolean; details: boolean;
  onTab: (t: WorkflowTab) => void; onDetails: () => void; onCloseDetails: () => void; onAdd: () => void;
}) {
  const problemsWords = `${problems.length} problem${problems.length === 1 ? "" : "s"}`;
  return (
    <div className="flex flex-wrap items-center gap-2">
      <Tabs value={tab} onValueChange={(t) => onTab(t as WorkflowTab)}>
        <TabsList>
          <TabsTrigger value="graph" id="wf-tab-graph" className="px-3">Graph</TabsTrigger>
          <TabsTrigger value="text" id="wf-tab-text" className="px-3">Text</TabsTrigger>
        </TabsList>
      </Tabs>
      <span className="font-mono text-xs text-muted-foreground">{id}.yaml</span>
      {dirty && <span className="rounded-full bg-wb-s-amber/10 px-2 py-0.5 text-xs font-medium text-foreground">Not saved</span>}
      {problems.length > 0 && (tab === "graph" ? (
        // What they are stands in the workflow's panel; the Text tab says them itself.
        <Button id="wf-problems" variant="ghost" size="sm" className="rounded-full bg-destructive/10 px-3 text-xs text-destructive wb-num hover:bg-destructive/20 hover:text-destructive" onClick={onDetails}>{problemsWords}</Button>
      ) : <span className="rounded-full bg-destructive/10 px-2 py-0.5 text-xs font-medium text-destructive wb-num">{problemsWords}</span>)}
      <span className="ml-auto flex gap-2">
        {tab === "graph" && (
          <Button id="wf-details" variant="outline" className="h-10 rounded-full" aria-expanded={panelOpen && !hasStep} onClick={() => { if (hasStep || !details) onDetails(); else onCloseDetails(); }}>
            <Settings2 />Details{warnings.length > 0 && <span className="wb-num rounded-full bg-wb-s-amber/10 px-1.5 text-xs">{warnings.length}<span className="sr-only"> note{warnings.length === 1 ? "" : "s"}</span></span>}
          </Button>
        )}
        {!readOnly && hasModel && <Button id="wf-add-step" variant="outline" className="wb-press h-10 rounded-full" onClick={onAdd}><Plus />Add step</Button>}
      </span>
    </div>
  );
}

function EditorGraph({ org, id, model, steps, edges, start, positions, agentNames, sel, readOnly, mobile, panelOpen, hasStep, problems, panel, onSelect, onMoved, onConnect, onEdgeClick, onTextTab, onClosePanel }: {
  org: string; id: string; model: Model | null; steps: Step[]; edges: Edge[]; start: string;
  positions: Positions; agentNames: Record<string, string>; sel: string | null; readOnly: boolean; mobile: boolean;
  panelOpen: boolean; hasStep: boolean; problems: Said[]; panel: ReactNode;
  onSelect: (s: string | null) => void; onMoved: (p: Positions) => void;
  onConnect: (from: string, to: string) => void; onEdgeClick: (from: string) => void; onTextTab: () => void; onClosePanel: () => void;
}) {
  // The graph takes all the room the page has. The panel is there only while a step is picked or Details is open:
  // beside the graph where there is room for both, over its right side in a narrower page.
  return (
    <div className={cn("relative flex gap-4", !mobile && "min-h-[380px] flex-1")}>
      <div className={cn("relative min-w-0 flex-1 overflow-hidden rounded-2xl border bg-card wb-lift", mobile && "h-[62dvh] min-h-[380px]")} id="wf-graph">
        {model ? (
          <ErrorBoundary name="graph" resetKeys={[id]}>
            <Fetched part={graph}>{({ Graph }) => (
              <Graph org={org} id={id} steps={steps} edges={edges} start={start} positions={positions} agents={agentNames} selected={sel} readOnly={readOnly}
                onSelect={onSelect} onMoved={onMoved} onConnect={onConnect} onEdgeClick={onEdgeClick} />
            )}</Fetched>
          </ErrorBoundary>
        ) : (
          <ErrorState name="workflow-text" title="The text cannot be drawn" body={problems.length ? `${saidLine(problems[0])}. Mend it in the Text tab.` : "Mend it in the Text tab."} action={<Button variant="outline" onClick={onTextTab}>Open the text</Button>} />
        )}
      </div>
      {!mobile && panelOpen && (
        <aside
          onKeyDown={(e) => { if (e.key === "Escape" && !e.defaultPrevented && e.currentTarget.contains(e.target as globalThis.Node)) { e.preventDefault(); onClosePanel(); } }}
          className="absolute inset-y-3 right-3 w-80 max-w-[62%] overflow-y-auto rounded-2xl border bg-card p-5 wb-lift @min-[56rem]/main:static @min-[56rem]/main:shrink-0" aria-label={hasStep ? "Step details" : "Workflow details"} id="wf-panel">{panel}</aside>
      )}
    </div>
  );
}

function EditorPanel({ org, orgRow, id, v, model, step, steps, start, agents, readOnly, problems, warnings, onName, onKey, change, onRemove, onClose }: {
  org: string; orgRow: Org | undefined; id: string; v: WorkflowView; model: Model | null; step: Step | null; steps: Step[]; start: string;
  agents: PickOption[]; readOnly: boolean; problems: Said[]; warnings: Said[];
  onName: (s: Step, n: string) => void; onKey: (s: Step, k: string, val: string | number | boolean | string[] | undefined) => void;
  change: (o: Op | Op[]) => boolean; onRemove: (s: Step) => Promise<void>; onClose: () => void;
}) {
  if (!step) {
    // The built-in one and default.yaml are what every project may get, so neither is one workspace's.
    return (
      <WorkflowPanel who={model && !readOnly && id !== DEFAULT_ID ? { org: orgRow, value: model.workspace ?? "" } : null} name={model?.name ?? v.name ?? id} about={model?.about ?? ""} start={start} stopNew={model?.stop_new_when_waiting} steps={steps}
        readOnly={readOnly || !model} problems={problems} warnings={warnings} onTop={(k, val) => change({ op: "top", key: k as "name", value: val })} />
    );
  }
  return (
    <StepPanel
      org={org} workflow={id} step={step} steps={steps} start={start} agents={agents} readOnly={readOnly}
      problems={problems.filter((p) => p.step === step.id)}
      warnings={runsCheck(step) ? warnings.filter((p) => p.step === step.id) : []}
      onName={(n) => n && onName(step, n)}
      onKey={(k, val) => onKey(step, k, val as string | number | boolean | string[] | undefined)}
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
      onRemove={() => void onRemove(step)}
      onClose={onClose}
    />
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
