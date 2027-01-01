// seconds: 27
// fits: crates/workroom/web-app/src/task/TaskView.tsx crates/workroom/web-app/src/task/useTask.ts crates/workroom/web-app/src/lib/soon.ts crates/workroom/web-app/src/task/Sides.tsx crates/workroom/src/engine/standing.rs crates/workroom/src/engine/maker.rs
// An open task whose turn has ended while Workroom is still at what follows it (its check, its workflow, the bell): the
// page says "under way", and once that is over whose move it is, with no other event and no reload. So does a page
// that was opened during the turn and got its first answer, from before the end, only after it: a task's, and a side
// question's.
//   node pages-turn-over.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { startWorkroom, waitFor } from "./kitpage.mjs";

// While this file is there, what follows a turn waits at its end (test_hooks.rs).
let hold;
const w = await startWorkroom("pages-turn-over", { env: (base) => { hold = `${base}/hold`; return { WORKROOM_TEST_NOTICE_HOLD: hold }; } });
const { b, ok, get, post } = w;
const pill = () => b.evaluate("document.querySelector('#t-state')?.textContent");
const says = (words) => b.until(`document.querySelector('#t-state')?.textContent === ${JSON.stringify(words)}`, words, 15000).catch(() => {});

let error;
try {
  const id = (await post("/api/tasks", { project_id: w.project.id, title: "Talks back", prompt: "say Ready." })).id;
  await b.evaluate(`location.hash = "task-${id}"`);
  await b.reload();
  await b.wait("#stream", 20000);
  fs.writeFileSync(hold, "");
  await b.click("#act-start");
  await waitFor(async () => fs.readFileSync(hold, "utf8") === "waits", "what follows the turn to begin", 40000);
  await says("under way");
  ok(await pill() === "under way", "a turn has ended and what follows it goes on: the open task says so", await pill());

  fs.rmSync(hold);
  await waitFor(async () => (await get(`/api/tasks/${id}`)).task.move?.why === "answer", "the server to say that the answer is there", 20000);
  await says("answer ready to read");
  ok(await pill() === "answer ready to read", "once that is over the open task says its answer is there to read", await pill());

  // Opened while the agent works, on a slow line: what the page asks first is answered, and arrives after the turn's end.
  const late = (await post("/api/tasks", { project_id: w.project.id, title: "Ends meanwhile", prompt: "waitfor go\nsay Done." })).id;
  await post(`/api/tasks/${late}/start`);
  const now = async () => (await get(`/api/tasks/${late}`)).task;
  await waitFor(async () => (await now()).state === "working", "the second task's turn to begin", 40000);
  await b.send("Fetch.enable", { patterns: [{ urlPattern: `*/api/tasks/${late}`, requestStage: "Response" }] });
  const answered = b.next("Fetch.requestPaused", 20000);
  await b.evaluate(`location.hash = "task-${late}"`);
  const { requestId } = await answered;
  // What the page hears live: that what followed the turn is over is the last of it.
  let heard = false;
  await b.send("Network.enable");
  const off = b.listen((m) => { if (m.method === "Network.eventSourceMessageReceived") heard ||= JSON.parse(m.params.data).data?.move === late; });
  await w.go(late);
  await waitFor(async () => heard && (await now()).move?.why === "answer", "the page to hear of the second answer", 40000);
  off(); await b.send("Network.disable");
  // It asks again a tenth of a second after it hears of a change, while its first answer is still held.
  await new Promise((go) => setTimeout(go, 1000));
  await b.send("Fetch.continueRequest", { requestId }); await b.send("Fetch.disable");
  await b.wait("#t-state", 20000);
  await says("answer ready to read");
  ok(await pill() === "answer ready to read", "a page opened during the turn, whose first answer came late, says that the turn is over", await pill());

  // A side question that says one thing after another meanwhile: read once more after its first answer, not once for each.
  const sides = `/api/tasks/${late}/sides`;
  await post(sides, { text: `${[1, 2, 3, 4, 5, 6].map((n) => `say Part ${n}.\nsleep 0.5`).join("\n")}\nsay The end.` });
  const side = `${sides}/${(await get(sides)).sides[0].id}`;
  // The last the page hears of it: that it is at rest.
  let over = false;
  await b.send("Network.enable");
  const told = b.listen((m) => {
    if (m.method !== "Network.eventSourceMessageReceived") return;
    const e = JSON.parse(m.params.data);
    if (e.kind === "state" && e.task_id === Number(side.split("/").pop()) && e.data?.state === "idle") over = true;
  });
  await b.send("Fetch.enable", { patterns: [{ urlPattern: `*${side}`, requestStage: "Response" }] });
  const first = b.next("Fetch.requestPaused", 20000);
  await b.evaluate(`location.hash = "${side.replace("/api/tasks/", "side/").replace("/sides/", "/")}"`);
  const held = (await first).requestId;
  await waitFor(async () => !(await get(side)).running && over, "the page to hear of the side question's end", 40000);
  told(); await b.send("Network.disable");
  await new Promise((go) => setTimeout(go, 1000));
  let reads = 0;
  const done = b.listen((m) => { if (m.method === "Network.requestWillBeSent" && m.params.request.url.endsWith(side)) reads++; });
  await b.send("Network.enable");
  await b.send("Fetch.continueRequest", { requestId: held }); await b.send("Fetch.disable");
  await b.wait("#side-stream .side-add", 20000).catch(() => {});
  await b.settle();
  done(); await b.send("Network.disable");
  ok(await b.evaluate(`/The end\\./.test(document.querySelector("#side-stream")?.innerText ?? "") && !!document.querySelector("#side-ask")`) && reads <= 1,
    "so does a side question, which is read once more for all that it said meanwhile", `read ${reads} times more`);

  // A turn that failed, and the check runs again: that goes on by itself, so it is said, and Retry is there all the same.
  await post(`/api/projects/${w.project.id}/check-command`, { command: "touch at-gate; until test -e go; do sleep 0.05; done", fix_rounds: 0 });
  const bad = (await post("/api/tasks", { project_id: w.project.id, title: "Fails", prompt: "fail" })).id;
  await post(`/api/tasks/${bad}/start`);
  const of = async () => (await get(`/api/tasks/${bad}`)).task;
  await waitFor(async () => (await of()).move?.why === "failed", "its turn to have failed", 40000);
  await b.evaluate(`location.hash = "task-${bad}"`);
  await b.wait(`#t-key[data-id="${bad}"]`, 20000);
  const shown = () => b.evaluate(`[document.querySelector("#t-state").textContent, document.querySelector("#d-standing").textContent, /turn failed/.test(document.querySelector("#t-note")?.textContent ?? ""), document.querySelector("#act-retry")?.hidden === false].join(" | ")`);
  await says("turn failed");
  ok(await shown() === "turn failed | The last turn failed | true | true", "a task whose turn failed says so, and offers to retry it", await shown());
  await b.click("#act-check");
  await waitFor(async () => (await of()).move?.why === "working", "the check to run", 20000);
  await says("under way");
  ok(await shown() === "under way | Under way | false | true", "while its check runs it is not said to be failed, and Retry is still there", await shown());
  // It runs in a folder of its own, and stands at the gate there.
  const checks = `${w.base}/data/checks`;
  const gate = await waitFor(async () => fs.readdirSync(checks).map((d) => `${checks}/${d}/work`).find((d) => fs.existsSync(`${d}/at-gate`)), "the check to stand at its gate", 20000);
  fs.writeFileSync(`${gate}/go`, "");
  await waitFor(async () => (await of()).move?.why === "failed", "the check to end", 20000);
  await says("turn failed");
  const check = (await get(`/api/tasks/${bad}`)).check?.state;
  ok(check === "passed" && await shown() === "turn failed | The last turn failed | true | true", "once the check has passed, the turn is said to have failed again", `${check}: ${await shown()}`);

  // In a workflow of the person's own it stops the workflow: the page and the board's card say that the turn failed.
  await post("/api/orgs/default/workflows", { text: [
    "schema: 1", "id: built", "name: Built", "start: todo", "", "steps:", "  - id: todo", "    name: To do", "    category: backlog",
    "  - id: build", "    name: Building", "    category: active", "    on:", "      enter: [start_agent]", "      turn_end: [use_outcome]", "    outcomes:", "      done: done",
    "  - id: done", "    name: Done", "    category: done", "",
  ].join("\n") });
  const item = (await post("/api/tasks", { project_id: w.project.id, title: "Fails in its step", prompt: "fail", workflow: "built" })).id;
  await post(`/api/tasks/${item}/move`, { step: "build" });
  await waitFor(async () => (await get(`/api/tasks/${item}`)).task.move?.why === "decide", "its workflow to stop for the person", 40000);
  await b.evaluate(`location.hash = "task-${item}"`);
  await b.wait(`#t-key[data-id="${item}"]`, 20000);
  await says("turn failed");
  ok(await pill() === "turn failed", "an item whose workflow stopped for a failed turn says that it failed", await pill());
  const stands = await b.text("#d-standing");
  ok(stands === "The last turn failed", "and so does the sentence in its details", stands);
  await b.goto(`${w.url}#board?workflow=built`);
  const card = `document.querySelector('[data-card="${item}"]')?.innerText ?? ""`;
  await b.until(`/Failed/.test(${card})`, "its card to say so", 15000).catch(() => {});
  ok(/Failed/.test(await b.evaluate(card)), "and so does its card on the board", await b.evaluate(card));
  await post("/api/orgs/default/goals", { name: "Shop" });
  await post(`/api/tasks/${item}/goal`, { goal: "shop" });
  await b.goto(`${w.url}#goals`);
  await b.wait(`.goal-tasks [data-task="${item}"]`, 20000);
  const row = await b.text(`.goal-tasks [data-task="${item}"]`);
  ok(/turn failed$/.test(row), "and so does its row on the Goals page", row);
} catch (e) { error = e; } finally { await w.done(error); }
