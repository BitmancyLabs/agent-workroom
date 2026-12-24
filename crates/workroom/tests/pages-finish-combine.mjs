// seconds: 30
// fits: crates/workroom/web-app/src/task/FinishLine.tsx crates/workroom/src/engine/finish_combine.rs
// Finished work that clashes in the line of finished work, as a person sees it: the task says that its agent combines
// it; then it is among what needs them, to look at and to finish; and a project's settings say whether it is shown first.
//   node pages-finish-combine.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-finish-combine");
const { b, ok, get, post } = w;
const pid = w.project.id;
const LINE = "[data-place-in-line]";
const view = async (id) => (await get(`/api/tasks/${id}`)).task;
const openTask = async (id) => { await b.goto(`${w.url}#task-${id}`); await b.wait(`#t-key[data-id="${id}"]`, 20000); await b.settle(); };
const lineSays = (words) => b.until(`document.querySelector('${LINE}')?.innerText.includes(${JSON.stringify(words)})`, `the line to say ${words}`, 20000);
const make = async (title, prompt) => {
  const id = (await post("/api/tasks", { project_id: pid, title, prompt })).id;
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length; }, `${title} to be done`);
  return id;
};
const finish = async (id) => post(`/api/tasks/${id}/merge`, { head: (await get(`/api/tasks/${id}/diff`)).head });

try {
  const letter = await make("Write the letter", "writenow a.txt letter");
  const reply = await make("Write the reply", "onclash a.txt letter and reply\noncombine bash touch asked.txt\nwritenow a.txt reply");

  // The letter's check runs while both are finished, so they stand in line.
  await post(`/api/projects/${pid}/check-command`, { command: "sleep 3", fix_rounds: 0 });
  await post(`/api/tasks/${letter}/check`);
  await waitFor(async () => (await get(`/api/tasks/${letter}`)).check?.state === "running", "the check to run");
  await finish(letter);
  await post(`/api/projects/${pid}/pause`, {});
  await waitFor(async () => (await get(`/api/tasks/${letter}`)).check?.state === "passed", "the check to pass");
  await finish(reply);
  await post(`/api/projects/${pid}/pause`, { paused: false });

  await openTask(reply);
  await lineSays("its agent combines it with newer work in main");
  ok(/You see the result before it goes in/.test(await b.text(LINE)) && await b.evaluate("document.querySelector('#act-merge').hidden") && await b.evaluate(`!!document.querySelector('${LINE} [data-line=out]')`),
    "while its agent combines it, the task says so and what comes after, and offers no Finish", await b.text(LINE));
  await b.wait("#asks .perm-allow", 20000);
  const asked = await b.text("#asks .note");
  ok(/You pressed Finish already: this work goes into your project as the project's settings say/.test(asked) && !/when you finish/.test(asked),
    "what it asks to run then does not promise a Finish still to come", asked);
  await w.shot("finish-combine-at-it.png");
  await b.click("#asks .perm-allow");
  await lineSays("Combined with newer work in main: look at it, then finish it");
  await b.until("!document.querySelector('#act-merge').hidden", "Finish to be offered");
  ok(/combined: look at it/.test(await b.text("#t-state")) && /look at it, then finish it/.test(await b.text("#d-standing")) && (await b.text(`${LINE} [data-line=finish]`)) === "Finish it",
    "then it is the person's: to look at, and to finish", `${await b.text("#t-state")} | ${await b.text("#d-standing")} | ${await b.text(LINE)}`);
  await w.shot("finish-combine-shown.png");
  await b.viewport(390, 844);
  await openTask(reply);
  await lineSays("Combined with newer work in main");
  ok(await b.evaluate(FITS), "on a phone it fits");
  await w.shot("finish-combine-phone.png");
  await b.viewport();

  await b.goto(w.url);
  await w.open("overview");
  await b.wait(`[data-task="${reply}"][data-finish-line=left]`, 20000);
  const card = await b.text(`[data-task="${reply}"][data-finish-line=left]`);
  ok(/Combined, ready for you/.test(card) && !/Did not go in/.test(card), "what needs you has it, as work that is ready", card);

  await b.goto(`${w.url}#project/${pid}`);
  await b.wait(`.pp-task[data-task="${reply}"][data-group=you]`, 20000);
  ok(/Combined with newer work in main: look at it, then finish it/.test(await b.text(`.pp-task[data-task="${reply}"]`)), "the project's page has it among what waits on the person, with the reason",
    await b.text(`.pp-task[data-task="${reply}"]`));

  await openTask(reply);
  await b.wait(`${LINE} [data-line=finish]`, 20000);
  await b.click(`${LINE} [data-line=finish]`);
  await b.wait("[data-slot=alert-dialog-content]", 10000);
  await w.answer("Add to main");
  await waitFor(async () => (await view(reply)).state === "merged", "it to be in", 20000);
  ok(fs.readFileSync(`${w.repo}/a.txt`, "utf8").trim() === "letter and reply", "one press more, and both are in");

  // The project's setting.
  await w.open("tasks");
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-combine-goes", 10000);
  const choices = await b.evaluate("[...document.querySelectorAll('#ps-combine-goes option')].map((o) => o.innerText)");
  ok(JSON.stringify(choices) === '["Show me first","Let it go in"]' && (await b.evaluate("document.querySelector('#ps-combine-goes').value")) === "" && await b.evaluate("document.querySelector('#ps-combine-save').disabled"),
    "every project has the choice, and shows combined work first", JSON.stringify(choices));
  await b.evaluate("document.querySelector('#ps-combine').scrollIntoView({ block: 'center' })");
  await b.type("#ps-combine-goes", "goes_in");
  await b.click("#ps-combine-save");
  await waitFor(async () => (await get("/api/state")).projects.find((p) => p.id === pid).after_combine === "goes_in", "the choice to be saved", 10000);
  ok(true, "it can be told to let combined work go in");
  await w.shot("finish-combine-setting.png");
  // A command after Finish: it runs only on work the person has seen.
  await post(`/api/projects/${pid}/after-finish`, { command: "true" });
  await b.until("document.querySelector('#ps-combine-goes')?.disabled", "the choice to be held", 15000);
  ok(/runs only on work you have seen/.test(await b.text("#ps-combine")) && (await b.evaluate("document.querySelector('#ps-combine-goes').value")) === "",
    "with a command after Finish combined work is shown first, and the card says why", await b.text("#ps-combine"));
  await w.done();
} catch (e) { await w.done(e); }
