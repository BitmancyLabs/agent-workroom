// seconds: 20
// fits: crates/workroom/web-app/src/views/NewTask.tsx crates/workroom/web-app/src/pages/Agents.tsx crates/workroom/src/engine/chats.rs
// A quick chat is held with one of the person's own named agents (a copywriter), not only with an agent program: from the
// agent's own page, or picked in the form. It is told that agent's instructions and answers by its name; made into a task,
// the task is that agent's too.
//   node pages-chat-agent.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-chat-agent");
const { b, ok, get, post } = w;
const answered = (id) => waitFor(async () => { const v = await get(`/api/tasks/${id}`); return !["new", "working"].includes(v.task.state) && v.turns.at(-1)?.state !== "running" && v; }, `chat ${id}'s answer`, 60000);
const value = (sel) => b.evaluate(`document.querySelector(${JSON.stringify(sel)})?.dataset.value`);
const opened = async () => { await b.until("/^#task-\\d+$/.test(location.hash) && document.querySelector('#task-dialog').hidden", "the chat's page", 20000); return Number((await b.evaluate("location.hash")).slice(6)); };

try {
  const folder = `${w.base}/spring`;
  fs.mkdirSync(folder); fs.writeFileSync(`${folder}/brief.md`, "Candles\n");
  const shop = (await post("/api/projects", { path: folder, name: "Spring shop", keep_history: true })).id;
  await post("/api/orgs/default/agents", { name: "Copywriter", about: "Writes the words of the shop", kind: "claude", model: "opus", mode: "ask", instructions: "Write short, warm sentences." });
  await post("/api/orgs/default/agents", { name: "Planner", kind: "claude", mode: "plan", instructions: "Plan first." });

  await w.open("agents");
  await b.click('[data-agent="copywriter"] .ag-open'); await b.wait("#ag-form .ag-chat:not([disabled])", 10000);
  await w.shot("chat-agent-page.png");
  await b.click("#ag-form .ag-chat"); await b.wait("#task-dialog:not([hidden])", 10000);
  await b.until("document.querySelector('#task-named')?.dataset.value === 'copywriter'", "the form to take the agent", 10000);
  ok(await b.text("#task-dialog-title") === "New quick chat" && await value("#task-model") === "opus" && /Copywriter's instructions/.test(await b.text("#task-named-note")),
    "Chat on an agent's page opens a quick chat with that agent, its model chosen, and says its instructions go along", await b.text("#task-form"));
  await w.shot("chat-agent-form.png");
  await b.type("#task-prompt", "say Warm light, slow evenings."); await b.click("#task-create");
  const chat = await opened();
  const v = await answered(chat);
  ok(v.chat && v.task.named_agent === "copywriter" && v.task.agent_notes === "Write short, warm sentences." && v.task.model === "opus", "the chat is held as that agent, with its instructions", JSON.stringify([v.task.named_agent, v.task.agent_notes, v.task.model]));
  await b.until("/Warm light/.test(document.querySelector('#stream').innerText)", "the answer", 10000);
  ok(/Copywriter/.test(await b.text("#stream")), "and it answers by its name", await b.text("#stream"));

  // Made into a task: the same agent does it.
  await b.click("#act-carry"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 15000);
  await w.pick("#task-project", "Spring shop");
  await b.until("document.querySelector('#task-named')?.dataset.value === 'copywriter'", "the form to take the chat's agent", 10000);
  ok(true, "made into a task, the chat's agent is chosen for it");
  await b.type("#task-prompt", "say carried on"); await b.click("#task-create");
  const task = await opened();
  const made = (await get(`/api/tasks/${task}`)).task;
  ok(made.named_agent === "copywriter" && made.project_id === shop, "and the task is that agent's", JSON.stringify([made.named_agent, made.project_id]));

  // The side's Chat button: nobody is chosen, and the menu has them. One that plans first plans nothing in a chat.
  await b.click("#chat-new"); await b.wait("#task-dialog:not([hidden]) #task-named", 10000);
  ok(await value("#task-named") === "", "Chat at the side chooses none of them by itself", await value("#task-named"));
  await w.pick("#task-named", "Planner");
  await b.type("#task-prompt", "say Two plans."); await b.click("#task-create");
  const second = await answered(await opened());
  ok(second.task.named_agent === "planner" && second.task.mode !== "plan", "one picked there holds the chat", JSON.stringify([second.task.named_agent, second.task.mode]));

  // An agent that is not there any more is not chosen: the task then takes the program the chat ran as.
  ok((await get(`/api/tasks/${chat}/carry`)).agent === "copywriter", "the chat says whose it was");
  await post("/api/orgs/default/agents/copywriter/remove", {});
  ok((await get(`/api/tasks/${chat}/carry`)).agent === null, "an agent that was removed since is not chosen for the task");

  await b.viewport(390, 664); await b.goto(`${w.url}#agents`); await b.reload();
  await b.click('[data-agent="planner"] .ag-open', 20000); await b.wait("#ag-form .ag-chat", 10000); await b.settle();
  ok(await b.evaluate("(() => { const r = document.querySelector('#ag-form .ag-chat').getBoundingClientRect(); return r.left >= 0 && r.right <= innerWidth && document.documentElement.scrollWidth <= innerWidth; })()"), "on a phone the button is on the agent's page whole");
  await w.shot("chat-agent-phone.png");
} catch (e) { await w.done(e); }
await w.done();
