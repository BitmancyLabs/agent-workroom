// seconds: 25
// fits: crates/workroom/src/engine/actions/command_wait.rs crates/workroom/web-app/src/pages/workflows/StepPanel.tsx crates/workroom/web-app/src/pages/workflows/stepWords.ts crates/workroom/web-app/src/task/FlowBar.tsx crates/workroom/web-app/src/lib/workflowEdits.ts
// A step's command and a restart of Workroom, as a person sees them: the switch beside each command in the step's panel
// changes that command's setting in the file and nothing else; an item whose command waits for its place says so and is not
// in Needs you; one whose command a restart cut is, with why and a way on.
//   node pages-command-wait.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-command-wait");
const { b, ok, get, post, GATE } = w;
const pid = w.project.id;
const TEXT = `# The person's own words stay.
schema: 1
id: gated
name: Two commands
start: todo

steps:
  - id: todo
    name: To do
    category: backlog
  - id: go
    name: Testing
    category: active
    on:
      enter:
        # The first may take long.
        - run_command: { run: ["bash", "-c", ${JSON.stringify(GATE)}], timeout: 300 } # held
        - run_command:
            run: ["echo", "second"] # quick
            timeout: 60
    outcomes:
      ok: finished
      failed: todo
  - id: finished
    name: Finished
    category: done
`;
const item = (id) => get(`/api/tasks/${id}`);
const file = async () => (await get("/api/orgs/default/workflows/gated")).text;
const checked = (id) => b.evaluate(`document.querySelector('${id}').checked`);
const save = async () => { await b.click("#wf-save"); await b.until("document.querySelector('#wf-save')?.innerText.includes('Saved')", "the save"); };
const make = async (title, project = pid) => {
  const { id } = await post("/api/tasks", { project_id: project, title, prompt: "say nothing", workflow: "gated" });
  await post(`/api/tasks/${id}/move`, { step: "go" });
  return id;
};
const inNeeds = (id) => b.evaluate(`!!document.querySelector('#needs-list [data-task="${id}"]')`);

