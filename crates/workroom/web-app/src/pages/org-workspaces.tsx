// The workspaces of one organization, on its card of the Organizations page: each with how many projects it has, to
// change or remove, and a new one to add. One whose file is wrong says what is wrong with it.
import { useState } from "react";
import { AlertTriangle, Layers, Pencil, Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { useConfirm } from "@/components/workbench/confirm";
import { logAction } from "@/components/workbench/log";
import { Field, FormDialog, NAME_FIRST, Refusal, TextInput } from "@/components/app/form";
import { act, api, send } from "../lib/api";
import type { Workspace } from "../lib/org";
import { toast } from "../lib/toast";
import { plural } from "../lib/words";

type Of = { id: string; name: string };
type Draft = { id?: string; name: string; about: string };
const EMPTY: Draft = { name: "", about: "" };

/** Whether a file that is not used is a workspace's, which says so itself. */
export const brokenWorkspace = (file: string) => /(^|\/)workspaces\/[^/]+\/workspace\.md$/.test(file);

const pathOf = (org: Of, id?: string) => `/api/orgs/${encodeURIComponent(org.id)}/workspaces${id === undefined ? "" : `/${encodeURIComponent(id)}`}`;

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
    const body = { name: d.name.trim(), about: d.about.trim() };
    const { r, error } = await send(pathOf(org, d.id), body, [], d.id ? `Saved ${body.name}.` : `Added ${body.name} to ${org.name}. Put projects in it under Projects, below.`);
    setBusy(false); setWhy(error);
    if (r) { onChanged(); onClose(); }
  };
  return (
    <FormDialog id="workspace-form" open={draft !== null} onOpenChange={(open) => { if (!open) onClose(); }} busy={busy} onSubmit={() => void save()}
      title={d.id ? `Edit ${seen?.name ?? d.name}` : `Add a workspace to ${org.name}`} submit={d.id ? "Save" : "Add it"}
      description="A part of your work with projects of its own, such as marketing or research. The side column lists its projects under its name. It changes nothing agents are told or may do.">
      <Field id="workspace-name" label="Name" error={missing ? NAME_FIRST : null}>
        {(p) => <TextInput {...p} value={d.name} maxLength={60} autoComplete="off" placeholder="e.g. Marketing" onChange={(e) => { setD({ ...d, name: e.target.value }); setMissing(false); setWhy(null); }} />}
      </Field>
      <Field id="workspace-about" label="What it is for" optional>
        {(p) => <TextInput {...p} value={d.about} maxLength={300} autoComplete="off" placeholder="One line, e.g. Campaigns, the newsletter and the shop window" onChange={(e) => setD({ ...d, about: e.target.value })} />}
      </Field>
      <Refusal id="workspace-why" text={why} />
    </FormDialog>
  );
}

export function OrgWorkspaces({ org, list, nameOf, onChanged }: { org: Of; list: Workspace[]; nameOf: (project: number) => string; onChanged: () => void }) {
  const [draft, setDraft] = useState<Draft | null>(null);
  const [dialog, confirm] = useConfirm();
  const sorted = [...list].sort((a, b) => (a.name ?? a.id).localeCompare(b.name ?? b.id));
  const remove = async (w: Workspace) => {
    const name = w.name ?? w.id;
    const its = w.projects.map(nameOf);
    const yes = await confirm({
      name: "workspace-remove", danger: true, yes: "Remove it", no: "Keep it", title: `Remove ${name} from ${org.name}?`,
      body: its.length ? `It still has ${its.join(", ")}. Put each in another workspace, or in none, first (Projects, below); until then it is not removed.`
        : "Only the workspace goes: no project, task or file of yours is touched.",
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
                    : <div className="workspace-problem break-words text-xs text-destructive">Not used until its file is mended: {w.problem}</div>}
                  {w.about ? <div className="line-clamp-2 break-words text-xs text-muted-foreground" title={w.about}>{w.about}</div> : null}
                </div>
                {w.ok ? <Button variant="ghost" size="icon" className="workspace-edit flex-none" title={`Edit ${w.name}`} aria-label={`Edit the workspace ${w.name} of ${org.name}`}
                  onClick={() => setDraft({ id: w.id, name: w.name ?? "", about: w.about ?? "" })}><Pencil /></Button> : null}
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
