// seconds: 12
// fits: crates/workroom/web-app/src/views/NewTask.tsx crates/workroom/web-app/src/lib/newTaskRuns.ts crates/workroom/web-app/src/task/carryChat.ts crates/workroom/web-app/src/lib/startTask.ts crates/workroom/web-app/src/lib/newTask.ts
// A quick chat that turns into work, as a person carries it on: Make it a task opens New task with what was said and the
// files the agent made there, and Start the task makes the task and starts it, so that its agent has those files at
// once. Create, start later only makes one. On a phone the form fits with all of it. What the agent asked on a card and the
// person's answer go along too, and with more than one project the form asks which one the task is for.
//   node pages-chat-to-task.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import http from "node:http";
import { git, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-chat-to-task");
const { b, ok, get, post } = w;
const chips = () => b.evaluate("[...document.querySelectorAll('#task-chips .cm-chip .nm')].map((e) => e.innerText)");
const says = (v) => v.events.filter((e) => e.kind === "say").map((e) => e.data.text ?? "");
const answered = (id) => waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v; }, `task ${id} to answer`, 60000);
const opened = async () => { await b.until("document.querySelector('#task-dialog').hidden && !document.querySelector('#task').hidden", "the task's page", 20000); return Number(await b.evaluate("document.querySelector('#t-key').dataset.id")); };

