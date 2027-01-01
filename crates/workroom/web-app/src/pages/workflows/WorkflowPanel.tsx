// What the person edits of the workflow itself, while no step is picked.
import { useEffect, useState } from "react";
import { Textarea } from "@/components/ui/textarea";
import { Picker } from "@/components/workbench/picker";
import { canChoose, WHO, WhoCanUse } from "@/components/app/who-can-use";
import type { Org } from "../../lib/org";
import { saidLine, type Said } from "../../lib/workflows";
import type { Step } from "../../lib/workflowText";
import { Commit, Field, Limit } from "./fields";

export function WorkflowPanel({ who, name, about, start, stopNew, steps, readOnly, problems, warnings, onTop }: {
  // Whose it is, where that can be chosen.
  who: { org: Org | undefined; value: string } | null;
  name: string; about: string; start: string; stopNew?: number; steps: Step[]; readOnly: boolean; problems: Said[]; warnings: Said[];
  onTop: (key: string, v: string | number) => void;
}) {
  const [a, setA] = useState(about);
  useEffect(() => setA(about), [about]);
  return (
    <div className="flex flex-col gap-5" data-panel="workflow">
      <div>
        <h2 className="text-balance font-display text-lg font-bold tracking-tight">This workflow</h2>
        <p className="text-sm text-muted-foreground">Pick a box to change that step.</p>
      </div>
      {problems.length > 0 && (
        <div role="alert" className="grid gap-1 rounded-lg bg-destructive/10 p-3 text-xs text-destructive">
          <span className="font-semibold">Not saved as it is:</span>
          <ul className="grid gap-1">{problems.map((p, i) => <li key={i}>{saidLine(p)}</li>)}</ul>
        </div>
      )}
      {warnings.length > 0 && (
        <ul className="grid gap-1 rounded-lg bg-wb-s-amber/10 p-3 text-xs text-foreground">
          {warnings.map((p, i) => <li key={i}>{saidLine(p)}</li>)}
        </ul>
      )}
      <Field label="Name" htmlFor="wf-name"><Commit id="wf-name" label="Workflow name" value={name} onCommit={(v) => v && onTop("name", v)} disabled={readOnly} /></Field>
      <Field label="About" htmlFor="wf-about">
        <Textarea id="wf-about" value={a} disabled={readOnly} rows={2} onChange={(e) => setA(e.target.value)}
          onBlur={() => a.trim() !== about && onTop("about", a.trim().replace(/\s+/g, " "))} />
      </Field>
      {who && canChoose(who.org, who.value) && (
        <Field label={WHO}><WhoCanUse name="wf-who" org={who.org} value={who.value} disabled={readOnly} onChange={(v) => onTop("workspace", v)} /></Field>
      )}
      <Field label="New items start in">
        <Picker name="wf-start" label="New items start in" value={start}
          options={steps.map((s) => ({ value: s.id, label: s.name || s.id, description: s.id }))}
          onChange={(v) => !readOnly && onTop("start", v)} />
      </Field>
      <Limit id="wf-stop-new" label="Start nothing new while this many wait for you" value={stopNew} disabled={readOnly} onCommit={(v) => onTop("stop_new_when_waiting", v)}
        hint="Counted in each project. What has begun goes on, and what you start yourself starts. Empty: no limit." />
    </div>
  );
}
