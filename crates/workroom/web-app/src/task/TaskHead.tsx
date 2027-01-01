// The top of a task's page: its title and where it stands, the next step, and the lines under them.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { PanelRightClose, PanelRightOpen, ShieldOff } from "lucide-react";
import { Said } from "@/components/app/said";
import { Button } from "@/components/ui/button";
import { cost } from "../lib/figures";
import { withKeys } from "../lib/keys";
import { openProjectSettings, openSettings } from "../lib/openSettings";
import { plainWhy } from "../lib/plain";
import { useNav } from "../lib/route";
import { capital, checkWaits, personMerges, seconds, short } from "../lib/words";
import { AttemptLine } from "./AttemptLine";
import { TaskStatePill } from "./finish";
import { FinishLine } from "./FinishLine";
import { FlowBar } from "./FlowBar";
import { AsideLine } from "./Later";
import type { Actions, NextStep, Offers } from "./offers";
import { CheckPill } from "./pills";
import { PlaceInLine } from "./PlaceInLine";
import { RoomLine } from "./RoomLine";
import { AskAside } from "./Sides";
import { readAgain } from "./useTask";

/** The next step, in the head or on a phone under it (`nextOf` in task/offers.ts says when). */
export function NextButton({ next, actions }: { next: NextStep | undefined; actions: Actions }) {
  return next ? <Button id="t-next" data-next={next.key} size="sm" variant={next.quiet ? "outline" : "default"}
    className="wb-press ml-auto h-8 max-w-64 flex-none rounded-full" title={next.title} onClick={() => void actions[next.key]()}><span className="truncate">{next.label}</span></Button> : null;
}

type Details = { shown: boolean; keys: string; toggle: () => void };
export function TaskHead({ v, offers, actions, projectName, heldN, phone, details, onHeld }: { v: any; offers: Offers; actions: Actions; projectName: string; heldN: number; phone: boolean; details: Details; onHeld: () => void }) {
  const { go } = useNav();
  const { task, project, permissions } = v, { chat, line, place } = offers;
  const does = withKeys(`${details.shown ? "Hide" : "Show"} the details`, details.keys);
  return (
    <div className="task-head">
      <div className="crumbs"><button className="link" data-view="overview" type="button" aria-label="Overview" onClick={() => go("overview")}><span className="l-wide">Overview</span><span className="l-phone" aria-hidden="true">‹</span></button><span className="l-wide"> / </span><span id="t-key" data-id={task.id}>{projectName}</span></div>
      <h2 className="text-balance" id="t-title">{task.title}</h2>
      <TaskStatePill id="t-state" task={{ ...task, chat, line, finish_line: place, pending: permissions.length }} base={project.base_branch} plain={offers.kept && !offers.several} />
      {v.no_sandbox ? <button id="t-open" className="pill warn flex-none before:hidden" type="button" aria-label="No sandbox" title="The sandbox is off for this project: this agent runs as you, and can reach whatever you can on this computer" onClick={() => void (v.chat ? openSettings("rules") : openProjectSettings(project.id, undefined, "agent.sandbox"))}><ShieldOff className="size-3.5" aria-hidden /><span className="max-sm:hidden">no sandbox</span></button> : null}
      {heldN ? <button id="t-held" className="pill warn" type="button" title="A message between agents waits for you: release or drop it" onClick={onHeld}>{heldN === 1 ? "message held" : `${heldN} messages held`}</button> : null}
      {/* One group, at the right end of whichever line it is on. */}
      <div className="head-end ml-auto flex flex-none items-center gap-2">
        {chat || ["new", "discarded"].includes(task.state) ? null : <AskAside task={task.id} />}
        {phone ? null : <NextButton next={offers.next} actions={actions} />}
        <Button id="t-panel" variant="ghost" size="icon" className="text-muted-foreground max-[640px]:size-10" aria-controls="details" aria-expanded={details.shown}
          aria-label={does} title={does} onClick={(e) => { e.stopPropagation(); details.toggle(); }}>
          {details.shown ? <PanelRightClose /> : <PanelRightOpen />}
        </Button>
      </div>
    </div>
  );
}

/** The lines under the head: what the task waits for and what its last turn came to. `asRead`: the task as the server has
 *  it, put aside or not. */
export function TaskLines({ id, v, asRead, st, diff, offers, actions, projectName, phone }: { id: number; v: any; asRead: any; st: any; diff: any; offers: Offers; actions: Actions; projectName: string; phone: boolean }) {
  const { task, sessions, check } = v, { chat, line, place, heavy, show, restart } = offers;
  const usd = sessions.reduce((n: number, s: any) => n + (s.cost_usd || 0), 0);
  return (<>
    <div id="t-under" className="flex items-center justify-between gap-2">
      <div id="t-meta" className="dim small min-w-0">{[projectName, usd ? `${cost(usd)} so far` : ""].filter(Boolean).join("  ·  ")}</div>
      {phone ? <NextButton next={offers.next} actions={actions} /> : null}
    </div>
    <AttemptLine task={task} st={st} />
    {line ? <RoomLine id={id} line={line} onDone={() => readAgain(id)} /> : null}
    {/* While what goes in waits for a command, the line below says for what: that is the one to read. */}
    {place && !(heavy && place.state === "going") ? <FinishLine id={id} place={place} combines={offers.combines} onFinish={offers.ready ? () => void actions.merge() : undefined} onDone={() => readAgain(id)} /> : null}
    {heavy ? <PlaceInLine words={heavy.words} why={`${heavy.why}. It starts by itself.`} /> : null}
    <div id="t-note" className={`dim small${offers.failed ? " bad" : ""}`}><Said text={offers.note} /></div>
    {show.merge && personMerges(diff) ? <div id="t-person-merges" className="dim small wrap-anywhere">{personMerges(diff)}</div> : null}
    <AsideLine task={asRead} />
    {restart ? <div id="t-restart" className="dim small">{restart}</div> : null}
    <div id="t-check" className="dim small">{!check ? null : <>
      <CheckPill c={check} finished={task.state === "merged"} waits={checkWaits({ command_waits: heavy })} title={`${check.command} on ${short(check.head).slice(0, 7)}`} />{check.state === "running" ? "" : ` · ${seconds(check.duration_ms)}`}{check.why ? `: ${plainWhy(check.why).head}` : ""}</>}</div>
    {/* Which of the project's two checks the work has had, in words and with no pill: it is not the check. */}
    {!chat && v.quick_check ? <div id="t-quick" className="dim small">{capital(v.quick_check.words)}</div> : null}
    {chat ? null : <FlowBar id={id} task={task} flow={v.workflow} asks={v.permissions.length > 0} finish={offers.toFinish && show.merge ? { words: offers.words.merge, run: () => void actions.merge(), plain: offers.kept && !offers.several } : undefined} />}
  </>);
}
