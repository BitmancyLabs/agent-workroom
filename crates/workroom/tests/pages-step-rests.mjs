// seconds: 20
// fits: crates/workroom/web-app/src/task/FlowBar.tsx crates/workroom/web-app/src/task/RunsAs.tsx crates/workroom/web-app/src/pages/CardPanel.tsx crates/workroom/src/engine/turn_line.rs
// A workflow's step whose account rests after its usage limit, as a person sees it: Start leaves no note that something is
// under way, the item says until when it rests and is not in Needs you, and what its conversation names is on its page:
// run the step again, or move the item to another step.
//   node pages-step-rests.mjs WORKROOM [PICTURE-FOLDER]
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-step-rests");
const { b, ok, get, post } = w;
const pid = w.project.id;
const TEXT = `schema: 1
id: rests
name: Rests
start: todo

steps:
  - id: todo
    name: To do
    category: backlog
  - id: go
    name: Writing
    category: active
    agent: ada
    on:
      enter:
        - start_agent
  - id: later
    name: Later
    category: waiting
  - id: finished
    name: Finished
    category: done
`;
const item = (id) => get(`/api/tasks/${id}`);
const shows = (css) => b.evaluate(`(() => { const e = document.querySelector(${JSON.stringify(css)}); return !!e && !e.hidden && !!e.getClientRects().length; })()`);
const open = async (id) => { await b.goto(`${w.url}#task-${id}`); await b.wait(`#t-key[data-id="${id}"]`, 20000); };

try {
  await post("/api/orgs/default/agents", { name: "Ada", about: "Writes", kind: "claude", instructions: "Write." });
  await post("/api/orgs/default/workflows", { text: TEXT });
  const { id: limited } = await post("/api/tasks", { project_id: pid, title: "Uses it up", prompt: "limit 7200", agent: "ada" });
  await post(`/api/tasks/${limited}/start`);
  await waitFor(async () => (await item(limited)).task.waits?.for === "limit", "the account to rest");

  const { id } = await post("/api/tasks", { project_id: pid, title: "Write the letter", prompt: "say written", workflow: "rests" });
  await open(id);
  await b.wait("#t-flow-start", 20000);
  await b.click("#t-flow-start");
  await b.until("/resting until/.test(document.querySelector('#t-flow-why')?.innerText ?? '')", "the item to say until when it rests", 20000);
  const why = await b.text("#t-flow-why");
  ok(/^This step waits for its account, resting until .+\.$/.test(why.trim()), "after Start the item's page says that its step waits for its account, and until when", why);
  ok(!(await shows("#t-flow-start")) && !(await shows("#act-start")) && !(await shows("#act-here")), "no other start is offered, which would be refused");
  const toast = await b.text("#toast");
  ok(!/is starting|under way/.test(toast), "and no note says that something is under way", toast);
  await b.until("/It has not begun\\. Its account reached its usage limit/.test(document.querySelector('.chat-empty')?.innerText ?? '')", "the reason above its text", 10000);
  const told = (await item(id)).events.filter((e) => e.kind === "note" && /rests until/.test(e.data.text)).map((e) => e.data.text);
  ok(told.length === 1 && /run this step again, or move the item/.test(told[0]) && (await shows("#t-flow-again")) && (await shows("#t-flow-move")), "what the conversation says the person can do is on the page", JSON.stringify(told));
  await w.shot("step-rests.png");
  await b.viewport(390, 844, true); await b.settle();
  ok(await b.evaluate(FITS), "a phone's width holds it");
  await w.shot("step-rests-phone.png");
  await b.viewport(1280, 860); await b.settle();

  await b.goto(`${w.url}#needs`);
  await b.settle();
  ok(!(await b.evaluate(`!!document.querySelector('#needs-list [data-task="${id}"]')`)), "it is not in Needs you");
  await b.goto(`${w.url}#board?workflow=rests`);
  await b.wait(`[data-card="${id}"], [data-task="${id}"]`, 20000);
  await w.shot("step-rests-board.png");

  await open(id);
  await b.wait("#t-flow-again", 20000);
  await b.click("#t-flow-again");
  await waitFor(async () => (await item(id)).events.filter((e) => /rests until/.test(e.data.text ?? "")).length === 2, "the step run again to wait");
  ok((await item(id)).turns.length === 0, "run again from its page, the step waits again");
  await b.until("!!document.querySelector('#t-flow-move')", "Move to", 10000);
  await w.pick("#t-flow-move", "Later");
  await waitFor(async () => (await item(id)).task.step === "later", "the item to be moved");
  const v = await item(id);
  ok(!v.task.waits && !v.task.line && v.turns.length === 0, "moved to another step from its page, it waits for nothing", JSON.stringify([v.task.waits, v.task.line]));
  await b.until("!/resting until/.test(document.querySelector('#t-flow')?.innerText ?? '')", "the page to follow", 10000);
} catch (e) { await w.done(e); }
await w.done();
