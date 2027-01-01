// One task given to two or three agents: each attempt beside the others, and the choice of the one to keep. Its address
// is `attempts/PROJECT/ID`, which every list, notification and `workroom task` leads to. All that it shows comes in one
// answer (engine/attempts_view.rs).
//
// Design: a calm comparison. The attempts are equals, so no card and no button stands out from the others, and the parts
// of the cards stand at one height so that the eye goes across. The accent is for what works now and what asks. Borrowed
// from the "compare" tables of shops and phones, with a switch in place of the columns where there is room for one.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { SquareSplitHorizontal } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Segmented } from "@/components/app/form";
import { EmptyState } from "@/components/workbench/empty-state";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import { useNarrow } from "@/hooks/use-narrow";
import { cn } from "@/lib/utils";
import { act, api } from "../lib/api";
import { useAppState } from "../lib/appState";
import { attemptName, canStart } from "../lib/attempts";
import { inTokens } from "../lib/attemptUse";
import { placeName } from "../lib/chats";
import { useHere } from "../lib/here";
import { queryClient } from "../lib/query";
import { place, useNav, useRoute } from "../lib/route";
import { useLiveReread } from "../lib/soon";
import { AttachedChip } from "../task/Conversation";
import { AttemptCard, partsOf } from "../task/AttemptCard";
import { useKeep } from "../task/keepAttempt";
import { modelWords } from "../task/ranAs";
import { Differences, SkillWords, Words } from "../task/Suggestions";
import { Fold } from "../task/WaitCard";
import { Page } from "./Page";

/** The least width of an attempt's card where they stand beside each other: three from about 1200 px of the page. */
const CARD_PX = 380;
// The events of an attempt that change what is shown here; an answer that is just being written is not among them.
const MOVES = ["say", "ask", "answer", "result", "note", "check", "quick_check"];

/** What the two of a trial try: the agent's words for the note or skill, or the person's own, in full and as plain text, as
 *  the suggestion's card shows them. */
function Tried({ trial: t }: { trial: any }) {
  if (t.moved) return <p id="attempts-tried" className="m-0 max-w-3xl text-sm text-muted-foreground">This project is in another organization now than the agent, so what was tried is not said here.</p>;
  const skill = t.kind === "skill", what = skill ? "skill" : "note";
  const title = { add: `A new ${what} for ${t.agent_name}`, change: `A change of a ${what} of ${t.agent_name}`, remove: `Removing a ${what} of ${t.agent_name}` }[t.action as "add" | "change" | "remove"];
  return (
    <section aria-label="What is tried" id="attempts-tried" className="flex max-w-3xl min-w-0 flex-col gap-3">
      <h2 className="m-0 text-sm font-semibold wrap-anywhere">{title}</h2>
      {skill ? <>
        <Words quiet name="name" label="Its name">{t.note}</Words>
        {t.action === "change" ? <Differences was={t.was} now={t.text} /> : null}
        <SkillWords says={t.action === "remove" ? t.was : t.text} label={t.action === "remove" ? "It said" : t.action === "change" ? "The whole text, as it would read" : "The how-to"} />
      </> : <>
        {t.action === "add" ? null : <Words name="now" label="It said">{t.was}</Words>}
        {t.action === "remove" ? null : <Words name="text" label={t.action === "change" ? "It would say" : "The note"}>{t.text}</Words>}
      </>}
      <p className="m-0 text-xs text-muted-foreground wrap-anywhere">{"Tried on "}<a href={`#task-${t.task.id}`} className="font-medium text-foreground underline decoration-border underline-offset-2">{t.task.title || `task ${t.task.id}`}</a>{t.stepless ? ", without the steps of its workflow" : ""}. Nothing of it goes into your project.</p>
    </section>
  );
}

