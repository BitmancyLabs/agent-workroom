// Organizations: folders of agents, their standing notes and workflows of your own. Each is a card with what it holds
// and what is wrong with its files; one is open at a time (the side column's switcher), and each project is in one.
// Workroom decides nothing about the work an organization does: the words here say what it is for, never how to work.
import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { AlertTriangle, ArrowRight, Bot, Building2, FolderGit2, FolderPlus, Layers, Pencil, Plus, Trash2, Workflow } from "lucide-react";
import { Button } from "@/components/ui/button";
import { MarkdownArea } from "@/components/app/markdown-area";
import { EmptyState } from "@/components/workbench/empty-state";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import { Picker } from "@/components/workbench/picker";
import { useConfirm } from "@/components/workbench/confirm";
import { logAction } from "@/components/workbench/log";
import { cn } from "@/lib/utils";
import { Field, FormDialog, NAME_FIRST, TextInput } from "@/components/app/form";
import { act, api, at } from "../lib/api";
import { LoginsField, useLogins } from "./org-logins";
import { brokenWorkspace, OrgWorkspaces } from "./org-workspaces";
import { reloadSoon, useAppState, useStateOfAll } from "../lib/appState";
import { isChatProject } from "../lib/chats";
import { setOrg, useEveryOrg, useOrg, type Org } from "../lib/org";
import { queryClient } from "../lib/query";
import { go, place } from "../lib/route";
import { againWorkflows, useWorkflowExamples, type Listed } from "../lib/workflows";
import { toast } from "../lib/toast";
import { usableWorkspaces } from "../lib/here";
import { workspaceOptions } from "../lib/workspaces";
import { Choose } from "../lib/Choose";
import { LIMIT_KEYS, valueWords } from "../lib/levels";
import { RULE_WORDS, settingWords, useSettingWords } from "../lib/settingWords";
import { openProjectDialog } from "../views/AddProject";
import { Page } from "./Page";

type Problem = { file: string; problem: string };
type OrgRow = Omit<Org, "problems" | "agents" | "name"> & { name: string | null; problem?: string; problems: Problem[]; agents: { ok: boolean }[] };
type Draft = { id?: string; name: string; about: string; notes: string; limits?: Record<string, string> };

// What each limit may hold a value to: the words stricter than no limit at all (docs/agents.md, "Limits only narrow").
const LIMIT_WORDS: Record<string, string[]> = {
  "rules.edits": ["ask", "deny"], "rules.commands": ["ask", "deny"], "rules.read_commands": ["ask"], "rules.other_tools": ["ask", "deny"],
  "messages.reach": ["project", "family", "off"], "sessions.reach": ["project", "family", "off"], "sandbox.off": ["never", "attended"],
};
const limitLabel = (key: string) => RULE_WORDS[key]?.[0] ?? settingWords(key)?.label ?? key;
const limitWords = (key: string, w: string) => key === "rules.read_commands" && w === "ask" ? "Asks as other commands do" : valueWords(settingWords(key), w);

const again = () => {
  void queryClient.invalidateQueries({ queryKey: ["orgs"] });
  void queryClient.invalidateQueries({ queryKey: ["org-workflows"] });
  void queryClient.invalidateQueries({ queryKey: ["org-agents"] });
  void queryClient.invalidateQueries({ queryKey: ["named-agents"] });
};
const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

// The workflows of an organization's own folder; the built-in ones every organization has are not counted.
function useWorkflowCount(org: OrgRow) {
  return useQuery<number>({
    queryKey: ["org-workflows", org.id], enabled: org.ok, staleTime: 10_000,
    queryFn: () => api("GET", `/api/orgs/${org.id}/workflows`).then((v) => (v.workflows ?? []).filter((w: { builtin?: boolean }) => !w.builtin).length),
  });
}

function Count({ icon: Ic, n, words }: { icon: typeof Bot; n: number | string; words: string }) {
  return (
    <span className="inline-flex items-center gap-1.5 text-muted-foreground">
      <Ic className="size-3.5" aria-hidden /><span className="wb-num font-semibold text-foreground">{n}</span>{words}
    </span>
  );
}

