// A restart of Workroom that waits for running commands to end, such as for an update: a line under the top bar says
// so, which tasks' commands it waits for (each a way to it), how many other tasks are at work and are cut, and when it
// happens at the latest. Of those in another organization it says only how many.
// The person may have it at once, which cuts what runs, or call it off. A restart that could not be made says why.
import { useState } from "react";
import { Hourglass, RefreshCw, TriangleAlert, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { useConfirm } from "@/components/workbench/confirm";
import { logAction } from "@/components/workbench/log";
import { api } from "../lib/api";
import { loadState } from "../lib/appState";
import { ELSEWHERE, useHere } from "../lib/here";
import { GONE_WORDS, NOT_ALL_AGAIN, movedTo, restartWorkroom, waitedFor, workWords, type Restart } from "../lib/restart";
import { restEnds } from "../lib/time";
import { toast } from "../lib/toast";
import { plural } from "../lib/words";

const LINE = "flex flex-none flex-wrap items-center gap-x-3 gap-y-2 border-b bg-muted px-4 py-2 text-sm";
// The tasks named one by one; more than these are counted.
const NAMED = 4;

export function Restarting({ now }: { now: Restart | undefined }) {
  const here = useHere();
  const [dialog, confirm] = useConfirm();
  const [busy, setBusy] = useState(false);
  const [read, setRead] = useState("");
  const failed = now?.failed ?? "";
  if (!now?.waiting) {
    if (!failed || failed === read) return null;
    return (
      <div id="restart-failed" role="alert" className={LINE}>
        <TriangleAlert className="size-4 flex-none text-wb-s-amber" aria-hidden="true" />
        <span className="min-w-0 flex-1 text-pretty">{failed}</span>
        <Button size="sm" variant="ghost" aria-label="Close" onClick={() => setRead(failed)}><X className="size-4" /></Button>
      </div>
    );
  }
  const { until, update, port, at_work: work, turns_unread: unread } = now.waiting;
  const held = waitedFor(now.waiting);
  // What it does not wait for: cut at the restart, to go on by itself afterwards. Not said where it is not known.
  const cut = unread ? 0 : work.length - held.length;
  const named = held.filter((w) => here?.holdsTask(w.task)), away = held.filter((w) => !here?.holdsTask(w.task));
  const asks = away.filter((w) => w.asks).length;
  const turns = unread ? 0 : work.filter((w) => w.what === "turn").length, commands = held.filter((w) => w.runs).length;
  const stops = [commands ? plural(commands, "command") : "", turns ? plural(turns, "turn") : ""].filter(Boolean).join(" and ");
  const next = movedTo(port);
  const go = async () => {
    logAction("page.restart_now");
    if ((work.length || unread) && !(await confirm({ name: "restart-now", title: "Restart now?", yes: "Restart now", no: "Keep waiting", danger: true,
      body: `${stops ? `${stops} still ${commands + turns === 1 ? "runs and is" : "run and are"} cut. ` : ""}What was written so far is kept, and the work goes on by itself after the restart.${held.some((w) => w.again === false) ? ` ${NOT_ALL_AGAIN}` : ""}` }))) return;
    setBusy(true);
    try { if ((await restartWorkroom(true)) === "gone") { toast(GONE_WORDS, true); setBusy(false); } }
    catch (e) { toast((e as Error).message, true); setBusy(false); }
  };
  const off = async () => {
    logAction("page.restart_off");
    setBusy(true);
    try { await api("POST", "/api/restart/cancel", {}); toast("Workroom does not restart. Turns start again."); }
    catch (e) { toast((e as Error).message, true); }
    await loadState().catch(() => {});
    setBusy(false);
  };
  return (
    <div id="restart-waiting" role="status" className={LINE}>
      {dialog}
      <Hourglass className="size-4 flex-none text-muted-foreground" aria-hidden="true" />
      <div className="min-w-0 flex-1 basis-72 text-pretty">
        <span className="font-medium">{update ? "An update of Workroom is waiting for running commands to end." : "Workroom restarts once running commands have ended."}</span>{" "}
        {held.length ? <span id="restart-for">Waiting for {named.slice(0, NAMED).map((w, i) => (
          <span key={w.task}>{i ? ", " : ""}<a className="underline underline-offset-2" href={`#task-${w.task}`}>{w.title || `#${w.task}`}</a> ({workWords(w)})</span>
        ))}{named.length > NAMED ? ` and ${named.length - NAMED} more` : ""}{away.length ? `${named.length ? ", and " : ""}${plural(away.length, "task")} in ${away.length === 1 ? ELSEWHERE : "other organizations"}${asks ? ` (${asks} ${asks === 1 ? "waits" : "wait"} for your answer)` : ""}` : ""}.</span> : null}{" "}
        {cut ? <><span id="restart-cuts">It does not wait for {cut === 1 ? `one ${held.length ? "other " : ""}task that is` : `${cut} ${held.length ? "other " : ""}tasks that are`} at work: a turn is cut at the restart, and goes on by itself afterwards.</span>{" "}</> : null}
        <span className="text-muted-foreground">Until then no new turn, check, build or command of a workflow starts. At {restEnds(until)} at the latest it restarts, and cuts what still runs; a turn or a check goes on by itself afterwards, and so does a workflow's command where its step allows it.</span>
        {next ? <>{" "}<span>The page is then at <a className="underline underline-offset-2" href={next}>{next.replace(/#.*$/, "")}</a>.</span></> : null}
      </div>
      <div className="flex flex-none gap-2">
        <Button id="restart-off" size="sm" variant="ghost" className="wb-press rounded-full" disabled={busy} onClick={() => void off()}>Don't restart</Button>
        <Button id="restart-now" size="sm" className="wb-press rounded-full" disabled={busy} onClick={() => void go()}><RefreshCw className="size-3.5" />Restart now</Button>
      </div>
    </div>
  );
}