export default function AttemptsPage() {
  const { path, query } = useRoute();
  const nav = useNav();
  const [project, id] = path;
  const st = useAppState();
  const here = useHere();
  const [el, setEl] = useState<HTMLElement | null>(null);
  const key = ["try", project, id];
  const q = useQuery<any>({ queryKey: key, enabled: !!project && !!id, queryFn: () => api("GET", `/api/projects/${encodeURIComponent(project)}/tries/${encodeURIComponent(id)}`) });
  const work = q.data, attempts: any[] = work?.attempts ?? [];
  // Until the first answer is there, whose task it is that moved is not known: the answer can be from before it did.
  useLiveReread([key], (e) => e.kind === "state" || (MOVES.includes(e.kind) && (!work || attempts.some((a) => a.task === e.task_id))), { ms: 1000, min: 200, mode: "throttle" });
  const narrow = useNarrow(el, CARD_PX * (attempts.length || 2) - 1);
  const [dialog, keep, none] = useKeep();
  // Where one is shown at a time: the one that was picked, else the one that asked as the page opened, which stays.
  const first = useRef(0);
  if (!first.current && attempts.length) first.current = (attempts.find((a) => a.asks.length) ?? attempts[0]).place;
  const picked = attempts.some((a) => String(a.place) === query.attempt) ? Number(query.attempt) : first.current;

  if (!work) {
    return <div id="attempts" ref={setEl}>{!project || !id ? <EmptyState icon={<SquareSplitHorizontal className="size-5" />} title="Several attempts at one task" body="Open one from the list of tasks."
      action={<Button variant="outline" className="wb-press h-10 rounded-full px-5" onClick={() => nav.go("tasks")}>Open Tasks</Button>} />
      : q.error ? <ErrorState name="attempts" title="This work can’t be shown" body={(q.error as Error).message} onRetry={() => void q.refetch()} />
      : <LoadingRows rows={4} label="Reading the attempts" />}</div>;
  }
  const open = work.state === "open", kept = attempts.find((a) => a.task === work.kept_task);
  const where = { project: Number(project), id: Number(id) };
  const all = attempts.map((a) => ({ n: a.place, task: a.task, state: a.state }));
  // Two attempts that only try a suggestion for an agent: nothing of them is kept, and the way on is the suggestion's card.
  const trial = work.trial;
  const start = async () => {
    await act(() => api("POST", `/api/projects/${where.project}/tries/${where.id}/start`, {}), null);
    void queryClient.invalidateQueries({ queryKey: ["try"] });
  };
  const keepOne = async (a: any) => {
    if (await keep(where, all.find((x) => x.task === a.task)!, all.filter((x) => x.task !== a.task)) && !work.hidden) nav.go(`task-${a.task}`);
    // Where it was hidden, this page says now who it was.
  };
  const show = async () => {
    await act(() => api("POST", `/api/projects/${where.project}/tries/${where.id}/show`, {}), null);
    void queryClient.invalidateQueries({ queryKey: ["try"] });
  };
  // The one that was kept is a task like any other, and can have been discarded since.
  const since = kept?.state === "discarded" ? ` Attempt ${kept.place} was discarded since.` : "";
  const who = work.was_hidden && kept?.agent ? `: ${kept.agent.named || kept.agent.runs_as_name || kept.agent.runs_as}, ${modelWords(st, kept.agent, String(project))}` : "";
  const stands = open ? work.try?.words ?? "" : trial ? "The trial is over. Both attempts were discarded, and can still be looked at."
    : kept ? `Attempt ${kept.place} was kept${who}. ${attempts.length === 2 ? "The other one was" : "The others were"} discarded, and can still be looked at.${since}` : "None of these attempts was kept. They can still be looked at.";
  const back = <Button id="attempts-back" type="button" className="wb-press h-10 rounded-full px-4" onClick={() => nav.go("needs")}>Back to the suggestion</Button>;
  return (
    <div id="attempts" ref={setEl} data-state={work.state} data-narrow={narrow || undefined}>
      {dialog}
      <Page wide title={<span className="wrap-anywhere">{work.title}</span>}
        purpose={<><span id="attempts-stand" role="status" className="text-foreground">{stands}</span>{`  ·  ${here?.nameOf(where.project) ?? placeName(st, where.project)}`}
          {work.hidden ? <span id="attempts-hidden" className="block">{"Who did what is hidden until you choose. "}<button id="attempts-show" type="button" onClick={() => void show()}
            className="min-h-8 rounded-sm font-medium underline decoration-border underline-offset-2 hover:decoration-current focus-visible:outline-2 focus-visible:outline-ring max-sm:min-h-10">Show who did what</button></span> : null}</>}
        actions={open ? <>
          {attempts.every(canStart) ? <Button id="attempts-start" type="button" className="wb-press h-10 rounded-full px-4" onClick={() => void start()}>{`Start ${attempts.length} attempts`}</Button> : null}
          {trial?.waits ? back : null}
          <Button id="attempts-none" type="button" variant="ghost" className="wb-press h-10 rounded-full px-4" onClick={() => void none(where, all, !!trial)}>{trial ? "Stop the trial" : "Keep none"}</Button>
        </> : trial?.waits ? back : kept ? <Button id="attempts-kept" type="button" className="wb-press h-10 rounded-full px-4" onClick={() => nav.go(`task-${kept.task}`)}>Open the kept one</Button> : null}>
        {trial ? <Tried trial={trial} /> : null}
        <section aria-label="What you asked for" id="attempts-asked" className="flex max-w-3xl min-w-0 flex-col gap-2">
          <Fold><p className="m-0 whitespace-pre-wrap text-sm leading-5 wrap-anywhere">{work.prompt}</p></Fold>
          {work.attachments?.length ? <div className="legacy flex flex-wrap gap-1.5">{work.attachments.map((a: any, i: number) => <AttachedChip key={`${i}-${a.name}`} a={a} />)}</div> : null}
        </section>
        {narrow ? <Segmented name="attempt" label="Which attempt is shown" value={String(picked)} onChange={(v) => nav.replace(place("attempts", [project, id], { attempt: v }))}
          options={attempts.map((a) => ({ value: String(a.place), label: `${attemptName({ n: a.place, name: a.name })}: ${a.says}` }))} /> : null}
        {/* The cards share the rows of one grid, so the same part of each stands at the same height. */}
        <div id="attempts-cards" className={cn("grid min-w-0 gap-x-4 gap-y-0", narrow ? "grid-cols-[minmax(0,1fr)]" : attempts.length === 3 ? "grid-cols-3" : "grid-cols-2")} style={{ gridTemplateRows: `repeat(${partsOf(work) - 1}, auto) 1fr` }}>
          {attempts.map((a) => <AttemptCard key={a.task} a={a} st={st} hidden={narrow && a.place !== picked} keep={() => void keepOne(a)}
            projectName={here?.nameOf(where.project) ?? ""} work={{ open, trial: !!trial, project: String(project), tokens: inTokens(attempts), documents: work.documents, has_check: work.has_check, kept_task: work.kept_task }} />)}
        </div>
      </Page>
    </div>
  );
}
