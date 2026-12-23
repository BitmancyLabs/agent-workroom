// A restart of Workroom that waits for running work to end, such as for an update: a line under the top bar says so,
// which tasks it waits for (each a way to it, since one may only wait for an answer), and when it happens at the latest.
// Of those in another organization it says only how many, and whether one of them waits for the person. A turn cut before is waited for longer: new turns start as usual at first then, and the line says until when.
// The person may have it at once, which cuts what runs, or call it off. A restart that could not be made says why.
import { useState } from "react";
import { Hourglass, RefreshCw, TriangleAlert, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { useConfirm } from "@/components/workbench/confirm";
import { logAction } from "@/components/workbench/log";
import { api } from "../lib/api";
import { loadState } from "../lib/appState";
import { ELSEWHERE, useHere } from "../lib/here";
import { GONE_WORDS, movedTo, restartWorkroom, waitedFor, workWords, type Restart } from "../lib/restart";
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
  const { until, closing, closes, update, port, at_work: work } = now.waiting;
  const held = waitedFor(now.waiting);
  const named = held.filter((w) => here?.holdsTask(w.task)), away = held.filter((w) => !here?.holdsTask(w.task));
  const asks = away.filter((w) => w.asks).length;
  const turns = work.filter((w) => w.what === "turn").length;
  const next = movedTo(port);
  const go = async () => {
    logAction("page.restart_now");
    if (work.length && !(await confirm({ name: "restart-now", title: "Restart now?", yes: "Restart now", no: "Keep waiting", danger: true,
      body: `${turns ? `${plural(turns, "turn")} still ${turns === 1 ? "runs" : "run"} and ${turns === 1 ? "is" : "are"} cut. ` : ""}What was written so far is kept, and the work goes on by itself after the restart.` }))) return;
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
        <span className="font-medium">{update ? "An update of Workroom is waiting for running work to end." : "Workroom restarts once running work has ended."}</span>{" "}
        {held.length ? <span id="restart-for">Waiting for {named.slice(0, NAMED).map((w, i) => (
          <span key={w.task}>{i ? ", " : ""}<a className="underline underline-offset-2" href={`#task-${w.task}`}>{w.title || `#${w.task}`}</a> ({workWords(w)})</span>
        ))}{named.length > NAMED ? ` and ${named.length - NAMED} more` : ""}{away.length ? `${named.length ? ", and " : ""}${plural(away.length, "task")} in ${away.length === 1 ? ELSEWHERE : "other organizations"}${asks ? ` (${asks} ${asks === 1 ? "waits" : "wait"} for your answer)` : ""}` : ""}.</span> : null}{" "}
        <span className="text-muted-foreground">{closing ? "No new turn starts until then." : `New turns start as usual until ${restEnds(closes)} at the latest.`} At {restEnds(until)} at the latest it restarts, and cuts what still runs; that goes on by itself afterwards.</span>
        {next ? <>{" "}<span>The page is then at <a className="underline underline-offset-2" href={next}>{next.replace(/#.*$/, "")}</a>.</span></> : null}
      </div>
      <div className="flex flex-none gap-2">
        <Button id="restart-off" size="sm" variant="ghost" className="wb-press rounded-full" disabled={busy} onClick={() => void off()}>Don't restart</Button>
        <Button id="restart-now" size="sm" className="wb-press rounded-full" disabled={busy} onClick={() => void go()}><RefreshCw className="size-3.5" />Restart now</Button>
      </div>
    </div>
  );
}
