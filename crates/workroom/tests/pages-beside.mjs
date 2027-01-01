// seconds: 30
// A workflow step whose agent reads while the project's check runs, as a person sees it: two switches in the step's panel
// write it into the file; the item's page says that both run and stops the check alone; and it says what each of them said,
// also while the check waits for room on the machine. Words picked in the panel let the first of the two end the other.
//   node pages-beside.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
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
  await post("/api/orgs/default/prompts", { path: "prompts/review.md", text: "waitfor go\nmd I read it.\noutcome approve\n" });
  await post(`/api/projects/${pid}/check-command`, { command: "sleep 600" });
  await post("/api/orgs/default/workflows", { text: TEXT });
  await post(`/api/projects/${pid}/settings`, { key: "workflow", value: "reviewed" });

  // The panel: the check is offered once the agent only reads, and both go into the file.
  await b.goto(`${w.url}#workflows/default/reviewed?step=review`);
  await b.wait("#wf-reads", 20000);
  ok((await on("#wf-reads")) === false && !(await b.evaluate("!!document.querySelector('#wf-beside')")), "the check is not offered beside an agent that may change the work");
  ok(!(await b.evaluate("!!document.querySelector('#wf-reads-own')")), "a step that may change the work is not said to read its own");
  await b.click("#wf-reads");
  await b.wait("#wf-beside");
  ok(/^The same agent works in “Building”, so here it reads its own work, in the same conversation\. Pick another agent for a fresh look\.$/.test((await b.text("#wf-reads-own")).trim()),
    "a reading step says so when its agent wrote the work it reads", await b.text("#wf-reads-own"));
  await b.click("#wf-anew");
  await b.until("document.querySelector('#wf-anew').checked", "the switch for a new conversation");
  ok(/here it reads its own work\. Pick another agent/.test(await b.text("#wf-reads-own")), "with a new conversation each time it is not said to be the same one", await b.text("#wf-reads-own"));
  await b.click("#wf-anew");
  await b.until("!document.querySelector('#wf-anew').checked", "the switch off again");
  await b.click("#wf-beside");
  await b.until("document.querySelector('#wf-beside').checked", "the switch");
  ok((await b.evaluate("[...document.querySelectorAll('[data-settles]')].map((x) => `${x.dataset.settles} ${x.ariaPressed}`).join()")) === "approve false,failed false", "each outcome may stop the other one, and none does until it is picked");
  await b.click('[data-settles="failed"]');
  await b.click('[data-settles="approve"]');
  await b.click('[data-settles="approve"]');
  await b.until("document.querySelector('[data-settles=failed]').ariaPressed === 'true' && document.querySelector('[data-settles=approve]').ariaPressed === 'false'", "the picked word");
  await b.evaluate("document.querySelector('#wf-reads-own').scrollIntoView({ block: 'center' })");
  await w.shot("beside-panel.png");
  await b.evaluate("document.querySelector('[data-part=step-settles]').scrollIntoView({ block: 'center' })");
  await w.shot("beside-settles.png");
  await b.click("#wf-save");
  await waitFor(async () => (await text()).includes("beside:"), "the save");
  ok(/access: read/.test(await text()) && /beside: \[run_check\]/.test(await text()) && /stop_rest_on: \[failed\]/.test(await text()), "the switches and the picked word write the step's three keys", await text());

  // The item's page: both run, and the person stops the check alone.
  const begin = async (title, workflow = "reviewed", step = "build") => {
    const { id } = await post("/api/tasks", { project_id: pid, title, prompt: "writenow page.txt draft\noutcome done", mode: "accept-edits", workflow });
    if (!(await item(id)).workflow.busy && (await item(id)).task.state === "new") await post(`/api/tasks/${id}/move`, { step, again: true });
    return id;
  };
  const id = await begin("The page");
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
  await w.go(id);
  await b.until("/you stopped the project.s check/.test(document.querySelector('#t-flow-why')?.innerText ?? '')", "the item to wait for the person", 30000);
  ok(/^you stopped the project's check \(its agent reported approve\)$/i.test((await why()).trim()), "the page says what became of the check, and what the agent said", await why());
  await w.shot("beside-stopped.png");

  // The check fails while the agent reads: its turn is ended, and nothing of it reads like a stop of the person's.
  await post(`/api/projects/${pid}/check-command`, { command: "sleep 2; echo test the_total ... FAILED; exit 1" });
  const early = await begin("Fails first");
  await waitFor(async () => (await item(early)).workflow.step.id === "decide", "the item to go on without the agent");
  await b.goto(`${w.url}#task-${early}`);
  await b.until("/so the agent.s turn was ended/.test(document.querySelector('#main, main, body').innerText)", "the item to say why the turn ended", 20000);
  const seen = await b.evaluate("document.body.innerText");
  ok(/The project's check had failed already, so the agent's turn was ended: this step does not wait for it then\./.test(seen) && !/stopped by a person|by you/.test(seen), "the item says that the check ended the turn, not the person", seen.slice(0, 1500));
  await w.shot("beside-ended-early.png");
  await post(`/api/projects/${pid}/check-command`, { command: "sleep 600" });

  // One heavy command at once: the second item's check waits for the first one's, and its reader does not.
  fs.writeFileSync(`${w.base}/settings.toml`, '[machine]\ncommands = "1"\n');
  const first = await begin("Has the room");
  await waitFor(async () => (await item(first)).workflow.can_stop_check, "the first item's check");
  const second = await begin("Waits for room");
  await waitFor(async () => { const v = await item(second); return v.workflow.step.id === "review" && v.task.command_waits; }, "the second item's check to wait");
  await b.goto(`${w.url}#task-${second}`);
  await b.until("/its agent is working, and the project.s check waits for room on this machine/.test(document.querySelector('#t-flow-why')?.innerText ?? '')", "the page to say that the reader works and the check waits", 6000);
  await w.shot("beside-waits.png");
  await w.go(second);
  await b.until("/its agent has reported approve, and the project.s check waits for room on this machine/.test(document.querySelector('#t-flow-why')?.innerText ?? '')", "the page to say what the reader reported", 20000);
  ok(await b.evaluate("!!document.querySelector('#t-flow-stop-check')"), "while the check waits for room the page says what the reader does, and the check can be stopped", await why());

  // The setup of the project comes before the agent's turn: while that waits, no agent works.
  await post("/api/orgs/default/workflows", { text: `schema: 1
id: read-only
name: Read only
start: read
steps:
  - id: read
    name: Reading
    category: active
    prompt: prompts/review.md
    access: read
    beside: [run_check]
    on:
      enter: [start_agent]
      turn_end: [use_outcome]
    outcomes:
      approve: finished
      failed: finished
  - id: finished
    name: Finished
    category: done
` });
  await post(`/api/projects/${pid}/setup`, { command: "echo set up" });
  const third = await begin("Setup waits", "read-only", "read");
  await waitFor(async () => (await item(third)).task.command_waits?.what === "The project's setup", "the third item's setup to wait");
  await b.goto(`${w.url}#task-${third}`);
  await b.wait("#t-flow-why", 20000);
  ok(/^In this step a command waits for room on this machine/.test(await why()), "while the project's setup waits for room the page does not say that the agent works", await why());
} catch (e) { await w.done(e); }
await w.done();
