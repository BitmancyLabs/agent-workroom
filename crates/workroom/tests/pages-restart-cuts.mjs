// seconds: 25
// fits: crates/workroom/web-app/src/lib/restart.ts crates/workroom/web-app/src/shell/Restarting.tsx
// A turn that restarts cut, as the page tells it: while it runs again, how often it was cut and that it goes on by
// itself; while the next restart waits for a check that runs and not for it, that it is cut then and goes on; and
// once Workroom has stopped three times in a row with nobody asking for it, that the task needs the person, and why.
//   node pages-restart-cuts.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-restart-cuts");
const { b, ok, get, post, restartNow, checkAtGate } = w;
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
  await restartNow();
  await waitFor(async () => (await run()) !== before, "the restart");
  await atWork(long, 2);
  await b.goto(`${w.url}#task-${long}`); await b.wait("#stream", 20000);
  await said(OWN, /goes on by itself/, "what the task says of its cut");
  ok(/A restart of Workroom cut this turn; it goes on by itself\./.test(await words(OWN)), "a task whose turn a restart cut says so while it runs again, and that it goes on by itself", await words(OWN));

  const checked = await checkAtGate("Checked work");
  await post("/api/restart"); await b.wait(LINE, 10000);
  const line = await words(LINE);
  ok(/Waiting for Checked work \(the project's check runs\)\. It does not wait for one other task that is at work: a turn is cut at the restart, and goes on by itself afterwards\./.test(line) && !/Long work/.test(line),
    "the next restart waits for the check that runs, and says that it does not wait for the task whose turn runs", line);
  await said(OWN, /about to restart/, "what the task says of the restart");
  ok(/Workroom is about to restart, at .+ at the latest\. It waits for commands that run, not for turns: what still runs here then is cut, and goes on by itself after the restart\. It was cut once before\./.test(await words(OWN)),
    "and the task says that its turn is not waited for, that it is cut then and goes on by itself, and how often it was cut", await words(OWN));
  for (const width of [1280, 390]) {
    await b.viewport(width, 844, width < 641); await b.settle();
    ok(await w.fits(), `the task and the line fit at ${width} px`);
    await w.shot(`restart-not-waited-${width}.png`);
  }
  await b.goto(`${w.url}#task-${checked}`); await b.wait("#stream", 20000);
  await said(OWN, /about to restart/, "what the task with the check says of the restart");
  ok(/waits until .+ at the latest for what runs here now\. What still runs then is cut, and the task goes on by itself after the restart\./.test(await words(OWN)),
    "the task whose check runs says that the restart waits for it, and until when", await words(OWN));
  await w.shot("restart-waited.png");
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
