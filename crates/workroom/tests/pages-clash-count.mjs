// seconds: 25
// fits: crates/workroom/web-app/src/task/ClashCount.tsx crates/workroom/web-app/src/task/FinishBar.tsx
// How many of a task's files clash with the newest version of its project, as a person sees it before pressing Update:
// nothing while there is nothing newer, the count and the names in the Details and above Finish on a page that is open,
// at a phone's width too, and nothing once the task is finished. The same for a plain folder, with no word of git.
//   node pages-clash-count.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { FITS, git, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-clash-count");
const { b, ok, get, post } = w;
const pid = w.project.id, repo = w.project.path;
const put = (dir, name, text) => fs.writeFileSync(`${dir}/${name}`, text);
const names = ["agenda.txt", "budget.txt", "guests.txt", "menu.txt", "prices.txt", "a-file-with-a-long-name-for-the-spring-campaign-in-three-countries.txt"];
for (const name of names) put(repo, name, "start\n");
git(repo, "add", "-A"); git(repo, "commit", "-qm", "files");

/** A task whose agent has written these files. */
async function changed(project, title, files) {
  const { id } = await post("/api/tasks", { project_id: project, title, prompt: files.map((f) => `writenow ${f} ${title}`).join("\n"), mode: "accept-edits" });
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length > 0; }, `${title} to be done`);
  return id;
}
const row = () => b.evaluate("document.querySelector('#d-clash-count')?.textContent ?? null");
const words = () => b.evaluate("document.querySelector('#d-clashes')?.textContent ?? null");
/** The page is told of what happens in its project by the live stream; a change with no word comes with the next look. */
const lookAgain = () => b.evaluate("window.dispatchEvent(new Event('visibilitychange'))");

try {
  const party = await changed(pid, "Summer party", names);
  await b.goto(`${w.url}#task-${party}`);
  await b.wait("#d-files .f", 20000); await b.settle();
  ok(await row() === null && await words() === null, "with nothing newer in the project nothing is said", await row());

  // Another task is finished while the page is open.
  const list = await changed(pid, "Price list", ["prices.txt"]);
  await post(`/api/tasks/${list}/merge`, { head: (await get(`/api/tasks/${list}/diff`)).head });
  await b.until("document.querySelector('#d-clash-count')?.textContent === '1 file'", "the open page to count it", 15000).catch(() => {});
  ok(await row() === "1 file" && await words() === "1 file clashes with the newest main: prices.txt. Both sides changed it, so it has to be combined, or one version chosen, before this work goes in.",
    "once another task's work is in, the open page says which file clashes", `${await row()} | ${await words()}`);

  for (const name of names) put(repo, name, "newer\n");
  git(repo, "commit", "-qam", "newer");
  await b.goto(`${w.url}#tasks`); await b.wait("#project-table", 10000);
  await b.goto(`${w.url}#task-${party}`);
  await b.until("document.querySelector('#d-clash-count')?.textContent === '6 files'", "all to be counted", 15000).catch(() => {});
  const all = await words();
  ok(await row() === "6 files" && all?.startsWith("6 files clash with the newest main: a-file-with-") && all.includes("menu.txt and 1 more. Both sides changed them, so they have to be combined"), "the first are named and the rest counted", all);
  await w.shot("clash-count.png");
  ok(!(await b.evaluate("!!document.querySelector('#d-clashes button, #d-clashes a')")) && (await get(`/api/tasks/${party}`)).turns.length === 1, "there is nothing to press at it, and nothing started");
  await b.click('#tabs [data-tab="changes"]');
  await b.wait("#fin-clashes", 10000); await b.settle();
  ok(await b.text("#fin-clashes") === all, "Review & finish says the same above its buttons", await b.text("#fin-clashes"));
  await w.shot("clash-count-review.png");
  await b.viewport(390, 800); await b.settle();
  await b.click("#t-panel"); await b.settle();
  await b.evaluate("document.querySelector('#fin-clashes').scrollIntoView({ block: 'center' })"); await b.settle();
  await w.shot("clash-count-review-phone.png");
  const seen = (id) => b.evaluate(`(() => { const r = document.querySelector('${id}').getBoundingClientRect(); return r.width > 0 && r.left >= 0 && r.right <= innerWidth && r.top >= 0 && r.bottom <= innerHeight; })()`);
  ok(await b.evaluate(FITS) && await seen("#fin-clashes"), "a phone's width holds it");
  await b.click('#tabs [data-tab="session"]');
  await b.wait("#d-clashes", 10000);
  await b.evaluate("document.querySelector('#d-clashes').scrollIntoView({ block: 'center' })"); await b.settle();
  await w.shot("clash-count-phone.png");
  ok(await b.evaluate(FITS) && await seen("#d-clashes"), "and so it does in the Details");
  await b.viewport(1280, 860); await b.settle();

  // A plain folder: the person changes a file in it, and no word of git is said.
  const folder = `${repo}-family`;
  fs.mkdirSync(folder); put(folder, "menu.txt", "soup\n"); put(folder, "forms.txt", "trip\n");
  const family = await post("/api/projects", { path: folder, keep_history: true });
  const week = await changed(family.id, "Week menu", ["menu.txt"]);
  await b.goto(`${w.url}#task-${week}`);
  await b.wait("#d-files .f", 20000); await b.settle();
  const before = await row();
  put(folder, "menu.txt", "rice\n");
  await lookAgain();
  await b.until("document.querySelector('#d-clash-count')?.textContent === '1 file'", "the person's change to be seen", 15000).catch(() => {});
  const said = await words();
  ok(before === null && said === "1 file clashes with your folder's newest files: menu.txt. Both sides changed it, so it has to be combined, or one version chosen, before this work goes in.", "in a plain folder what the person changed is seen, in their words", `${before} | ${said}`);
  await w.shot("clash-count-folder.png");
  put(folder, "menu.txt", "soup\n");
  await lookAgain();
  await b.until("!document.querySelector('#d-clash-count')", "the word to be gone", 15000).catch(() => {});
  ok(await row() === null && await words() === null, "and it goes once they change it back", await row());
} catch (e) { await w.done(e); }
await w.done();
