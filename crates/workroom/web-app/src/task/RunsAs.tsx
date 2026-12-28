// Which agent or account a task runs as, and how the person changes it: the Agent menu in the reply box, on every task
// at any time, and the picker said where the task can take no turn as it is (AccountStop here, AgentOff). All of them
// ask the server the same (POST /api/tasks/N/runs-as). Nothing moves a task by itself: only the person's choice here.
import { useState } from "react";
import { Bot } from "lucide-react";
import { Button } from "@/components/ui/button";
import type { ConfirmAsk } from "@/components/workbench/confirm";
import { Choose, type Option } from "@/lib/Choose";
import { send } from "@/lib/api";
import { useNav } from "@/lib/route";
import { hm } from "@/lib/time";
import { isClosed } from "@/lib/words";
import { isOpenAttempt, isTrial } from "@/lib/attempts";
import { CHAT } from "@/lib/newTask";
import { newTaskAgentOptions, ownKindOf } from "@/views/agentChoice";
import type { View } from "../chat/Composer";
import { useHere } from "../lib/here";
import { taskAgentName } from "./chatView";

// The project whose agents a task can run, as the lists name it: a quick chat has a list of its own.
const listOf = (task: any) => (task.chat ? CHAT : String(task.project_id));
// The word of what the task runs as now, and what it can run as (the first entry stands for "nobody chose").
const wordNow = (st: any, task: any): string => task.kind || ownKindOf(st, listOf(task));
const offered = (st: any, task: any): Option[] => newTaskAgentOptions(st, listOf(task)).slice(1);
export const othersFor = (st: any, task: any): Option[] => offered(st, task).filter(([w]) => w !== wordNow(st, task));

// Move the task. `goOn`: the agent it moves to is given what the first one left undone, at once.
export const moveTask = (taskId: number, word: string, goOn: boolean) =>
  send(`/api/tasks/${taskId}/runs-as`, { runs_as: word, go_on: goOn }, [["task"]], null);

// The Agent menu of the reply box: what the task runs as, the others it can run as, and why it cannot be changed now.
export function agentMenu(st: any, v: any): View["agent"] {
  const { task } = v;
  const step = v.step_agent;
  const why = task.state === "working" ? "The agent is working. Stop it, or wait for it to end, then switch."
    : isClosed(task) ? "This task has ended. A new task can run as another agent."
    : step ? `This step's own agent, ${step.name || step.id}, is on it. The Agents page has what it runs as.` : "";
  const now = wordNow(st, task);
  const options = offered(st, task);
  // Its agent is paused: whoever is picked, the account it is on as well, takes the task without that agent.
  const paused: string | undefined = !why && v.agent_paused?.name;
  if (paused) {
    return {
      main: taskAgentName(st, task) ?? "Agent", title: "The agent or account that does this task",
      items: options.map(([value, name, sub]) => ({ value, name: value === now ? `${name}, without ${paused}` : name, sub, on: false })),
      foot: `You paused ${paused}. An agent picked here goes on without it, and without its instructions and tools.`,
    };
  }
  return {
    main: taskAgentName(st, task) ?? "Agent", title: "The agent or account that does this task",
    items: options.map(([value, name, sub]) => ({ value, name, sub, on: value === now, disabled: !!why && value !== now })),
    foot: why || (options.length > 1 ? "Another agent starts a new conversation, with the same work." : "This is the only agent offered here. Add another, or turn one on, on Accounts."),
  };
}

// What is asked before the task moves: what is kept, and what the new agent does not have.
export const moveAsk = (name: string, goOn: boolean): ConfirmAsk => ({
  name: "switch-agent", title: `Switch this task to ${name}?`, yes: goOn ? "Switch and go on" : "Switch", no: "Cancel",
  body: `The work done so far stays. ${name} starts a new conversation: it is told what the task is, but has not read what was said here. ${goOn ? "It goes on with your request right away." : "It starts at your next message."}`,
});

