// seconds: 20
// fits: crates/workroom/web-app/src/lib/restart.ts crates/workroom/web-app/src/shell/Restarting.tsx crates/workroom/src/engine/restart.rs
// A check that a restart ended, as the page tells it while the next restart waits: the line under the top bar and
// the task say that this restart waits longer for it, the time they give is later than the usual wait, and when the
// check has ended by itself Workroom restarts.
//   node pages-cut-once.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-cut-once");
const { b, ok, get, post, restartNow, checkAtGate, atGate, openGate } = w;
const LINE = "#restart-waiting", OWN = "#t-restart";
const words = (css) => b.evaluate(`document.querySelector('${css}')?.innerText ?? ""`);
const said = (css, re, what) => b.until(`${re}.test(document.querySelector('${css}')?.innerText ?? "")`, what, 15000);
const run = async () => (await get("/api/restart")).run;

try {
  // A restart ends the project's check of a task while it runs. The check begins again by itself after the start.
  const checked = await checkAtGate("Checked work");
  const first = await run();
  await restartNow();
  await waitFor(async () => (await run()) !== first, "the first restart");
  await atGate(checked);

  // The next restart is asked for with its usual wait, ten minutes.
  const second = await run();
  const asked = (await post("/api/restart")).restart.waiting;
  ok(asked.until - asked.since > 20 * 60 && asked.usual - asked.since === 10 * 60 && asked.at_work.find((x) => x.task === checked)?.cut_before === true,
    "a restart asked for while a check runs that an earlier restart ended waits for it past its ten minutes", JSON.stringify(asked));
  await b.goto(`${w.url}#task-${checked}`); await b.wait("#stream", 20000);
  await b.wait(LINE, 10000);
  await said(LINE, /waits longer/, "what the line says of the check");
  const line = await words(LINE);
  ok(/Waiting for Checked work \(the project's check runs: an earlier restart ended one like it, so this one waits longer for it\)/.test(line),
    "the line under the top bar says which check an earlier restart ended, and that this one waits longer for it", line);
  await said(OWN, /about to restart/, "what the task says of the restart");
  ok(/Workroom is about to restart\. An earlier restart ended a command like the one that runs here now, so this one waits longer for it: until .+ at the latest\. What still runs then is cut, and the task goes on by itself after the restart\./.test(await words(OWN)),
    "the task says the same, and until when", await words(OWN));
  for (const width of [1280, 390]) {
    await b.viewport(width, 844, width < 641); await b.settle();
    ok(await w.fits(), `the task and the line fit at ${width} px`);
    await w.shot(`restart-waits-longer-${width}.png`);
  }
  await b.viewport(1280, 800, false);

  // The check ends by itself: Workroom restarts, and the check is through.
  await openGate(checked);
  await waitFor(async () => (await run()) !== second, "the second restart");
  await waitFor(async () => (await get(`/api/tasks/${checked}`)).check?.state === "passed", "the check to have passed");
  ok(true, "when the check has ended by itself Workroom restarts, and the check has passed");
} catch (e) { await w.done(e); }
await w.done();
