// "How it was tested", in Review & finish: the command a step of the task's workflow ran, and the project's check.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { plainWhy } from "../lib/plain";
import { capital, seconds, short } from "../lib/words";
import { CheckPill } from "./pills";

/** `head` is the commit the person reads here: a test of any other one is said to be of that other one. */
export function HowTested({ v, head }: { v: any; head?: string }) {
  // The last command a step of its workflow ran on the item (the tests, say), when one did.
  const ran: Ran | null = v.workflow?.command ?? null;
  const command = v.project.check_command;
  return (
    <>
      <h4 className="rv-h">How it was tested</h4>
      <div id="rv-tested" className="small">
        {ran && <WorkflowCommand ran={ran} step={stepName(v.workflow, ran.step)} head={head} />}
        {command ? (v.check ? <ProjectCheck c={v.check} head={head} /> : <NotCheckedYet command={command} />) : ran ? null : <NothingTests />}
        {/* Not a test of the whole, and said as what it is: the server sends it where no check has looked at the work. */}
        {v.quick_check ? <div id="rv-quick" className="dim">{`${capital(v.quick_check.words)}.`}</div> : null}
      </div>
    </>
  );
}

const stepName = (workflow: any, id: string): string => (workflow.steps ?? []).find((s: any) => s.id === id)?.name ?? id;

function onCommit(tested: string, head?: string): string {
  return tested === head ? "on the commit you read" : `on ${short(tested).slice(0, 7)}, not the commit you read`;
}

function EndOfOutput({ text }: { text: string }) {
  return <pre className="step-out">{text.split("\n").slice(-12).join("\n")}</pre>;
}

function NothingTests() {
  return <div className="dim">No command tested this work: its workflow ran none, and this project has no check command. Set one in the project's settings, and Workroom runs it on the work after each turn.</div>;
}

function NotCheckedYet({ command }: { command: string }) {
  return <><div className="dim">Check </div><span className="mono">{command}</span><span className="dim">: not run yet.</span></>;
}

function ProjectCheck({ c, head }: { c: any; head?: string }) {
  const took = c.state === "running" ? "" : ` · ${seconds(c.duration_ms)}`;
  const why = c.why ? ` · ${plainWhy(c.why).head}` : "";
  return (
    <>
      <div><CheckPill c={{ ...c, current: c.head === head }} /></div>
      <div className="mono dim">{`$ ${c.command}`}</div>
      <div className="dim">{`${onCommit(c.head, head)}${took}${why}`}</div>
      {c.output && c.state !== "passed" ? <EndOfOutput text={String(c.output)} /> : null}
    </>
  );
}

type Ran = { step: string; head: string; result: string; run: string[]; exit_code: number | null; duration_ms: number; why: string; output: string; ts: number };
const RAN_WORDS: Record<string, string> = { ok: "passed", failed: "failed", stopped: "stopped", "not run": "could not run" };

/** What a step of the item's workflow ran on it: the command, its result, on which commit, and the end of its output
 *  when it did not pass. A command that ended well with something to say about it (`why`) is not known to have passed. */
function WorkflowCommand({ ran, step, head }: { ran: Ran; step: string; head?: string }) {
  const passed = ran.result === "ok" && !ran.why;
  const result = ran.result === "ok" && !passed ? "not known whether it passed" : RAN_WORDS[ran.result] ?? ran.result;
  const inShell = ran.run.length >= 3 && ran.run[0] === "sh" && ran.run[1] === "-c";
  const command = (inShell ? ran.run.slice(2) : ran.run).join(" ");
  return (
    <div id="rv-workflow-command" data-result={ran.result} className="grid gap-1">
      <div>{`The step ${step} ran a command: ${result}${ran.why ? ` (${ran.why})` : ""}`}</div>
      <div className="mono dim">{`$ ${command}`}</div>
      <div className="dim">{`${onCommit(ran.head, head)} · ${seconds(ran.duration_ms)}`}</div>
      {ran.output && !passed ? <EndOfOutput text={ran.output} /> : null}
    </div>
  );
}
