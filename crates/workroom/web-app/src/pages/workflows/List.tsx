import { useEffect, useMemo, useState } from "react";
import type { UseQueryResult } from "@tanstack/react-query";
import { Copy, FolderGit2, MoreHorizontal, Plus, Trash2, Workflow as WorkflowIcon } from "lucide-react";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { useConfirm } from "@/components/workbench/confirm";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import { Picker } from "@/components/workbench/picker";
import { cn } from "@/lib/utils";
import { send } from "../../lib/api";
import { FormDialog } from "@/components/app/form";
import { useAppState } from "../../lib/appState";
import { projectsIn, usableWorkspaces, type LookedAt } from "../../lib/here";
import { ForWorkspace, listedFor, LookAtWorkspace } from "@/components/app/who-can-use";
import type { Org } from "../../lib/org";
import { toast } from "../../lib/toast";
import { getsWords, WORKFLOW_KEYS, useProjectsFor, useProjectWorkflows, useWorkflows, type Listed, type ProjectWorkflow } from "../../lib/workflows";
import { OtherOrgs } from "../OtherOrgs";
import { Page } from "../Page";

const enc = encodeURIComponent;
type Project = { id: number; name: string; workspace?: string };

function useOrgProjects(org: string): Project[] {
  const st = useAppState();
  return useMemo(() => projectsIn(st, org).map((p: Project) => ({ id: p.id, name: p.name, workspace: p.workspace })), [st, org]);
}

// `asked`: a workflow that the address asks to use for a project (`?use=ID&project=N`), or to use no longer: that form opens.
export function List({ org, orgName, orgs, look, asked, onAsked, onOpen, onNew }: {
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
  const [missing, setMissing] = useState(false);
  const projects = uses.data ?? [];
  const which = useProjectsFor(org, workflow?.id, projects);
  const q = uses.data ? which : uses;
  const may = projects.filter((x) => which.data?.includes(x.id) || (which.data && String(x.id) === asked && x.workflow === workflow?.id));
  const at = may.find((x) => String(x.id) === asked) ?? (may.length === 1 ? may[0] : undefined);
  const first = at ? String(at.id) : "";
  useEffect(() => { setPick(first); setMissing(false); }, [workflow, first]);
  const p = may.find((x) => String(x.id) === pick);
  const gives = p && giver(p.id);
  // Named for this project, or none: what it gets without one of its own again.
  const use = async (id: string) => {
    if (!p) return;
    const { r } = await send(`/api/projects/${p.id}/settings`, id ? { key: "workflow", value: id } : { key: "workflow", unset: true }, WORKFLOW_KEYS);
    if (r) onClose();
  };
  return (
    <FormDialog id="wf-use" submitId="wf-use-go" open={workflow !== null} onOpenChange={(o) => !o && onClose()} onSubmit={() => { if (!workflow) return; if (!p) { setMissing(may.length > 0); return; } void use(workflow.id); }}
      title={`Use ${workflow?.name ?? workflow?.id} for a project`} submit="Use it"
      description="New tasks of the project get it. Tasks made before keep the one they were made with."
      extra={p?.workflow ? <Button type="button" variant="ghost" className="mr-auto h-10 rounded-full px-4" onClick={() => void use("")}>{gives ? `Back to ${gives}’s workflow` : "Back to the default"}</Button> : null}>
      {q.isPending ? <LoadingRows rows={1} label="Reading which projects may use it" />
        : q.error ? <ErrorState title="Which projects may use it could not be read" body={(q.error as Error).message} onRetry={() => void q.refetch()} />
        : !may.length ? <p className="text-sm text-muted-foreground">No project here may use it now.</p>
        : <div className="grid gap-1.5">
            <Picker name="wf-use-project" label="Project" value={pick} onChange={(v) => { setPick(v); setMissing(false); }}
              options={may.map((x) => ({ value: String(x.id), label: x.name, description: getsWords(x.gets) }))} />
            {missing ? <p id="wf-use-missing" role="alert" className="text-xs font-medium text-destructive">Choose the project first.</p> : null}
          </div>}
    </FormDialog>
  );
}
