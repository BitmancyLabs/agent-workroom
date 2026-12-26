// The record as sentences: who did a step ("You", "Workroom", the agent) and what ("allowed Bash", "finished into
// main"). The Record page, a task's Record tab, its review and the Overview's "What just happened" read these. What
// each action says is the server's list (docs/record.md); the page adds sentences of its own for some.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useQuery } from "@tanstack/react-query";
import { api } from "./api";
import { clockTime } from "./time";
import { queryClient } from "./query";
import { AUTONOMY_WORDS, CHOICE_WORDS, choiceLabel, settingWords } from "./settingWords";
import { agentName, allowedWords, capital, local, short } from "./words";
import { getAppState } from "./appState";
import { otherName } from "./me";
import { runsAsName } from "./runsAs";

// A setting as a person names it in a sentence ("set commands to Deny"), and its value in the page's words.
const SETTING_NOUNS: Record<string, string> = { "rules.edits": "file edits", "rules.commands": "commands", "rules.other_tools": "other tools", "agent.egress": "the network list", "agent.commands_egress": "the places commands may reach", "agent.tools": "the tool folders", "agent.extra_ro": "the read-only folders" };
const settingNoun = (key: string) => SETTING_NOUNS[key] ?? (settingWords(key)?.label ?? key ?? "a setting").toLowerCase();
function settingValue(key: string, value: any) {
  if (value === null || value === undefined) return "the default";
  if (CHOICE_WORDS[value]) return CHOICE_WORDS[value];
  if (key === "agent.egress" || key === "agent.commands_egress") return value ? String(value).split(",").map((x) => x.trim().replace(/:443$/, "")).join(", ") : "nothing";
  const shown = choiceLabel(settingWords(key), value)[0];
  return shown.length > 60 ? `${shown.slice(0, 60)}…` : shown;
}
const folderName = (dir: unknown) => String(dir ?? "").split("/").filter(Boolean).pop() ?? "a project";

// How a check ended; any other end is one that could not run.
const CHECK_ENDS: Record<string, string> = { passed: "passed", failed: "failed", unsure: "not known whether it passed", stopped: "stopped" };
// The same of work that went in although its check had not passed on it, after "with its check".
const WENT_IN_WITH: Record<string, string> = { failed: "failed", unsure: "not known to have passed", running: "not known to have passed", stopped: "stopped before its end" };

