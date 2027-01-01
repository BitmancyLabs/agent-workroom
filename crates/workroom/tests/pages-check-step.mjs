// seconds: 25
// A workflow step that waits for the project's own check, as a person sees it: the step's panel says what it does and
// which project has no check for it; the item's page says that it waits, offers to stop the wait and to move the item, and
// says what failed in the end.
//   node pages-check-step.mjs WORKROOM [PICTURE-FOLDER]
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-check-step");
const { b, ok, get, post } = w;
const pid = w.project.id;
const TEXT = `schema: 1
id: checked
name: Build, check, decide
start: build

steps:
  - id: build
    name: Building
    category: active
    on:
      enter: [start_agent]
      turn_end: [use_outcome]
    outcomes:
      done: check
  - id: check
    name: Checking
    category: active
    on:
      enter: [run_check]
    outcomes:
      ok: finished
      failed: decide
  - id: decide
    name: Your decision
    category: waiting
    show: [check]
    on:
      enter: [wait_for_person]
    outcomes:
      again: build
      stop: finished
  - id: finished
    name: Finished
    category: done
`;
const item = (id) => get(`/api/tasks/${id}`);
const has = (text) => b.evaluate(`document.querySelector('#app').innerText.includes(${JSON.stringify(text)})`);

try {
  await post("/api/orgs/default/workflows", { text: TEXT });
  await post(`/api/projects/${pid}/settings`, { key: "workflow", value: "checked" });

  // The step on the Workflows page: what it does, in words, and that this project has no check for it.
  await b.goto(`${w.url}#workflows/default/checked?step=check`);
  await b.wait("#wf-step-notes", 20000);
  const panel = await b.text("[data-panel=step]");
  ok(/wait for the project's check, and follow what it says/.test(panel), "the step's panel says what the step does", panel.slice(0, 900));
  const note = await b.text("#wf-step-notes");
  ok(note.includes(w.project.name) && /has none/.test(note), "and which project has no check for it to wait for", note);
  await w.shot("check-step-panel.png");

  // With a check set the note is gone, and an item waits for it: it stands at a gate to be looked at, then it fails.
  await post(`/api/projects/${pid}/check-command`, { command: `${w.GATE}; echo 'test page::has_a_date ... FAILED'; exit 1` });
  await b.goto(`${w.url}#workflows`);
  await b.goto(`${w.url}#workflows/default/checked?step=check`);
  await b.wait("[data-panel=step]", 20000);
  await b.until("!document.querySelector('#wf-step-notes')", "the note to be gone", 10000).catch(() => {});
  ok(!(await b.evaluate("!!document.querySelector('#wf-step-notes')")), "with a check set the note is gone");

  const { id } = await post("/api/tasks", { project_id: pid, title: "The page", prompt: "writenow page.txt draft\noutcome done", mode: "accept-edits", workflow: "checked" });
  if (!(await item(id)).workflow.busy && (await item(id)).task.state === "new") await post(`/api/tasks/${id}/move`, { step: "build", again: true });
  await waitFor(async () => (await item(id)).workflow.running?.action === "run_check", "the item to wait for the check");
  await b.goto(`${w.url}#task-${id}`);
  await b.wait("#t-flow-stop-wait", 20000);
  ok((await b.text("#t-flow-why")).trim() === "In this step it waits for the project's check, and goes on by what that says.", "the item's page says what it waits for", await b.text("#t-flow-why"));
  ok(await b.evaluate("!!document.querySelector('#t-flow-move') && !document.querySelector('#t-flow [data-outcome]')"), "it can be moved meanwhile, and no outcome is offered before the check spoke");
  const standing = () => b.evaluate("document.querySelector('#d-standing').innerText");
  ok((await standing()) === "Waiting for its check" && await has("waits for its check") && !(await has("ready for you")), "nothing says that it waits for you", await standing());
  const notices = async () => (await get("/api/notices")).notices.filter((n) => n.task_id === id).map((n) => `${n.title}: ${n.body}`);
  ok((await notices()).length === 0, "and the bell tells nothing yet", JSON.stringify(await notices()));
  await w.shot("check-step-waits.png");
  await b.viewport(390, 800); await b.settle();
  ok(await b.evaluate(FITS), "a phone's width holds it");
  await w.shot("check-step-waits-phone.png");
  await b.viewport(1280, 860); await b.settle();

  await w.openGate(id);
  // It fails: the page follows by itself to the person's step, and nobody is told they ran the check.
  await b.wait("#t-flow [data-outcome=again]", 30000);
  ok(await has("The item's workflow waited for this check and decides what follows."), "the failed check says who acts on it");
  ok(!(await has("you ran this check")), "and not that the person ran it");
  await waitFor(async () => (await notices()).length, "the notice").catch(() => {}); // written a moment after the step moved
  ok((await notices()).length === 1 && /^The page is ready for you: /.test((await notices())[0]), "now the bell says once that it is ready for you", JSON.stringify(await notices()));
  ok((await standing()) === "Waiting for you to look it over", "and so do the Details", await standing());
  await w.shot("check-step-failed.png");

  // The same work comes into the step again: its failure was followed already, so the check runs once more, and that counts.
  const first = (await item(id)).check.id;
  await post(`/api/tasks/${id}/move`, { step: "check" });
  await w.openGate(id);
  await waitFor(async () => (await item(id)).workflow.step.id === "decide" && !(await item(id)).workflow.busy, "the second run's result to be followed");
  const again = await item(id);
  const followed = again.events.filter((e) => e.kind === "workflow" && e.data.check).map((e) => e.data.check);
  ok(again.check.id !== first && followed.join() === `${first},${again.check.id}`, "moved back with the same work, the item follows a second run of the check, not the kept result", JSON.stringify([first, again.check.id, followed]));
  // The page too: the button of the wait that has just ended goes with it.
  await b.wait("#t-flow [data-outcome=again]", 20000);

  // The person stops a wait: the item stays, says so, and offers to run the step again.
  await post(`/api/projects/${pid}/check-command`, { command: "sleep 600" });
  await post(`/api/tasks/${id}/move`, { step: "check" });
  await b.wait("#t-flow-stop-wait", 20000);
  await b.click("#t-flow-stop-wait");
  await b.wait("#t-flow-again", 20000);
  ok(/you stopped its wait for the project's check/i.test(await b.text("#t-flow-why")), "Stop waiting ends it, and the page says so", await b.text("#t-flow-why"));
} catch (e) { await w.done(e); }
await w.done();
