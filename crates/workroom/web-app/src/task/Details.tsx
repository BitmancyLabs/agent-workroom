// The panel beside the conversation, as cards: where the task stands and what to do next, what it changed, the task
// and its agent, the wall around it, the work it is connected to, and (folded) what a developer opens it with. On a
// narrow window or a phone it opens over the conversation, the same panel.
/* eslint-disable @typescript-eslint/no-explicit-any */
import type { ReactNode } from "react";
import { atRestWords, busyWords, capital, checkWait, choiceWaits, COMMAND_WAIT, CHECK_WORDS, combinesOf, finishBack, finishPlace, isClosed, local, QUICK_WORDS, restWords, saysFailed, short, stageOf, finishCombined } from "../lib/words";
import { isOpenAttempt } from "../lib/attempts";
import { MoveLine } from "./MoveLine";
import { costWords, taskCost } from "../lib/figures";
import { CHAT_WORDS } from "../lib/chats";
import { runsAsName } from "../lib/runsAs";
import { modelOfItem, taskAgentName } from "./chatView";
import { shownPath, type DiffFile } from "./Diff";
import { spentWords, timeSpent } from "../lib/time";
import { CopyText } from "@/components/app/copy";
import { ClashingFiles, clashesInShort, useClashes } from "./ClashCount";
import { Links } from "./Links";
import { Requests } from "./Requests";
import { SharedFolders } from "./Shares";
import { SidesCard } from "./Sides";
import { TimesCard } from "./TimesCard";
import { WhyThis } from "./WhyThis";
import { grantWords } from "./Asks";
import { act, api } from "../lib/api";
import { useOpenTask } from "../lib/openTask";
import { dateTime, rel } from "../lib/time";
import { Button } from "@/components/ui/button";
import { LeadOverview } from "../pages/Project";

// What passes without a question in this task: the person's rules, the choice made with the task, and every "always
// allow" since.
function goesAhead(task: any, rules: any, granted?: string[]) {
  const byRule = [["edits", "file edits"], ["commands", "commands"], ["other_tools", "other tools"]].filter(([k]) => rules[k] === "allow").map(([, w]) => `${w} (your rules)`);
  const reading = rules.commands !== "allow" && rules.commands !== "deny" && rules.read_commands !== "ask" ? ["commands that only read"] : [];
  const free = [...(task.mode === "accept-edits" && rules.edits !== "allow" && rules.edits !== "deny" ? ["file edits"] : []), ...byRule, ...reading, ...(granted ?? [])];
  return free.length ? free.join(", ") : "nothing: it asks first";
}

// What a person allowed for this task alone, each with a way to take it back: the next such request asks again. What
// is allowed for the whole project is taken back in the project's settings.
function TaskAllowed({ taskId, chat, list }: { taskId: number; chat: boolean; list: any[] }) {
  return (
    <section id="d-allowed" className="d-card" aria-labelledby="d-allowed-h">
      <h3 id="d-allowed-h" className="d-card-h">{chat ? "Always allowed in this chat" : "Always allowed in this task"}</h3>
      <ul className="m-0 flex list-none flex-col gap-2 p-0">
        {list.map((r) => (
          <li key={r.id} data-rule={r.id} className="flex min-w-0 items-center gap-2">
            <span className="flex min-w-0 flex-1 flex-col">
              <span className="text-sm [overflow-wrap:anywhere]">{grantWords(r)}</span>
              <span className="text-xs text-muted-foreground" title={dateTime(r.created_ts)}>{`allowed ${rel(r.created_ts)}`}</span>
            </span>
            <Button type="button" size="sm" variant="outline" className="wb-press h-8 flex-none rounded-full px-3" aria-label={`Take back: ${grantWords(r)}`}
              onClick={() => void act(() => api("POST", `/api/tasks/${taskId}/rules/${r.id}/remove`, {}), "Taken back: those requests ask again.")}>Take back</Button>
          </li>
        ))}
      </ul>
    </section>
  );
}