// The page's own sentences, for actions whose words depend on their detail more than the server's list can say
// (whether a check passed, how a request was answered). Every other action is said with the server's words.
const ACTION_WORDS: Record<string, (d: any) => string> = {
  "person.name": (d) => `changed what Workroom calls ${otherName(d.person_id) ? "them" : "you"}`,
  "task.merge": (d) => `finished into ${d.into ?? "the base"}${d.check ? `, with its check ${d.check.current ? WENT_IN_WITH[d.check.state] ?? "not able to run" : "not run on this version"}` : ""}`,
  "permission.ask": (d) => (d.tool === "AskUserQuestion" ? `asks: ${d.what ?? "a question"}` : d.tool === "ExitPlanMode" ? `wants to start work on its ${d.what ?? "plan"}` : `asks to use ${d.tool ?? "a tool"}${d.what ? `: ${d.what}` : ""}`),
  "permission.answer": (d) => (d.tool === "AskUserQuestion" ? (d.decision === "deny" ? "declined a question" : "answered a question") : d.tool === "ExitPlanMode" ? (d.decision === "deny" ? "kept the agent planning" : "let the agent start work on its plan") : `${d.decision === "deny" ? "denied" : d.decision === "allow_always" ? "always allowed" : "allowed"} ${allowedWords(d).length ? `commands that start with ${allowedWords(d).map((w) => `"${w}"`).join(" or ")}` : d.tool ?? ""}${d.scope === "project" ? " in this project" : ""}`),
  // Entries of earlier versions, which kept agents' decisions and ran a review of their own: a record that has them
  // is still read in words (`decision`, `project.decision_*`, `review.*`, `task.sendback`).
  decision: (d) => `decided (${d.area}): ${d.choice}${(d.options ?? []).length > 1 ? ` over ${d.options.filter((o: string) => o !== d.choice).join(", ")}` : ""}${d.reversible === false ? ", which may not be undone easily" : ""}${d.reverses ? `, reversing entry ${d.reverses}` : ""}`,
  "project.decision_level": (d) => `set how much agents decide alone in ${d.area} (project ${d.project}) from ${AUTONOMY_WORDS[d.from] ?? d.from} to ${AUTONOMY_WORDS[d.to] ?? d.to}${d.because ? `: ${d.because}` : ""}`,
  "project.decision_proposal_put_off": (d) => `put off the proposal for ${d.area} (project ${d.project}) for 4 weeks`,
  "project.decision_areas": (d) => (d.areas ? `set the decision areas of project ${d.project} to ${d.areas}` : `cleared the decision areas of project ${d.project}`),
  "project.rule_removed": (d) => `took back "always allow" ${d.prefix ? `on commands that start with "${d.prefix}"` : `on ${d.tool}`} in project ${d.project}`,
  "task.rule_removed": (d) => `took back "always allow" ${d.prefix ? `on commands that start with "${d.prefix}"` : `on ${d.tool}`} in this task`,
  "permission.rule": (d) => `${d.decision === "deny" ? "refused" : "allowed"} by a rule: ${d.what ?? d.tool ?? ""}`,
  "review.verdict": (d) => `review finished · ${d.verdict === "approve" ? "approve" : d.verdict === "request_changes" ? "changes asked" : "no verdict"}`,
  "prompt.steer": (d) => `sent while it worked: ${String(d.text ?? "").split("\n")[0]}`,
  "prompt.send": (d) => (d.role === "reviewer" ? "asked the reviewer" : `prompt: ${String(d.text ?? "").split("\n")[0]}`), "turn.end": (d) => `turn ended${d.state === "failed" ? " with an error" : ""}`,
  "work.commit": (d) => `committed ${short(d.commit).slice(0, 7)}`,
  "settings.set": (d) => `set ${settingNoun(d.key)} to ${settingValue(d.key, d.value)}`, "settings.unset": (d) => `set ${settingNoun(d.key)} back to the default`,
  "settings.project.set": (d) => `set ${settingNoun(d.key)} to ${settingValue(d.key, d.value)} in ${folderName(d.project)}`,
  "settings.project.unset": (d) => `set ${settingNoun(d.key)} in ${folderName(d.project)} back to every project's`,
  "named_agent.add": (d) => `added the agent ${d.name ?? d.id ?? ""}`, "named_agent.change": (d) => `changed the agent ${d.name ?? d.id ?? ""}`,
  "project.check_command": (d) => (d.command ? `set the check command to ${d.command}` : "took the check command away"),
  "project.task_setup": (d) => (d.command ? `set the setup before an agent starts to ${d.command}` : "took the setup before an agent starts away"),
  "project.made_files": (d) => (d.command ? `set the files a command writes to ${d.files}, written by ${d.command}` : "took the files a command writes away"),
  "task.made_files": (d) => (d.ok ? `wrote ${d.files} again with ${d.command ?? ""}` : `could not write ${d.files} again with ${d.command ?? ""}: ${d.why ?? ""}`),
  "task.setup": (d) => `ran the project's setup${!d.ok ? ", which did not end well" : d.why ? ", which is not known to have gone well" : ""}: ${d.command ?? ""}`,
  "project.check_prepare": (d) => (d.prepare ? `set the check's prepare step to ${d.prepare}` : "took the check's prepare step away"),
  "project.check_fix": (d) => (String(d.rounds) === "0" ? "let a failed check go back to the agent never" : `let a failed check go back to the agent ${d.rounds} times in a row`),
  "project.check_needs": (d) => `let the check use ${d.needs}`,
  "project.check_ci": (d) => `set where the check runs to ${d.where}`,
  "check.tried": (d) => `ran ${d.command} in the check's sandbox: ${CHECK_ENDS[d.state] ?? "could not run"}`,
  "project.quick_check": (d) => (d.command ? `set the quick check to ${d.command}` : "took the quick check away"),
  "project.own_words": (d) => `asked for a quick check made from ${d.count === 1 ? "one sentence" : `${d.count} sentences`} of their own`,
  "check.described": () => "looked at the project's files for the agent that makes the quick check",
  "check.shown": (d) => `tried the quick check made from your sentences, before you were asked: ${d.state === "ready" ? "ready to show you" : d.state === "none" ? "no program can check them" : "not ready"}`,
  "project.own_words_yes": () => "said yes to the quick check made from their sentences",
  "project.ready_build": (d) => (d.command ? `set the build made ready for new tasks to ${d.command}` : "took the build made ready for new tasks away"),
  "project.ready_made": (d) => (d.state === "made" ? "built the project ahead of its tasks" : d.state === "damaged" ? `gave up the build it had ready for new tasks: ${d.why}` : `could not build the project ahead of its tasks: ${d.why}`),
  "check.quick": (d) => `ran the project's quick check: ${d.state === "nothing" ? "it found nothing in what it looked at" : d.state === "found" ? "it found something" : d.state === "unsure" ? "not known whether it looked at everything" : "it could not run to its end"}`,
  "project.check_when": (d) => (d.when === "asked" ? "let the check run only when asked" : d.when === "finish" ? "let the quick check run after each turn, and the check when the work is finished" : "let the check run after each turn"),
  "project.check_carry": (d) => (d.carry ? `let the check carry in ${String(d.carry).split(",").join(", ")}` : "let the check carry nothing in"),
  "project.clone": (d) => `cloned ${d.url ?? "a repository"}`, "project.new_folder": (d) => `made a new folder ${folderName(d.path ?? d.folder)}`,
  "project.org": (d) => `put ${folderName(d.project)} in the organization ${d.org ?? ""}${d.workspace ? `, in its workspace ${d.name ?? d.workspace}` : ""}`,
  "project.workspace": (d) => (d.workspace ? `put ${folderName(d.project)} in the workspace ${d.name ?? d.workspace}` : `took ${folderName(d.project)} out of its workspace`),
  "project.workflow": (d) => (d.workflow ? `set the workflow of new tasks in ${folderName(d.project)} to ${d.workflow}` : `set new tasks in ${folderName(d.project)} back to their organization's workflow`),
  "work.takeback": (d) => `brought back ${d.written ?? 0} file${d.written === 1 ? "" : "s"}${d.removed ? `, ${d.removed} removed` : ""}`,
  "work.left_out": (d) => `left out of the commit as build output: ${(d.build_output ?? []).join(", ")}`,
  "work.cleared": (d) => `cleared from the task's copy of the project: ${(d.paths ?? []).join(", ")}`,
  "builds.cleared": (d) => `removed files that a run builds again (${d.size ?? ""})`,
  "work.put_back": (d) => `put back into the task's copy of the project: ${(d.paths ?? []).join(", ")}`,
  "check.run": (d) => `check ${CHECK_ENDS[d.state] ?? "could not run"} on ${short(d.head).slice(0, 7)}`,
  "workroom.backup": (d) => (d.error ? `could not make a backup: ${d.error}` : `made the backup ${d.name ?? ""}`),
  "budget.allow": (d) => `allowed ${d.turns} more turn${d.turns === 1 ? "" : "s"} past budget ${d.budget}${d.item ? " for this task" : ""}`,
  "task.move": (d) => `moved the task from step ${d.from} to ${d.to}${d.word ? ` (${d.word})` : ""}${d.message ? `: ${String(d.message).split("\n")[0]}` : ""}`,
  // Messages between agents (docs/messages.md).
  "message.send": (d) => `sent message #${d.message ?? ""} to item ${d.to?.item ?? ""}${d.needs_reply ? ", asking for an answer" : ""}${d.state === "held" ? ": held for you" : ""}`,
  "message.deliver": (d) => `gave message #${d.message ?? ""} to the agent${({ steer: " while it worked", wake: ", starting its turn", turn_start: " at its turn's start", read: " when it read its messages", reply_wait: " as the answer it waited for" } as Record<string, string>)[d.how] ?? ""}`,
};

