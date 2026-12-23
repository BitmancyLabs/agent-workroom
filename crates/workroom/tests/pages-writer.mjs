// seconds: 25
// Who combines an item's work with newer work, as a person sees it before anything is pressed: the agent that wrote it,
// by name, in the Details, on the button, in the question Finish asks and in the line of finished work; and who stands in
// for it once it is gone. A task with one agent says nothing of it.
//   node pages-writer.mjs WORKROOM [PICTURE-FOLDER]
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-writer");
const { b, ok, get, post } = w;
const pid = w.project.id;
const TEXT = `schema: 1
id: team
name: Write, then look
start: write

steps:
  - id: write
    name: Writing
    category: active
    agent: writer
    on:
      enter: [start_agent]
      turn_end: [use_outcome]
    outcomes:
      done: ready
  - id: ready
    name: Ready
    category: waiting
    on:
      enter: [wait_for_person]
    outcomes:
      done: finished
  - id: finished
    name: Finished
    category: done
`;
const item = (id) => get(`/api/tasks/${id}`);
const says = () => b.evaluate("document.querySelector('#d-combines')?.innerText ?? ''");
const openTask = async (id) => { await b.goto(`${w.url}#task-${id}`); await b.wait(`#t-key[data-id="${id}"]`, 20000); await b.settle(); };

try {
  await post("/api/orgs/default/agents", { name: "Writer", kind: "claude", instructions: "Write it." });
  await post("/api/orgs/default/workflows", { text: TEXT });
  const make = async (title) => {
    const { id } = await post("/api/tasks", { project_id: pid, title, prompt: `onclash page.txt both\nwritenow page.txt ${title}\noutcome done`, mode: "accept-edits", workflow: "team" });
    const now = await item(id);
    if (!now.workflow.busy && now.task.state === "new") await post(`/api/tasks/${id}/move`, { step: "write", again: true });
    await waitFor(async () => { const v = await item(id); return v.workflow.step.id === "ready" && !v.workflow.busy && v.task.state === "idle"; }, `${title} to rest at Ready`);
    return id;
  };
  const id = await make("agents");
  await openTask(id);
  await b.wait("#d-combines", 10000);
  ok((await says()) === "Writer combines it", "the Details say who would combine it, before anything is pressed", await says());
  ok(/Writer is asked to resolve it/.test(await b.evaluate("document.querySelector('#act-update').title")), "and so does Update");
  await w.shot("writer-details.png");
  await b.viewport(390, 800); await b.settle();
  ok(await b.evaluate(FITS), "a phone's width holds it");
  await b.viewport(1280, 860); await b.settle();

  // The project got newer work on the same file: Finish asks, and names it.
  const folder = w.project.path;
  fs.writeFileSync(path.join(folder, "page.txt"), "newer\n");
  for (const args of [["add", "-A"], ["-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-q", "-m", "newer"]]) execFileSync("git", ["-C", folder, ...args]);
  await b.until("!document.querySelector('#act-merge').hidden", "Finish to be offered");
  await b.click("#act-merge");
  await b.wait("[data-slot=alert-dialog-content]", 10000);
  await w.answer("Add to main");
  await b.until("/Writer can combine the two/.test(document.querySelector('[data-slot=alert-dialog-content]')?.innerText ?? '')", "Finish to say who can combine them", 15000);
  ok(await b.evaluate("[...document.querySelectorAll('[data-slot=alert-dialog-content] button')].some((x) => x.innerText.trim() === 'Let Writer combine them')"), "Finish names the agent that can combine the two, and its button does");
  await w.shot("writer-asked.png");
  await w.answer("Let Writer combine them");
  await waitFor(async () => { const v = await item(id); return v.turns.length === 2 && v.task.state === "idle"; }, "the two to be combined");
  await b.until("/Writer is combining the two versions/.test(document.querySelector('#app').innerText)", "the conversation to name it");
  ok((await item(id)).workflow.step.id === "ready", "the item stays in its step");

  // Finished with its check still running: it waits in the line, which says who would see to a clash.
  await post(`/api/projects/${pid}/check-command`, { command: "sleep 8", fix_rounds: 0 });
  const next = await make("second");
  await openTask(next);
  await b.until("!document.querySelector('#act-merge').hidden", "Finish to be offered");
  await b.click("#act-merge");
  await b.wait("[data-slot=alert-dialog-content]", 10000);
  await w.answer("Add to main");
  await b.until("/Writer can combine the two/.test(document.querySelector('[data-place-in-line]')?.innerText ?? '')", "the line to say who combines", 15000);
  ok(true, "the line of finished work says it too");
  await w.shot("writer-line.png");

  // Its file is gone: somebody else stands in, and the Details say for whom.
  await post("/api/orgs/default/agents/writer/remove", {});
  const v = await item(id);
  ok(v.workflow.combines.instead_of === "Writer", "without that agent another one stands in", JSON.stringify(v.workflow.combines));
  await openTask(id);
  await b.until("/, as Writer can't now$/.test(document.querySelector('#d-combines')?.innerText ?? '')", "the Details to say for whom", 10000);
  ok(true, "and the Details say for whom", await says());

  const { id: alone } = await post("/api/tasks", { project_id: pid, title: "Alone", prompt: "writenow alone.txt x" });
  await post(`/api/tasks/${alone}/start`);
  await waitFor(async () => { const v = await item(alone); return v.task.state === "idle" && v.turns.length; }, "the task with one agent to end");
  await openTask(alone);
  ok((await says()) === "", "a task with one agent says nothing of it", await says());
} catch (e) { await w.done(e); }
await w.done();
