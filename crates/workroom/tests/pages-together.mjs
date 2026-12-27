// seconds: 25
// A task that changes several projects, as a person sees it: chosen in the project's settings, picked for the task, its
// changes by project, one check, and one Finish. With no project chosen, nothing on the page speaks of it.
//   node pages-together.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { FITS, git, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-together");
const { b, ok, get, post } = w;
const app = w.project.id;
const task = (id) => get(`/api/tasks/${id}`);
const said = (css) => b.text(css);
const openTask = async (id) => { await b.goto(`${w.url}#task-${id}`); await b.wait("#details", 20000); };

try {
  const repo = `${w.base}/login`; fs.mkdirSync(`${repo}/src`, { recursive: true });
  fs.writeFileSync(`${repo}/src/session.txt`, "stays signed in for a day\n");
  git(repo, "init", "-q", "-b", "main"); git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "first");
  const papers = `${w.base}/papers`; fs.mkdirSync(papers); fs.writeFileSync(`${papers}/help.md`, "# Help\n\nSign in once a day.\n");
  const login = (await post("/api/projects", { path: repo, name: "Login" })).id;
  const docs = (await post("/api/projects", { path: papers, name: "Help pages", keep_history: true })).id;
  await post(`/api/projects/${login}/check-command`, { command: "grep -q week src/session.txt" });

  // Before anything is chosen the form has no word of it.
  await b.goto(`${w.url}#tasks`);
  await b.wait(`#project-table tr[data-project="${app}"]`, 20000);
  await b.click("#task-new"); await b.wait("#task-prompt", 10000);
  ok(!(await b.evaluate("!!document.querySelector('#task-also')")), "with no project chosen for it, New task does not speak of others");
  await b.click("#task-cancel");

  await b.click(`#project-table tr[data-project="${app}"] .project-settings-open`);
  await b.wait("#ps-together", 10000);
  await b.click(`#ps-together-${login}`); await b.click(`#ps-together-${docs}`);
  await b.evaluate("document.querySelector('#ps-together').scrollIntoView({ block: 'center' })"); await b.settle();
  await w.shot("together-settings.png");
  await b.click("#ps-together-save");
  await waitFor(async () => (await get("/api/state")).projects.find((p) => p.id === app).together.length === 2, "the choice to be saved", 10000);
  ok(true, "the person chooses which other projects a task here may change");
  await b.click("#ps-close");

  // Picked for one task.
  await b.click("#task-new"); await b.wait("#task-also", 10000);
  ok(/no other/.test(await said("#task-also")), "none is picked for them", await said("#task-also"));
  await b.type("#task-prompt", "writenow login.txt asks once a week\nwritenow ../more/login/src/session.txt stays signed in for a week\nwritenow ../more/help-pages/help.md Sign in once a week.");
  await b.type("#task-title", "Stay signed in for a week");
  await b.tap("#task-also"); await b.wait(`[data-project="${login}"][role=menuitemcheckbox]`, 10000);
  await b.click(`[data-project="${login}"][role=menuitemcheckbox]`); await b.click(`[data-project="${docs}"][role=menuitemcheckbox]`); await b.settle();
  await w.shot("together-new-menu.png");
  await b.key("Escape"); await b.settle();
  ok(/Login, Help pages/.test(await said("#task-also")), "the form names those that were picked", await said("#task-also"));
  await w.shot("together-new.png");
  await b.viewport(390, 800); await b.settle(); await w.shot("together-new-phone.png");
  ok(await b.evaluate(FITS), "a phone's width holds the form");
  await b.viewport(1280, 860); await b.settle();
  await w.pick("#task-mode", "Allow in the sandbox");
  await b.click("#task-start");
  const id = await waitFor(async () => (await get("/api/state")).tasks[0]?.id, "the task to be made", 10000);
  await waitFor(async () => { const v = await task(id); return v.task.state === "idle" && v.check && v.check.state !== "running"; }, "its turn and its check", 40000);

  await openTask(id);
  await b.until("document.querySelector('#d-files')?.innerText.includes('Help pages')", "the files", 10000);
  ok((await said("#d-also")).trim() === "Login, Help pages", "the Details say which projects it changes too", await said("#d-also"));
  await b.until("/passed/.test(document.querySelector('#d-status')?.innerText ?? '')", "the check in the details", 10000).catch(() => {});
  ok(/passed/.test(await said("#d-status")), "and that the check passed, though the task's own project has none", await said("#d-status"));
  ok(/Login: src\/session\.txt/.test(await said("#d-files")), "a file there is named with its project", await said("#d-files"));
  await w.shot("together-task.png");

  await b.click('[data-tab="changes"]'); await b.wait("#rv-files [data-file]", 10000);
  const heads = await b.evaluate("[...document.querySelectorAll('#rv-files .rv-of')].map((x) => x.innerText.trim())");
  ok(JSON.stringify(heads.slice(1)) === '["Login","Help pages"]' && heads.length === 3, "the changes stand by project", JSON.stringify(heads));
  ok((await said("#rv-n")).trim() === "3" && /^3 files changed: 1 in .+, 1 in Login, 1 in Help pages$/.test((await said("#diff-head")).trim()), "all of them are counted", await said("#diff-head"));
  await w.shot("together-changes.png");
  await b.click(`#rv-files [data-file="${docs}:help.md"]`); await b.until("/once a week/.test(document.querySelector('.rv-diff')?.innerText ?? '')", "the page's preview", 10000).catch(() => {});
  ok(/once a week/.test(await said(".rv-diff")) && (await said("#rv-file")).trim() === "Help pages: help.md", "a page of another project shows as it looks", await said(".rv-diff"));
  await b.viewport(390, 800); await b.settle();
  if (!(await b.evaluate("!!document.querySelector('#rv-files')?.offsetParent"))) await b.click("#t-panel");
  await b.evaluate("document.querySelector('.rv-files').scrollIntoView({ block: 'center' })"); await b.settle(); await w.shot("together-changes-phone.png");
  ok(await b.evaluate(FITS), "a phone's width holds the changes");
  await b.viewport(1280, 860); await b.settle();

  // Newer work in one of them: nothing goes in, and the page says where.
  fs.writeFileSync(`${repo}/src/session.txt`, "stays signed in for an hour\n"); git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "by hand");
  await b.click("#fin-merge"); await b.wait('[data-confirm="task-finish"], [role=alertdialog]', 10000); await b.settle();
  const ask = await said("[role=alertdialog]");
  ok(/3 projects/.test(ask) && /nothing goes in anywhere/.test(ask), "Finish says where it all goes, before it does", ask);
  await w.shot("together-finish.png");
  const yes = "[...document.querySelectorAll('[role=alertdialog] button')].at(-1).click()";
  await b.evaluate(yes);
  await b.until("/the project Login/.test(document.querySelector('[role=alertdialog]')?.innerText ?? '')", "what did not fit", 10000).catch(() => {});
  const clash = await said("[role=alertdialog]");
  ok(/session\.txt/.test(clash) && /the project Login/.test(clash) && /added to any of its projects/.test(clash), "where one has newer work on the same file it is said, with its project", clash);
  await w.shot("together-clash.png");
  ok(!fs.existsSync(`${w.base}/repo/login.txt`) && !/week/.test(fs.readFileSync(`${papers}/help.md`, "utf8")), "and nothing is in any of them");

  // Its work is in another project alone: that is said before, and it is not told as nothing afterwards.
  const only = (await post("/api/tasks", { project_id: app, title: "Only there", mode: "accept-edits", also: [login], prompt: "writenow ../more/login/src/session.txt a week, again" })).id;
  await post(`/api/tasks/${only}/start`);
  await waitFor(async () => { const v = await task(only); return v.task.state === "idle" && v.check && v.check.state !== "running"; }, "its turn and its check", 40000);
  // The check of that other project fails: the question leads to "Run the check", which is there though the task's own
  // project has none.
  const checks = async (command, state) => {
    await post(`/api/projects/${login}/check-command`, { command, fix_rounds: 0 });
    const last = (await task(only)).check.id;
    await openTask(only); await b.until("document.querySelector('#act-check')?.hidden === false", "Run the check to be offered", 10000);
    await b.click("#act-check");
    await waitFor(async () => { const c = (await task(only)).check; return c.id > last && c.state === state; }, `the check to have ${state}`, 40000);
  };
  await checks("exit 1", "failed");
  await b.click("#act-merge"); await b.wait("[role=alertdialog]", 10000); await b.settle();
  const failed = await said("[role=alertdialog]");
  ok(/The check of this task's work failed on this version\. It can run again first: press “Run the check”/.test(failed), "where another project's check failed, Finish says that it can run again", failed);
  await w.answer("Not yet"); await b.gone("[role=alertdialog]", 10000);
  await checks("grep -q week src/session.txt", "passed");
  await openTask(only); await b.click('[data-tab="changes"]'); await b.wait("#fin-merge", 10000); await b.settle();
  await b.click("#fin-merge"); await b.wait("[role=alertdialog]", 10000); await b.settle();
  const alone = await said("[role=alertdialog]");
  ok(/work to Login\?/.test(alone) && /commit without files/.test(alone), "work in another project alone: Finish names that one, and what its own gets", alone);
  await b.evaluate(yes);
  await b.until("/Added to its projects/.test(document.body.innerText)", "what the page says of it", 10000).catch(() => {});
  ok(/Added to its projects/.test(await said("body")) && !/nothing new/.test(await said("body")), "and it is told as added");
  await waitFor(async () => (await task(only)).task.state === "merged", "it to be in", 10000);
  // The page hears of it a moment after the server says so.
  const inBox = () => b.evaluate("document.querySelector('#main #composer [contenteditable]')?.getAttribute('aria-placeholder') ?? ''");
  await b.until("!!document.querySelector('#main #composer [aria-placeholder*=\"Its work is in its projects\"]')", "the box of the finished task", 10000).catch(() => {});
  ok(/Its work is in its projects/.test(await inBox()), "finished, its box says where its work is", await inBox());

  // Its details say the same of it as the box.
  await b.wait("#d-standing", 10000); await b.until("/Its work is in/.test(document.querySelector('#d-standing').textContent)", "its details to say that it is in", 10000);
  ok(/^Its work is in its projects$/.test(await said("#d-standing")), "and so do its details", await said("#d-standing"));

  // Nothing changed anywhere: it is closed, and that is what the page asks.
  const none = (await post("/api/tasks", { project_id: app, title: "Only asked", mode: "accept-edits", also: [login], prompt: "hello" })).id;
  await post(`/api/tasks/${none}/start`); await waitFor(async () => (await task(none)).task.state === "idle", "its turn", 40000);
  await openTask(none); await b.wait("#details", 10000);
  await b.until("/Close/.test(document.body.innerText)", "the page to offer it", 10000).catch(() => {});
  ok((await task(none)).task.move.why === "answer" && /Close/.test(await said("body")), "one that changed nothing in any project is offered to be closed", JSON.stringify((await task(none)).task.move));
} catch (e) { await w.done(e); }
await w.done();