// The server's list of the record's actions and their words (GET /api/record/actions, from the one table in
// record_actions.rs): asked once and kept in the page's cache. A view that calls this is drawn again when it comes.
type ServedAction = { name: string; words: string; fields: string[]; writer: string };
const ACTIONS_KEY = ["record-actions"];
export function useRecordActions() {
  useQuery({ queryKey: ACTIONS_KEY, queryFn: () => api("GET", "/api/record/actions"), staleTime: Infinity });
}
function served(name: string): ServedAction | undefined {
  return queryClient.getQueryData<{ actions?: ServedAction[] }>(ACTIONS_KEY)?.actions?.find((a) => a.name === name);
}
// A detail field as a sentence shows it: a text's first line, a list joined, at most 120 characters.
function fieldWords(v: unknown): string {
  if (v === null || v === undefined || (typeof v === "object" && !Array.isArray(v))) return "";
  const t = Array.isArray(v) ? v.map((x) => (typeof x === "object" ? JSON.stringify(x) : String(x))).join(", ") : String(v).split("\n")[0];
  return t.length > 120 ? `${t.slice(0, 120)}…` : t;
}
// The server's words with `{field}` filled from the detail; a field the entry does not have leaves no gap.
export const fillWords = (words: string, d: any): string =>
  words.replace(/\{([a-z_]+)\}/g, (_, f: string) => fieldWords(d?.[f])).replace(/\s+/g, " ").replace(/[\s:]+$/, "").trim();
