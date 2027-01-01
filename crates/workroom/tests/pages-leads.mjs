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
  await b.wait("#ps-coordinator #ps-lead-on", 15000);
  ok(await b.evaluate("document.querySelector('#ps-lead-save').disabled"), "Save the coordinator waits for a change");
  ok(/nobody looks after needs you: never on a timer/.test(await b.text("#ps-coordinator")) && /waits for its next turn/.test(await b.text("#ps-coordinator")) && /cannot answer a permission request/.test(await b.text("#ps-coordinator")),
    "the section says when it runs and what it cannot do", await b.text("#ps-coordinator"));
  await b.click("#ps-lead-on");
  // Nobody chose yet: it only proposes. Starting tasks itself is the person's choice to make.
  ok(/Proposes them to you/.test(await b.text("#ps-lead-may")), "a coordinator only proposes tasks until the person lets it start them",
    await b.text("#ps-lead-may"));
  await b.type("#ps-lead-wakes", "5");
  await w.shot("coordinator-settings.png");
  await b.evaluate("document.querySelector('#ps-lead-wakes').focus()");
  await b.key("Enter"); // saves, as in the boxes of the other cards
  await b.until("/the coordinator is on/.test(document.querySelector('#toast')?.textContent ?? '')", "the coordinator to be saved", 15000);
  const p = await project();
  ok(p.lead_on === 1 && p.lead_may === "propose" && p.lead_wakes === 5 && p.lead_task > 0,
    "the settings turn the coordinator on, proposing only (as nobody chose otherwise), with 5 news a day", JSON.stringify(p));
  const lead = p.lead_task;
  await waitFor(async () => (await view(lead)).task.state === "idle", "its first turn");

  // The side column lists it at the top of its project, not among the quick chats.
  await b.wait(`#projects .project[data-project="${pid}"] [data-lead="${pid}"]`, 15000);
  ok(!(await b.evaluate(`!!document.querySelector('#chats [data-task="${lead}"]')`)), "its conversation is not listed as a quick chat");
  ok(/Coordinator/.test(await b.text(`#projects [data-lead="${pid}"]`)), "it is listed as the project's Coordinator");
  await w.shot("coordinator-side.png");

  // Saved, but its conversation could not start: a warning, which stays longer than a note and is read out at once.
  await b.wait("#ps-lead-new", 10000);
  await b.evaluate(`(() => { const real = window.fetch; window.fetch = async (...a) => {
    if (!String(a[0]?.url ?? a[0]).endsWith("/coordinator")) return real(...a);
    window.fetch = real; return new Response(JSON.stringify({ ok: true, started: "its account is signed out" }), { headers: { "content-type": "application/json" } }); }; })()`);
  await b.click("#ps-lead-new");
  await b.until("/could not start: its account is signed out/.test(document.querySelector('#toast')?.textContent ?? '')", "the page to say so", 10000);
  ok(await b.evaluate("document.querySelector('#toast').classList.contains('bad')"), "a coordinator that is saved but could not start is said as a warning");

  // The settings open its conversation.
  await b.wait("#ps-lead-open", 10000);
  await b.click("#ps-lead-open");
  await b.until(`location.hash === "#task-${lead}"`, "its conversation to open", 10000);
  ok(true, "Open its conversation opens the coordinator's chat");

  // What it proposes waits for the person in Needs you.
  const before = (await view(lead)).turns.length;
  await post("/api/orgs/default/agents", { name: "Tidier", kind: "claude" });
  const past = (await post("/api/tasks", { project_id: pid, title: "Look first", prompt: "say looked" })).id;
  await post(`/api/tasks/${lead}/prompt`, { text: `wr start_task {"title": "Tidy the readme", "prompt": "say tidied", "agent": "tidier", "workflow": "simple", "summaries": [${past}]}` });
  await waitFor(async () => { const v = await view(lead); return v.task.state === "idle" && v.turns.length > before; }, "its turn");
  await w.open("needs");
  await b.until("/Tidy the readme/.test(document.body.innerText)", "the proposal in Needs you", 15000);
  const chosen = await b.text("#needs-list .proposal .proposal-chosen");
  ok(/^Started, it runs as “Tidier”, on the workflow “.+”, with the summary of task \d+\.$/.test(chosen.trim()),
    "a task the coordinator proposes waits in Needs you, and its card says what the coordinator chose for it", chosen);
  await w.shot("coordinator-proposal.png");

  // From the side column, its conversation opens.
  await b.click(`#projects [data-lead="${pid}"]`);
  await b.until(`location.hash === "#task-${lead}"`, "the side column to open it", 10000);
  await b.until("/Tidy the readme/.test(document.body.innerText)", "its conversation to show what it did", 15000);
  ok(true, "the side column's Coordinator opens its conversation");
  await w.shot("coordinator-chat.png");
} catch (e) { await w.done(e); }
await w.done();