type Pair = [string, ReactNode, string?] | null | false;
function KV({ id, className, pairs }: { id: string; className: string; pairs: Pair[] }) {
  return <dl id={id} className={className}>{pairs.filter(Boolean).flatMap((p) => { const [k, v, cls] = p as [string, ReactNode, string?]; return [<dt key={`${k}-t`}>{k}</dt>, <dd key={`${k}-d`} className={cls ?? ""}>{v}</dd>]; })}</dl>;
}

export function Details({ v, st, now, files, diffPending, fileCount, onClose, onReview, primary, more, shown, tabs, pane }: {
  v: any; st: any; now: number; files: DiffFile[]; diffPending: boolean; fileCount: number; onClose: () => void;
  // Whether a person can see the panel: what is asked for only then goes by it.
  shown: boolean;
  onReview?: () => void; primary: ReactNode; more: ReactNode;
  // Beside the conversation the panel has tabs, as Claude Code's panes do: Overview is these cards, the others a pane
  // (the changes, the record, the messages) shown in their place. The cards stay on the page, hidden, so what is
  // typed in them and which ones are open is kept when Overview shows again.
  tabs?: ReactNode; pane?: ReactNode;
}) {
  const { task, project, sessions } = v;
  const openTask = useOpenTask();
  // The rules of its project as its organization holds them (each project's own settings), not every project's.
  const rules = st?.projects?.find((p: any) => p.id === task.project_id)?.agent?.rules ?? st?.agent?.rules ?? {};
  // The same clock and the same count as the working line under the conversation.
  const spent = timeSpent(v, now).total;
  // A cost no program reported (a model server of your own, an agent that names none, a turn cut before it said any) is
  // not known, and not $0.
  const spend = taskCost(v);
  const replyTo = v.workflow?.reply_to;
  const combines = combinesOf(v);
  const clashes = useClashes(v);
  const add = files.reduce((n, f) => n + f.add, 0), del = files.reduce((n, f) => n + f.del, 0);
  const pending = v.permissions.length;
  const ended = { ...task, pending, chat: !!v.chat };
  const stage = saysFailed(ended) ? "failed" : stageOf(ended);
  const agentWords: [string, string] = ({ asks: ["waiting on you", "warn"], held: ["waits to be let in", "warn"], failed: ["turn failed", "bad"], resting: [restWords(task), ""], line: ["waits in line", ""], finishing: ["in line to finish", ""], online: ["waits online", ""], running: ["working", "ok"], checking: [checkWait(task), ""], command: [COMMAND_WAIT, ""], yours: ["your turn", "warn"], finish: ["done in its workflow", ""], ended: ["done in its workflow", ""], finished: ["ended", ""], closed: ["ended", ""], answer: ["answered", ""], maker: ["at rest", ""], busy: [busyWords(task), ""], rest: ["at rest", ""], chat: ["answered", ""], new: ["not started", ""], other: [task.state, ""] } as Record<string, [string, string]>)[stage];
  const denied = v.events.filter((e: any) => e.kind === "answer" && e.data?.decision === "deny").length;
  const a = st?.agent ?? {};
  // The places this task's own account reaches, as the server makes its sandbox: a task on a model server of the
  // person's own reaches that server, not what the program's own login does. None when the settings no longer offer
  // what the task runs as: its next turn is refused, and nothing is reached.
  const network: string[] | null = v.network === undefined ? a.network ?? [] : v.network;
  const fence: string[] = [...v.events].reverse().find((e: any) => e.kind === "note" && /^(Sandbox ready|No sandbox)/.test(e.data?.text ?? ""))?.data?.lines ?? [];
  const sees = fence.find((l) => /sees/.test(l));
  const chat = !!v.chat;
  // A plain folder Workroom keeps the history of: no branch or base is shown, and the copy is said in plain words.
  const kept = !!project.history;
  const c = v.check;
  // Where it stands, in a sentence a first-time person reads at a glance; the pill in the task's head says it short.
  const place = finishPlace(task);
  const standing: Record<string, string> = { asks: "Waiting for your answer", held: "Waiting to be let in", failed: "The last turn failed",
    resting: task.waits?.for === "limit" ? `Its account is ${restWords(task)}` : task.waits?.why, line: ["consent", "restart", "refused"].includes(task.line?.for) ? task.line.why : task.line?.for === "after" ? "Waiting for other tasks" : task.line?.for === "paused" ? task.line.why : ["server", "step", "start"].includes(task.line?.for) ? task.line.words : "Waiting in line to start", finishing: finishPlace(task)?.words ?? "In line to finish", online: finishPlace(task)?.words ?? "Waits online", running: "Working on it", checking: capital(checkWait(task)).replace("Waits", "Waiting"), command: "Waiting for its command", yours: chat ? "Answered, your turn" : choiceWaits(task) ? "Waiting for your choice" : finishCombined(task) ? "Combined with newer work: look at it, then finish it" : place?.state === "online" && !place.newer && place.still ? place.words : finishBack(task) ? "Left the line without going in" : finishPlace(task)?.still ? "In line to finish, and the line stands still" : "Waiting for you to look it over",
    finish: "Done in its workflow", ended: "Done in its workflow", finished: `Its work is in ${task.also?.length ? "its projects" : "the project"}`, closed: "Closed: it changed no file, so there was nothing to bring in",
    answer: "Its answer is ready to read; it changed no file", maker: "Waiting for whoever started it", busy: capital(busyWords(task)), rest: capital(atRestWords(task)), chat: "Answered", new: "Not started yet", other: task.state };
  const checkWords = !project.check_command && !c ? "none set (the project's settings)" : !c ? "not run yet"
    : `${(CHECK_WORDS[c.state] ?? [c.state])[0].replace(/^check /, "")}${c.current || c.state === "running" ? "" : task.state === "merged" ? " (before Finish)" : " (earlier work)"}`;
  const checkTone = !c ? "" : c.state === "passed" && (c.current || task.state === "merged") ? "ok" : c.state === "running" || c.state === "stopped" ? "" : c.state === "passed" || c.state === "unsure" ? "warn" : "bad";
  const showWork = !chat && task.worktree && !isClosed(task);
  return (
    <aside id="details" className={`details${tabs ? " d-tabbed" : ""}${pane ? " d-pane" : ""}`} aria-label="Details of this task">
      <div className="phone-only details-head"><b>Details</b><span className="grow" /><button id="details-close" className="link" type="button" onClick={onClose}>Close</button></div>
      {tabs}
      {pane}
      <div className="d-body" hidden={!!pane}>
      {/* Where it stands and what to do next come first: the buttons are never under the fold. */}
      <section id="d-now" className="d-now" aria-label="Where it stands">
        <span className="d-label">Where it stands</span>
        <b id="d-standing" className={agentWords[1]}>{standing[stage] ?? task.state}</b>
        <MoveLine task={task} />
        <div className="details-actions">{primary}{onReview && fileCount ? <button id="d-review" type="button" onClick={onReview}>{chat ? "See the files" : "Review changes"}</button> : null}</div>
        <div className="details-more" aria-label="More you can do">{more}</div>
      </section>

      <section className="d-card" aria-labelledby="d-changes-h">
        <h3 id="d-changes-h" className="d-card-h">{chat ? "Files" : "Changes"}</h3>
        <KV id="d-status" className="kv small" pairs={[
          ["Changes", diffPending ? "…" : files.length ? `+${add} −${del} · ${fileCount} file${fileCount === 1 ? "" : "s"}` : "none yet"],
          !chat && ["Check", checkWords, checkTone],
          // Beside the check and never in its place: where the check waits for Finish, what the quick one said.
          !chat && v.quick_check && ["Quick check", <span id="d-quick" title={v.quick_check.words}>{`${(QUICK_WORDS[v.quick_check.state] ?? [v.quick_check.state])[0].replace(/^quick check /, "")}${v.quick_check.current ? "" : " (earlier work)"}`}</span>],
          clashes && showWork && ["Clashes now", <span id="d-clash-count" title="How many of this task's files don't fit together with the project's newest version by themselves">{clashesInShort(clashes)}</span>, clashes.count ? "warn" : ""],
          // Said before Update or Finish is pressed: nobody else than the one who wrote the work, if it can be helped.
          combines && showWork && ["If newer work clashes", <span id="d-combines" title={combines.why ? `${combines.instead_of} wrote this work and cannot take it now: ${combines.why}` : `${combines.name} is asked to bring the two together`}>{`${combines.name} combines it${combines.instead_of ? `, as ${combines.instead_of} can't now` : ""}`}</span>],
          // Named by whoever made the task: a word to the others, not a limit.
          task.changes?.length ? ["Is to change", <span id="d-will-change">{task.changes.join(", ")}</span>] : null]} />
        {files.length ? <div id="d-files" className="files mono small">
          {files.slice(0, 8).map((f) => <div key={f.id} className="f"><span className="p" title={shownPath(f)}>{shownPath(f)}</span><span className="add">{`+${f.add}`}</span>{f.del ? <span className="del">{`−${f.del}`}</span> : null}</div>)}
          {files.length > 8 ? <div className="dim">{`and ${files.length - 8} more`}</div> : null}
        </div> : <div id="d-files" hidden />}
        <ClashingFiles id="d-clashes" clashes={showWork ? clashes : null} project={project} several={!!task.also?.length} className="text-xs text-muted-foreground" />
        {/* Other unfinished tasks that changed the same files: known before one of them is finished. */}
        {task.same_files?.length ? <ul id="d-same" className="mt-2 grid list-none gap-1 p-0 text-xs text-muted-foreground" aria-label="Also changed by other tasks">
          {task.same_files.map((s: any) => <li key={s.task} className="wrap-anywhere">
            <button type="button" className="link" data-task={s.task} onClick={() => openTask(s.task)}>{`“${s.title}”`}</button>
            {` has changed ${s.files.join(", ")}${s.count > s.files.length ? ` and ${s.count - s.files.length} more` : ""} too`}</li>)}
        </ul> : null}
      </section>

      <section className="d-card" aria-labelledby="d-agent-h">
        <h3 id="d-agent-h" className="d-card-h">{chat ? "Chat" : "Task"}</h3>
        <KV id="d-facts" className="kv" pairs={[
          // A coordinator's conversation is a quick chat of its own, about one project: that project is named.
          ["Project", task.lead_of ? `${CHAT_WORDS}, coordinator of ${st?.projects?.find((p: any) => p.id === Number(task.lead_of))?.name ?? "a project"}` : chat ? CHAT_WORDS : project.name],
          task.also?.length ? ["Also changes", <span id="d-also">{task.also.map((x: any) => x.project || "a project of another organization").join(", ")}</span>] : null,
          // The goal it counts toward, as it was when the task was put in it.
          !chat && task.goal ? ["Goal", <span id="d-goal">{task.goal_name || task.goal}</span>] : null,
          ["Agent", `${taskAgentName(st, task) ?? "the project's"}${v.agent_off ? (v.agent_off.elsewhere ? " (for other organizations only)" : " (turned off in Settings)") : task.kind ? " (chosen for this task)" : ""}`],
          task.agent_name ? ["Started as", task.agent_name] : null,
          // On a workflow of your own: the agent a step put on the item, and who a message written now goes to.
          task.agent_on ? ["Worked last", <span id="d-agent-on">{task.agent_on.name || task.agent_on.agent || "the item's agent"}</span>] : null,
          // The account it runs as is said too: a step with no agent of its own gives the turn to the item's, which may run
          // as another account than the step's agent that worked last.
          replyTo && !v.workflow?.builtin ? ["Messages go to", <span id="d-reply-to">{replyTo.of === "workflow" ? "this step's actions" : `${replyTo.name || "the item's agent"}${replyTo.of === "step" ? " (this step's agent)" : ""}${replyTo.account ? `, as ${runsAsName(st, task.project_id, replyTo.account)}` : ""}${replyTo.access === "read" ? ", which only reads here" : replyTo.access === "try" ? ", which only tries things here" : ""}`}</span>] : null,
          ["Model", <span id="d-model">{modelOfItem(task)}</span>],
          ["Goes ahead", goesAhead(task, rules, v.rules)],
          ["Runtime", <span id="d-runtime">{spentWords(spent)}</span>],
          spend ? ["Cost", <span id="d-cost" className="wb-num">{spend}</span>] : null]} />
        {/* In sight, not behind a pointer: a phone has none, and what a cost means is asked at once. */}
        {spend ? <p id="d-cost-why" className="dim small">{costWords(spend, [...v.turns, ...sessions, ...(v.searches ?? [])].map((x: any) => x.no_cost))}</p> : null}
      </section>

      {task.lead_of ? <section className="d-card"><h3 className="d-card-h">Its project's tasks</h3><LeadOverview st={st} projectId={Number(task.lead_of)} /></section> : null}

      <section className="d-card" aria-labelledby="d-wall-h">
        <h3 id="d-wall-h" className="d-card-h">Safety</h3>
        <KV id="d-wall" className="kv" pairs={[
          ["Sandbox", v.no_sandbox ? "off: its agent runs as you" : a.sandbox ?? "", !v.no_sandbox && a.sandbox ? "ok" : "bad"],
          ["Internet", <span id="d-network">{v.no_sandbox ? "open: it can connect anywhere" : !network ? "not known: the settings no longer offer its account" : network.length
            // Each address whole (a host and its port are not split across lines); the list breaks between them.
            ? network.map((x: string, i: number) => <span key={x}>{i ? ", " : ""}<span className="inline-block max-w-full">{x.replace(/:443$/, "")}</span></span>) : "none"}</span>],
          ["Sees", <span title={sees ? local(sees) : ""}>{v.no_sandbox ? "all you can: your home folder and other projects too" : sees ? "its work copy, /usr, the loader's cache" : "a copy of the task's files"}</span>],
          ["Blocked", denied ? `${denied} in this task` : "nothing so far", denied ? "bad" : ""]]} />
      </section>

      {v.task_rules?.length ? <TaskAllowed taskId={task.id} chat={chat} list={v.task_rules} /> : null}

      {chat ? null : <SidesCard task={task.id} />}
      {chat ? null : <WhyThis taskId={task.id} />}

      <section className="d-card d-connected" aria-label="Connected work">
        {/* An attempt is linked, and asks a goal for something, once it was kept. */}
        {chat || isOpenAttempt(task) ? null : <Links taskId={task.id} st={st} />}
        {chat || isOpenAttempt(task) ? null : <Requests task={task} st={st} />}
        <h3 className="sec">Shared folders</h3>
        <SharedFolders id="d-shares" taskId={task.id} st={st} />
      </section>

      {/* What a developer opens the work with: the branch, what it started from, and its folder on this machine. */}
      {!chat && (!kept || showWork) ? <details id="d-dev" className="d-dev">
        <summary>Details for developers</summary>
        <KV id="d-dev-facts" className="kv small" pairs={[
          !kept && task.branch ? ["Branch", task.branch, "mono"] : null,
          !kept ? ["Base", `${project.base_branch}${task.base_sha ? ` @ ${short(task.base_sha).slice(0, 7)}` : ""}`, "mono"] : null,
          // Where the task's work is on this machine, to open in an editor or a terminal: its git worktree. Gone once the
          // task is finished or discarded.
          showWork ? ["Work copy",
            <span className="grid gap-1"><CopyText id="d-worktree" text={task.worktree} what="work copy's folder" className="mt-0.5" />
              {kept ? <span className="dim small">The task's copy of your folder.</span>
                : <span className="dim small" title="In git words: the task's worktree, its branch checked out in a folder of its own">Open it in your editor or a terminal. What you change there is committed at the end of the agent's next turn; a finish takes only what is committed.</span>}</span>] : null]} />
      </details> : null}

      {/* The last: it comes a moment after the rest, may not come at all, and changes its height, so nothing stands below. */}
      {shown && !pane && !chat && (v.turns.length || c || v.quick_check) ? <TimesCard task={task.id} steps={v.workflow?.steps ?? []} /> : null}
      </div>
    </aside>
  );
}
