// seconds: 20
// fits: crates/workroom/src/engine/cut_runs.rs crates/workroom/web-app/src/task/Conversation.tsx crates/workroom/web-app/src/task/conversation.ts
// An agent's own checks that a restart of Workroom ended, as the task's page tells them: the one that went and the one
// that still waited are each a closed line that says the restart did it, and neither is shown as going any more.
//   node pages-cut-runs.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-cut-runs");
const { b, ok, get, post, restartNow } = w;
const checks = `${w.base}/data/checks`;
// The work folder of the one command that stands at the gate now.
const atGate = () => waitFor(async () => {
  const at = fs.existsSync(checks) ? fs.readdirSync(checks).map((d) => `${checks}/${d}/work`).filter((work) => fs.existsSync(`${work}/at-gate`)) : [];
  return at.length === 1 ? at[0] : null;
}, "an agent's check to stand at the gate", 60000);
const tried = (t, n, state) => waitFor(async () => (await get(`/api/tasks/${t}`)).events.some((e) => e.kind === "note" && e.data.run === n && e.data.check_try === state), `run ${n} to be ${state}`, 60000);
const lines = () => b.evaluate(`[...document.querySelectorAll('#stream details.tried')].map((d) => [d.dataset.state, d.querySelector('summary').innerText])`);

try {
  // An agent may run checks of its own where the project has a check; this one runs only when asked.
  await post(`/api/projects/${w.project.id}/check-command`, { command: "echo checked", when: "asked" });
  const gate = "touch at-gate; until test -e go; do sleep 0.05; done; rm at-gate go; echo first";
  const prompt = `say on it\nwrs ${JSON.stringify([["run_check", { command: gate }]])}\nwrs ${JSON.stringify([["run_check", { command: "echo second" }]])}\nwaitfor go\nsay through`;
  const t = (await post("/api/tasks", { project_id: w.project.id, title: "Asks for two checks", prompt })).id;
  await post(`/api/tasks/${t}/start`);
  await atGate();
  await tried(t, 2, "waiting");
  await b.goto(`${w.url}#task-${t}`); await b.wait("#stream details.tried", 20000);
  ok(JSON.stringify((await lines()).map((l) => l[0])) === JSON.stringify(["running", "waiting"]), "before the restart the page shows one check going and one waiting", JSON.stringify(await lines()));

  const before = (await get("/api/restart")).run;
  await restartNow();
  await waitFor(async () => { try { return (await get("/api/restart")).run !== before; } catch { return false; } }, "the restart");
  // The turn goes on and asks for both again: the new first one stands at the gate, the old two are closed.
  await atGate();
  await tried(t, 4, "waiting");
  await b.goto(`${w.url}#overview`); await b.goto(`${w.url}#task-${t}`);
  await b.until(`document.querySelectorAll('#stream details.tried[data-state="cut"]').length === 2`, "the two closed lines", 20000);
  await b.until(`document.querySelectorAll('#stream details.tried').length === 4`, "the lines of the checks asked for again", 20000);
  const after = await lines();
  ok(after[0][1] === "The agent was checking its work when Workroom restarted, so that check did not end"
    && after[1][1] === "The agent had asked for a check that had not begun when Workroom restarted, so it was not run",
    "after the restart the check that went and the one that waited each say that the restart ended them", JSON.stringify(after));
  ok(JSON.stringify(after.map((l) => l[0])) === JSON.stringify(["cut", "cut", "running", "waiting"]),
    "and only the checks the agent asked for again are shown as going or waiting", JSON.stringify(after));
  for (const width of [1280, 390]) {
    await b.viewport(width, 844, width < 641); await b.settle();
    ok(await w.fits(), `the task's page fits at ${width} px`);
    await w.shot(`cut-runs-${width}.png`);
  }
  fs.writeFileSync(`${await atGate()}/go`, "");
  await tried(t, 4, "passed");
  await w.go(t);
  await waitFor(async () => (await get(`/api/tasks/${t}`)).task.state === "idle", "the turn to end");
} catch (e) { await w.done(e); }
await w.done();
