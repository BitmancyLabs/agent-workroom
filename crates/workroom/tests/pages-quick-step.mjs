// seconds: 25
// fits: crates/workroom/web-app/src/pages/workflows/StepPanel.tsx crates/workroom/web-app/src/pages/workflows/StepAgent.tsx crates/workroom/web-app/src/pages/workflows/stepWords.ts crates/workroom/web-app/src/task/FlowBar.tsx crates/workroom/web-app/src/lib/words.ts crates/workroom/src/engine/actions/quick_step.rs
// A workflow step that waits for the project's quick check, as a person sees it: a switch in the panel of a reading step
// writes it into the file in the place of the full check; a step that only waits says what it does, and which project has
// none; the item's page says which check it waits for, and ends the quick one alone; and nothing calls it a check that
// passed.
//   node pages-quick-step.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-quick-step");
const { b, ok, get, post } = w;
const pid = w.project.id;
const TEXT = `schema: 1
id: looked
name: Build and read
start: build

steps:
  - id: build
    name: Building
    category: active
    on:
      enter: [start_agent]
      turn_end: [use_outcome]
    outcomes:
      done: look
  - id: look
    name: Quick look
    category: active
    on:
      enter: [run_quick_check]
    outcomes:
      nothing-found: review
      found: decide
  - id: review
    name: In review
    category: active
    prompt: prompts/review.md
    access: read
    on:
      enter: [start_agent]
      turn_end: [use_outcome]
    outcomes:
      approve: decide
      found: decide
  - id: decide
    name: Your decision
    category: waiting
    on:
      enter: [wait_for_person]
    outcomes:
      again: review
      stop: finished
  - id: finished
    name: Finished
    category: done
`;
const item = (id) => get(`/api/tasks/${id}`);
const text = async () => (await get("/api/orgs/default/workflows/looked")).text;
const why = async () => (await b.text("#t-flow-why")).trim();
const checked = (css) => b.evaluate(`document.querySelector(${JSON.stringify(css)})?.checked`);
// The quick check stands at a gate that the test opens, where the stand-in agent waits for `w.go`.
const gates = () => { try { return fs.readdirSync(`${w.base}/data/checks`).map((d) => `${w.base}/data/checks/${d}/work`).filter((d) => fs.existsSync(`${d}/at-gate`)); } catch { return []; } };
const openGate = async () => { await waitFor(async () => gates().length, "the quick check to begin"); fs.writeFileSync(`${gates()[0]}/go`, ""); };
const GATE = "touch at-gate; until test -e go; do sleep 0.05; done; rm at-gate go; echo looked";

try {
  await post("/api/orgs/default/prompts", { path: "prompts/review.md", text: "waitfor go\nmd I read it.\noutcome approve\n" });
  await post("/api/orgs/default/workflows", { text: TEXT });
  await post(`/api/projects/${pid}/settings`, { key: "workflow", value: "looked" });

  // The step that only waits: what it does, in words, and that this project has no quick check for it.
  await b.goto(`${w.url}#workflows/default/looked?step=look`);
  await b.wait("#wf-step-notes", 20000);
  const panel = await b.text("[data-panel=step]");
  ok(/wait for the project's quick check, and follow what it says/.test(panel), "the step's panel says what the step does", panel.slice(0, 900));
  const note = await b.text("#wf-step-notes");
  ok(note.includes(w.project.name) && /quick check/.test(note) && /has none/.test(note), "and which project has no quick check for it", note);

  // The reading step: one of the two checks beside its agent, and the other gives way.
  await b.goto(`${w.url}#workflows/default/looked?step=review`);
  await b.wait("#wf-beside-quick", 20000);
  await b.click("#wf-beside");
  await b.until("document.querySelector('#wf-beside').checked", "the full check's switch");
  await b.click("#wf-beside-quick");
  await b.until("document.querySelector('#wf-beside-quick').checked", "the quick check's switch");
  ok((await checked("#wf-beside")) === false, "the quick check takes the full one's place beside the agent");
  const said = await b.text("[data-panel=step]");
  ok(/“found” leads/.test(said) && /does not stand for the project's check, which runs when the project's settings say/.test(said) && !/if it passed|Finish/.test(said), "the panel says where a find leads, and that it is not the project's check, and promises none at Finish", said.slice(0, 1500));
  await b.click('[data-settles="found"]');
  await b.until("document.querySelector('[data-settles=found]').ariaPressed === 'true'", "the picked word");
  await b.evaluate("document.querySelector('#wf-beside-quick').scrollIntoView({ block: 'center' })");
  await w.shot("quick-step-panel.png");
  await b.viewport(390, 800); await b.settle();
  ok(await b.evaluate(FITS), "a phone's width holds the panel");
  await b.viewport(1280, 860); await b.settle();
  await b.click("#wf-save");
  await waitFor(async () => (await text()).includes("beside:"), "the save");
  ok(/beside: \[run_quick_check\]/.test(await text()) && /stop_rest_on: \[found\]/.test(await text()), "the switch and the picked word are in the file", await text());

  // The item waits in its step: the page says for which check.
  await post(`/api/projects/${pid}/check-command`, { command: "true", quick: GATE, when: "finish" });
  const { id } = await post("/api/tasks", { project_id: pid, title: "The page", prompt: "writenow page.txt draft\noutcome done", mode: "accept-edits", workflow: "looked" });
  if (!(await item(id)).workflow.busy && (await item(id)).task.state === "new") await post(`/api/tasks/${id}/move`, { step: "build", again: true });
  await waitFor(async () => (await item(id)).workflow.running?.action === "run_quick_check", "the item to wait for the quick check");
  await b.goto(`${w.url}#task-${id}`);
  await b.wait("#t-flow-stop-wait", 20000);
  ok((await why()) === "In this step it waits for the project's quick check, and goes on by what that says.", "the item's page says which check it waits for", await why());
  const standing = await b.text("#d-standing");
  ok(standing.trim() === "Waiting for its quick check", "and so do the Details", standing);
  await w.shot("quick-step-waits.png");
  await openGate();

  // The same work is known now, so the reader has nothing beside it: run the step anew, and both go on.
  await waitFor(async () => { const v = await item(id); return v.workflow.step.id === "review" && v.task.state === "working"; }, "the reader to begin");
  await w.go(id);
  await b.wait("#t-flow [data-outcome=again]", 30000);
  await post(`/api/tasks/${id}/move`, { step: "review" });
  await waitFor(async () => (await item(id)).task.state === "working", "the reader to begin again");
  await post(`/api/tasks/${id}/stop`);
  await b.wait("#t-flow-again", 20000);
  await b.click("#t-flow-again");
  await b.wait("#t-flow-stop-check", 30000);
  ok((await why()) === "In this step its agent is working, and the project's quick check runs at the same time.", "beside the reader the page says that both run", await why());
  ok(/Stop the quick check/.test(await b.text("#t-flow-stop-check")), "and offers to end the quick check alone", await b.text("#t-flow-stop-check"));
  await w.shot("quick-step-beside.png");
  await b.click("#t-flow-stop-check");
  await b.until("!document.querySelector('#t-flow-stop-check')", "the quick check to be ended", 15000);
  await w.go(id);
  await b.until("/you stopped the project.s quick check/i.test(document.querySelector('#t-flow-why')?.innerText ?? '')", "the item to wait for the person", 30000);
  ok(/reported approve/.test(await why()), "the item then waits, with what the reader said", await why());
  ok(!/check passed/i.test(await b.evaluate("document.body.innerText")), "nothing on the page says that a check passed");
} catch (e) { await w.done(e); }
await w.done();
