// A task whose agent the settings no longer offer cannot take a turn: said above the box to write in, with who turned
// the agent off and when (the record's change, `agent_off` of the task's view) and where to turn it back on.
import { openSettings } from "@/views/Settings";
import { whoWords } from "../lib/recordWords";

export type AgentOffFacts = { kind: string; name: string; setting_label: string; at?: number; actor?: string; action?: string; via?: string };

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

export function AgentOff({ off }: { off: AgentOffFacts }) {
  const gone = off.action === "settings.account.remove";
  return (
    <div id="agent-off" className="banner bad" role="status" data-kind={off.kind}>
      <b>{off.name} is turned off, so this task can't take a turn.</b>{" "}
      <span id="agent-off-why">{offWords(off)}</span>{" "}
      {gone ? `Add the account again in Settings, then turn it on under ${off.setting_label}, to send it work.`
        : `Turn it back on in Settings, under ${off.setting_label}, to send it work.`}{" "}
      A task never runs as another agent instead.
      <button id="agent-off-settings" type="button" className="link" onClick={() => void openSettings("agent")}>Open Settings</button>
    </div>
  );
}
