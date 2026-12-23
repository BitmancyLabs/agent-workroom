// seconds: 25
// fits: crates/workroom/web-app/src/lib/restart.ts crates/workroom/web-app/src/shell/Restarting.tsx
// A turn that restarts cut, as the page tells it: while it runs again, how often it was cut and that it goes on by
// itself; while the next restart waits longer for it, until when, and that new turns start as usual until then; and
// once Workroom has stopped three times in a row with nobody asking for it, that the task needs the person, and why.
//   node pages-restart-cuts.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-restart-cuts");
const { b, ok, get, post } = w;
const LINE = "#restart-waiting", OWN = "#t-restart";
const words = (css) => b.evaluate(`document.querySelector('${css}')?.innerText ?? ""`);
const said = (css, re, what) => b.until(`${re}.test(document.querySelector('${css}')?.innerText ?? "")`, what, 15000);
const start = async (title, prompt) => {
  const t = (await post("/api/tasks", { project_id: w.project.id, title, prompt })).id;
  await post(`/api/tasks/${t}/start`);
  return t;
};
// Its turn number `n` runs, and its agent has said its word in it.
const atWork = (t, n) => waitFor(async () => {
  const v = await get(`/api/tasks/${t}`);
  return v.turns.length === n && v.turns[n - 1].state === "running" && v.events.filter((e) => e.kind === "say" && /on it/.test(e.data.text ?? "")).length >= n;
}, `item ${t}'s turn ${n}`);
const run = async () => (await get("/api/restart")).run;

try {
  const long = await start("Long work", "say on it\nsleep 90");
  await atWork(long, 1);
  const before = await run();
  await post("/api/restart", { now: true });
  await waitFor(async () => (await run()) !== before, "the restart");
  await atWork(long, 2);
  await b.goto(`${w.url}#task-${long}`); await b.wait("#stream", 20000);
  await said(OWN, /goes on by itself/, "what the task says of its cut");
  ok(/A restart of Workroom cut this turn; it goes on by itself\./.test(await words(OWN)), "a task whose turn a restart cut says so while it runs again, and that it goes on by itself", await words(OWN));

  await post("/api/restart"); await b.wait(LINE, 10000);
  const line = await words(LINE);
  ok(/Long work \(its agent works; cut once before\)/.test(line) && /New turns start as usual until .+ at the latest\. At .+ at the latest it restarts/.test(line) && !/No new turn starts/.test(line),
    "the restart that waits longer for it says for which task, until when, and that new turns start meanwhile", line);
  await said(OWN, /about to restart/, "what the task says of the restart");
  ok(/If this still runs at .+ it is cut, and goes on by itself after the restart\. It was cut once before, so Workroom waits longer for it\./.test(await words(OWN)),
    "and the task says that it may be cut at that time, and goes on by itself", await words(OWN));
  const other = await start("New work", "say started meanwhile");
  await waitFor(async () => (await get(`/api/tasks/${other}`)).task.state === "idle", "the new work");
  ok((await get("/api/restart")).waiting.closing === false, "new work is done meanwhile");
  for (const width of [1280, 390]) {
    await b.viewport(width, 844, width < 641); await b.settle();
    ok(await w.fits(), `the task and the line fit at ${width} px`);
    await w.shot(`restart-longer-${width}.png`);
  }
  await b.viewport(1280, 800, false);
  await b.click("#restart-off");
  await b.until(`!document.querySelector('${LINE}')`, "the line to go", 10000);

  // Three times in a row killed: nobody asked for that.
  for (let n = 3; n <= 5; n++) {
    w.server.kill("SIGKILL");
    await w.restart();
    if (n < 5) await atWork(long, n);
  }
  await waitFor(async () => (await get(`/api/tasks/${long}`)).task.state === "idle", "the turn to be left to the person");
  await b.goto(`${w.url}#overview`); await b.wait(`[data-task="${long}"][data-cut]`, 20000);
  const card = await words(`[data-task="${long}"][data-cut]`);
  ok(/Needs you/i.test(card) && /stopped 3 times while this work ran/.test(card) && !/interrupted/i.test(card), "one Workroom gave up on needs the person, and says why", card);
  await b.goto(`${w.url}#task-${long}`); await said("#t-note", /Send a follow-up/, "the task's note");
  ok((await words("#t-state")) === "needs you to go on" && /does not go on by itself\. Send a follow-up to go on\./.test(await words("#t-note")) && !(await words(OWN)),
    "its page says the same", `${await words("#t-state")} | ${await words("#t-note")}`);
  await w.shot("restart-given-up.png");
} catch (e) { await w.done(e); }
await w.done();
