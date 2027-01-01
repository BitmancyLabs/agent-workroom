import { useEffect } from "react";
import { ELSEWHERE, type Here } from "../lib/here";
import { go } from "../lib/route";
import { anyWorks, attemptOf, canChoose, couldNotStart, isHidden, isOpenAttempt, placeOfAttempt, placeOfRow, taskIn, titleIn, tryWords } from "../lib/attempts";
import { READY_STATE, choiceWaits, choiceWords, cutWords, failWords, stageOf } from "../lib/words";
import { hasAnswer, isAside, isYours, moveOf, moveWords, needsEverywhere } from "../lib/move";
import { toast } from "../lib/toast";

// The tab's title counts what waits on the person, so a page in another tab still says so. With notifications on, each
// new request or question, and each task whose next move becomes the person's, is a browser notification too, unless
// that task is open in a page they are looking at. What was there when the page loaded is not announced, nor is a task
// that waits for whoever drives it.
// They count every organization, as the tab is the whole Workroom's, but of a task in another one than the open one a
// notification says only that it is there: no title and no words of it.
const TITLE = "Workroom";
const NOTIFY_KEY = "workroom.notify";
// `back`: the tasks that are back at the time they were put aside for. `aside`: what waited on each that is put aside.
const seen: { asks: Set<number> | null; ready: Map<string, boolean> | null; back: Set<number>; aside: Map<number, string[]> } = { asks: null, ready: null, back: new Set(), aside: new Map() };
// At rest and the person's to look at. One they put away counts as seen, so bringing it back is not news; a quick chat
// that answered waits on nothing, and is still told. One put aside was seen too; that it is back is told.
const readyFor = (t: any) => t.state === READY_STATE && (!!t.chat || t.archived_ts > 0 || isAside(t) || isYours(t)); // eslint-disable-line @typescript-eslint/no-explicit-any

// What may become the person's, each under a name of its own, and whether it is: a task, an attempt at a piece of work,
// and the choice between the attempts (`work-`, or for those in another organization `choice-`). Of an attempt in another
// organization the state has a row that says no more than any task's there does, so it is known by its list alone, and
// the choice by whose move it is. Its rows are all taken from that list: which attempt has the one row among the tasks
// changes, and one that takes it over is nothing new. Nor does a row there say which work it is of, and the attempt a
// choice is said of changes, so the choices in a project there are only counted: the first, the second, and so on.
type May = { t: any; now: boolean; choice?: boolean }; // eslint-disable-line @typescript-eslint/no-explicit-any
function mayBeReady(st: any): Map<string, May> { // eslint-disable-line @typescript-eslint/no-explicit-any
  const all = new Map<string, May>();
  for (const t of st.tasks ?? []) {
    if (t.try) all.set(`work-${t.try.id}`, { t, now: canChoose(t) && isYours(t), choice: true });
    else all.set(`task-${t.id}`, { t, now: readyFor(t) });
  }
  const chooses = (t: any) => moveOf(t).why === "choose"; // eslint-disable-line @typescript-eslint/no-explicit-any
  const rows: any[] = st.attempts ?? [], there = rows.filter((t) => t.elsewhere); // eslint-disable-line @typescript-eslint/no-explicit-any
  for (const t of rows) if (isOpenAttempt(t) || t.elsewhere) all.set(`task-${t.id}`, { t, now: (readyFor(t) && !chooses(t)) || couldNotStart(t) });
  for (const now of [true, false]) {
    for (const t of there.filter((x) => (chooses(x) && isYours(x)) === now)) {
      let n = 1;
      while (all.has(`choice-${t.project_id}-${n}`)) n++;
      all.set(`choice-${t.project_id}-${n}`, { t, now, choice: true });
    }
  }
  return all;
}

