// fits: crates/workroom/web-app/src/task/Later.tsx crates/workroom/web-app/src/lib/putAside.ts crates/workroom/web-app/src/lib/move.ts crates/workroom/web-app/src/views/Overview.tsx crates/workroom/web-app/src/task/WaitCard.tsx crates/workroom/src/engine/later.rs
// seconds: 25
// Later: a card of Needs you put aside until a time or until something happens. Its menu, the times it offers and the
// moment that is kept, what leaves with the card (the counts in the title, the side column and the bell), "1 put aside"
// at the end with the way back, Undo, the task's own page, and all of it with the keyboard and at a phone's width.
//   node pages-put-aside.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const HOUR = 3600;
let clock;
const w = await startWorkroom("pages-put-aside", { env: (base) => { clock = `${base}/clock`; fs.writeFileSync(clock, "0"); return { WORKROOM_TEST_CLOCK_FILE: clock }; } });
const { b, ok, get, post } = w;
// A selector as a string literal of the code the browser runs: characters that could end a script or a line in it are
// written as their numbers.
const literal = (text) => JSON.stringify(text).replace(/[<>\/\u2028\u2029]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const start = async (title, prompt) => {
  const { id } = await post("/api/tasks", { project_id: w.project.id, title, prompt });
  await post(`/api/tasks/${id}/start`);
  return id;
};
const card = (id) => `#needs-list .need[data-task="${id}"]`;
const shows = (sel) => b.evaluate(`!!document.querySelector(${literal(sel)})`);
const words = (sel) => b.evaluate(`[...document.querySelectorAll(${literal(sel)})].map((e) => e.innerText.trim())`);
const kept = async (id) => (await get("/api/state")).tasks.find((t) => t.id === id).move.later;
// What says how much waits: the window's title, the side column, and the bell's unread notices of the task.
const counts = async () => (await b.evaluate("[/^\\((\\d+)\\)/.exec(document.title)?.[1] ?? '0', document.querySelector('#needs-count')?.textContent.trim() || '0']")).join(" ");
const unread = async (id) => (await get("/api/notices")).notices.filter((n) => n.task_id === id && !n.read).length;
const LATER = "[data-slot=dropdown-menu-content]";
const inView = (sel) => b.evaluate(`document.querySelector(${literal(sel)}).scrollIntoView({ block: "center" })`);
const openMenu = async (id) => { await inView(`${card(id)} .need-aside`); await b.tap(`${card(id)} .need-aside`); await b.wait(`${LATER}[data-later="${id}"]`, 5000); };
const choose = async (id, until) => { await openMenu(id); await b.tap(`${LATER} [data-until="${until}"]`); await b.gone(card(id), 10000); };
const aside = "#needs-aside > button";

try {
  await b.timezone("Europe/Berlin");
  // What this browser would say outside the page, kept in a list.
  await b.onLoad("window.__notes = []; localStorage.setItem('workroom.notify', 'on'); window.Notification = class { static permission = 'granted'; constructor(t, o) { window.__notes.push(`${t}. ${o?.body ?? ''}`); } };");
  await b.reload();
  const ready = await start("Price list", "writenow price.txt 1");
  const answer = await start("Why so slow", "say It is the disk.");
  const asks = await start("Two files", "write a.txt 1");
  await w.open("needs");
  for (const id of [ready, answer, asks]) await b.wait(card(id), 30000);
  await waitFor(async () => (await unread(ready)) && (await unread(answer)), "the bell to tell of both");
  await b.until("document.querySelector('#needs-count').textContent.trim() === '3'", "three to be counted", 10000);
  ok((await counts()) === "3 3", "three tasks wait for the person", await counts());
  ok(!(await shows("#needs-aside")), "with nothing put aside there is no line about it");

  // --------------------------------------------------------------------------------------------- the menu and its times
  await openMenu(ready);
  const offered = await words(`${LATER} [data-until]`);
  // On a Sunday next week begins tomorrow morning, and the menu offers that moment once. Which day it is, is asked where
  // the browser is: around midnight this program's own calendar can be a day off it.
  const sunday = new Date(Date.now()).toLocaleString("en-GB", { timeZone: "Europe/Berlin", weekday: "long" }) === "Sunday";
  const times = [/^In 3 hours\s+\S/, /^Tomorrow morning\s.*8:00/s, ...(sunday ? [] : [/^Next week\s.*8:00/s])];
  ok(offered.length === times.length + 2 && times.every((t, i) => t.test(offered[i])) && offered.slice(times.length).join() === "Pick a time…,Until something happens",
    "the menu offers the times with the day and the time each means", JSON.stringify(offered));
  ok((await words(`${LATER} [data-slot=dropdown-menu-label]`)).join() === "Leaves Needs you until then.", "and says what a choice does", (await words(`${LATER} [data-slot=dropdown-menu-label]`)).join());
  await w.shot("put-aside-menu.png");
  await b.key("Escape"); await b.gone(LATER, 5000);
  await openMenu(asks);
  ok((await words(`${LATER} [data-slot=dropdown-menu-label]`)).join() === "Leaves Needs you until then. The agent waits meanwhile.", "of a task whose agent asks it says that the agent waits meanwhile");
  await b.key("Escape"); await b.gone(LATER, 5000);

  await choose(ready, "tomorrow");
  const tomorrow = new Date(new Date(Date.now()).toLocaleString("en-US", { timeZone: "Europe/Berlin" }));
  const until = (await kept(ready)).until;
  const inBerlin = new Date(until * 1000).toLocaleString("en-GB", { timeZone: "Europe/Berlin", day: "numeric", hour: "2-digit", minute: "2-digit" });
  tomorrow.setDate(tomorrow.getDate() + 1);
  ok(/08:00$/.test(inBerlin) && parseInt(inBerlin) === tomorrow.getDate(), "tomorrow morning is 8:00 on the next day where the browser is", inBerlin);
  await b.until("document.querySelector('#needs-count').textContent.trim() === '2'", "the count to follow", 5000).catch(() => {});
  ok((await counts()) === "2 2" && (await unread(ready)) === 0, "its card leaves, and the title, the side column and the bell count it no more", `${await counts()} ${await unread(ready)}`);
  await b.until("/Put aside until/.test(document.body.innerText)", "the note", 5000).catch(() => {});
  await b.tapWords("button", "Undo");
  await b.wait(card(ready), 10000);
  ok(!(await kept(ready)), "Undo in the note brings it back");

  // ------------------------------------------------------------------------------- a time of one's own, in summer time
  await openMenu(ready);
  await b.tap(`${LATER} [data-until="pick"]`);
  await b.wait("#later-day", 5000);
  await b.type("#later-day", "2020-01-01"); await b.type("#later-time", "09:00");
  await w.press("Put aside");
  await b.wait("#later-pick [role=alert], #later-day[aria-invalid=true]", 5000).catch(() => {});
  ok(/over already/.test(await w.dialogText()) && !(await kept(ready)), "a time that is over is refused in the window itself", await w.dialogText());
  await w.shot("put-aside-pick.png");
  // The next of these days that is more than a day off: summer time there, and never more than a year away.
  const now = Date.now(), year = new Date(now).getUTCFullYear();
  const summer = [`${year}-04-01`, `${year}-07-01`, `${year + 1}-04-01`].find((d) => Date.parse(`${d}T07:00:00Z`) > now + 24 * HOUR * 1000);
  await b.type("#later-day", summer);
  await w.press("Put aside");
  await b.gone(card(ready), 10000);
  ok((await kept(ready)).until === Date.parse(`${summer}T07:00:00Z`) / 1000, "nine o'clock on a day in summer time is nine o'clock there then", String((await kept(ready)).until));

  // -------------------------------------------------------------------------------------------------- what is put aside
  await choose(asks, "something");
  await b.until("document.querySelector('#needs-aside .aside-n')?.textContent === '2'", "the line to count two", 10000);
  ok((await b.text(aside)) === "2 put aside" && !(await shows("#needs-aside li")), "one quiet line says how many are put aside", await b.text("#needs-aside"));
  await b.tap(aside); await b.wait("#needs-aside li", 5000);
  const rows = await words("#needs-aside li");
  ok(rows.length === 2 && /Price list/.test(rows[0]) && /back .*9:00/.test(rows[0]) && /Two files/.test(rows[1]) && /until something happens/.test(rows[1]), "opened, it names each with when it comes back, the first one first", JSON.stringify(rows));
  await w.shot("put-aside-list.png");
  for (const [width, height, phone] of [[390, 844, true], [900, 900, false]]) {
    await b.viewport(width, height, phone);
    ok(await w.fits(), `nothing runs off the side at ${width} px`);
    await b.evaluate("document.querySelector('#needs-aside').scrollIntoView({ block: 'center' })");
    await w.shot(`put-aside-list-${width}.png`);
    await openMenu(answer);
    const at = await b.evaluate(`(() => { const r = document.querySelector(${literal(LATER)}).getBoundingClientRect(); return [r.left, innerWidth - r.right, r.top, innerHeight - r.bottom, Math.min(...[...document.querySelectorAll(${literal(`${LATER} [data-until]`)})].map((e) => e.getBoundingClientRect().height))]; })()`);
    ok(at.slice(0, 4).every((n) => n >= 0) && at[4] >= 40, `the menu is inside the window at ${width} px, with rows a finger can press`, at.join());
    await w.shot(`put-aside-menu-${width}.png`);
    await b.key("Escape"); await b.gone(LATER, 5000);
  }
  await b.viewport();

  // ------------------------------------------------------------------------------------------------ the task's own page
  await b.goto(`${w.url}#task-${asks}`); await b.wait("#t-aside", 20000);
  ok(/^Put aside until something happens/.test(await b.text("#t-aside")) && !!(await get(`/api/tasks/${asks}`)).permissions.length, "its own page says that it is put aside, and it still asks", await b.text("#t-aside"));
  await w.shot("put-aside-task.png");
  await b.tap("#t-aside .aside-back"); await b.gone("#t-aside", 10000);
  ok(!(await kept(asks)), "and brings it back from there");
  await b.goto(`${w.url}#task-${answer}`); await b.wait("#act-later", 20000);
  await b.tap("#act-later"); await b.wait(`${LATER} [data-until="tomorrow"]`, 5000);
  ok(true, "a task's page has the same menu with its other buttons");
  await w.shot("put-aside-task-menu.png");

  // ---------------------------------------------------------------------------------------- with the keyboard, and back
  await w.open("needs"); await b.wait(card(answer), 20000);
  // Told from here on: the page was open as the three first came to wait, and may have told of those.
  const notes = () => b.evaluate("window.__notes.splice(0)");
  await notes();
  await b.evaluate(`document.querySelector(${literal(`${card(answer)} .need-aside`)}).focus()`);
  await b.key("Enter"); await b.wait(LATER, 5000);
  await b.key("Enter"); await b.gone(card(answer), 10000);
  const three = (await kept(answer)).until - Date.now() / 1000;
  ok(Math.abs(three - 3 * HOUR) < 120, "the keyboard alone puts one aside for three hours", String(three));
  fs.writeFileSync(clock, String(3 * HOUR + 60));
  await b.wait(card(answer), 20000);
  ok(/You put this aside earlier today/.test(await b.text(card(answer))) || new Date(Date.now()).getUTCHours() >= 20, "at its time its card is back and says when it was put aside", await b.text(card(answer)));
  // The list is open still: a view that is left keeps what was opened in it.
  const bring = `#needs-aside li[data-task="${ready}"] .aside-back`;
  await b.wait(bring, 5000); await inView(bring); await b.tap(bring); await b.wait(card(ready), 10000);
  await b.gone("#needs-aside", 5000);
  ok(!(await kept(ready)), "Bring back now brings it back, and the line goes with the last one");
  await w.shot("put-aside-back.png");
  const told = await notes();
  ok(told.filter((n) => /is back/.test(n)).join() === "Why so slow is back. You had put it aside until now." && !told.some((n) => /Price list/.test(n)),
    "with notifications on, the browser tells of the one whose time came, and not of one brought back by hand", JSON.stringify(told));

  // ------------------------------------------------------------------------------------------------ what comes meanwhile
  const failed = async () => { await post(`/api/tasks/${ready}/check`); await waitFor(async () => (await get(`/api/tasks/${ready}`)).check?.state === "failed", "the check to fail"); };
  await post(`/api/projects/${w.project.id}/check-command`, { command: "exit 1", fix_rounds: 0 });
  // Given over while its menu is open: the card stays. Beside a check that runs it leaves, and the menu with it.
  await openMenu(ready);
  await post(`/api/tasks/${ready}/hand-over`, { why: "two orders look wrong" });
  await b.tap(`${LATER} [data-until="something"]`);
  await b.until("/Something new came on this task/.test(document.body.innerText)", "the refusal", 5000).catch(() => {});
  ok((await shows(card(ready))) && !(await kept(ready)), "what came while the menu was open is not put aside unseen: the page says to look again");
  await choose(ready, "something");
  await b.until("document.querySelector('#needs-aside .aside-n')?.textContent === '1'", "it to be put aside", 5000);
  await notes();
  await failed();
  await b.wait(card(ready), 10000);
  const early = await notes();
  ok(early.length === 1 && /^Price list/.test(early[0]), "what is new on one put aside brings its card back, and the browser tells of it once", JSON.stringify(early));
  await w.done();
} catch (e) { await w.shot("put-aside-failed.png"); await w.done(e); }