try {
  const shop = `${w.base}/shop`;
  fs.mkdirSync(shop); git(shop, "init", "-q", "-b", "main"); fs.writeFileSync(`${shop}/a.txt`, "a\n"); git(shop, "add", "-A"); git(shop, "commit", "-q", "-m", "a");
  const second = (await post("/api/projects", { path: shop, name: "Spring shop" })).id;
  const chat = await post("/api/chats", { title: "Prices", prompt: ["ask What does a pot cost?|36 dollars|40 dollars", "writenow prices.csv pot,36", ...[1, 2, 3, 4, 5, 6].map((n) => `writenow notes-${n}.md note ${n}`), "say here they are"].join("\n") });
  const asked = await waitFor(async () => (await get(`/api/tasks/${chat.id}`)).permissions[0], "the chat's question", 30000);
  await post(`/api/permissions/${asked.id}/answer`, { decision: "allow", answers: { "What does a pot cost?": "36 dollars" } });
  await answered(chat.id);
  await w.open("overview"); await b.goto(`${w.url}#task-${chat.id}`); await b.wait("#act-carry:not([hidden])", 20000);
  await b.click("#task-new"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 5000);
  await w.pick("#task-project", "Spring shop"); await b.type("#task-prompt", "my own draft"); await b.click("#task-cancel");
  await b.click("#act-carry"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 15000);
  await b.until("document.querySelectorAll('#task-chips .cm-chip').length === 6", "the chat's files", 10000).catch(() => {});
  const all = await chips();
  ok(all.length === 6 && all.includes("notes-1.md") && /prices\.csv does not go along/.test(await b.text("#task-dialog-help")),
    "Make it a task attaches the files the chat's agent made, as many as a message takes, and names what stays behind", `${all} | ${await b.text("#task-dialog-help")}`);
  // Closed, it leaves nothing of the chat in the next new task, which stands on the project chosen last.
  const form = () => b.evaluate("({ prompt: document.querySelector('#task-prompt').value, title: document.querySelector('#task-title').value, project: document.querySelector('#task-project').dataset.value })");
  const text = (await form()).prompt;
  await b.type("#task-prompt", `${text}half a thought`); await b.type("#task-title", "Changed");
  await b.click("#task-cancel"); await b.click("#task-new"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 5000);
  const after = await form();
  ok(after.prompt === "my own draft" && after.title === "" && after.project === String(second), "a chat's form that was closed, written in or not, is not in the next new task: what the person had begun there is", JSON.stringify(after));
  await b.click("#task-cancel"); await b.click("#act-carry"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 15000);
  ok(/\n\nAgent: What does a pot cost\?\n\nMe: 36 dollars\n\nAgent: /.test(text), "what the agent asked and the person's answer are in the prompt", text);
  const tasks = async () => (await get("/api/state")).tasks.length;
  const before = await tasks();
  await b.click("#task-start"); await b.wait("#task-project-missing", 5000).catch(() => {});
  ok(/Say what to do now/.test(await b.text("#task-prompt-missing")) && /Choose the project/.test(await b.text("#task-project-missing")) && await b.evaluate("document.activeElement?.id") === "task-prompt",
    "with neither said, what to do and the project are asked for at once, and the keyboard is where the words go", await b.text("#task-form"));
  const box = await b.evaluate("(() => { const e = document.querySelector('#task-prompt'); return Math.round(e.clientHeight / parseFloat(getComputedStyle(e).lineHeight)); })()");
  ok(box >= 8, "the box shows enough lines to read what was asked and answered", `${box} lines`);
  await b.type("#task-prompt", ""); await b.click("#task-start"); await b.settle();
  ok(/the prompt is empty/.test(await b.text("#task-prompt-missing")) && /Choose the project/.test(await b.text("#task-project-missing")) && await tasks() === before,
    "an emptied prompt is asked for too, beside the project", await b.text("#task-form"));
  await b.type("#task-prompt", `${text}blocks\nattached`);
  await b.click("#task-start"); await b.wait("#task-project-missing", 5000).catch(() => {});
  ok(await b.evaluate("document.querySelector('#task-project').dataset.value") === "" && /Choose one/.test(await b.text("#task-project"))
    && /Choose the project/.test(await b.text("#task-project-missing")) && await tasks() === before,
    "with two projects none is chosen for the person: the form says so, and no task is made", await b.text("#task-form"));
  ok(await b.evaluate("document.querySelector('#task-project').contains(document.activeElement)"), "and the keyboard stands on the choice of project");
  await w.shot("chat-to-task-which-project.png");
  await b.viewport(390, 664); await b.settle();
  ok(await b.evaluate("document.documentElement.scrollWidth <= innerWidth && [...document.querySelectorAll('#task-start, #task-create, #task-cancel')].every((e) => { const r = e.getBoundingClientRect(); return r.left >= 0 && r.right <= innerWidth; })"),
    "on a phone the form with its files and its three buttons fits the width");
  await b.evaluate("document.querySelector('#task-start').scrollIntoView({ block: 'end' })"); await w.shot("chat-to-task-phone.png");
  await b.viewport(1280, 800); await b.settle(); await w.shot("chat-to-task.png");

  // Started from the form: no second press on the task's own page.
  await w.pick("#task-project", "Spring shop");
  ok(!(await b.evaluate("!!document.querySelector('#task-project-missing')")), "chosen, the form asks no more");
  await b.click("#task-start");
  const id = await opened();
  const v = await answered(id);
  const heard = says(v).join("\n");
  ok(id !== chat.id && v.task.project_id === second && v.turns.length === 1 && /notes-1\.md/.test(heard), "Start the task makes the task and starts it, and its agent has the chat's files", heard.slice(0, 600));

  // Made and left for later.
  await b.click("#task-new"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 5000);
  ok((await chips()).length === 0 && (await form()).prompt === "my own draft", "the next new task starts with no file of that chat, and with what was begun before it", `${await chips()} | ${(await form()).prompt}`);
  await b.type("#task-prompt", "say later"); await b.click("#task-create");
  const later = await opened();
  await b.wait("#act-start", 10000);
  const waits = await get(`/api/tasks/${later}`);
  ok(waits.task.state === "new" && waits.turns.length === 0, "Create, start later makes a task that waits for Start on its page", waits.task.state);

  // A chat that ran as another agent: the form says that one before a project is chosen, and after.
  const server = http.createServer((req, res) => {
    req.resume();
    req.on("end", () => {
      res.writeHead(200, { "content-type": "application/json" });
      res.end(JSON.stringify(req.url === "/v1/models" ? { object: "list", data: [{ id: "small" }] }
        : { id: "msg", type: "message", role: "assistant", model: "small", content: [{ type: "text", text: "pong" }], stop_reason: "end_turn", stop_sequence: null, usage: { input_tokens: 1, output_tokens: 1 } }));
    });
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r)); server.unref();
  await post("/api/accounts", { id: "small-one", kind: "claude", label: "Small model here", base_url: `http://127.0.0.1:${server.address().port}`, model: "small", offer: true });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  const other = await post("/api/chats", { title: "Names", prompt: "say Fern", kind: "small-one" });
  await answered(other.id);
  await b.goto(`${w.url}#task-${other.id}`); await b.until(`document.querySelector('#t-key')?.dataset.id === '${other.id}'`, "the other chat", 20000);
  await b.click("#act-carry"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 15000);
  const runs = () => b.text("#task-kind");
  const first = [await b.text("#task-project"), await runs()];
  await w.pick("#task-project", "Spring shop");
  ok(/Choose one/.test(first[0]) && /Small model here/.test(first[1]) && /Small model here/.test(await runs()), "the agent the chat ran as is shown before a project is chosen, and stays", `${first} | ${await runs()}`);
} catch (e) { await w.done(e); }
await w.done();