// The tab's icon: the logo, with an amber dot while something waits on the person, a green one while agents work. The
// icon is a picture, which cannot read the page's colours, so they are read from the theme's roles when it is drawn.
let faviconDot: string | null | undefined;
const role = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
function favicon(dot: "--wb-s-amber" | "--wb-s-green" | null) {
  if (dot === faviconDot) return;
  faviconDot = dot;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="${role("--primary")}" stroke-width="2.2" stroke-linecap="round"><path d="M12 3v4M12 17v4M3 12h4M17 12h4"/><circle cx="12" cy="12" r="4"/>${dot ? `<circle cx="19" cy="5" r="5" fill="${role(dot)}" stroke="none"/>` : ""}</svg>`;
  const link = document.getElementById("favicon") as HTMLLinkElement | null;
  if (link) link.href = `data:image/svg+xml,${encodeURIComponent(svg)}`;
}
export const notifyOn = () => typeof Notification !== "undefined" && Notification.permission === "granted" && localStorage.getItem(NOTIFY_KEY) === "on";
// `where` a press on it leads, and `also` another place that shows the same; `open` is the place that is open now.
function notify(text: string, body: string, where: string, tag: string, open: string, also?: string) {
  if (!notifyOn() || (!document.hidden && (open === where || open === also))) return;
  try {
    const n = new Notification(text, { body, tag });
    n.onclick = () => { window.focus(); go(where); n.close?.(); };
  } catch { /* the browser said no */ }
}
export async function turnNotifyOn() {
  const answer = Notification.permission === "granted" ? "granted" : await Notification.requestPermission();
  if (answer === "granted") localStorage.setItem(NOTIFY_KEY, "on");
  else toast("This browser blocks notifications from this page. Allow them in its site settings.", true);
}
export function turnNotifyOff() { try { localStorage.setItem(NOTIFY_KEY, "off"); } catch { /* private mode */ } }
// Notifications are turned on and off in Settings. The first time an agent waits on the person, the page offers them
// once, in this browser, if the browser has not been asked yet.
function offerNotify() {
  if (typeof Notification === "undefined" || Notification.permission !== "default") return;
  try { if (localStorage.getItem(NOTIFY_KEY) || localStorage.getItem(`${NOTIFY_KEY}.offered`)) return; localStorage.setItem(`${NOTIFY_KEY}.offered`, "1"); } catch { return; }
  toast("An agent waits on you. Get a browser notification when this page is not in view?", false, { label: "Turn on", run: () => turnNotifyOn().catch((e) => toast(e.message, true)) });
}

/** `open`: the address of what is open now. */
export function useNoticeWaiting(st: any, here: Here | null, open: string) { // eslint-disable-line @typescript-eslint/no-explicit-any
  useEffect(() => {
    if (!st) return;
    const waiting: any[] = st.waiting ?? []; // eslint-disable-line @typescript-eslint/no-explicit-any
    const running = (st.tasks ?? []).filter((t: any) => t.state === "working" || anyWorks(t)).length; // eslint-disable-line @typescript-eslint/no-explicit-any
    const needs = needsEverywhere(st);
    document.title = `${needs ? `(${needs}) ` : ""}${running ? `${running} running · ` : ""}${TITLE}`;
    favicon(needs ? "--wb-s-amber" : running ? "--wb-s-green" : null);
    const asks = new Set<number>(waiting.map((w) => w.permission_id));
    const may = mayBeReady(st), ready = new Map([...may].map(([key, m]) => [key, m.now]));
    const back = new Map<number, any>([...may.values()].filter(({ t, choice }) => !choice && isYours(t) && moveOf(t).put_aside).map(({ t }) => [t.id, t])); // eslint-disable-line @typescript-eslint/no-explicit-any
    const aside = new Map<number, string[]>((st.tasks ?? []).filter(isAside).map((t: any) => [t.id, moveOf(t).waits_for ?? []])); // eslint-disable-line @typescript-eslint/no-explicit-any
    // Back before its time, for something they had not seen; one they brought back themselves is no news.
    const early = (t: any) => isYours(t) && seen.aside.has(t.id) && (moveOf(t).waits_for ?? []).some((n) => !seen.aside.get(t.id)!.includes(n)); // eslint-disable-line @typescript-eslint/no-explicit-any
    const away = (id: number) => !!here && !here.holdsTask(id);
    const there = "Open it to go to that organization.";
    if (seen.asks && seen.ready) {
      for (const w of waiting) {
        if (seen.asks.has(w.permission_id)) continue;
        // The own page of an attempt whose doer is hidden names it: the page of the work has its question too.
        const asker = taskIn(st, w.task_id), at = isHidden(asker) ? placeOfAttempt(asker) : `task-${w.task_id}`;
        if (away(w.task_id)) { notify(`An agent in ${ELSEWHERE} waits on you`, there, at, `ask-${w.permission_id}`, open); continue; }
        const what = w.tool === "AskUserQuestion" ? "asks you a question" : w.tool === "ExitPlanMode" ? "wants to start work on its plan" : `asks to use ${w.tool}`;
        // The page of all attempts at the same work shows what one of them asks too.
        notify(`${w.title} ${what}`, w.what, at, `ask-${w.permission_id}`, open, attemptOf(taskIn(st, w.task_id))?.page);
      }
      for (const [key, { t, now, choice }] of may) {
        if (now && (seen.ready.get(key) === false || early(t)) && (choice || !waiting.some((w) => w.task_id === t.id))) {
          const at = isHidden(t) ? placeOfAttempt(t) : placeOfRow(t);
          const say = (text: string, body: string) => notify(text, body, at, `ready-${key}`, open, attemptOf(t)?.page);
          if (away(t.id)) say(`Work in ${ELSEWHERE} is ready for you`, there);
          else if (choice) say(`${t.title}: you can choose which attempt to keep`, `${tryWords(t)}.`);
          else if (isOpenAttempt(t)) say(`${titleIn(st, t.id)} needs you`, couldNotStart(t) ? t.note : t.last_turn?.state === "failed" ? failWords(t.last_turn) : cutWords(t));
          else if (choiceWaits(t)) say(`${t.title} waits for your choice`, choiceWords(t));
          // Its workflow ended in a final step: what is left is the person's Finish, not another look at a turn.
          else if (stageOf(t) === "finish") say(`${t.title} is done in its workflow`, "Finish it to merge its work.");
          else if (moveOf(t).words) say(`${t.title} waits for you`, moveWords(t));
          else if (hasAnswer(t)) say(`${t.title}: its answer is ready to read`, "It changed no file.");
          else say(`${t.title ?? "A task"} is ready for you`, "Open it to see what the agent did.");
        }
      }
      for (const [id, t] of back) {
        if (seen.back.has(id)) continue;
        if (away(id)) notify(`Work in ${ELSEWHERE} is back`, there, placeOfRow(t), `back-${id}`, open);
        else notify(`${t.title} is back`, "You had put it aside until now.", placeOfRow(t), `back-${id}`, open);
      }
      if (waiting.some((w) => !seen.asks!.has(w.permission_id))) offerNotify();
    }
    seen.asks = asks; seen.ready = ready; seen.back = new Set(back.keys()); seen.aside = aside;
  }, [st]); // eslint-disable-line react-hooks/exhaustive-deps
}
