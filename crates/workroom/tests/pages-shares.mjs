// Shared folders on the page: an agent asks to read a folder (ask_for_folder); its card waits in Needs you and in the
// task's conversation, with the folder it named offered; Allow for this task shares it, and the agent's next turn
// starts by itself and reads it at /opt/ref/NAME. The task's Details list it, with Stop sharing. A project's settings
// share a folder with every task of the project, typed as a person types it, and hold the project's instructions.
//   node pages-shares.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { git, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-shares");
const { b, ok, get, post } = w;
const pid = w.project.id;
const view = (id) => get(`/api/tasks/${id}`);
const says = (v) => v.events.filter((e) => e.kind === "say").map((e) => e.data.text ?? "");
async function turn(id, text) {
  const before = (await view(id)).turns.length;
  await post(`/api/tasks/${id}/prompt`, { text });
  await waitFor(async () => { const v = await view(id); return v.task.state === "idle" && v.turns.length > before; }, `item ${id}'s turn`);
}

try {
  // Another project of the person's, which the agent asks for by its name.
  const other = `${w.base}/fleet-tools`;
  fs.mkdirSync(other);
  git(other, "init", "-q", "-b", "main");
  fs.writeFileSync(`${other}/README.txt`, "words of the other project\n");
  git(other, "add", "-A"); git(other, "commit", "-q", "-m", "first");
  await post("/api/projects", { path: other, start_tracking: false });
  const notes = `${w.base}/team-notes`;
  fs.mkdirSync(notes);
  fs.writeFileSync(`${notes}/plan.txt`, "the plan in the notes\n");

  const t = (await post("/api/tasks", { project_id: pid, title: "Flesh out agents", prompt: "say ready" })).id;
  await post(`/api/tasks/${t}/start`);
  await waitFor(async () => (await view(t)).task.state === "idle", "the task to start");
  await turn(t, 'wr ask_for_folder {"what": "the fleet-tools repository", "why": "To match its agent fields."}');

  // Needs you shows the ask, with the project it named offered.
  await w.open("overview");
  await b.wait(".share-ask[data-share]", 15000);
  const card = await b.text(".share-ask");
  const offered = await b.evaluate("document.querySelector('.share-ask .share-folder').value");
  ok(/asks to read a folder/.test(card) && /the fleet-tools repository/.test(card) && /To match its agent fields/.test(card)
    && /Flesh out agents/.test(card) && offered === fs.realpathSync(other),
    "Needs you shows the agent's ask, why, which task, and offers the project it named", JSON.stringify([card, offered]));
  await w.shot("shares-needs-you.png");

  // The task's own conversation shows it too; Allow for this task, as a person does there.
  await b.goto(`${w.url}#task-${t}`);
  await b.wait("#asks .share-ask", 15000);
  ok(/The agent asks/.test(await b.text("#asks .share-ask")), "the task's conversation shows the ask as a card", await b.text("#asks"));
  await w.shot("shares-in-task.png");
  const turns = (await view(t)).turns.length;
  await b.click("#asks .share-allow-task");
  await b.until("!document.querySelector('#asks .share-ask')", "the card to go once allowed", 10000);
  await waitFor(async () => { const v = await view(t); return v.task.state === "idle" && v.turns.length > turns; }, "the turn the allow started");
  const allowed = (await get("/api/record?limit=20")).entries?.find((e) => e.action === "share.allow");
  ok(allowed?.actor === "person" && allowed.detail.at === "/opt/ref/fleet-tools",
    "Allow for this task shares it at /opt/ref/NAME, by the person, and the agent's next turn starts by itself", JSON.stringify(allowed));
  await turn(t, "cat /opt/ref/fleet-tools/README.txt");
  ok(says(await view(t)).some((x) => /words of the other project/.test(x)), "the agent reads the shared folder", says(await view(t)).slice(-2).join(" | "));

  // The Details list it; Stop sharing takes it away.
  await b.goto(`${w.url}#task-${t}`);
  await b.wait("#d-shares [data-share]", 15000);
  ok(/\/opt\/ref\/fleet-tools/.test(await b.text("#d-shares")), "the task's Details list the shared folder and where", await b.text("#d-shares"));
  await w.shot("shares-details.png");
  await b.click("#d-shares .share-remove");
  await b.until("!document.querySelector('#d-shares [data-share]')", "the folder to go from the list", 10000);
  ok((await get(`/api/tasks/${t}/shares`)).shares.length === 0, "Stop sharing takes it back");

  // A project's settings share a folder with every task of it.
  await w.open("tasks");
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-nav", 15000);
  await b.evaluate("[...document.querySelectorAll('#ps-nav button')].find((x) => x.textContent.trim() === 'Permissions & access')?.click()");
  await b.wait("#ps-shares .share-new", 15000);
  await b.click("#ps-shares .share-new");
  await b.type("#ps-share-list-new-folder", "/no/such/folder");
  await b.click("#ps-shares .share-add");
  await b.until("/cannot be opened/.test(document.querySelector('#ps-shares').innerText)", "a missing folder to be refused", 10000);
  ok(true, "a folder that is not there is refused, in words, where it was typed");
  await b.type("#ps-share-list-new-folder", notes);
  await b.click("#ps-shares .share-add");
  await b.wait("#ps-shares [data-share][data-scope=project]", 10000);
  ok(/\/opt\/ref\/team-notes/.test(await b.text("#ps-shares")), "the project's settings share a folder with every task", await b.text("#ps-shares"));
  await w.shot("shares-project-settings.png");

  // The same settings hold the project's instructions, which every agent on it is told from its next turn.
  await b.evaluate("[...document.querySelectorAll('#ps-nav button')].find((x) => x.textContent.trim() === 'Agent context')?.click()");
  await b.wait("#ps-instructions-text", 10000);
  ok(!(await b.evaluate("!!document.querySelector('#ps-save-bar')")), "Save bar waits for a change");
  await b.type("#ps-instructions-text", "Keep pages fast on phones.");
  await b.click("#ps-save-bar-submit");
  await b.until("/Project settings saved/.test(document.querySelector('#toast')?.textContent ?? '')", "the instructions to be saved", 10000);
  const saved = (await get("/api/state")).projects.find((p) => p.id === pid);
  ok(saved.instructions === "Keep pages fast on phones.", "the project's settings save its instructions", JSON.stringify(saved.instructions));
  await b.until("document.querySelectorAll('#ps-instructions').length === 1", "one Instructions section after the save", 5000).catch(() => {});
  ok(await b.evaluate("document.querySelectorAll('#ps-instructions').length") === 1, "after the save the section shows once");
  await w.shot("project-instructions.png");
  await turn(t, "cat /opt/ref/team-notes/plan.txt");
  ok(says(await view(t)).some((x) => /the plan in the notes/.test(x)), "a task of the project reads it from its next turn");
} catch (e) { await w.done(e); }
await w.done();
