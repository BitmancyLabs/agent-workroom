// seconds: 20
// fits: crates/workroom/web-app/src/task/FinishLine.tsx crates/workroom/web-app/src/views/settings/CommandCards.tsx
// The project's own commands after Finish, as a person sets them up and meets them: both in one card of the project's
// settings, named in Finish's confirm; a task that waits for the command of the one before it says so and can go on
// without it; one that failed offers to run again or to go on; and the one run for several is said in each task.
//   node pages-finish-commands.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-finish-commands");
const { b, ok, get, post } = w;
const pid = w.project.id;
const LINE = "[data-place-in-line]";
const project = async () => (await get("/api/state")).projects.find((p) => p.id === pid);
const view = async (id) => (await get(`/api/tasks/${id}`)).task;
const openTask = async (id) => { await b.goto(`${w.url}#task-${id}`); await b.wait(`#t-key[data-id="${id}"]`, 20000); await b.settle(); };
const lineSays = (words) => b.until(`document.querySelector('${LINE}')?.innerText.includes(${JSON.stringify(words)})`, `the line to say ${words}`, 15000);
const has = (sel) => b.evaluate(`!!document.querySelector(${JSON.stringify(sel)})`);
const make = async (title, file) => {
  const id = (await post("/api/tasks", { project_id: pid, title, prompt: `writenow ${file} x` })).id;
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length; }, `${title} to be done`);
  return id;
};
const finish = async (id) => post(`/api/tasks/${id}/merge`, { head: (await get(`/api/tasks/${id}/diff`)).head });
const go = `${w.repo}/../go-${pid}`, mended = `${w.repo}/../mended-${pid}`;
const each = `while [ ! -e '${go}' ]; do sleep 0.1; done; [ -e '${mended}' ] || exit 4`;

try {
  await w.open("tasks");
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-after-command", 10000);
  ok(await b.evaluate("document.querySelector('#ps-after-waits').checked && document.querySelector('#ps-after-group-waits').checked && document.querySelector('#ps-after-group-wait').value === '20' && document.querySelector('#ps-after-save').disabled"),
    "nothing is set at first; the next task waits, and the others are waited for 20 minutes", await b.text("#ps-after"));
  await b.type("#ps-after-command", each);
  await b.type("#ps-after-group", "echo sent all");
  await b.type("#ps-after-group-wait", "0");
  await b.click("#ps-after-save");
  await b.until("/whole number from 1/.test(document.querySelector('#ps-after [role=alert]')?.textContent ?? '')", "a time that makes no sense to be refused", 10000);
  ok((await project()).after_finish === "" && (await project()).after_group === "", "and nothing of it is kept then");
  await b.type("#ps-after-group-wait", "5");
  await w.shot("finish-commands-settings.png");
  await b.click("#ps-after-save");
  await waitFor(async () => { const p = await project(); return p.after_finish === each && p.after_group === "echo sent all" && p.after_group_wait === "5"; }, "both to be saved", 10000);
  ok(true, "both commands and the time are saved together");
  // Whether finished tasks wait for the one that runs for several is a choice of its own.
  await b.until("document.querySelector('#ps-after-save').disabled", "the card to show what is saved", 10000);
  await b.click("#ps-after-group-waits");
  await b.click("#ps-after-save");
  await waitFor(async () => (await project()).after_group_waits === "no", "that nothing waits for it to be saved", 10000);
  ok((await project()).after_finish_waits === "" && (await project()).after_group_wait === "5", "switched off by itself, the rest stays");
  await b.until("document.querySelector('#ps-after-save').disabled && !document.querySelector('#ps-after-group-waits').checked", "the card to show that", 10000);
  await b.click("#ps-after-group-waits");
  await b.click("#ps-after-save");
  await waitFor(async () => (await project()).after_group_waits === "", "it to be on again", 10000);
  await b.click("#ps-close");

  const letter = await make("Write the letter", "a.txt");
  const photos = await make("Sort the photos", "b.txt");
  const bills = await make("Pay the bills", "c.txt");
  await openTask(letter);
  await b.until("!document.querySelector('#act-merge').hidden", "Finish to be offered");
  await b.click("#act-merge");
  await b.wait("[data-slot=alert-dialog-content]", 10000);
  const asked = await b.text("[data-slot=alert-dialog-content]");
  ok(asked.includes(each) && /And once for all that is finished together, it runs there: echo sent all/.test(asked), "Finish names both commands before anything goes in", asked);
  await w.answer("Add to main");
  await b.until("document.querySelector('#t-state').textContent === 'in the project'", "the first to be in");

  // The next waits for it, and can go on without it.
  await finish(photos);
  await openTask(photos);
  await lineSays("waits for the step after Finish of “Write the letter”");
  ok(/It goes in when the project's step after Finish has ended/.test(await b.text(LINE)) && (await b.text(`${LINE} [data-line=go-on]`)) === "Go on without waiting" && !(await has(`${LINE} [data-line=run-again]`)),
    "the next one says what it waits for, and offers to go on without waiting", await b.text(LINE));
  await b.viewport(390, 844);
  await lineSays("waits for the step after Finish");
  ok(await b.evaluate(FITS), "it fits on a phone");
  await w.shot("finish-commands-phone.png");
  await b.viewport();

  // It ends badly: the line stands still, where the person looks for what needs them, with both ways on.
  fs.writeFileSync(go, "");
  await lineSays("Go on anyway");
  ok(/The line stands still: the project's step after Finish did not go well for “Write the letter”/.test(await b.text(LINE)) && await has(`${LINE} [data-line=run-again]`),
    "one that failed says so, and offers to run it again or to go on anyway", await b.text(LINE));
  await w.shot("finish-commands-failed.png");
  await w.open("overview");
  await b.wait(`[data-task="${photos}"][data-finish-line=waits]`, 20000);
  ok(/did not go well for “Write the letter”/.test(await b.text(`[data-task="${photos}"][data-finish-line=waits]`)), "what needs you has it too");
  await finish(bills);
  fs.writeFileSync(mended, "");
  await openTask(photos);
  await b.wait(`${LINE} [data-line=run-again]`, 10000);
  await b.click(`${LINE} [data-line=run-again]`);
  await waitFor(async () => (await view(bills)).state === "merged", "the others to go in", 30000);
  await b.until("/for all that was finished together ended well/.test(document.querySelector('#stream')?.textContent ?? '')", "the one run for all to be said", 20000);
  const runs = (await get("/api/record?limit=200")).entries.filter((e) => e.action === "project.after_group_end");
  ok(runs.length === 1 && JSON.stringify(runs[0].detail.tasks) === JSON.stringify([letter, photos, bills]), "run again well, the line goes on, and one run is for all three", JSON.stringify(runs));
  await w.shot("finish-commands-all.png");
  await w.done();
} catch (e) { await w.done(e); }
