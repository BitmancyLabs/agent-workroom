import { useEffect, useState, type ReactNode } from "react";
import { ArrowRight, Check, CircleAlert, Flag, Plus, Trash2, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { Textarea } from "@/components/ui/textarea";
import { Picker, type PickOption } from "@/components/workbench/picker";
import { canChoose, WHO, WhoCanUse } from "@/components/app/who-can-use";
import { cn } from "@/lib/utils";
import type { Org } from "../../lib/org";
import { ACCESS_WORDS, accessOf, CATEGORY_DOT, CATEGORY_WORDS, nextMoveWords, saidLine, type Access, type Said } from "../../lib/workflows";
import { CATEGORIES, commandOf, FOLLOWS, final, has, idleSteps, plain, readsItsOwn, RUN_AGAIN, STARTS, startsAgent, type Step } from "../../lib/workflowText";
import { StepPrompt } from "./PromptDialog";

// What the person edits of one step, and what the step does, said in words. Keys the panel has no field for
// (show, actions) are shown here and changed in the text. The prompt is picked here, and its file written.
// The two actions that make a step's agent work (start it when an item comes in; follow the word it reports) are
// switches here while each is all its list holds: nothing else starts an agent (docs/workflows.md).

const TRIGGERS: Record<string, string> = {
  enter: "When an item comes in", turn_end: "When its agent's turn ends", comment: "When you write to the item",
  children_done: "When the items it made have all ended", unblocked: "When every task that blocks it has ended",
};

const ACCESS_ID: Record<Access, string> = { write: "wf-writes", read: "wf-reads", try: "wf-tries" };

function actionWords(a: unknown, nameOf: (id: string) => string): string {
  if (typeof a === "string") {
    return ({ start_agent: "start the step's agent", use_outcome: "follow the outcome that was reported", wait_for_person: "wait for you", run_check: "wait for the project's check, and follow what it says", run_quick_check: "wait for the project's quick check, and follow what it says" } as Record<string, string>)[a] ?? a;
  }
  if (a && typeof a === "object") {
    const o = a as Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
    if (typeof o.move_to === "string") return `move to ${nameOf(o.move_to)}`;
    if (o.run_command) {
      const run = Array.isArray(o.run_command.run) ? o.run_command.run.join(" ") : "";
      return `run “${run}”${o.run_command.timeout ? ` (at most ${o.run_command.timeout} s)` : ""}`;
    }
    if (Array.isArray(o.create_items)) {
      const titles = o.create_items.map((i: { title?: string }) => i?.title).filter(Boolean);
      return `make ${o.create_items.length} item${o.create_items.length === 1 ? "" : "s"}${titles.length ? `: ${titles.join(", ")}` : ""}`;
    }
  }
  return JSON.stringify(a);
}

function Field({ label, htmlFor, children, hint }: { label: string; htmlFor?: string; children: ReactNode; hint?: ReactNode }) {
  return (
    <div className="grid grid-cols-1 gap-1.5">
      <Label htmlFor={htmlFor} className="text-xs font-semibold text-muted-foreground">{label}</Label>
      {children}
      {hint && <p className="text-xs text-muted-foreground">{hint}</p>}
    </div>
  );
}

// A text field that changes the text when the person leaves it or presses Enter, not with each letter.
function Commit({ id, value, onCommit, label, mono, numeric, placeholder, disabled }: { id: string; value: string; onCommit: (v: string) => void; label: string; mono?: boolean; numeric?: boolean; placeholder?: string; disabled?: boolean }) {
  const [v, setV] = useState(value);
  useEffect(() => setV(value), [value]);
  const done = () => { if (v.trim() !== value) onCommit(v.trim()); };
  return (
    <Input id={id} aria-label={label} value={v} disabled={disabled} placeholder={placeholder} inputMode={numeric ? "numeric" : undefined} className={cn("h-9", mono && "font-mono text-xs")}
      onChange={(e) => setV(e.target.value)} onBlur={done} onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); done(); } }} />
  );
}

