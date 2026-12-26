// The workspaces of one organization, on its card of the Organizations page: each with how many projects it has, to
// change or remove, and a new one to add. One that cannot be used says why. Its form is the organization's own, in small:
// its name, what it is for, its standing notes and its limits. A save sends only what was changed in it.
import { useEffect, useState } from "react";
import { AlertTriangle, Layers, Pencil, Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { useConfirm } from "@/components/workbench/confirm";
import { logAction } from "@/components/workbench/log";
import { Field, FormDialog, NAME_FIRST, Refusal, TextInput } from "@/components/app/form";
import { limitChanges, NO_LIMITS, WorkspaceLimits, type Limits } from "@/components/app/limits-field";
import { MarkdownArea } from "@/components/app/markdown-area";
import { BudgetsOf, idleWords } from "@/components/app/budgets-of";
import { ForOthers } from "@/components/app/who-can-use";
import { Choose, type Option } from "../lib/Choose";
import { act, api, EVERY, send } from "../lib/api";
import { budgetForm } from "../lib/budgets";
import { setOrg, type Workspace } from "../lib/org";
import { useBudgets, useOrgAgents, type Budget } from "../lib/queries";
import { go, replace } from "../lib/route";
import { toast } from "../lib/toast";
import { plural } from "../lib/words";
import { useWorkflows } from "../lib/workflows";

// This page shows every organization.
const ALL_BUDGETS = `&org=${EVERY}`;

type Of = Limits & { id: string; name: string };
type Draft = Limits & { id?: string; name: string; about: string; notes: string; agent: string; workflow: string; wrong: { agent?: string; workflow?: string } };
const EMPTY: Draft = { name: "", about: "", notes: "", agent: "", workflow: "", wrong: {}, ...NO_LIMITS };
const draftOf = (w: Workspace): Draft => ({ id: w.id, name: w.name ?? "", about: w.about ?? "", notes: w.notes ?? "", agent: w.agent ?? "", workflow: w.workflow ?? "",
  wrong: { agent: w.agent_problem, workflow: w.workflow_problem }, limits: { ...(w.limits ?? {}) }, only: [] });

/** Whether a file that is not used is a workspace's, which says so itself. */
export const brokenWorkspace = (file: string) => /(^|\/)workspaces\/[^/]+\/workspace\.md$/.test(file);

const pathOf = (org: Of, id?: string) => `/api/orgs/${encodeURIComponent(org.id)}/workspaces${id === undefined ? "" : `/${encodeURIComponent(id)}`}`;

/** What new tasks of the workspace's projects get: an agent and a workflow, of the whole organization or its own. What the
 *  file names stays in the list where it cannot be used any more, with why. */
function NewTasksGet({ org, d, was, onPick }: { org: Of; d: Draft; was: Draft; onPick: (v: { agent?: string; workflow?: string }) => void }) {
  const agents = useOrgAgents(org.id, { staleTime: 0 }), flows = useWorkflows(org.id);
  const mayHave = (its: string | undefined) => !its || its === d.id;
  const list = (all: { id: string; name?: string; about?: string; ok: boolean; workspace?: string }[], none: Option, now: string, why?: string): Option[] => {
    const may = all.filter((x) => x.ok && mayHave(x.workspace)).map((x): Option => [x.id, x.name || x.id, x.about || undefined]);
    return [none, ...may, ...(now && !may.some(([v]) => v === now) ? [[now, `${all.find((x) => x.id === now)?.name || now} (cannot be used)`, why] as Option] : [])];
  };
  const others = (all: { ok: boolean; workspace?: string }[] = []) => all.filter((x) => x.ok && !mayHave(x.workspace)).length;
  const usual = flows.data?.workflows.find((w) => w.default)?.name ?? flows.data?.default;
  const rows = [
    { word: "agent" as const, label: "Agent", q: agents, all: agents.data?.agents, none: ["", "None of its own", "Each project’s own agent, as in no workspace"] as Option },
    { word: "workflow" as const, label: "Workflow", q: flows, all: flows.data?.workflows, none: ["", "None of its own", usual ? `${usual}, the organization’s usual one` : "The organization’s usual one"] as Option },
  ];
  return (
    <div className="grid gap-2" role="group" aria-labelledby="workspace-new-tasks">
      <span id="workspace-new-tasks" className="text-sm font-semibold">New tasks here get</span>
      <p className="-mt-1 text-xs text-muted-foreground">Where neither the task nor its project says another. Tasks made before stay as they are.</p>
      {rows.map(({ word, label, q, all, none }) => {
        const now = d[word], wrong = now === was[word] ? d.wrong[word] : undefined;
        return (
          <div key={word} className="grid gap-1">
            <span className="text-xs font-semibold text-muted-foreground">{label}</span>
            {all ? <Choose id={`workspace-${word}`} name={`workspace-${word}`} label={label} variant="field" className="w-full" value={now} options={list(all, none, now, wrong)} onChange={(v) => onPick({ [word]: v })} />
              : q.isError ? <p role="alert" className="text-xs text-destructive">It did not load: {(q.error as Error).message}</p>
              : <p role="status" className="text-xs text-muted-foreground">Reading what there is…</p>}
            {wrong ? <p id={`workspace-${word}-wrong`} role="alert" className="break-words text-xs text-destructive">{`It cannot be used any more: ${wrong}. Until you choose another, or none, a new task here is refused unless it says its own.`}</p> : null}
          </div>
        );
      })}
      <ForOthers id="workspace-for-others" agents={others(agents.data?.agents)} workflows={others(flows.data?.workflows)} />
    </div>
  );
}

function WorkspaceDialog({ org, draft, onClose, onChanged }: { org: Of; draft: Draft | null; onClose: () => void; onChanged: () => void }) {
  const [d, setD] = useState<Draft>(draft ?? EMPTY);
  const [seen, setSeen] = useState(draft);
  const [busy, setBusy] = useState(false);
  const [missing, setMissing] = useState(false);
  const [why, setWhy] = useState<string | null>(null);
  // The words stay while it closes.
  if (draft !== seen) { setSeen(draft); if (draft) { setD(draft); setMissing(false); setWhy(null); } }
  const save = async () => {
    if (!d.name.trim()) { setMissing(true); return; }
    setBusy(true); setWhy(null);
    const was = seen ?? EMPTY, name = d.name.trim();
    const body = {
      ...(name !== was.name ? { name } : {}), ...(d.about.trim() !== was.about ? { about: d.about.trim() } : {}),
      ...(d.notes !== was.notes ? { notes: d.notes } : {}), ...(d.agent !== was.agent ? { agent: d.agent } : {}), ...(d.workflow !== was.workflow ? { workflow: d.workflow } : {}), limits: limitChanges(was, d).limits,
    };
    const { r, error } = await send(pathOf(org, d.id), body, [["project-workflows"]], d.id ? `Saved ${name}.` : `Added ${name} to ${org.name}. Put projects in it under Projects, below.`);
    setBusy(false); setWhy(error);
    if (r) { onChanged(); onClose(); }
  };
  return (
    <FormDialog id="workspace-form" open={draft !== null} onOpenChange={(open) => { if (!open) onClose(); }} busy={busy} onSubmit={() => void save()}
      title={d.id ? `Edit ${seen?.name ?? d.name}` : `Add a workspace to ${org.name}`} submit={d.id ? "Save" : "Add it"}
      description="A part of your work with projects of its own, such as marketing or research. The side column lists its projects under its name.">
      <Field id="workspace-name" label="Name" error={missing ? NAME_FIRST : null}>
        {(p) => <TextInput {...p} value={d.name} maxLength={60} autoComplete="off" placeholder="e.g. Marketing" onChange={(e) => { setD({ ...d, name: e.target.value }); setMissing(false); setWhy(null); }} />}
      </Field>
      <Field id="workspace-about" label="What it is for" optional>
        {(p) => <TextInput {...p} value={d.about} maxLength={300} autoComplete="off" placeholder="One line, e.g. Campaigns, the newsletter and the shop window" onChange={(e) => setD({ ...d, about: e.target.value })} />}
      </Field>
      <Field id="workspace-notes" label="Standing notes" optional>
        {(p) => <MarkdownArea {...p} rows={5} value={d.notes} onChange={(e) => setD({ ...d, notes: e.target.value })}
          placeholder={`Told to every agent at work on its projects, after the notes of ${org.name}. Your rules still decide what any agent may do.`} />}
      </Field>
      <NewTasksGet org={org} d={d} was={seen ?? EMPTY} onPick={(v) => { setD({ ...d, ...v }); setWhy(null); }} />
      <WorkspaceLimits held={org} was={seen ?? EMPTY} value={d} onChange={(v) => { setD({ ...d, ...v }); setWhy(null); }} />
      <Refusal id="workspace-why" text={why} />
    </FormDialog>
  );
}

/** `asked`: the workspace whose form the page's address asks for. */
export function OrgWorkspaces({ org, list, nameOf, onChanged, asked }: { org: Of; list: Workspace[]; nameOf: (project: number) => string; onChanged: () => void; asked?: string }) {
  const [draft, setDraft] = useState<Draft | null>(null);
  const [dialog, confirm] = useConfirm();
  const budgets = useBudgets({}, ALL_BUDGETS).data?.budgets ?? [];
  const own = (w: Workspace) => (b: Budget) => b.scope === `workspace:${org.id}/${w.id}`;
  useEffect(() => {
    if (!asked) return;
    const w = list.find((x) => x.id === asked);
    if (w?.ok) setDraft(draftOf(w));
    // One that cannot be used has no form: its line says why.
    else document.querySelector(`[data-org="${CSS.escape(org.id)}"] [data-workspace="${CSS.escape(asked)}"]`)?.scrollIntoView({ block: "center" });
    replace("orgs");
  }, [asked]); // eslint-disable-line react-hooks/exhaustive-deps
  const sorted = [...list].sort((a, b) => (a.name ?? a.id).localeCompare(b.name ?? b.id));
  const remove = async (w: Workspace) => {
    const name = w.name ?? w.id;
    const its = w.projects.map(nameOf);
    const yes = await confirm({
      name: "workspace-remove", danger: true, yes: "Remove it", no: "Keep it", title: `Remove ${name} from ${org.name}?`,
      body: its.length ? `It still has ${its.join(", ")}. Put each in another workspace, or in none, first (Projects, below); until then it is not removed.`
        : `Only the workspace goes: no project, task or file of yours is touched.${idleWords(budgets.filter(own(w)))}`,
    });
    if (!yes) return;
    // The answer says when files of the person's are left in its folder.
    const r = await act(() => api<{ said: string }>("POST", `${pathOf(org, w.id)}/remove`));
    if (r) { toast(r.said); onChanged(); }
  };
  return (
    <div className="org-workspaces flex flex-col gap-1.5">
      {sorted.length ? (
        <>
          <h4 className="text-sm font-semibold">Workspaces</h4>
          <ul className="flex flex-col gap-1.5" aria-label={`Workspaces of ${org.name}`}>
            {sorted.map((w) => (
              <li key={w.id} data-workspace={w.id} className="flex min-w-0 items-start gap-2 rounded-xl bg-muted/50 py-1.5 pl-3 pr-1.5 text-sm">
                {w.ok ? <Layers className="mt-1.5 size-4 flex-none text-muted-foreground" aria-hidden /> : <AlertTriangle className="mt-1.5 size-4 flex-none text-destructive" aria-hidden />}
                <div className="min-w-0 flex-1 py-1">
                  <div className="line-clamp-2 break-words font-medium" title={w.name ?? w.id}>{w.name ?? w.id}</div>
                  {w.ok ? <div className="text-xs text-muted-foreground">{w.projects.length ? plural(w.projects.length, "project") : "No project yet"}</div>
                    : <div className="workspace-problem break-words text-xs text-destructive">Cannot be used: {w.problem}. {w.projects.length ? "Its projects are held as strictly as a limit goes until that is put right." : "No project can be put in it until that is put right."}</div>}
                  {w.about ? <div className="line-clamp-2 break-words text-xs text-muted-foreground" title={w.about}>{w.about}</div> : null}
                  {/* The form is the open organization's, so this one is opened first. */}
                  <BudgetsOf className="mt-1" what={w.name ?? w.id} query={ALL_BUDGETS} orgName={() => org.name} counts={(b) => own(w)(b) || b.scope === `org:${org.id}`}
                    onSet={w.ok ? () => void setOrg(org.id).then((open) => { if (open) go(budgetForm({ workspace: w.id })); }) : undefined} />
                </div>
                {w.ok ? <Button variant="ghost" size="icon" className="workspace-edit flex-none" title={`Edit ${w.name}`} aria-label={`Edit the workspace ${w.name} of ${org.name}`}
                  onClick={() => setDraft(draftOf(w))}><Pencil /></Button> : null}
                <Button variant="ghost" size="icon" className="workspace-remove flex-none text-destructive hover:text-destructive" title={`Remove ${w.name ?? w.id}`} aria-label={`Remove the workspace ${w.name ?? w.id} of ${org.name}`}
                  onClick={() => void remove(w)}><Trash2 /></Button>
              </li>
            ))}
          </ul>
        </>
      ) : null}
      <Button variant="ghost" className="workspace-add wb-press h-9 self-start rounded-full" aria-label={`Add a workspace to ${org.name}`} onClick={() => { logAction("workspace.new", { org: org.id }); setDraft({ ...EMPTY }); }}><Plus />Add a workspace</Button>
      <WorkspaceDialog org={org} draft={draft} onClose={() => setDraft(null)} onChanged={onChanged} />
      {dialog}
    </div>
  );
}
