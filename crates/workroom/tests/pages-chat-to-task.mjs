// seconds: 12
// fits: crates/workroom/web-app/src/views/NewTask.tsx crates/workroom/web-app/src/task/carryChat.ts crates/workroom/web-app/src/lib/startTask.ts crates/workroom/web-app/src/lib/newTask.ts
// A quick chat that turns into work, as a person carries it on: Make it a task opens New task with what was said and the
// files the agent made there, and Start the task makes the task and starts it, so that its agent has those files at
// once. Create, start later only makes one. On a phone the form fits with all of it.
//   node pages-chat-to-task.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-chat-to-task");
const { b, ok, get, post } = w;
const chips = () => b.evaluate("[...document.querySelectorAll('#task-chips .cm-chip .nm')].map((e) => e.innerText)");
const says = (v) => v.events.filter((e) => e.kind === "say").map((e) => e.data.text ?? "");
const answered = (id) => waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v; }, `task ${id} to answer`, 60000);
const opened = async () => { await b.until("document.querySelector('#task-dialog').hidden && !document.querySelector('#task').hidden", "the task's page", 20000); return Number(await b.evaluate("document.querySelector('#t-key').dataset.id")); };

try {
  const chat = await post("/api/chats", { title: "Prices", prompt: ["writenow prices.csv pot,36", ...[1, 2, 3, 4, 5, 6].map((n) => `writenow notes-${n}.md note ${n}`), "say here they are"].join("\n") });
  await answered(chat.id);
  await w.open("overview"); await b.goto(`${w.url}#task-${chat.id}`); await b.wait("#act-carry:not([hidden])", 20000);
  await b.click("#act-carry"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 15000);
  await b.until("document.querySelectorAll('#task-chips .cm-chip').length === 6", "the chat's files", 10000).catch(() => {});
  const all = await chips();
  ok(all.length === 6 && all.includes("notes-1.md") && /prices\.csv does not go along/.test(await b.text("#task-dialog-help")),
    "Make it a task attaches the files the chat's agent made, as many as a message takes, and names what stays behind", `${all} | ${await b.text("#task-dialog-help")}`);
  await b.viewport(390, 664); await b.settle();
  ok(await b.evaluate("document.documentElement.scrollWidth <= innerWidth && [...document.querySelectorAll('#task-start, #task-create, #task-cancel')].every((e) => { const r = e.getBoundingClientRect(); return r.left >= 0 && r.right <= innerWidth; })"),
    "on a phone the form with its files and its three buttons fits the width");
  await b.evaluate("document.querySelector('#task-start').scrollIntoView({ block: 'end' })"); await w.shot("chat-to-task-phone.png");
  await b.viewport(1280, 800); await b.settle(); await w.shot("chat-to-task.png");

  // Started from the form: no second press on the task's own page.
  await b.type("#task-prompt", `${await b.evaluate("document.querySelector('#task-prompt').value")}blocks\nattached`);
  await b.click("#task-start");
  const id = await opened();
  const v = await answered(id);
  const heard = says(v).join("\n");
  ok(id !== chat.id && v.turns.length === 1 && /notes-1\.md/.test(heard), "Start the task makes the task and starts it, and its agent has the chat's files", heard.slice(0, 600));

  // Made and left for later.
  await b.click("#task-new"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 5000);
  ok((await chips()).length === 0, "the next new task starts with no file of that chat", String(await chips()));
  await b.type("#task-prompt", "say later"); await b.click("#task-create");
  const later = await opened();
  await b.wait("#act-start", 10000);
  const waits = await get(`/api/tasks/${later}`);
  ok(waits.task.state === "new" && waits.turns.length === 0, "Create, start later makes a task that waits for Start on its page", waits.task.state);
} catch (e) { await w.done(e); }
await w.done();
