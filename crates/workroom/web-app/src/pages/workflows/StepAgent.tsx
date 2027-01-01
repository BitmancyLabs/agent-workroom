// The parts of a step's form that are about its agent: when it works, what it may do, and the check beside it. What they
// say is worked out in stepWords.ts.
import { Check, CircleAlert } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { ACCESS_WORDS, accessOf, type Access } from "../../lib/workflows";
import { FOLLOWS, has, STARTS, type Step } from "../../lib/workflowText";
import { anewHint, besideHint, besideOf, followsHint, settlesAfter, settlesHint, startsAnew, startsHint, switchesOf } from "./stepWords";

const ACCESS_ID: Record<Access, string> = { write: "wf-writes", read: "wf-reads", try: "wf-tries" };
type OnKey = (key: string, v: unknown) => void;
export type OnAction = (a: typeof STARTS | typeof FOLLOWS, on: boolean) => void;

export function StepRuns({ step, agentName, readOnly, onAction }: { step: Step; agentName: string; readOnly: boolean; onAction: OnAction }) {
  const switches = switchesOf(step), starts = startsHint(step, agentName);
  if (!switches.length) return null;
  return (
    <section className="grid grid-cols-1 gap-3" aria-label="When its agent works" data-part="step-runs">
      {switches.includes(STARTS) && (
        <div className="grid gap-1">
          <div className="flex items-center justify-between gap-3">
            <Label htmlFor="wf-starts" className="text-sm">Start {agentName ? agentName : "its agent"} when an item comes in</Label>
            <Switch id="wf-starts" checked={has(step, STARTS)} disabled={readOnly} onCheckedChange={(c: boolean) => onAction(STARTS, c)} />
          </div>
          {starts.idle
            ? <p id="wf-starts-idle" role="note" className="flex items-start gap-1.5 text-xs text-foreground"><CircleAlert className="mt-px size-3.5 shrink-0 text-wb-s-amber" aria-hidden />
                {starts.words}</p>
            : <p className="text-xs text-muted-foreground">{starts.words}</p>}
        </div>
      )}
      {switches.includes(FOLLOWS) && (
        <div className="grid gap-1">
          <div className="flex items-center justify-between gap-3">
            <Label htmlFor="wf-follows" className="text-sm">Follow the outcome its agent reports</Label>
            <Switch id="wf-follows" checked={has(step, FOLLOWS)} disabled={readOnly} onCheckedChange={(c: boolean) => onAction(FOLLOWS, c)} />
          </div>
          <p className="text-xs text-muted-foreground">{followsHint(step)}</p>
        </div>
      )}
    </section>
  );
}

export function StepReads({ step, readOnly, onKey }: { step: Step; readOnly: boolean; onKey: OnKey }) {
  const access = accessOf(step.access);
  return (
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
          <Switch id="wf-anew" checked={startsAnew(step)} disabled={readOnly} onCheckedChange={(c: boolean) => onKey("conversation", c ? "new" : undefined)} />
        </div>
        <p className="text-xs text-muted-foreground">{anewHint(step)}</p>
      </div>
      <StepBeside step={step} readOnly={readOnly} onKey={onKey} />
    </section>
  );
}

// The check beside its agent, and the words that stop the other one of the two.
function StepBeside({ step, readOnly, onKey }: { step: Step; readOnly: boolean; onKey: OnKey }) {
  const beside = besideOf(step), words = Object.keys(step.outcomes ?? {}), settles = step.stop_rest_on ?? [];
  return (
    <>
      {beside.offered && (
        <div className="grid gap-1">
          <div className="flex items-center justify-between gap-3">
            <Label htmlFor="wf-beside" className="text-sm">Run the project's check at the same time</Label>
            <Switch id="wf-beside" checked={beside.full} disabled={readOnly} onCheckedChange={(c: boolean) => onKey("beside", c ? ["run_check"] : undefined)} />
          </div>
          <div className="flex items-center justify-between gap-3">
            <Label htmlFor="wf-beside-quick" className="text-sm">Run the project's quick check at the same time</Label>
            <Switch id="wf-beside-quick" checked={beside.quick} disabled={readOnly} onCheckedChange={(c: boolean) => onKey("beside", c ? ["run_quick_check"] : undefined)} />
          </div>
          <p className="text-xs text-muted-foreground">{besideHint(step)}</p>
        </div>
      )}
      {beside.on && words.length > 0 && (
        <div className="grid gap-1.5" role="group" aria-labelledby="wf-settles-label" data-part="step-settles">
          <span id="wf-settles-label" className="text-sm font-medium">Stop the other one after</span>
          <div className="flex flex-wrap gap-1.5">
            {words.map((word) => (
              <Button key={word} size="sm" variant={settles.includes(word) ? "default" : "outline"} className="wb-press h-8 rounded-full font-mono text-xs"
                aria-pressed={settles.includes(word)} data-settles={word} disabled={readOnly} onClick={() => onKey("stop_rest_on", settlesAfter(step, word))}>
                {settles.includes(word) && <Check />}{word}
              </Button>
            ))}
          </div>
          <p className="text-xs text-muted-foreground">{settlesHint(step)}</p>
        </div>
      )}
    </>
  );
}