function OrgCard({ o, current, nameOf, onEdit, onRemove, delay }: { o: OrgRow; current: boolean; nameOf: (project: number) => string; onEdit: () => void; onRemove: () => void; delay: number }) {
  const wf = useWorkflowCount(o);
  const name = o.name ?? o.id;
  const agents = o.agents.filter((a) => a.ok).length;
  // A workspace's own file is said at the workspace.
  const problems = o.problems.filter((p) => !(o.ok && brokenWorkspace(p.file)));
  const open = () => { logAction("org.open", { id: o.id }); void setOrg(o.id).then((open) => open && go(place("agents", [o.id]))); };
  return (
    <article data-org={o.id} style={{ animationDelay: `${delay}ms` }}
      className={cn("wb-enter wb-lift flex min-w-0 flex-col gap-3 rounded-2xl border bg-card p-5", current && "border-primary/40")}>
      <div className="flex min-w-0 items-start gap-3">
        <span className={cn("grid size-10 flex-none place-items-center rounded-xl", o.ok ? "bg-primary/10 text-primary" : "bg-destructive/10 text-destructive")}>
          {o.ok ? <Building2 className="size-5" /> : <AlertTriangle className="size-5" />}
        </span>
        <div className="min-w-0 flex-1">
          <h3 className="org-name line-clamp-2 break-words text-balance font-display text-lg font-bold tracking-tight" title={name}>{name}</h3>
          <div className="flex flex-wrap items-center gap-x-2 gap-y-1 font-mono text-xs text-muted-foreground">
            <span className="truncate">{o.id}</span>
            {o.builtin ? <span className="rounded-full bg-muted px-2 py-0.5">Built-in</span> : null}
            {current ? <span className="rounded-full bg-primary/10 px-2 py-0.5 text-primary">Open now</span> : null}
          </div>
        </div>
      </div>
      <p className="org-about text-pretty text-sm text-muted-foreground">
        {o.about || (o.ok ? "No line yet on what it is for. Edit adds one." : "")}
      </p>
      {o.ok ? (
        <div className="flex flex-wrap gap-x-4 gap-y-1 text-sm">
          <Count icon={Bot} n={agents} words={agents === 1 ? " agent" : " agents"} />
          <Count icon={FolderGit2} n={o.projects.length} words={o.projects.length === 1 ? " project" : " projects"} />
          <Count icon={Workflow} n={wf.data ?? (wf.isError ? "?" : "…")} words={wf.data === 1 ? " workflow of its own" : " workflows of its own"} />
        </div>
      ) : null}
      {o.ok && Object.keys(o.limits ?? {}).length ? (
        <ul className="org-limits space-y-0.5 text-sm" aria-label="Limits for every project in it">
          {LIMIT_KEYS.filter((k) => o.limits?.[k]).map((k) => (
            <li key={k} data-limit={k} className="min-w-0 break-words"><span className="text-muted-foreground">{limitLabel(k)}: </span>at most {limitWords(k, o.limits![k])}</li>
          ))}
        </ul>
      ) : null}
      {problems.length ? (
        <div className="org-problems rounded-xl bg-destructive/10 p-3 text-sm" role="note">
          <div className="mb-1 font-semibold text-destructive">{o.ok ? `${plural(problems.length, "file")} not used` : "This organization is not used until its file is mended"}</div>
          <ul className="space-y-1">
            {problems.map((p) => (
              <li key={p.file + p.problem} className="min-w-0 break-words"><span className="font-mono text-xs">{p.file}</span>: {p.problem}</li>
            ))}
          </ul>
        </div>
      ) : null}
      {o.ok ? <OrgWorkspaces org={{ id: o.id, name }} list={o.workspaces ?? []} nameOf={nameOf} onChanged={again} /> : null}
      <div className="mt-auto flex flex-wrap items-center gap-2 pt-1">
        {o.ok ? (
          <Button className={cn("org-open wb-press h-9 rounded-full px-4", !current && "wb-glow")} variant={current ? "outline" : "default"} onClick={open}>
            {current ? "Show its agents" : "Open"}<ArrowRight />
          </Button>
        ) : null}
        {o.ok ? <Button variant="ghost" className="org-edit wb-press h-9 rounded-full" onClick={onEdit}><Pencil />Edit</Button> : null}
        {o.builtin
          ? <span className="text-xs text-muted-foreground">Stays: it is the settings folder itself.</span>
          : <Button variant="ghost" className="org-remove wb-press h-9 rounded-full text-destructive hover:text-destructive" onClick={onRemove}><Trash2 />Remove</Button>}
      </div>
    </article>
  );
}

