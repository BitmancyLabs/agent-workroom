import { useEffect, useState } from "react";
import { ArrowRight, CircleAlert, Flag, Plus, Trash2, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { Textarea } from "@/components/ui/textarea";
import { Picker, type PickOption } from "@/components/workbench/picker";
import { cn } from "@/lib/utils";
import { CATEGORY_DOT, CATEGORY_WORDS, nextMoveWords, saidLine, type Said } from "../../lib/workflows";
import { CATEGORIES, commandOf, final, RUN_AGAIN, type Step } from "../../lib/workflowText";
import { Commit, Field, Limit } from "./fields";
import { StepPrompt } from "./PromptDialog";
import { StepReads, StepRuns, type OnAction } from "./StepAgent";
import { actionWords, agentNameOf, agentWorks, factsOf, listsOf, nameIn, ownWorkNote, TRIGGERS } from "./stepWords";

// What the person edits of one step, and what the step does, said in words (stepWords.ts). Keys the panel has no field for
// (show, actions) are shown here and changed in the text. The prompt is picked here, and its file written.

type OnAgain = (trigger: string, at: number, on: boolean) => void;
type OutcomeEdits = {
  onOutcome: (word: string, to: string) => void; onRename: (word: string, to: string) => void; onDrop: (word: string) => void; onAddOutcome: () => void;
};

export function StepPanel({ org, workflow, step, steps, start, agents, readOnly, problems, warnings, onName, onKey, onAction, onAgain, onStart, onRemove, onClose, ...outcomes }: {
  org: string; workflow: string; step: Step; steps: Step[]; start: string; agents: PickOption[]; readOnly: boolean; problems: Said[]; warnings: Said[];
  onName: (v: string) => void; onKey: (key: string, v: unknown) => void; onStart: () => void; onAction: OnAction; onAgain: OnAgain;
  onRemove: () => void; onClose?: () => void;
} & OutcomeEdits) {
  const agentName = agentNameOf(step, agents), ownWork = ownWorkNote(step, steps);
  return (
    <div className="flex flex-col gap-5" data-panel="step">
      <StepHead step={step} onClose={onClose} />
      <StepNotes problems={problems} warnings={warnings} />
      <Field label="Name" htmlFor="wf-step-name">
        <Commit id="wf-step-name" label="Step name" value={step.name} onCommit={onName} disabled={readOnly} />
      </Field>
      <StepAbout value={step.about ?? ""} readOnly={readOnly} onCommit={(v) => onKey("about", v)} />
      <Field label="Kind of step" hint="It decides where the column stands on the board. Done and stopped are final.">
        <Picker name="wf-category" label="Kind of step" value={step.category}
          options={CATEGORIES.map((c) => ({ value: c, label: CATEGORY_WORDS[c], description: c }))}
          onChange={(v) => !readOnly && onKey("category", v)} />
      </Field>
      <Field label="Agent" hint={agents.length ? "Who works on an item in this step. None: the item's own agent." : "This organization has no named agents yet."}>
        <Picker name="wf-agent" label="Agent" value={step.agent ?? ""} placeholder="None"
          options={[{ value: "", label: "None", description: "the item's own agent" }, ...agents]}
          onChange={(v) => !readOnly && onKey("agent", v)} />
      </Field>
      {ownWork && (
        <p id="wf-reads-own" role="note" className="-mt-3 flex items-start gap-1.5 text-xs text-foreground"><CircleAlert className="mt-px size-3.5 shrink-0 text-wb-s-amber" aria-hidden />
          {ownWork}</p>
      )}
      <StepPrompt org={org} workflow={workflow} step={step.id} path={step.prompt} readOnly={readOnly}
        onPick={(p) => onKey("prompt", p)} />
      <StepRuns step={step} agentName={agentName} readOnly={readOnly} onAction={onAction} />
      {agentWorks(step) && <StepReads step={step} readOnly={readOnly} onKey={onKey} />}
      <div className="flex items-center justify-between gap-3">
        <Label htmlFor="wf-manual" className="text-sm">People may move items here by hand</Label>
        <Switch id="wf-manual" checked={step.manual !== false} disabled={readOnly}
          onCheckedChange={(c: boolean) => onKey("manual", c ? undefined : false)} />
      </div>
      {/* What has ended stays in a final step, so it has no limit; one a file gives it can be emptied here. */}
      {(!final(step) || step.max_items !== undefined) && (
        <Limit id="wf-max-items" label="Most items here at once" value={step.max_items} disabled={readOnly} onCommit={(v) => onKey("max_items", v)}
          hint="With so many here, the workflow keeps the next ones where they are until there is room. What you move goes through. Empty: no limit." />
      )}
      {step.next_move && (
        <p id="wf-next-move" data-next-move={step.next_move} className="text-sm">
          <span className="text-muted-foreground">Next move: </span>{nextMoveWords(step.next_move, agentName)}
          <span className="block text-xs text-muted-foreground">Worked out from what the step does when an item comes in.</span>
        </p>
      )}
      {step.id === start
        ? <p className="inline-flex items-center gap-1.5 text-sm text-muted-foreground"><Flag className="size-4 text-primary" />New items start here.</p>
        : !readOnly && <Button variant="outline" className="wb-press h-9 w-fit rounded-full" onClick={onStart}><Flag />Start new items here</Button>}
      <StepOutcomes step={step} steps={steps} readOnly={readOnly} {...outcomes} />
      <StepDoes step={step} steps={steps} readOnly={readOnly} onAgain={onAgain} />
      {!readOnly && (
        <Button variant="destructive" className="wb-press h-9 w-fit rounded-full" onClick={onRemove}><Trash2 />Remove step</Button>
      )}
    </div>
  );
}

function StepHead({ step, onClose }: { step: Step; onClose?: () => void }) {
  return (
    <div className="flex items-start gap-2">
      <span aria-hidden className={cn("mt-2 size-2.5 shrink-0 rounded-full", CATEGORY_DOT[step.category] ?? "bg-muted-foreground")} />
      <div className="min-w-0 flex-1">
        <h2 className="truncate text-balance font-display text-lg font-bold tracking-tight">{step.name || step.id}</h2>
        <p className="font-mono text-xs text-muted-foreground">{step.id}</p>
      </div>
      {onClose && <Button variant="ghost" size="icon" aria-label="Close the step" onClick={onClose}><X /></Button>}
    </div>
  );
}

function StepNotes({ problems, warnings }: { problems: Said[]; warnings: Said[] }) {
  return (
    <>
      {problems.length > 0 && (
        <ul role="alert" className="grid gap-1 rounded-lg bg-destructive/10 p-3 text-xs text-destructive">
          {problems.map((p, i) => <li key={i}>{saidLine(p)}</li>)}
        </ul>
      )}
      {warnings.length > 0 && (
        <ul id="wf-step-notes" role="note" className="grid gap-1 rounded-lg bg-muted/60 p-3 text-xs text-foreground">
          {warnings.map((p, i) => <li key={i} className="flex items-start gap-1.5"><CircleAlert className="mt-px size-3.5 shrink-0 text-wb-s-amber" aria-hidden />{p.text}</li>)}
        </ul>
      )}
    </>
  );
}

function StepOutcomes({ step, steps, readOnly, onOutcome, onRename, onDrop, onAddOutcome }: { step: Step; steps: Step[]; readOnly: boolean } & OutcomeEdits) {
  const targets: PickOption[] = steps.map((s) => ({ value: s.id, label: s.name || s.id, description: s.id }));
  const outcomes = Object.entries(step.outcomes ?? {});
  return (
    <section className="grid grid-cols-1 gap-2" aria-label="Outcomes">
      <div className="flex items-center gap-2">
        <h3 className="text-balance text-xs font-semibold text-muted-foreground">Outcomes</h3>
        <span className="wb-num text-xs text-muted-foreground">{outcomes.length}</span>
      </div>
      <p className="text-xs text-muted-foreground">The words that end this step, each with the step it leads to. Drag from the dot under a box to another box to add one.</p>
      {outcomes.map(([word, to]) => (
        <div key={word} className="flex min-w-0 items-center gap-1.5" data-outcome={word}>
          <div className="w-24 shrink-0"><Commit id={`wf-word-${word}`} label={`Outcome word ${word}`} value={word} mono onCommit={(v) => v && onRename(word, v)} disabled={readOnly} /></div>
          <ArrowRight className="size-4 shrink-0 text-muted-foreground" aria-hidden />
          <div className="min-w-0 flex-1 overflow-hidden"><Picker name="wf-outcome-to" label={`Where ${word} leads`} value={String(to)} options={targets} onChange={(v) => !readOnly && onOutcome(word, v)} /></div>
          {!readOnly && <Button variant="ghost" size="icon" className="shrink-0" aria-label={`Remove the outcome ${word}`} onClick={() => onDrop(word)}><X /></Button>}
        </div>
      ))}
      {!readOnly && <Button variant="outline" className="wb-press h-9 w-fit rounded-full" onClick={onAddOutcome}><Plus />Add outcome</Button>}
    </section>
  );
}

function StepDoes({ step, steps, readOnly, onAgain }: { step: Step; steps: Step[]; readOnly: boolean; onAgain: OnAgain }) {
  const on = listsOf(step), facts = factsOf(step, steps);
  if (!on.length && !facts.length) return null;
  return (
    <section className="grid grid-cols-1 gap-2" aria-label="What the step does">
      <h3 className="text-balance text-xs font-semibold text-muted-foreground">What it does</h3>
      {on.map(([trigger, list]) => (
        <div key={trigger} className="rounded-lg bg-muted/60 p-3 text-sm">
          <div className="font-medium">{TRIGGERS[trigger] ?? trigger}</div>
          <ol className="mt-1 list-decimal pl-5 text-muted-foreground">
            {(Array.isArray(list) ? list : []).map((a, i) => (
              <li key={i}>{actionWords(a, nameIn(steps))}
                {commandOf(a) && <RunAgain id={`wf-again-${trigger}-${i + 1}`} on={commandOf(a)![RUN_AGAIN] === true} readOnly={readOnly} onChange={(c) => onAgain(trigger, i, c)} />}
              </li>
            ))}
          </ol>
        </div>
      ))}
      {facts.length > 0 && (
        <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-sm">
          {facts.map(([k, v, figures]) => <div key={k} className="contents"><dt className="text-muted-foreground">{k}</dt><dd className="min-w-0 break-words">{figures ? <span className="wb-num">{v}</span> : v}</dd></div>)}
        </dl>
      )}
      <p className="text-xs text-muted-foreground">Change the rest in the Text tab.</p>
    </section>
  );
}

// Whether a command may run once more, from the start, when a restart of Workroom cut it (docs/workflows.md).
function RunAgain({ id, on, readOnly, onChange }: { id: string; on: boolean; readOnly: boolean; onChange: (on: boolean) => void }) {
  return (
    <div className="my-1.5 grid gap-1 text-foreground">
      <div className="flex items-center justify-between gap-3">
        <Label htmlFor={id} className="text-sm">Safe to run again if Workroom restarts in the middle</Label>
        <Switch id={id} checked={on} disabled={readOnly} aria-describedby={`${id}-about`} onCheckedChange={onChange} />
      </div>
      <p id={`${id}-about`} className="text-xs text-muted-foreground">{on ? "It starts over by itself then. Not for a command that sends, publishes or pays: that would happen twice." : "Off: a command that was cut waits for you."}</p>
    </div>
  );
}

// What the step is for, in one line: its definition, shown beside its name in the graph and on the board.
function StepAbout({ value, readOnly, onCommit }: { value: string; readOnly: boolean; onCommit: (v: string) => void }) {
  const [v, setV] = useState(value);
  useEffect(() => setV(value), [value]);
  return (
    <Field label="What it is for" htmlFor="wf-step-about" hint="One line, shown beside the step's name. Optional.">
      <Textarea id="wf-step-about" value={v} disabled={readOnly} rows={2} maxLength={300} placeholder="An agent drafts the work from the brief"
        onChange={(e) => setV(e.target.value)}
        onBlur={() => { const t = v.trim().replace(/\s+/g, " "); if (t !== value) onCommit(t); }} />
    </Field>
  );
}