// The same for a task whose agent is paused. What waits for that agent on the task goes on at once.
export const leaveAsk = (name: string, paused: string): ConfirmAsk => ({
  name: "leave-agent", title: `Go on with ${name}?`, yes: "Switch", no: "Cancel",
  body: `${paused} stays paused, and this task goes on without it. The work done so far stays. ${paused}’s instructions, notes, skills and tools go with it, and so do its limits on tools: your project’s rules alone decide then. What waits here starts right away.`,
});

// The picker and its button, where the task can take no turn as it is.
export function RunAsPick({ id, options, taskId, goOn, running, label, after }: { id: string; options: Option[]; taskId: number; goOn: boolean; running: boolean; label: string; after: string }) {
  const [pick, setPick] = useState("");
  const [busy, setBusy] = useState(false);
  const chosen = options.some(([w]) => w === pick) ? pick : options[0]?.[0] ?? "";
  const move = async () => {
    setBusy(true);
    await moveTask(taskId, chosen, goOn);
    setBusy(false);
  };
  return (
    <div id={`${id}-fix`} className="run-as mt-2 flex flex-wrap items-center gap-2">
      <span>Run this task as</span>
      <Choose id={`${id}-pick`} name={`${id}-pick`} label="Agent" icon={Bot} value={chosen} onChange={setPick} options={options} />
      <Button id={`${id}-move`} type="button" size="sm" className="wb-press h-8 rounded-full px-4" disabled={busy || running || !chosen}
        onClick={() => void move()} title={running ? "Stop the running turn first" : undefined}>{label}</Button>
      <span className="text-xs">{after}</span>
    </div>
  );
}

/** In the place of that picker for one of several attempts: it stays with its agent until it is kept, and one of a trial always. */
export const onceKept = (task: any) => (isTrial(task) ? "It tries a suggestion for this agent, so no other agent takes it over." : "Another agent can take it over once you have kept it.");

export type AccountStopFacts = { why: "limit" | "sign_in" | "server"; account: string; name: string; until?: number | null };

// The task stopped because its account can do no more: its limit is used up, it is not signed in, or its model server is off. Said above the
// box to write in, with the switch to another agent or account there.
export function AccountStop({ stop, st, task, fixed }: { stop: AccountStopFacts; st: any; task: any; fixed: boolean }) {
  const here = useHere();
  const { go } = useNav();
  const options = othersFor(task.chat ? here?.st ?? st : st, task);
  // The cut turn goes on, or the start of its step waits for the same reset.
  const resumes = task.resumes_at ?? task.waits?.at;
  const limit = stop.why === "limit", server = stop.why === "server", waits = server && !!task.line;
  return (
    <div id="account-stop" className={`banner ${waits ? "info" : "bad"}`} role="status" data-why={stop.why}>
      <p><b>{waits ? `The model server of ${stop.name} doesn’t answer, so this task waits.` : server ? `The model server of ${stop.name} stopped answering, so this task stopped.` : limit ? `${stop.name} has reached its usage limit, so this task stopped.` : `${stop.name} is not signed in, so this task stopped.`}</b>{" "}
        {waits ? "It goes on by itself once the server answers, or now with another agent or account." : resumes ? `It goes on by itself at ${hm(resumes)}, or sooner with another agent or account.` : ""}</p>
      {fixed ? <p>This step has its own agent. Pick what that agent runs as on the Agents page.</p>
        : isOpenAttempt(task) ? <p>{onceKept(task)}</p>
        : options.length ? <RunAsPick id="account-stop" options={options} taskId={task.id} goOn running={task.state === "working"} label="Switch and go on"
          after="It takes over the same work and your request." />
        : <p id="account-stop-none">No other agent is offered here. Add an account, or turn one on, then switch to it here.</p>}
      <p className="text-xs">{waits || isOpenAttempt(task) ? "" : server ? "Or see that the server runs, then send a message." : limit ? "Or wait for the limit to reset, then send a message." : "Or sign it in again, then send a message."}{" "}
        <button id="account-stop-accounts" type="button" className="link" onClick={() => go("accounts")}>Open Accounts</button></p>
    </div>
  );
}