function OrgDialog({ draft, onClose }: { draft: Draft | null; onClose: () => void }) {
  const [d, setD] = useState<Draft>(draft ?? { name: "", about: "", notes: "" });
  const [busy, setBusy] = useState(false);
  const [missing, setMissing] = useState(false);
  const [seen, setSeen] = useState(draft);
  // A new one may start from an example organization: its words fill the form, and its example workflows come along.
  const [example, setExample] = useState("");
  const starts = useWorkflowExamples().data?.orgs ?? [];
  // The logins a new one may use, picked here rather than all of them.
  const logins = useLogins(draft !== null && !draft.id);
  if (draft !== seen) { setSeen(draft); setD(draft ?? { name: "", about: "", notes: "" }); setMissing(false); setExample(""); }
  const startFrom = (id: string) => {
    const x = starts.find((e) => e.id === id);
    setExample(id); setMissing(false);
    setD(x ? { ...d, name: x.name, about: x.about, notes: x.notes } : { ...d, name: "", about: "", notes: "" });
  };
  const save = async () => {
    if (busy) return;
    if (!d.name.trim()) { setMissing(true); document.getElementById("org-name")?.focus(); return; }
    setBusy(true);
    // Every limit goes, an empty word taking one out, so the file says what the form shows.
    const limits = Object.fromEntries(LIMIT_KEYS.map((k) => [k, d.limits?.[k] ?? ""]));
    const body = { name: d.name.trim(), about: d.about.trim(), notes: d.notes, limits, ...(example && !d.id ? { example } : {}), ...logins.body };
    const r = await act(() => api("POST", d.id ? `/api/orgs/${d.id}` : "/api/orgs", body),
      d.id ? `Saved ${body.name}.` : example ? `Made ${body.name}, with example workflows to start from.` : `Made ${body.name}.`);
    setBusy(false);
    if (r) { again(); onClose(); }
  };
  return (
    <FormDialog id="org-form" submitId="org-save" open={draft !== null} onOpenChange={(open) => { if (!open) onClose(); }} busy={busy || logins.loading} busyText={logins.loading ? "Reading your accounts…" : undefined} onSubmit={() => void save()}
      title={d.id ? `Edit ${draft?.name || d.id}` : "New organization"} submit={d.id ? "Save" : "Make it"}
      description={<>A folder for a set of agents and the notes they all work by: a studio, a newsroom, a research desk. You decide
        how its work goes{example ? ": it starts with the example's workflows, yours to change." : "; it starts with no workflow of its own."}</>}>
      {!d.id && starts.length ? (
        <div id="org-start" role="group" aria-label="Start from" className="flex flex-wrap items-center gap-1.5">
          <span className="mr-1 text-sm text-muted-foreground">Start from</span>
          {[{ id: "", name: "Nothing" }, ...starts].map((x) => (
            <Button key={x.id || "none"} type="button" size="sm" variant={example === x.id ? "default" : "outline"} data-start={x.id || "none"}
              aria-pressed={example === x.id} onClick={() => startFrom(x.id)}>{x.name}</Button>
          ))}
        </div>
      ) : null}
      <Field id="org-name" label="Name" error={missing ? NAME_FIRST : null}>
        {(p) => <TextInput {...p} value={d.name} maxLength={60} autoComplete="off" placeholder="e.g. Newsroom"
          onChange={(e) => { setD({ ...d, name: e.target.value }); setMissing(false); }} />}
      </Field>
      <Field id="org-about" label="What it is for">
        {(p) => <TextInput {...p} value={d.about} maxLength={300} autoComplete="off" placeholder="One line, e.g. Drafts and checks the weekly letter"
          onChange={(e) => setD({ ...d, about: e.target.value })} />}
      </Field>
      <Field id="org-notes" label="Standing notes">
        {(p) => <MarkdownArea {...p} rows={5} value={d.notes} onChange={(e) => setD({ ...d, notes: e.target.value })}
          placeholder="Told to every agent at work in it, before its own instructions. Your rules still decide what any agent may do." />}
      </Field>
      <LoginsField logins={logins} />
      <fieldset id="org-limits" className="flex flex-col gap-2">
        <legend className="text-sm font-medium">Limits for every project in it</legend>
        <p className="text-xs text-muted-foreground">The most its agents may do, whatever a project or this computer allows. A limit only makes things stricter: a project set to ask stays at ask.</p>
        {LIMIT_KEYS.map((k) => (
          <div key={k} className="flex min-w-0 flex-wrap items-center justify-between gap-2" data-limit={k}>
            <span className="min-w-0 text-sm">{limitLabel(k)}{k === "sandbox.off" ? <span className="block text-xs text-muted-foreground">Holds for this whole computer, not only for this organization: what runs without a sandbox can reach everything on it.</span> : null}</span>
            <Choose id={`org-limit-${k.replace(".", "-")}`} name={`org-limit-${k}`} variant="field" className="w-56" label={limitLabel(k)}
              options={[["", "No limit"], ...LIMIT_WORDS[k].map((w): [string, string] => [w, `At most: ${limitWords(k, w)}`])]}
              value={d.limits?.[k] ?? ""} onChange={(w) => setD({ ...d, limits: { ...(d.limits ?? {}), [k]: w } })} />
          </div>
        ))}
      </fieldset>
    </FormDialog>
  );
}

