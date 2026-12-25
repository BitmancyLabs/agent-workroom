// A task whose agent the settings no longer offer cannot take a turn: said above the box to write in, with who turned
// the agent off and when (the record's change, `agent_off` of the task's view), and the fix where the person is: pick
// another agent the project offers for this task (POST /api/tasks/N/runs-as), or turn this one back on in Settings.
// Nothing moves the task by itself: only the person's choice here.
import { openSettings } from "@/lib/openSettings";
import { useNav } from "@/lib/route";
import { whoWords } from "../lib/recordWords";
import { useHere } from "../lib/here";
import { isOpenAttempt } from "../lib/attempts";
import { onceKept, othersFor, RunAsPick } from "./RunsAs";

export type AgentOffFacts = {
  kind: string; name: string; setting_label: string; at?: number; actor?: string; action?: string; via?: string;
  /** The person can move the task to another agent here; false while a step's own named agent is on it. */
  movable?: boolean; step_agent?: { id: string; name: string };
  /** It is on, but only other organizations may use it than the one the chat, or the coordinator's project, is in. */
  elsewhere?: boolean;
};

// When, as the person reads times on this page.
const when = (at: number) => new Date(at * 1000).toLocaleString([], { dateStyle: "medium", timeStyle: "short" });

// Who did it and when, in a sentence, or that the record has no change that turned it off.
export function offWords(off: AgentOffFacts): string {
  if (off.elsewhere) return "Only other organizations may use this account now.";
  if (!off.at) return "The record has no change that turned it off: the settings file may have been edited by hand.";
  const who = whoWords({ actor: off.actor });
  const how = off.action === "settings.account.remove" ? `removed its account in Settings`
    : off.via === "page" ? "turned it off in Settings" : "turned it off with workroom config";
  return `${who} ${how} on ${when(off.at)}.`;
}

export function AgentOff({ off, st, task }: { off: AgentOffFacts; st: any; task: any }) {
  const { go } = useNav();
  const gone = off.action === "settings.account.remove";
  // What the project offers now: the agent that is off is not among them.
  const here = useHere();
  // A quick chat can run only as what its organization may use.
  const options = othersFor(task.chat ? here?.st ?? st : st, task);
  return (
    <div id="agent-off" className="banner bad" role="status" data-kind={off.kind}>
      <p><b>{off.name} {off.elsewhere ? "can't be used in this organization" : "is turned off"}, so this {task.chat ? "chat" : "task"} can't take a turn.</b>{" "}
        <span id="agent-off-why">{offWords(off)}</span></p>
      {off.movable === false ? (
        <p id="agent-off-step">This step's agent, {off.step_agent?.name || off.step_agent?.id}, runs as it. Pick what that agent runs as on
          the Agents page, or turn {off.name} back on in Settings.</p>
      ) : isOpenAttempt(task) ? <p>{onceKept(task)}</p> : options.length ? (
        <RunAsPick id="agent-off" options={options} taskId={task.id} goOn={false} running={task.state === "working"} label="Run it as this"
          after="It goes on in a new conversation, with the same work." />
      ) : (
        <p id="agent-off-none">No other agent is offered {task.chat ? "here" : "for this project"}. {gone || off.elsewhere ? "Add an account on Accounts" : `Turn one on in Settings, under ${off.setting_label}`}, then pick it here.</p>
      )}
      {off.elsewhere ? <p className="text-xs">Or change which organizations may use it:{" "}
        <button id="agent-off-accounts" type="button" className="link" onClick={() => go("accounts")}>Open Accounts</button></p>
      : <p className="text-xs">Or {gone ? "add the account again" : `turn ${off.name} back on`}:{" "}
        <button id="agent-off-settings" type="button" className="link" onClick={() => void openSettings("agent")}>Open Settings</button></p>}
    </div>
  );
}