// The page's own sentence, else the server's words, else (the list not here yet) the action's name as words.
export const actionWords = (e: any): string => {
  const d = e.detail ?? {};
  const own = ACTION_WORDS[e.action];
  if (own) return own(d);
  const words = served(e.action)?.words;
  return words ? fillWords(words, d) : String(e.action).replace(/[._]/g, " ");
};

export function whoWords(e: any) {
  const [who, name] = String(e.actor ?? "").split(":");
  if (who === "person") return otherName(e.detail?.person_id) ?? "You";
  if (who === "workroom") return "Workroom";
  if (who === "reviewer") return name ? `Reviewer (${capital(name)})` : "Reviewer";
  // `agent:ID` or `agent:ORG/ID`: the account or program by the name the person reads, not its id.
  if (who === "agent" || who === "author") {
    if (!name) return agentName("author");
    const id = name.split("/").pop() ?? name;
    const named = runsAsName(getAppState(), 0, id);
    return named === id ? capital(id) : named;
  }
  return capital(e.actor);
}
// When an entry's step happened. An entry's own time is when it was written; one whose step had to wait for the record
// (its disk was busy) says when it happened in `late`.
export const happenedAt = (e: any): number => e.detail?.late?.happened ?? e.ts;
export const lateWords = (e: any): string => (e.detail?.late
  ? `This happened at ${clockTime(happenedAt(e))} and was written down at ${clockTime(e.ts)}, because the record could not be written sooner.\n` : "");
// A record entry's detail, one `name: value` per line, long values cut (the whole entry is in the record file).
export function detailWords(d: any) {
  if (!d || typeof d !== "object") return String(d ?? "");
  return Object.entries(d).filter(([k, v]) => k !== "late" && v !== "" && v !== null && !(typeof v === "object" && !Object.keys(v as object).length)).map(([k, v]) => {
    const t = local(typeof v === "string" ? v : JSON.stringify(v));
    return `${k}: ${t.length > 200 ? `${t.slice(0, 200)}…` : t}`;
  }).join("\n");
}