// A project that names a workflow for its new tasks cannot take it along to another organization: the program refuses
// a move to one that has no such workflow, as no task of it could be made there. The move asks which of that
// organization's workflows its new tasks get, or none (that organization's default), and names it around the move: the
// workflow is unset, the project moved, then the one picked named (the one it had is named again if the move is refused).
// A folder of another organization that the project's own settings show its agents stays shown: a setting is the person's
// to change, so it is said.
type Moved = { still_shown?: string[] };
const stays = (r: Moved | null | undefined) => {
  if (r?.still_shown?.length) toast(`Its own settings (agent.extra_ro) still show its agents ${r.still_shown.join(", ")}, which holds another organization's project. Take it out in the project's settings if they should not read it.`, true);
};
type Moving = { id: number; name: string; from: string; to: string; toName: string; workflow: string };
function MoveDialog({ moving, onClose }: { moving: Moving | null; onClose: () => void }) {
  const q = useQuery<{ default: string; workflows: Listed[] }>({ queryKey: ["workflows", moving?.to ?? ""], enabled: !!moving,
    queryFn: () => api("GET", `/api/orgs/${encodeURIComponent(moving?.to ?? "")}/workflows`) });
  const list = (q.data?.workflows ?? []).filter((w) => w.ok);
  const [pick, setPick] = useState("");
  const [busy, setBusy] = useState(false);
  // The same workflow, when the organization it goes to has one by that id; else none.
  useEffect(() => setPick(list.some((w) => w.id === moving?.workflow) ? moving?.workflow ?? "" : ""), [moving, q.data]); // eslint-disable-line react-hooks/exhaustive-deps
  const named = (id: string) => list.find((w) => w.id === id)?.name ?? id;
  const options = [
    { value: "", label: "None", description: q.data ? `${moving?.toName}'s default: ${named(q.data.default)}` : `${moving?.toName}'s default` },
    ...list.filter((w) => !w.default).map((w) => ({ value: w.id, label: w.name ?? w.id, description: w.about || `${w.steps ?? 0} steps` })),
  ];
  const settings = (org: string, body: unknown) => api("POST", at(org, `/api/projects/${moving?.id}/settings`), body);
  const move = async () => {
    if (!moving || busy) return;
    setBusy(true);
    try {
      await settings(moving.from, { key: "workflow", unset: true });
      let moved: Moved;
      try { moved = await settings(moving.from, { key: "org", value: moving.to }) as Moved; } catch (e) {
        await settings(moving.from, { key: "workflow", value: moving.workflow }).catch(() => {});
        throw e;
      }
      if (pick) await settings(moving.to, { key: "workflow", value: pick });
      toast(`Its next tasks are made in ${moving.toName}, with ${pick ? named(pick) : `its default workflow`}.`);
      stays(moved);
      onClose();
    } catch (e) { toast((e as Error).message, true); } finally {
      setBusy(false);
      again();
      againWorkflows();
      reloadSoon();
    }
  };
  return (
    <FormDialog id="org-move" submitId="org-move-go" open={moving !== null} onOpenChange={(o) => !o && onClose()} onSubmit={() => void move()} busy={busy} busyText="Moving…"
      title={`Move ${moving?.name ?? ""} to ${moving?.toName ?? ""}`} submit="Move it"
      description={`Its new tasks get the workflow ${moving?.workflow ?? ""}, which is not ${moving?.toName ?? ""}'s to give. Pick one of ${moving?.toName ?? ""}'s workflows for them, or none for its default. Tasks made before keep the workflow and organization they were made with.`}>
      {q.isPending ? <LoadingRows rows={1} label="Reading its workflows" />
        : q.error ? <ErrorState title="Its workflows could not be read" body={(q.error as Error).message} onRetry={() => void q.refetch()} />
        : <Picker name="org-move-workflow" label="Workflow for its new tasks" options={options} value={pick} onChange={setPick} />}
    </FormDialog>
  );
}

