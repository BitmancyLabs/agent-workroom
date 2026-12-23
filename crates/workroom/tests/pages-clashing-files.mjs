// seconds: 25
// The line on a project's page for a file its finished tasks keep clashing in: what it says, New task filled in and not
// started, a draft that is kept beside it, another project's page, "Don't tell me again", and a phone's width.
//   node pages-clashing-files.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { FITS, git, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-clashing-files");
const { b, ok, get, post } = w;
const pid = w.project.id, repo = w.project.path;
fs.writeFileSync(`${repo}/prices.txt`, "start\n"); git(repo, "add", "-A"); git(repo, "commit", "-qm", "prices");
const tasks = async () => (await get("/api/state")).tasks;

/** A finished task that had to be combined with newer work in prices.txt. */
async function clashed(n) {
  const { id } = await post("/api/tasks", { project_id: pid, title: `Entry ${n}`, prompt: `writenow prices.txt task ${n}\nonclash prices.txt both ${n}`, mode: "accept-edits" });
  const rests = (turns) => waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length === turns; }, `entry ${n} to rest`);
  await post(`/api/tasks/${id}/start`); await rests(1);
  fs.writeFileSync(`${repo}/prices.txt`, `project ${n}\n`);
  git(repo, "commit", "-qam", `newer ${n}`);
  await post(`/api/tasks/${id}/update`); await rests(2);
  await post(`/api/tasks/${id}/merge`, { head: (await get(`/api/tasks/${id}/diff`)).head });
}