try {
  await post("/api/orgs/default/workflows", { text: TEXT });
  await post("/api/settings", { key: "machine.commands", value: "1" });

  // The switches: one for each command, off; the second alone is turned on, then off again.
  await b.goto(`${w.url}#workflows/default/gated?step=go`);
  await b.wait("#wf-again-enter-2", 20000);
  ok(!(await checked("#wf-again-enter-1")) && !(await checked("#wf-again-enter-2")), "each command of a step has the switch, off by itself");
  const label = await b.text("label[for=wf-again-enter-2]");
  ok(label === "Safe to run again if Workroom restarts in the middle", "it says what it is for", label);
  await b.click("#wf-again-enter-2");
  await b.until("document.querySelector('#wf-again-enter-2').checked", "the switch to be on");
  await save();
  const withIt = TEXT.replace("            timeout: 60\n", "            timeout: 60\n            run_again_after_restart: true\n");
  ok((await file()) === withIt && !(await checked("#wf-again-enter-1")), "turned on, only that command's setting is in the file, and every comment stays", await file());
  await w.shot("command-again-panel.png");
  await b.click("#wf-again-enter-2");
  await b.until("!document.querySelector('#wf-again-enter-2').checked", "the switch to be off");
  await b.click("#wf-again-enter-1");
  await b.until("document.querySelector('#wf-again-enter-1').checked", "the first switch to be on");
  await save();
  ok((await file()) === TEXT.replace("timeout: 300 }", "timeout: 300, run_again_after_restart: true }"), "so it is for a command written on one line, and turned off nothing is left of it", await file());
  await b.click("#wf-again-enter-1");
  await save();
  ok((await file()) === TEXT, "with both off the file is as the person wrote it", await file());

  // One runs, the other waits for its place. The first in a project of its own: a pause stops what runs in the paused one.
  const folder = `${w.base}/holder`;
  fs.mkdirSync(folder);
  fs.writeFileSync(`${folder}/a.txt`, "a\n");
  const holder = (await post("/api/projects", { path: folder, name: "Holder", keep_history: true })).id;
  const runs = await make("Holds the place", holder);
  await waitFor(async () => fs.existsSync(`${w.base}/data/commands/t${runs}/work/at-gate`), "the first item's command to run");
  const waits = await make("Waits its turn");
  await waitFor(async () => (await item(waits)).workflow.running?.waits && (await item(waits)).task.command_waits, "the second item's command to wait");
  await b.goto(`${w.url}#task-${waits}`);
  await b.wait("#t-flow-stop-wait", 20000);
  await b.until("/room on this machine/.test(document.querySelector('#t-flow-why')?.innerText ?? '')", "what it waits for", 10000);
  const why = (await b.text("#t-flow-why")).trim();
  ok(why === "In this step a command waits for room on this machine (it is next), and starts by itself.", "the item's page says what its command waits for and that it goes on by itself", why);
  ok(await b.evaluate("!!document.querySelector('#t-flow-move') && !!document.querySelector('#t-flow [data-outcome=ok]')"), "it can be moved meanwhile, and an outcome chosen");
  ok(!(await b.evaluate("(() => { const e = document.querySelector('#act-here'); return !!e && !e.hidden; })()")), "running its agent beside the command is not offered, which the program would refuse");
  const own = await b.text(".chat-empty");
  ok(/^It is in Testing, where a command comes first\. It starts by itself\. Its text:/.test(own.trim()), "and the text above its own says that the command comes first", own);
  const standing = await b.text("#d-standing");
  ok(standing === "Waiting for its command", "the Details say so too", standing);
  await w.shot("command-waits.png");
  await b.viewport(390, 800); await b.settle();
  ok(await b.evaluate(FITS), "a phone's width holds it");
  await b.viewport(1280, 860); await b.settle();
  await b.goto(`${w.url}#needs`);
  await b.settle();
  ok(!(await inNeeds(waits)), "and it is not in Needs you");

  // With its project paused it has no place in the line: what the page says is true of each thing that can come first.
  await post(`/api/projects/${pid}/pause`);
  await b.goto(`${w.url}#task-${waits}`);
  await b.wait("#t-flow-stop-wait", 20000);
  await b.until("/what comes first/.test(document.querySelector('#t-flow-why')?.innerText ?? '')", "what comes before the command", 10000);
  const first = (await b.text("#t-flow-why")).trim();
  ok(first === "In this step a command waits for what comes first (a paused project, “Before you start”, or work that still ends or is being brought back), and starts by itself.", "held back by something else, the page names each thing that can hold it", first);
  await post(`/api/projects/${pid}/pause`, { paused: false });
  await waitFor(async () => (await item(waits)).task.command_waits, "the command to stand in line again");

  // A restart cuts the first, whose step does not let it run again; the second gets the place, and is left to run.
  await w.restart();
  await waitFor(async () => (await item(runs)).workflow.needs_person, "the cut item to be left to the person");
  await b.goto(`${w.url}#needs`);
  await b.wait(`#needs-list [data-task="${runs}"]`, 20000);
  ok(!(await inNeeds(waits)), "after the restart the item whose command was cut is in Needs you, and the one that goes on is not");
  await b.goto(`${w.url}#task-${runs}`);
  await b.wait("#t-flow-again", 20000);
  const cut = await b.text("#t-flow-why");
  ok(/^Workroom was restarted while a command of the workflow ran\. It was cut in the middle, and nobody can tell how much of it was done, so it was not run again…/.test(cut) && /Run this step again/.test(await b.text("#t-flow-again")), "its page says that it was cut in the middle, and offers to run the step again", cut);
  const told = (await get("/api/notices")).notices.filter((n) => n.task_id === runs);
  ok(told.length === 1 && told[0].title.includes("Holds the place"), "and one notification names it", JSON.stringify(told));
  await w.shot("command-cut.png");
  await waitFor(async () => fs.existsSync(`${w.base}/data/commands/t${waits}/work/at-gate`), "the command that waited to run after the restart");
} catch (e) { await w.done(e); }
await w.done();