// Which organization each project is in: one menu per project.
function ProjectsIn({ orgs, st }: { orgs: OrgRow[]; st: ReturnType<typeof useStateOfAll> }) {
  const projects: { id: number; name: string; path: string; kind: string; org?: string; workspace?: string }[] = (st?.projects ?? []).filter((p: { id: number }) => !isChatProject(st, p.id));
  const options = orgs.filter((o) => o.ok).map((o) => ({ value: o.id, label: o.name ?? o.id, description: o.about || undefined, icon: Building2 }));
  const orgOf = (id: number) => orgs.find((o) => o.projects.includes(id))?.id ?? "default";
  const [moving, setMoving] = useState<Moving | null>(null);
  const move = async (id: number, org: string) => {
    if (org === orgOf(id)) return;
    const name = orgs.find((o) => o.id === org)?.name ?? org;
    // A workflow the project names goes with it only where that organization has it: the move asks which instead.
    const own = await api("GET", at(orgOf(id), `/api/projects/${id}/settings`)).then((s) => (s.workflow as string | null) ?? "").catch(() => "");
    if (own) return setMoving({ id, name: projects.find((p) => p.id === id)?.name ?? "", from: orgOf(id), to: org, toName: name, workflow: own });
    const r = await act(() => api<Moved>("POST", at(orgOf(id), `/api/projects/${id}/settings`), { key: "org", value: org }), `Its next tasks are made in ${name}.`);
    if (r) { again(); stays(r); }
  };
  const into = async (p: { id: number; name: string }, o: OrgRow, workspace: string) => {
    const name = (o.workspaces ?? []).find((w) => w.id === workspace)?.name;
    const r = await act(() => api("POST", at(o.id, `/api/projects/${p.id}/settings`), { key: "workspace", value: workspace }),
      name ? `${p.name} is in ${name} (${o.name ?? o.id}) now.` : `${p.name} is in no workspace now.`);
    if (r) again();
  };
  return (
    <section id="org-projects" className="flex flex-col gap-3">
      <MoveDialog moving={moving} onClose={() => setMoving(null)} />
      <div>
        <h2 className="text-balance font-display text-xl font-bold tracking-tight">Projects</h2>
        <p className="max-w-prose text-sm text-muted-foreground">
          Each project is in one organization. Its new tasks are made there and can be started as that organization's agents;
          tasks made before keep the one they were made in. When a project moves, what you always allowed in it is asked
          again, and folders are no longer shared between it and projects of another organization.
        </p>
      </div>
      <div className="wb-lift rounded-2xl border bg-card">
        {!st ? <LoadingRows rows={2} label="Reading your projects" />
          : !projects.length ? (
            <EmptyState icon={<FolderGit2 className="size-5" />} title="No projects yet" body="A project is a folder agents work in. Add one, then put it in an organization here."
              action={<Button variant="outline" className="wb-press h-9 rounded-full" onClick={() => openProjectDialog()}><FolderPlus />Add a project</Button>} />
          ) : (
            <ul className="divide-y">
              {projects.map((p) => { const o = orgs.find((x) => x.id === orgOf(p.id)); return (
                <li key={p.id} data-project={p.id} className="flex flex-wrap items-center gap-x-4 gap-y-2 px-5 py-3">
                  <span className="grid size-8 flex-none place-items-center rounded-lg bg-muted text-muted-foreground"><FolderGit2 className="size-4" /></span>
                  <span className="min-w-0 flex-1">
                    <span className="block truncate font-semibold">{p.name}</span>
                    <span className="block truncate font-mono text-xs text-muted-foreground" title={p.path}>{p.path}</span>
                  </span>
                  <span className="project-org w-full min-[641px]:w-64">
                    <Picker name="project-org" label={`Organization of ${p.name}`} options={options} value={orgOf(p.id)} onChange={(v) => void move(p.id, v)} />
                  </span>
                  {/* Its workspace, where its organization has one; a word that names one that cannot be used can be taken out here. */}
                  {o?.ok && (o.workspaces?.length || p.workspace) ? (
                    <span className="project-workspace w-full min-[641px]:w-56">
                      <Picker name="project-workspace" label={`Workspace of ${p.name} in ${o.name ?? o.id}`} options={workspaceOptions(usableWorkspaces(o), p.workspace, "No workspace").map(([value, label, description]) => ({ value, label, description, icon: Layers }))}
                        value={p.workspace ?? ""} onChange={(v) => { if (v !== (p.workspace ?? "")) void into(p, o, v); }} />
                    </span>
                  ) : null}
                </li>
              ); })}
            </ul>
          )}
      </div>
    </section>
  );
}

