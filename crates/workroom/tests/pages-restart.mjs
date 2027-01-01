// seconds: 25
// A restart of Workroom that waits for running commands: with a check that runs, the page says under its top bar that
// an update is waiting, for which task's command, how many tasks at work it does not wait for, and until when at most;
// a task started meanwhile says that it starts after the restart. The person calls it off, or has it now, asked first,
// and the page comes back by itself with the cut turn going on and its conversation saying why it was cut.
//   node pages-restart.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import path from "node:path";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-restart");
const { b, ok, get, post, answer, checkAtGate } = w;
const LINE = "#restart-waiting";
const waits = () => b.wait(LINE, 10000);
const gone = () => b.until(`!document.querySelector('${LINE}')`, "the line to go", 10000);
const working = (t) => waitFor(async () => (await get(`/api/tasks/${t}`)).turns.some((x) => x.state === "running"), `item ${t}'s turn`);
const start = async (title, prompt) => {
  const t = (await post("/api/tasks", { project_id: w.project.id, title, prompt })).id;
  await post(`/api/tasks/${t}/start`);
  return t;
};

// The program in a folder of its own, so that an update can replace the file under the running one.
const dir = path.join(w.base, "program"), from = path.dirname(path.resolve(w.bin));
fs.mkdirSync(dir);
for (const f of ["workroom", "workroom-fence"]) fs.copyFileSync(path.join(from, f), path.join(dir, f));
const bin = path.join(dir, "workroom");
function replaced() { fs.copyFileSync(path.join(from, "workroom"), `${bin}.new`); fs.chmodSync(`${bin}.new`, 0o755); fs.renameSync(`${bin}.new`, bin); }

