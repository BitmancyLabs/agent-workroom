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
import { canStart } from "../lib/attempts";
import { placeName } from "../lib/chats";
import { useHere } from "../lib/here";
import { queryClient } from "../lib/query";
import { place, useNav, useRoute } from "../lib/route";
import { useLiveReread } from "../lib/soon";
import { AttachedChip } from "../task/Conversation";
import { AttemptCard, partsOf } from "../task/AttemptCard";
import { useKeep } from "../task/keepAttempt";
import { Fold } from "../task/WaitCard";
import { Page } from "./Page";

/** The least width of an attempt's card where they stand beside each other: three from about 1200 px of the page. */
const CARD_PX = 380;
// The events of an attempt that change what is shown here; an answer that is just being written is not among them.
const MOVES = ["say", "ask", "answer", "result", "note", "check", "quick_check"];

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
  useLiveReread([key], (e) => e.kind === "state" || (MOVES.includes(e.kind) && attempts.some((a) => a.task === e.task_id)), { ms: 1000, min: 200, mode: "throttle" });
  const narrow = useNarrow(el, CARD_PX * (attempts.length || 2) - 1);
  const [dialog, keep, none] = useKeep();
  // Where one is shown at a time: the one that was picked, else the one that asked as the page opened, which stays.
  const first = useRef(0);
  if (!first.current && attempts.length) first.current = (attempts.find((a) => a.asks.length) ?? attempts[0]).place;
  const picked = attempts.some((a) => String(a.place) === query.attempt) ? Number(query.attempt) : first.current;

  if (!work) {
    return <div id="attempts" ref={setEl}>{!project || !id ? <EmptyState icon={<SquareSplitHorizontal className="size-5" />} title="Several attempts at one task" body="Open one from the list of tasks." />
      : q.error ? <ErrorState name="attempts" title="This work can’t be shown" body={(q.error as Error).message} onRetry={() => void q.refetch()} />
      : <LoadingRows rows={4} label="Reading the attempts" />}</div>;
  }
  const open = work.state === "open", kept = attempts.find((a) => a.task === work.kept_task);
  const where = { project: Number(project), id: Number(id) };
  const all = attempts.map((a) => ({ n: a.place, task: a.task, state: a.state }));
  const start = async () => {
    await act(() => api("POST", `/api/projects/${where.project}/tries/${where.id}/start`, {}), null);
    void queryClient.invalidateQueries({ queryKey: ["try"] });
  };
  const keepOne = async (a: any) => {
    if (await keep(where, all.find((x) => x.task === a.task)!, all.filter((x) => x.task !== a.task))) nav.go(`task-${a.task}`);
  };
  const stands = !open ? (kept ? `Attempt ${kept.place} was kept. The others were discarded, and can still be looked at.` : "None of these attempts was kept. They can still be looked at.")
    : work.try?.words ?? "";
  return (
    <div id="attempts" ref={setEl} data-state={work.state} data-narrow={narrow || undefined}>
      {dialog}
      <Page wide title={<span className="wrap-anywhere">{work.title}</span>}
        purpose={<><span id="attempts-stand" role="status" className="text-foreground">{stands}</span>{`  ·  ${here?.nameOf(where.project) ?? placeName(st, where.project)}`}</>}
        actions={open ? <>
          {attempts.every(canStart) ? <Button id="attempts-start" type="button" className="wb-press h-10 rounded-full px-4" onClick={() => void start()}>{`Start ${attempts.length} attempts`}</Button> : null}
          <Button id="attempts-none" type="button" variant="ghost" className="wb-press h-10 rounded-full px-4" onClick={() => void none(where, all)}>Keep none</Button>
        </> : kept ? <Button id="attempts-kept" type="button" className="wb-press h-10 rounded-full px-4" onClick={() => nav.go(`task-${kept.task}`)}>Open the kept one</Button> : null}>
        <section aria-label="What you asked for" id="attempts-asked" className="flex max-w-3xl min-w-0 flex-col gap-2">
          <Fold><p className="m-0 whitespace-pre-wrap text-sm leading-5 wrap-anywhere">{work.prompt}</p></Fold>
          {work.attachments?.length ? <div className="legacy flex flex-wrap gap-1.5">{work.attachments.map((a: any, i: number) => <AttachedChip key={`${i}-${a.name}`} a={a} />)}</div> : null}
        </section>
        {narrow ? <Segmented name="attempt" label="Which attempt is shown" value={String(picked)} onChange={(v) => nav.replace(place("attempts", [project, id], { attempt: v }))}
          options={attempts.map((a) => ({ value: String(a.place), label: `Attempt ${a.place}: ${a.says}` }))} /> : null}
        {/* The cards share the rows of one grid, so the same part of each stands at the same height. */}
        <div id="attempts-cards" className={cn("grid min-w-0 gap-x-4 gap-y-0", narrow ? "grid-cols-[minmax(0,1fr)]" : attempts.length === 3 ? "grid-cols-3" : "grid-cols-2")} style={{ gridTemplateRows: `repeat(${partsOf(work) - 1}, auto) 1fr` }}>
          {attempts.map((a) => <AttemptCard key={a.task} a={a} st={st} hidden={narrow && a.place !== picked} keep={() => void keepOne(a)}
            projectName={here?.nameOf(where.project) ?? ""} work={{ open, documents: work.documents, has_check: work.has_check, kept_task: work.kept_task }} />)}
        </div>
      </Page>
    </div>
  );
}