try {
  await clashed(1); await clashed(2);
  await b.goto(`${w.url}#project/${pid}`);
  await b.wait("#pp-threads .pp-task", 20000); await b.settle();
  ok(!(await b.evaluate("!!document.querySelector('#pp-clash')")), "after two clashes the page says nothing");

  // The page is open while the third one is finished.
  await clashed(3);
  await b.wait("#pp-clash", 10000);
  const line = (await b.text("#pp-clash p")).trim();
  ok(line === "prices.txt was changed in two places at once in each of the last 3 finished tasks. That held finished work up.", "after three the open page names the file, in one line", line);
  ok(!(await b.evaluate("!!document.querySelector('#pp-waiting')")), "it is not among what waits for you");
  await w.shot("clashing-file.png");
  await b.viewport(390, 800); await b.settle();
  await b.evaluate("document.querySelector('#pp-clash').scrollIntoView({ block: 'center' })"); await b.settle();
  await w.shot("clashing-file-phone.png");
  ok(await b.evaluate(FITS) && await b.evaluate("[...document.querySelectorAll('#pp-clash button')].every((x) => { const r = x.getBoundingClientRect(); return r.left >= 0 && r.right <= innerWidth && x.scrollWidth <= x.clientWidth + 1; })"), "a phone's width holds it, with both buttons whole");

  // The task is offered in the form: nothing is made or started before the person creates it.
  const before = (await tasks()).length;
  await b.click("#pp-clash-task");
  await b.wait("#task-dialog:not([hidden]) #task-prompt", 10000); await b.settle();
  const form = JSON.parse(await b.evaluate("JSON.stringify({ head: document.querySelector('#task-dialog-title').textContent, title: document.querySelector('#task-title').value, prompt: document.querySelector('#task-prompt').value })"));
  ok(form.head === "New task" && form.title === "Keep tasks from clashing in prices.txt" && form.prompt.startsWith("The file “prices.txt” was changed in two places at once in 3 of"), "Make a task for it opens New task, filled in", JSON.stringify(form));
  ok(await b.evaluate(FITS), "the filled form fits a phone too");
  await w.shot("clashing-file-form-phone.png");
  ok((await tasks()).length === before, "and makes nothing by itself");
  await b.viewport(1280, 860); await b.settle();
  await b.click("#task-create");
  await waitFor(async () => (await tasks()).length === before + 1, "the task to be made", 10000);
  const made = (await tasks()).find((t) => t.title === "Keep tasks from clashing in prices.txt");
  ok(made?.state === "new" && made.project_id === pid, "created as it was offered, it is there and not started", JSON.stringify(made)?.slice(0, 300));

  // What the person had written comes back when the offer is not taken, and no other project's form holds it.
  const words = () => b.evaluate("document.querySelector('#task-title').value + '|' + document.querySelector('#task-prompt').value.slice(0, 40)");
  const opened = async (button) => { await b.click(button); await b.wait("#task-dialog:not([hidden]) #task-prompt", 10000); await b.settle(); };
  const write = (box, text) => b.evaluate(`(() => { const t = document.querySelector('${box}'); Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set.call(t, ${JSON.stringify(text)}); t.dispatchEvent(new Event('input', { bubbles: true })); })()`);
  await b.goto(`${w.url}#project/${pid}`);
  await b.wait("#pp-clash-task", 20000);
  await opened("#pp-new");
  const empty = await words();
  await write("#task-prompt", "my own draft"); await b.settle();
  await b.click("#task-cancel"); await opened("#pp-clash-task");
  const offered = await words();
  await b.click("#task-cancel"); await opened("#pp-new");
  ok(empty === "|" && offered.startsWith("Keep tasks from clashing") && (await words()) === "|my own draft", "an offer that is not taken leaves the form, and a draft comes back", JSON.stringify([empty, offered, await words()]));
  await write("#task-prompt", ""); await b.settle(); await b.click("#task-cancel");
  await opened("#pp-clash-task"); await b.click("#task-cancel");
  const repo2 = `${w.base}/repo2`; fs.mkdirSync(repo2); git(repo2, "init", "-q", "-b", "main");
  fs.writeFileSync(`${repo2}/a.txt`, "a\n"); git(repo2, "add", "-A"); git(repo2, "commit", "-qm", "a");
  const other = (await post("/api/projects", { path: repo2 })).id;
  // The old line must not stand on the other project's page, not even for the time its own answer takes.
  await b.evaluate(`window.wrong = false; new MutationObserver(() => { const p = document.querySelector('#project-page'); if (p?.dataset.project === '${other}' && p.querySelector('#pp-clash')) window.wrong = true; }).observe(document.body, { childList: true, subtree: true, attributes: true }); location.hash = 'project/${other}'`);
  await b.wait(`#project-page[data-project="${other}"]`, 10000); await b.settle();
  ok(!(await b.evaluate("window.wrong || !!document.querySelector('#pp-clash')")), "another project's page doesn't show it");
  await opened("#pp-new");
  ok((await words()) === "|", "nor does its New task hold the offer", await words());
  await b.click("#task-cancel");

  // The page follows what the person sets, without being loaded again.
  await b.evaluate(`location.hash = 'project/${pid}'`); await b.wait("#pp-clash", 10000);
  await post(`/api/projects/${pid}/made-files`, { files: "prices.txt", command: "true" });
  await b.until("!document.querySelector('#pp-clash')", "the line to be gone", 10000).catch(() => {});
  ok(!(await b.evaluate("!!document.querySelector('#pp-clash')")), "a file set as written by a command is gone from the open page");
  await post(`/api/projects/${pid}/made-files`, { files: "", command: "" });

  await b.wait("#pp-clash-quiet", 10000);
  await b.click("#pp-clash-quiet");
  await b.until("!document.querySelector('#pp-clash')", "the line to be gone", 10000).catch(() => {});
  ok(!(await b.evaluate("!!document.querySelector('#pp-clash')")) && (await get(`/api/projects/${pid}/clashes`)).clash === null, "Don't tell me again takes the line away");
  await b.goto(`${w.url}#overview`); await b.goto(`${w.url}#project/${pid}`);
  await b.wait("#pp-threads .pp-task", 20000); await b.settle();
  ok(!(await b.evaluate("!!document.querySelector('#pp-clash')")), "and it does not come back");
} catch (e) { await w.done(e); }
await w.done();
