// seconds: 30
// A workflow step whose agent reads while the project's check runs, as a person sees it: two switches in the step's panel
// write it into the file; the item's page says that both run and stops the check alone; and it says what each of them said.
//   node pages-beside.mjs WORKROOM [PICTURE-FOLDER]
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-beside");
const { b, ok, get, post } = w;
const pid = w.project.id;
const TEXT = `schema: 1
id: reviewed
name: Build and review
start: build

steps:
  - id: build
    name: Building
    category: active
    on:
      enter: [start_agent]
      turn_end: [use_outcome]
    outcomes:
      done: review
  - id: review
    name: In review
    category: active
    prompt: prompts/review.md
    on:
      enter: [start_agent]
      turn_end: [use_outcome]
    outcomes:
      approve: decide
      failed: decide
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
const on = (css) => b.evaluate(`document.querySelector(${JSON.stringify(css)})?.checked`);
const text = async () => (await get("/api/orgs/default/workflows/reviewed")).text;
const why = () => b.text("#t-flow-why");

try {
  await post("/api/orgs/default/prompts", { path: "prompts/review.md", text: "sleep 8\nmd I read it.\noutcome approve\n" });
  await post(`/api/projects/${pid}/check-command`, { command: "sleep 60" });
  await post("/api/orgs/default/workflows", { text: TEXT });
  await post(`/api/projects/${pid}/settings`, { key: "workflow", value: "reviewed" });

  // The panel: the check is offered once the agent only reads, and both go into the file.
  await b.goto(`${w.url}#workflows/default/reviewed?step=review`);
  await b.wait("#wf-reads", 20000);
  ok((await on("#wf-reads")) === false && !(await b.evaluate("!!document.querySelector('#wf-beside')")), "the check is not offered beside an agent that may change the work");
  await b.click("#wf-reads");
  await b.wait("#wf-beside");
  await b.click("#wf-beside");
  await b.until("document.querySelector('#wf-beside').checked", "the switch");
  await w.shot("beside-panel.png");
  await b.click("#wf-save");
  await waitFor(async () => (await text()).includes("beside:"), "the save");
  ok(/access: read/.test(await text()) && /beside: \[run_check\]/.test(await text()), "the two switches write the step's two keys", await text());

  // The item's page: both run, and the person stops the check alone.
  const { id } = await post("/api/tasks", { project_id: pid, title: "The page", prompt: "writenow page.txt draft\noutcome done", mode: "accept-edits", workflow: "reviewed" });
  if (!(await item(id)).workflow.busy && (await item(id)).task.state === "new") await post(`/api/tasks/${id}/move`, { step: "build", again: true });
  await waitFor(async () => { const v = await item(id); return v.workflow.step.id === "review" && v.workflow.can_stop_check; }, "both to run");
  await b.goto(`${w.url}#task-${id}`);
  await b.wait("#t-flow-stop-check", 20000);
  ok(/^In this step its agent is working, and the project's check runs at the same time\.$/.test((await why()).trim()), "the item's page says that both run", await why());
  await b.until("/^Working on it/.test(document.querySelector('#d-standing')?.innerText ?? '')", "the page to say that it is at work", 6000);
  ok(!(await b.evaluate("!!document.querySelector('#t-flow-stop-wait')")), "nothing waits yet, so there is no wait to stop");
  await w.shot("beside-both.png");
  await b.viewport(390, 800); await b.settle();
  ok(await b.evaluate(FITS), "a phone's width holds it");
  await w.shot("beside-both-phone.png");
  await b.viewport(1280, 860); await b.settle();
  await b.click("#t-flow-stop-check");
  await b.until("!document.querySelector('#t-flow-stop-check')", "the check to be stopped", 15000);
  const v = await item(id);
  ok(v.task.state === "working" && v.check.state === "error" && v.check.why === "a person stopped it", "the check is stopped and the agent works on", JSON.stringify([v.task.state, v.check]));

  // The agent has ended too: the item waits for the person, who reads both.
  await b.until("/you stopped the project.s check/.test(document.querySelector('#t-flow-why')?.innerText ?? '')", "the item to wait for the person", 30000);
  ok(/^you stopped the project's check \(its agent reported approve\)$/i.test((await why()).trim()), "the page says what became of the check, and what the agent said", await why());
  await w.shot("beside-stopped.png");
} catch (e) { await w.done(e); }
await w.done();
