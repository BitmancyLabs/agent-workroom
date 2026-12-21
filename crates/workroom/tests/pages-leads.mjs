// A project's coordinator on the page: the project's settings turn it on, as a person does, with what it runs as, whether
// it starts tasks or proposes them, and how often a day news may start it. Its conversation is listed at the top of its
// project in the side column, not among the quick chats, and opens from there and from the settings. A task it proposes
// waits in Needs you.
//   node pages-leads.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-leads");
const { b, ok, get, post } = w;
const pid = w.project.id;
const view = (id) => get(`/api/tasks/${id}`);
const project = async () => (await get("/api/state")).projects.find((p) => p.id === pid);

try {
  // The project's settings, as a person opens them.
  await w.open("tasks");
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-nav", 15000);
  await b.evaluate("[...document.querySelectorAll('#ps-nav button')].find((x) => x.textContent.trim() === 'Coordinator')?.click()");
  await b.wait("#ps-coordinator #ps-lead-on", 15000);
  ok(!(await b.evaluate("!!document.querySelector('#ps-save-bar')")), "Save bar waits for a change");
  ok(/never on a timer/.test(await b.text("#ps-coordinator")) && /cannot answer a permission request/.test(await b.text("#ps-coordinator")),
    "the section says when it runs and what it cannot do", await b.text("#ps-coordinator"));
  await b.click("#ps-lead-on");
  await w.pick("#ps-lead-may", "Proposes them to you");
  await b.type("#ps-lead-wakes", "5");
  await w.shot("coordinator-settings.png");
  await b.click("#ps-save-bar-submit");
  await b.until("/Project settings saved/.test(document.querySelector('#toast')?.textContent ?? '')", "the coordinator to be saved", 15000);
  const p = await project();
  ok(p.lead_on === 1 && p.lead_may === "propose" && p.lead_wakes === 5 && p.lead_task > 0,
    "the settings turn the coordinator on, proposing only, with 5 news a day", JSON.stringify(p));
  const lead = p.lead_task;
  await waitFor(async () => (await view(lead)).task.state === "idle", "its first turn");

  // The side column lists it at the top of its project, not among the quick chats.
  // Leave Project Settings first: SettingsNav replaces the work sidebar while open.
  await b.evaluate("[...document.querySelectorAll('#ps-nav button')].find((x) => x.textContent.includes('Back to'))?.click()");
  await b.wait(`#projects .project[data-project="${pid}"] [data-lead="${pid}"]`, 15000);
  ok(!(await b.evaluate(`!!document.querySelector('#chats [data-task="${lead}"]')`)), "its conversation is not listed as a quick chat");
  ok(/Coordinator/.test(await b.text(`#projects [data-lead="${pid}"]`)), "it is listed as the project's Coordinator");
  await w.shot("coordinator-side.png");

  // The settings open its conversation.
  await b.wait("#pp-coordinator button", 10000);
  await b.click("#pp-coordinator button");
  await b.wait("#ps-lead-open", 10000);
  await b.click("#ps-lead-open");
  await b.until(`location.hash === "#task-${lead}"`, "its conversation to open", 10000);
  ok(true, "Open its conversation opens the coordinator's chat");

  // What it proposes waits for the person in Needs you.
  const before = (await view(lead)).turns.length;
  await post(`/api/tasks/${lead}/prompt`, { text: 'wr start_task {"title": "Tidy the readme", "prompt": "say tidied"}' });
  await waitFor(async () => { const v = await view(lead); return v.task.state === "idle" && v.turns.length > before; }, "its turn");
  await w.open("needs");
  await b.until("/Tidy the readme/.test(document.body.innerText)", "the proposal in Needs you", 15000);
  ok(true, "a task the coordinator proposes waits in Needs you");
  await w.shot("coordinator-proposal.png");

  // From the side column, its conversation opens.
  await b.click(`#projects [data-lead="${pid}"]`);
  await b.until(`location.hash === "#task-${lead}"`, "the side column to open it", 10000);
  await b.until("/Tidy the readme/.test(document.body.innerText)", "its conversation to show what it did", 15000);
  ok(true, "the side column's Coordinator opens its conversation");
  await w.shot("coordinator-chat.png");
} catch (e) { await w.done(e); }
await w.done();
