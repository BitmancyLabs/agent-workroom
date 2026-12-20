// A project's own page, as a person reaches and uses it: the project's name in the side column opens it; its box starts a
// task (or, with a coordinator on, tells the coordinator); its tasks are grouped by where they stand, what waits on the
// person first; beside them are its instructions, shared folders, check and coordinator, each opening the project's
// settings where it is changed. The jump box finds a project by its name, and a coordinator's conversation lists its
// project's tasks beside it.
//   node pages-project.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-project");
const { b, ok, get, post } = w;
const pid = w.project.id;
const view = (id) => get(`/api/tasks/${id}`);
const project = async () => (await get("/api/state")).projects.find((p) => p.id === pid);
const page = `#project-page[data-project="${pid}"]`;
const openPage = async () => {
  await b.click(`#projects .project-open[data-project="${pid}"]`);
  await b.until(`location.hash === "#project/${pid}"`, "the project's page to open", 10000);
  await b.wait(`#view-project:not([hidden]) ${page}`, 15000);
};

try {
  await w.open("overview");
  // The name in the side column opens the project's page, marked there as the page open.
  await openPage();
  ok((await b.text("#pp-name")) === w.project.name, "the page is headed by the project's name", await b.text("#pp-name"));
  ok(await b.evaluate(`document.querySelector('#projects .project-open[data-project="${pid}"]').getAttribute('aria-current') === 'page'`),
    "the side column marks the project whose page is open");
  ok(/No task yet/.test(await b.text("#pp-threads")), "with no task, the list says what starts the first", await b.text("#pp-threads"));
  ok(/Off/.test(await b.text("#pp-coordinator")) && /None yet/.test(await b.text("#pp-instructions")),
    "beside the list: the coordinator is off and there are no instructions yet");
  ok(await b.evaluate("document.querySelector('#pp-say').dataset.to") === "task", "with no coordinator, the box starts a task");
  await w.shot("project-empty.png");

  // An empty send says what is missing, and makes nothing.
  await b.click("#pp-say-send");
  ok(/Write what needs doing first/.test(await b.text("#pp-say-help")), "an empty send says what is missing", await b.text("#pp-say-help"));
  ok((await get("/api/state")).tasks.length === 0, "an empty send makes no task");

  // Written in the box, it starts a task of this project and opens it.
  await b.type("#pp-say-text", "say the page started me");
  await b.click("#pp-say-send");
  await b.until("/^#task-\\d+$/.test(location.hash)", "the new task to open", 15000);
  const tid = Number((await b.evaluate("location.hash")).slice(6));
  const t = (await view(tid)).task;
  ok(t.project_id === pid && t.title === "say the page started me", "the box made a task of this project, titled by its first line", JSON.stringify(t));
  await waitFor(async () => (await view(tid)).task.state === "idle", "its first turn");

  // Back on the page, the task is listed in the group of where it stands.
  await openPage();
  await b.wait(`#pp-threads [data-task="${tid}"]`, 15000);
  const group = await b.evaluate(`document.querySelector('#pp-threads [data-task="${tid}"]').dataset.group`);
  ok(group === "you", "a task that answered and waits for the person is under Waiting on you", group);
  ok(/1 waiting on you/.test(await b.text(page)), "the head counts what waits on the person");
  await w.shot("project-tasks.png");
  // The find box narrows the list by the tasks' words.
  await b.type("#pp-find", "nothing like this");
  ok(/No task of this project matches/.test(await b.text("#pp-threads")), "words no task has leave none listed, and say so");
  await b.type("#pp-find", "started");
  ok(await b.evaluate(`!!document.querySelector('#pp-threads [data-task="${tid}"]')`), "words of its title find it");
  await b.type("#pp-find", "");
  // A row opens its task.
  await b.click(`#pp-threads [data-task="${tid}"]`);
  await b.until(`location.hash === "#task-${tid}"`, "the row to open its task", 10000);
  ok(true, "a task's row opens it");

  // The instructions show beside the list, and Edit opens the settings at them.
  await post(`/api/projects/${pid}/instructions`, { text: "Keep pages fast on phones." });
  await openPage();
  await b.until("/Keep pages fast on phones/.test(document.querySelector('#pp-instructions')?.textContent ?? '')", "the instructions on the page", 10000);
  ok(true, "the page shows the project's instructions");
  await b.click("#pp-instructions .pp-edit");
  await b.wait("#project-settings:not([hidden]) #ps-instructions-text", 10000);
  await b.until("document.activeElement?.id === 'ps-instructions-text'", "the instructions box to have the focus", 5000);
  ok(true, "Edit opens the project's settings with the instructions box in focus");
  await b.click("#ps-close");

  // The jump box finds the project by its name.
  await w.open("overview");
  await b.type("#jump", w.project.name);
  await b.wait(`#jump-menu [data-command="${w.project.name}"]`, 5000);
  await b.click(`#jump-menu [data-command="${w.project.name}"]`);
  await b.until(`location.hash === "#project/${pid}"`, "the jump box to open the project's page", 10000);
  ok(true, "the jump box opens a project's page by its name");

  // With a coordinator on, the box tells it, and its conversation lists the project's tasks beside it.
  await post(`/api/projects/${pid}/coordinator`, { on: true });
  const lead = (await waitFor(async () => { const p = await project(); return p.lead_task > 0 && p; }, "the coordinator")).lead_task;
  await waitFor(async () => (await view(lead)).task.state === "idle", "the coordinator's first turn");
  await openPage();
  await b.until("document.querySelector('#pp-say')?.dataset.to === 'coordinator'", "the box to go to the coordinator", 10000);
  ok(!(await b.evaluate(`!!document.querySelector('#pp-threads [data-task="${lead}"]')`)), "the coordinator's own conversation is not listed among the tasks");
  ok(await b.evaluate("!!document.querySelector('#pp-lead-open')"), "the coordinator card opens its conversation");
  await w.shot("project-coordinator.png");
  const turns = (await view(lead)).turns.length;
  await b.type("#pp-say-text", "say heard from the project page");
  await b.click("#pp-say-send");
  await b.until(`location.hash === "#task-${lead}"`, "the coordinator's conversation to open", 10000);
  await waitFor(async () => { const v = await view(lead); return v.task.state === "idle" && v.turns.length > turns; }, "the coordinator's turn");
  ok(/heard from the project page/.test((await view(lead)).turns.at(-1).prompt), "what was written went to the coordinator");
  await b.wait(`#d-lead-project [data-task="${tid}"]`, 15000);
  ok(true, "beside the coordinator's conversation, its project's open tasks are listed");
  await w.shot("project-lead-details.png");
  await b.click("#d-lead-page");
  await b.until(`location.hash === "#project/${pid}"`, "the details to open the project's page", 10000);
  ok(true, "the coordinator's details open its project's page");

  // On a phone the page fits its width.
  await b.viewport(390, 844);
  await b.settle();
  ok(await w.fits(), "on a phone the project's page is no wider than the screen");
  await w.shot("project-phone.png");
  await b.viewport(0, 0);
} catch (e) { await w.done(e); }
await w.done();
