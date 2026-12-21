// A task whose agent the settings no longer offer cannot take a turn: said above the box to write in, with who turned
// the agent off and when (the record's change, `agent_off` of the task's view), and the fix where the person is: pick
// another agent the project offers for this task (POST /api/tasks/N/runs-as), or turn this one back on in Settings.
// Nothing moves the task by itself: only the person's choice here.
import { useState } from "react";
import { Bot } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Choose } from "@/lib/Choose";
import { send } from "@/lib/api";
import { openSettings } from "@/views/Settings";
import { kindOptionsFor } from "@/views/NewTask";
import { whoWords } from "../lib/recordWords";

export type AgentOffFacts = {
  kind: string; name: string; setting_label: string; at?: number; actor?: string; action?: string; via?: string;
  /** The person can move the task to another agent here; false while a step's own named agent is on it. */
  movable?: boolean; step_agent?: { id: string; name: string };
};

// When, as the person reads times on this page.
const when = (at: number) => new Date(at * 1000).toLocaleString([], { dateStyle: "medium", timeStyle: "short" });

// Who did it and when, in a sentence, or that the record has no change that turned it off.
export function offWords(off: AgentOffFacts): string {
  if (!off.at) return "The record has no change that turned it off: the settings file may have been edited by hand.";
  const who = whoWords({ actor: off.actor });
  const how = off.action === "settings.account.remove" ? `removed its account in Settings`
    : off.via === "page" ? "turned it off in Settings" : "turned it off with workroom config";
  return `${who} ${how} on ${when(off.at)}.`;
}

export function AgentOff({ off, st, taskId, projectId, running }: { off: AgentOffFacts; st: any; taskId: number; projectId: string; running: boolean }) {
  const gone = off.action === "settings.account.remove";
  // What the project offers now: the agent that is off is not among them.
  const options = kindOptionsFor(st, projectId).filter(([w]) => w !== off.kind);
  const [pick, setPick] = useState(options[0]?.[0] ?? "");
  const [busy, setBusy] = useState(false);
  const chosen = options.some(([w]) => w === pick) ? pick : options[0]?.[0] ?? "";
  const move = async () => {
    setBusy(true);
    await send(`/api/tasks/${taskId}/runs-as`, { runs_as: chosen }, [["task"]], null);
    setBusy(false);
  };
  return (
    <div id="agent-off" className="banner bad" role="status" data-kind={off.kind}>
      <p><b>{off.name} is turned off, so this task can't take a turn.</b>{" "}
        <span id="agent-off-why">{offWords(off)}</span></p>
      {off.movable === false ? (
        <p id="agent-off-step">This step's agent, {off.step_agent?.name || off.step_agent?.id}, runs as it. Pick what that agent runs as on
          the Agents page, or turn {off.name} back on in Settings.</p>
      ) : options.length ? (
        <div id="agent-off-fix" className="mt-2 flex flex-wrap items-center gap-2">
          <span>Run this task as</span>
          <Choose id="agent-off-pick" name="agent-off-pick" label="Agent" icon={Bot} value={chosen} onChange={setPick} options={options} />
          <Button id="agent-off-move" type="button" size="sm" className="wb-press h-8 rounded-full px-4" disabled={busy || running || !chosen}
            onClick={() => void move()} title={running ? "Stop the running turn first" : undefined}>Run it as this</Button>
          <span className="text-xs">It goes on in a new conversation, with the same work.</span>
        </div>
      ) : (
        <p id="agent-off-none">No other agent is offered for this project. {gone ? "Add an account on Accounts" : `Turn one on in Settings, under ${off.setting_label}`}, then pick it here.</p>
      )}
      <p className="text-xs">Or {gone ? "add the account again" : `turn ${off.name} back on`}:{" "}
        <button id="agent-off-settings" type="button" className="link" onClick={() => void openSettings("agent")}>Open Settings</button></p>
    </div>
  );
}