// A limit: a whole number, or empty for none. What is no such number goes into the text as it is, and the program says
// what is wrong with it.
function Limit({ id, label, hint, value, onCommit, disabled }: { id: string; label: string; hint: string; value: number | undefined; onCommit: (v: string | number) => void; disabled?: boolean }) {
  return (
    <Field label={label} htmlFor={id} hint={hint}>
      <Commit id={id} label={label} value={value === undefined ? "" : String(value)} placeholder="No limit" numeric disabled={disabled}
        onCommit={(v) => onCommit(/^\d{1,9}$/.test(v) ? Number(v) : v)} />
    </Field>
  );
}

export function StepPanel({ org, workflow, step, steps, start, agents, readOnly, problems, warnings, onName, onKey, onAction, onAgain, onStart, onOutcome, onRename, onDrop, onAddOutcome, onRemove, onClose }: {
  org: string; workflow: string; step: Step; steps: Step[]; start: string; agents: PickOption[]; readOnly: boolean; problems: Said[]; warnings: Said[];
  onName: (v: string) => void; onKey: (key: string, v: unknown) => void; onStart: () => void;
  onAction: (a: typeof STARTS | typeof FOLLOWS, on: boolean) => void;
  onAgain: (trigger: string, at: number, on: boolean) => void;
  onOutcome: (word: string, to: string) => void; onRename: (word: string, to: string) => void; onDrop: (word: string) => void;
  onAddOutcome: () => void; onRemove: () => void; onClose?: () => void;
}) {
  const nameOf = (id: string) => steps.find((s) => s.id === id)?.name || id;
  const targets: PickOption[] = steps.map((s) => ({ value: s.id, label: s.name || s.id, description: s.id }));
  const outcomes = Object.entries(step.outcomes ?? {});
  // A switch for each of the two actions where it is the whole of its list; any other list is shown in words below.
  const switches = final(step) ? [] : [STARTS, FOLLOWS].filter((a) => plain(step, a));
  const on = Object.entries(step.on ?? {}).filter(([t]) => !switches.some((a) => a.trigger === t));
  const idle = idleSteps([step]).length > 0;
  // What its agent may do, and the check beside it, are asked where an agent is started.
  const works = !final(step) && startsAgent(step), access = accessOf(step.access), reads = access === "read", beside = !!step.beside?.length;
  const quick = !!step.beside?.includes("run_quick_check"), full = beside && !quick;
  const anew = step.conversation === "new", settles = step.stop_rest_on ?? [];
  const settle = (word: string) => {
    const next = settles.includes(word) ? settles.filter((w) => w !== word) : [...settles, word];
    onKey("stop_rest_on", next.length ? next : undefined);
  };
  const agentName = step.agent ? agents.find((a) => a.value === step.agent)?.label ?? step.agent : "";
  const own = readsItsOwn(steps, step).map((s) => `“${s.name || s.id}”`).join(" and ");
  const facts: [string, ReactNode][] = [];
  if (step.access && !works) facts.push(["Its agent", ACCESS_WORDS[access].pick]);
  if (step.show?.length) facts.push(["Its agent is also shown", step.show.map((s) => ({ diff: "the change", last_message: "the last agent's message", command_output: "the last command's output", check: "how the project's check stands", notes: "each earlier step's note", since_last: "what changed since this step last looked" } as Record<string, string>)[s] ?? s).join(", ")]);
  if (step.independent_of?.length) facts.push(["Done by another agent and model than", step.independent_of.map(nameOf).join(", ")]);
  if (step.max_visits !== undefined) facts.push(["At most", <span className="wb-num">{step.max_visits} {step.max_visits === 1 ? "try" : "tries"}, counted from your last decision</span>]);
  if (step.on_cap) facts.push(["Then it goes to", nameOf(step.on_cap)]);
  if (step.on_stall) facts.push([`After ${step.stall_after} with nothing running`, `it goes to ${nameOf(step.on_stall)}`]);
  return (
    <div className="flex flex-col gap-5" data-panel="step">
      <div className="flex items-start gap-2">
        <span aria-hidden className={cn("mt-2 size-2.5 shrink-0 rounded-full", CATEGORY_DOT[step.category] ?? "bg-muted-foreground")} />
        <div className="min-w-0 flex-1">
          <h2 className="truncate text-balance font-display text-lg font-bold tracking-tight">{step.name || step.id}</h2>
          <p className="font-mono text-xs text-muted-foreground">{step.id}</p>
        </div>
        {onClose && <Button variant="ghost" size="icon" aria-label="Close the step" onClick={onClose}><X /></Button>}
      </div>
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
      {own && (
        <p id="wf-reads-own" role="note" className="-mt-3 flex items-start gap-1.5 text-xs text-foreground"><CircleAlert className="mt-px size-3.5 shrink-0 text-wb-s-amber" aria-hidden />
          {`The same agent works in ${own}, so here it reads its own work${anew ? "" : ", in the same conversation"}. Pick another agent for a fresh look.`}</p>
      )}
      <StepPrompt org={org} workflow={workflow} step={step.id} path={step.prompt} readOnly={readOnly}
        onPick={(p) => onKey("prompt", p)} />
      {switches.length > 0 && (
        <section className="grid grid-cols-1 gap-3" aria-label="When its agent works" data-part="step-runs">
          {switches.includes(STARTS) && (
            <div className="grid gap-1">
              <div className="flex items-center justify-between gap-3">
                <Label htmlFor="wf-starts" className="text-sm">Start {agentName ? agentName : "its agent"} when an item comes in</Label>
                <Switch id="wf-starts" checked={has(step, STARTS)} disabled={readOnly} onCheckedChange={(c: boolean) => onAction(STARTS, c)} />
              </div>
              {idle
                ? <p id="wf-starts-idle" role="note" className="flex items-start gap-1.5 text-xs text-foreground"><CircleAlert className="mt-px size-3.5 shrink-0 text-wb-s-amber" aria-hidden />
                    {`Off, so nothing starts ${agentName || "an agent"} here: an item that comes in waits until you write to it.`}</p>
                : <p className="text-xs text-muted-foreground">{has(step, STARTS) ? (agentName ? "It is given the step's prompt and the item." : "With no agent picked, the item's own agent starts, with the step's prompt.") : "Off: an item here waits for you."}</p>}
            </div>
          )}
          {switches.includes(FOLLOWS) && (
            <div className="grid gap-1">
              <div className="flex items-center justify-between gap-3">
                <Label htmlFor="wf-follows" className="text-sm">Follow the outcome its agent reports</Label>
                <Switch id="wf-follows" checked={has(step, FOLLOWS)} disabled={readOnly} onCheckedChange={(c: boolean) => onAction(FOLLOWS, c)} />
              </div>
              <p className="text-xs text-muted-foreground">{has(step, FOLLOWS)
                ? "The agent is told the outcome words below and ends with one; the item goes where it leads. No word, and the item waits for you."
                : "Off: when its turn ends the item stays here, and you choose an outcome."}</p>
            </div>
          )}
        </section>
      )}
      {works && (
        <section className="grid grid-cols-1 gap-3" aria-label="What its agent may do" data-part="step-reads">
          <div role="radiogroup" aria-labelledby="wf-access" className="grid gap-2">
            <p id="wf-access" className="text-xs font-semibold text-muted-foreground">What its agent does with the work</p>
            {(Object.keys(ACCESS_WORDS) as Access[]).map((a) => (
              <Label key={a} htmlFor={ACCESS_ID[a]} className="flex items-start gap-2.5 text-sm">
                <input id={ACCESS_ID[a]} type="radio" name="wf-access" className="mt-0.5 size-4 flex-none accent-primary" checked={access === a} disabled={readOnly}
                  onChange={() => onKey("access", a === "write" ? undefined : a)} />
                <span className="grid gap-0.5">
                  <span>{ACCESS_WORDS[a].pick}</span>
                  {access === a && <span className="text-xs font-normal text-muted-foreground">{ACCESS_WORDS[a].about}</span>}
                </span>
              </Label>
            ))}
          </div>
          <div className="grid gap-1">
            <div className="flex items-center justify-between gap-3">
              <Label htmlFor="wf-anew" className="text-sm">Start a new conversation each time</Label>
              <Switch id="wf-anew" checked={anew} disabled={readOnly} onCheckedChange={(c: boolean) => onKey("conversation", c ? "new" : undefined)} />
            </div>
            <p className="text-xs text-muted-foreground">{anew ? "It is told the item again and remembers nothing of its earlier turns."
              : access !== "write" ? "Off: after another agent's turn it starts a new one by itself."
              : "Off: when an item comes back within an hour, the agent that wrote the work still knows it."}</p>
          </div>
          {(beside || (reads && has(step, FOLLOWS))) && (
            <div className="grid gap-1">
              <div className="flex items-center justify-between gap-3">
                <Label htmlFor="wf-beside" className="text-sm">Run the project's check at the same time</Label>
                <Switch id="wf-beside" checked={full} disabled={readOnly} onCheckedChange={(c: boolean) => onKey("beside", c ? ["run_check"] : undefined)} />
              </div>
              <div className="flex items-center justify-between gap-3">
                <Label htmlFor="wf-beside-quick" className="text-sm">Run the project's quick check at the same time</Label>
                <Switch id="wf-beside-quick" checked={quick} disabled={readOnly} onCheckedChange={(c: boolean) => onKey("beside", c ? ["run_quick_check"] : undefined)} />
              </div>
              <p className="text-xs text-muted-foreground">{!beside ? "Off: only its agent works here."
                : `The item goes on once both have ended${settles.length ? ", or at a word picked below" : ""}. ${quick
                  ? "If the quick check found something, it goes where the outcome “found” leads; if it found nothing, where the agent's outcome leads. It does not stand for the project's check, which runs when the project's settings say."
                  : "If the check failed, it goes where the outcome “failed” leads; if it passed, where the agent's outcome leads."}`}</p>
            </div>
          )}
          {beside && outcomes.length > 0 && (
            <div className="grid gap-1.5" role="group" aria-labelledby="wf-settles-label" data-part="step-settles">
              <span id="wf-settles-label" className="text-sm font-medium">Stop the other one after</span>
              <div className="flex flex-wrap gap-1.5">
                {outcomes.map(([word]) => (
                  <Button key={word} size="sm" variant={settles.includes(word) ? "default" : "outline"} className="wb-press h-8 rounded-full font-mono text-xs"
                    aria-pressed={settles.includes(word)} data-settles={word} disabled={readOnly} onClick={() => settle(word)}>
                    {settles.includes(word) && <Check />}{word}
                  </Button>
                ))}
              </div>
              <p className="text-xs text-muted-foreground">{settles.length
                ? "As soon as the check or the agent says one of these, the item goes on. The other one is stopped, and what it would have said is not known."
                : `None picked: both always run to their end. Pick a word that decides alone, such as “${quick ? "found" : "failed"}”, to save the rest of the time and its cost.`}</p>
            </div>
          )}
        </section>
      )}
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

      {(on.length > 0 || facts.length > 0) && (
        <section className="grid grid-cols-1 gap-2" aria-label="What the step does">
          <h3 className="text-balance text-xs font-semibold text-muted-foreground">What it does</h3>
          {on.map(([trigger, list]) => (
            <div key={trigger} className="rounded-lg bg-muted/60 p-3 text-sm">
              <div className="font-medium">{TRIGGERS[trigger] ?? trigger}</div>
              <ol className="mt-1 list-decimal pl-5 text-muted-foreground">
                {(Array.isArray(list) ? list : []).map((a, i) => (
                  <li key={i}>{actionWords(a, nameOf)}
                    {commandOf(a) && <RunAgain id={`wf-again-${trigger}-${i + 1}`} on={commandOf(a)![RUN_AGAIN] === true} readOnly={readOnly} onChange={(c) => onAgain(trigger, i, c)} />}
                  </li>
                ))}
              </ol>
            </div>
          ))}
          {facts.length > 0 && (
            <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-sm">
              {facts.map(([k, v]) => <div key={k} className="contents"><dt className="text-muted-foreground">{k}</dt><dd className="min-w-0 break-words">{v}</dd></div>)}
            </dl>
          )}
          <p className="text-xs text-muted-foreground">Change the rest in the Text tab.</p>
        </section>
      )}
      {!readOnly && (
        <Button variant="destructive" className="wb-press h-9 w-fit rounded-full" onClick={onRemove}><Trash2 />Remove step</Button>
      )}
    </div>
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
