// A project's setup: a command of the person's that Workroom runs on a task's work copy before its agent starts in a
// new sandbox, as a person sets it up and sees it: written in the project's settings, run before the first turn of a
// task, and said in the task's conversation with what it installed there for the agent.
//   node pages-task-setup.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-task-setup");
const { b, ok, get, post } = w;
const pid = w.project.id;
const COMMAND = "mkdir -p deps && echo installed-before-the-agent > deps/lib.txt";

try {
  await w.open("tasks");
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-nav", 10000);
  await b.evaluate("[...document.querySelectorAll('#ps-nav button')].find((x) => x.textContent.trim() === 'Checks & Finish')?.click()");
  await b.wait("#ps-setup-command", 10000);
  ok(/before the agent starts/.test(await b.text("#ps-setup")) && /no network/.test(await b.text("#ps-setup"))
    && !(await b.evaluate("!!document.querySelector('#ps-save-bar')")),
    "a project's settings have its setup, empty, saying when and where it runs", await b.text("#ps-setup"));
  await b.type("#ps-setup-command", COMMAND);
  await b.click("#ps-save-bar-submit");
  await waitFor(async () => (await get("/api/state")).projects.find((p) => p.id === pid)?.task_setup === COMMAND, "the setup to be saved", 10000);
  const set = (await get("/api/record?limit=50")).entries.filter((e) => e.action === "project.task_setup");
  ok(set.length === 1 && set[0].actor === "person" && set[0].detail.command === COMMAND, "the setup is kept on the project, and the record says who set it", JSON.stringify(set));
  await w.shot("task-setup-setting.png");

  // A new task: the setup runs before its agent starts, and the agent finds what it installed.
  const id = (await post("/api/tasks", { project_id: pid, title: "Uses the packages", prompt: "cat deps/lib.txt" })).id;
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => (await get(`/api/tasks/${id}`)).task.state === "idle", "the task's turn to end");
  await b.goto(`${w.url}#task-${id}`);
  await b.wait(`#t-key[data-id="${id}"]`, 20000);
  await b.until("/The project's setup ended with 0/.test(document.querySelector('#stream').textContent)", "the setup's end in the conversation");
  const stream = await b.text("#stream");
  const said = await b.evaluate("document.querySelector('#stream').textContent");
  ok(/Running the project's setup before the agent starts/.test(said) && /installed-before-the-agent/.test(stream),
    "the conversation says the setup ran before the agent, and the agent read what it installed", said.slice(-1200));
  await w.shot("task-setup-ran.png");

  // Emptied: nothing runs.
  await b.goto(`${w.url}#tasks`);
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-nav", 10000);
  await b.evaluate("[...document.querySelectorAll('#ps-nav button')].find((x) => x.textContent.trim() === 'Checks & Finish')?.click()");
  await b.wait("#ps-setup-command", 10000);
  await b.until(`document.querySelector('#ps-setup-command').value === ${JSON.stringify(COMMAND)}`, "the saved setup in its field");
  await b.type("#ps-setup-command", "");
  await b.click("#ps-save-bar-submit");
  await waitFor(async () => (await get("/api/state")).projects.find((p) => p.id === pid)?.task_setup === "", "the setup to be taken away", 10000);
  ok(true, "the setup can be taken away");
} catch (e) { await w.done(e); }
await w.done();
