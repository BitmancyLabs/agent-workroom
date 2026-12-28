import { useEffect, useMemo, useState } from "react";
import type { ConfirmAsk } from "@/components/workbench/confirm";
import { api, send } from "../../lib/api";
import { queryClient } from "../../lib/query";
import { toast } from "../../lib/toast";
import { WORKFLOW_KEYS, type Checked, type WorkflowView } from "../../lib/workflows";
import { apply, edgesOf, edit, FlowForm, idleSteps, wordsGone, type Model, type Op, type Step } from "../../lib/workflowText";

const enc = encodeURIComponent;
const modelOf = ({ name, about, workspace, start, stop_new_when_waiting, steps }: Model): Model => ({ name, about, workspace, start, stop_new_when_waiting, steps });

// A workflow's draft text, the version it was made from, the program's reading of it while typing, saving and discarding.
export function useDraft(org: string, id: string, v: WorkflowView | undefined, confirm: (ask: ConfirmAsk) => Promise<boolean>) {
  const [draft, setDraftText] = useState<string | null>(null);
  // The version of the file the draft was made from: Save is refused (409) when the file is not that one any more,
  // also after the page read someone else's save live.
  const [from, setFrom] = useState<string | null>(null);
  const [checked, setChecked] = useState<Checked | null>(null);
  const [saving, setSaving] = useState(false);
  // Why it was not saved, until something is changed again.
  const [why, setWhy] = useState<string | null>(null);
  // Another workflow that has to go to the workspace in the same save, as the refusal says: the two make tasks on each other.
  const [pair, setPair] = useState("");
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

  const problems = dirty ? checked?.problems ?? [] : v?.problems ?? [];
  const warnings = dirty ? checked?.warnings ?? [] : v?.warnings ?? [];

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
  const save = async (afterSave?: () => Promise<unknown>, other = "") => {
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
      await afterSave?.();
      await queryClient.refetchQueries({ queryKey: ["workflow", org, id] });
      setDraft(null); setOwn(null);
    }
    setSaving(false);
  };

  const discard = () => { setDraft(null); setOwn(null); };

  return { text, dirty, model, steps, edges, readOnly, problems, warnings, saving, why, pair, setDraft, change, save, discard };
}