try {
  await w.restart(undefined, bin);
  await b.goto(`${w.url}#overview`); await b.wait("#view-overview:not([hidden])", 20000); await b.settle();
  ok(!(await b.evaluate(`!!document.querySelector('${LINE}')`)), "with no restart asked for, the page says nothing of one");

  // ------------------------------------------------------------------------------------- it waits, and says for what
  const long = await start("Long work", "sleepfirst 90\nsay went on after it");
  const asks = await start("Asks something", "ask Which one?|This|That\nsay thanks");
  await working(long);
  await waitFor(async () => (await get(`/api/tasks/${asks}`)).permissions.length, "the question");
  const checked = await checkAtGate("Checked work");
  replaced();
  await post("/api/restart");
  await waits();
  const words = await b.text(LINE);
  ok(/An update of Workroom is waiting for running commands to end/.test(words), "the page says that an update is waiting, and for what", words);
  ok(/Waiting for Checked work \(the project's check runs\)\./.test(words) && !/Long work|Asks something/.test(words), "and for which task's command, and names no task whose turn only runs", words);
  ok(/It does not wait for 2 other tasks that are at work: a turn is cut at the restart, and goes on by itself afterwards\./.test(words), "and how many tasks at work it does not wait for, and what becomes of them", words);
  ok(/Until then no new turn, check, build or command of a workflow starts\. At .+ at the latest it restarts, and cuts what still runs; a turn or a check goes on by itself afterwards, and so does a workflow's command where its step allows it\./.test(words), "and what does not start until then, and when it restarts at the latest", words);
  for (const [width, height] of [[1280, 800], [950, 865], [390, 844]]) {
    await b.viewport(width, height, width < 641); await b.settle();
    ok(await w.fits() && await b.evaluate(`['#restart-now', '#restart-off'].every((s) => { const r = document.querySelector(s).getBoundingClientRect(); return r.width > 40 && r.left >= 0 && r.right <= innerWidth && r.top >= 0 && r.bottom <= innerHeight; })`),
      `the line and its two buttons fit at ${width} px`);
    await w.shot(`restart-${width}.png`);
  }
  await b.viewport(1280, 800, false); await b.settle();
  await b.evaluate(`[...document.querySelectorAll('${LINE} a')].find((a) => a.textContent === "Checked work").click()`);
  await b.until(`location.hash === "#task-${checked}"`, "the task whose check runs", 5000);
  ok(true, "a task it waits for is one press away");

  const late = await start("Comes late", "say started after all");
  await b.goto(`${w.url}#task-${late}`); await b.wait("#stream", 20000); await waits(); await b.settle();
  ok(/starts by itself once Workroom is up again/.test(await b.text("#stream")), "a task started meanwhile says that it starts after the restart", await b.text("#stream"));

  // ------------------------------------------------------------------------------------- called off
  await b.click("#restart-off"); await gone();
  await waitFor(async () => (await get(`/api/tasks/${late}`)).turns.length === 1, "the task that was kept", 10000);
  ok((await get("/api/restart")).waiting === null && (await get(`/api/tasks/${long}`)).turns.length === 1, "Don't restart calls it off: the kept task starts, and nothing was cut");
  // Its turn ends before the next restart is asked for: else that one would cut three turns, not two.
  await waitFor(async () => (await get(`/api/tasks/${late}`)).task.state === "idle", "the kept task's turn to end", 20000);

  // ------------------------------------------------------------------------------------- now
  await b.goto(`${w.url}#task-${long}`); await b.wait("#stream", 20000);
  await post("/api/restart"); await waits();
  // The server's answer where it could not read the turns: of their tasks only what it knows without them.
  const whole = await b.onLoad(`(() => { const real = window.fetch.bind(window); window.fetch = async (u, o) => {
    const r = await real(u, o); if (!String(u).includes("/api/state")) return r;
    const v = await r.json(), at = v.restart?.waiting; if (at) { at.at_work.forEach((x) => x.what === "turn" && Object.assign(x, { since: 0, asks: false, cuts: 0 })); at.turns_unread = true; }
    return new Response(JSON.stringify(v), { status: r.status, headers: r.headers }); }; })()`);
  await b.reload(); await waits();
  const unread = await b.text(LINE);
  await b.click("#restart-now"); await b.wait("[data-slot=alert-dialog-content]", 5000);
  const blind = await b.text("[data-slot=alert-dialog-content]");
  ok(/Waiting for Checked work \(the project's check runs\)\./.test(unread) && !/does not wait for|Long work/.test(unread) && /1 command still runs and is cut/.test(blind) && !/\d turn/.test(blind), "with the turns unread it names the command it waits for, and no number of turns", unread + blind);
  await answer("Keep waiting"); await whole(); await b.reload(); await waits();

  await b.evaluate("window.__same = 1");
  await b.click("#restart-now"); await b.wait("[data-slot=alert-dialog-content]", 5000);
  const asked = await b.text("[data-slot=alert-dialog-content]");
  ok(/1 command and 2 turns still run and are cut/.test(asked), "Restart now says first what it cuts", asked);
  await answer("Keep waiting");
  ok(await b.evaluate(`!!document.querySelector('${LINE}')`) && (await get(`/api/tasks/${long}`)).turns[0].state === "running", "Keep waiting cuts nothing");
  await b.click("#restart-now"); await answer("Restart now");
  await b.until("window.__same === undefined && document.readyState === 'complete'", "the page to come back by itself", 40000);
  await b.wait("#stream", 20000);
  await waitFor(async () => { const v = await get(`/api/tasks/${long}`); return v.task.state === "idle" && v.turns.length === 2; }, "the cut turn to go on");
  await b.until("/went on after it/.test(document.querySelector('#stream').innerText)", "its words", 10000);
  const said = await b.text("#stream");
  ok(/Workroom was restarted to update it, without waiting for anything that ran\. This turn had not ended, so it was cut here\./.test(said), "the conversation says that the turn was cut, and why", said.slice(-900));
  ok(!(await b.evaluate(`!!document.querySelector('${LINE}')`)), "and nothing waits any more");
} catch (e) { await w.done(e); }
await w.done();