export default function OrgsPage() {
  useSettingWords();
  const app = useAppState();
  const q = useEveryOrg();
  const st = useStateOfAll(true);
  const nameOf = (id: number): string => (st?.projects ?? []).find((p: { id: number }) => p.id === id)?.name ?? `project ${id}`;
  const { id: currentId } = useOrg();
  const [draft, setDraft] = useState<Draft | null>(null);
  const [confirmDialog, confirm] = useConfirm();
  const orgs = (q.data?.orgs ?? []) as unknown as OrgRow[];
  const remove = async (o: OrgRow) => {
    const name = o.name ?? o.id;
    const agents = o.agents.length;
    const yes = await confirm({
      name: "org-remove", danger: true, yes: "Remove it", no: "Keep it",
      title: `Remove ${name}?`,
      body: o.projects.length
        ? `It still has ${plural(o.projects.length, "project")}. Put each in another organization first (Projects, below); until then it is not removed.`
        : `Its org.md${agents ? ` and its ${plural(agents, "agent")}' files` : ""} are deleted${o.workspaces?.length ? `, and its ${plural(o.workspaces.length, "workspace")} with it` : ""}; the record keeps what each said. Other files you keep in its folder, such as workflows, are left as they are.`,
    });
    if (!yes) return;
    const r = await act(() => api<{ said?: string }>("POST", `/api/orgs/${o.id}/remove`), `Removed ${name}.`);
    if (r) {
      if (o.id === currentId) void setOrg("default");
      again();
    }
  };
  return (
    <Page title="Organizations"
      purpose="An organization is a folder of agents and the notes they all work by: a studio, a newsroom, a research desk. Put each project in one. How the work goes is yours to decide; an organization only keeps its agents and notes together."
      actions={<Button id="org-new" className="wb-glow wb-press h-9 rounded-full px-4" onClick={() => { logAction("org.new"); setDraft({ name: "", about: "", notes: "" }); }}><Plus />New organization</Button>}>
      {app?.agent?.some_open ? <p id="orgs-open" role="note" className="rounded-2xl bg-wb-s-amber/10 px-4 py-3 text-sm">The sandbox is off for some work on this computer. Its agents run as you, so they can read and change the files of every organization here. An organization's limit on working without a sandbox turns it back on for the whole computer.</p> : null}
      {q.isError ? (
        <div className="rounded-2xl border bg-card"><ErrorState name="orgs" title="Your organizations didn’t load" body={(q.error as Error).message} onRetry={() => void q.refetch()} /></div>
      ) : !q.data ? (
        <div className="rounded-2xl border bg-card"><LoadingRows rows={3} label="Reading your organizations" /></div>
      ) : !orgs.length ? (
        <div className="rounded-2xl border bg-card">
          <EmptyState icon={<Building2 className="size-5" />} title="No organizations yet"
            body="Make one for each set of agents that works by its own notes. Every project is in the built-in one until you move it."
            action={<Button className="wb-press h-9 rounded-full" onClick={() => setDraft({ name: "", about: "", notes: "" })}><Plus />New organization</Button>} />
        </div>
      ) : (
        <div id="org-list" className="grid gap-4 grid-cols-[repeat(auto-fill,minmax(min(100%,20rem),1fr))]">
          {orgs.map((o, i) => (
            <OrgCard key={o.id} o={o} current={o.id === currentId} nameOf={nameOf} delay={Math.min(i, 6) * 40}
              onEdit={() => setDraft({ id: o.id, name: o.name ?? "", about: o.about ?? "", notes: o.notes ?? "", limits: { ...(o.limits ?? {}) } })}
              onRemove={() => void remove(o)} />
          ))}
        </div>
      )}
      {q.data ? <ProjectsIn orgs={orgs} st={st} /> : null}
      {q.data?.folder ? <p className="font-mono text-xs text-muted-foreground">Each organization other than the built-in one is a folder in <span className="break-all">{q.data.folder}</span>. You can edit its files by hand; a change made there is not in the record.</p> : null}
      <OrgDialog draft={draft} onClose={() => setDraft(null)} />
      {confirmDialog}
    </Page>
  );
}
