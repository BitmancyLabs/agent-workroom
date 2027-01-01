// seconds: 35
// fits: crates/workroom/web-app/src/task/FinishLine.tsx crates/workroom/src/engine/finish_line.rs
// Finished work that waits its turn, as a person sees and works it: Finish with others ahead says the task's place, on
// the task, on the project's page, on its card and on a phone; one is let go first, one is taken out; the line goes on
// by itself with the page closed; and the one that did not go in says why, where the person looks for what needs them.
//   node pages-finish-line.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { execFileSync } from "node:child_process";
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-finish-line");
const { b, ok, get, post } = w;
const pid = w.project.id;
const LINE = "[data-place-in-line]";
const view = async (id) => (await get(`/api/tasks/${id}`)).task;
const openTask = async (id) => { await b.goto(`${w.url}#task-${id}`); await b.wait(`#t-key[data-id="${id}"]`, 20000); await b.settle(); };
const lineSays = (words) => b.until(`document.querySelector('${LINE}')?.innerText.includes(${JSON.stringify(words)})`, `the line to say ${words}`, 15000);
const has = (sel) => b.evaluate(`!!document.querySelector(${JSON.stringify(sel)})`);
const make = async (title, file, text) => {
  const id = (await post("/api/tasks", { project_id: pid, title, prompt: `writenow ${file} ${text}` })).id;
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length; }, `${title} to be done`);
  return id;
};
// Finish, pressed on the task's page and answered in its confirm.
const press = async (id) => {
  await openTask(id);
  await b.until("!document.querySelector('#act-merge').hidden", "Finish to be offered");
  await b.click("#act-merge");
  await b.wait("[data-slot=alert-dialog-content]", 10000);
  await w.answer("Add to main");
};

try {
  const letter = await make("Write the letter", "a.txt", "letter");
  const reply = await make("Write the reply", "a.txt", "reply");
  const photos = await make("Sort the photos", "c.txt", "photos");
  const bills = await make("Pay the bills", "d.txt", "bills");

  // Its check runs: Finish waits for it, and says so.
  await post(`/api/projects/${pid}/check-command`, { command: w.GATE, fix_rounds: 0 });
  await post(`/api/tasks/${letter}/check`);
  await waitFor(async () => (await get(`/api/tasks/${letter}`)).check?.state === "running", "the check to run");
  await press(letter);
  await lineSays("In line to finish: waits for its check");
  ok(await b.evaluate("document.querySelector('#act-merge').hidden") && !(await has(`${LINE} [data-line=first]`)) && (await view(letter)).state === "idle",
    "a task finished while its check runs says what it waits for, and offers Finish no more", await b.text(LINE));

  // Paused, so nothing moves: the others stand behind it.
  await post(`/api/projects/${pid}/pause`, {});
  await w.openGate(letter);
  await waitFor(async () => (await get(`/api/tasks/${letter}`)).check?.state === "passed", "the check to pass");
  await post(`/api/projects/${pid}/check-command`, { command: "echo checked", fix_rounds: 0 }); // the next ones stand at no gate
  await press(reply);
  await lineSays("In line to finish: 1 ahead of it");
  ok(/The line stands still while the project is paused/.test(await b.text(LINE)) && /1 ahead of it/.test(await b.text("#t-state")),
    "the next one says its place, and why the line stands still", `${await b.text(LINE)} | ${await b.text("#t-state")}`);
  await press(photos);
  await lineSays("2 ahead of it");
  await press(bills);
  await lineSays("3 ahead of it");
  await w.shot("finish-line-task.png");

  // Let it go first, and take it out.
  await b.click(`${LINE} [data-line=first]`);
  await lineSays("In line to finish: it is next");
  ok(!(await has(`${LINE} [data-line=first]`)) && (await view(letter)).finish_line.ahead === 1, "one is let go first, and is offered that no more");
  await b.click(`${LINE} [data-line=out]`);
  await b.gone(LINE, 10000);
  await b.until("!document.querySelector('#act-merge').hidden", "Finish to be offered again");
  ok((await view(bills)).finish_line === null && /you took it out/.test(await b.text("#stream")), "one is taken out, and can be finished again");

  // The project's page and the board say each one's place.
  await b.goto(`${w.url}#project/${pid}`);
  await b.until(`document.querySelectorAll('.pp-task[data-group=finishing]').length === 3`, "the project's page to list the three", 20000);
  ok(/In line to finish: 2 ahead of it/.test(await b.text(`.pp-task[data-task="${photos}"]`)), "the project's page has them in a group of their own, each with its place",
    await b.text(`.pp-task[data-task="${photos}"]`));
  const listed = await b.evaluate("[...document.querySelectorAll('.pp-task[data-group=finishing]')].map((x) => Number(x.dataset.task))");
  ok(JSON.stringify(listed) === JSON.stringify([letter, reply, photos]), "the group lists them in the order they go in", JSON.stringify({ listed, want: [letter, reply, photos] }));
  await w.shot("finish-line-project.png");
  await w.open("board");
  await b.wait(`[data-card="${photos}"] [data-finish-line]`, 20000);
  ok(/In line to finish: 2 ahead of it/.test(await b.text(`[data-card="${photos}"] [data-finish-line]`)), "its card on the board says its place");

  // A phone.
  await b.viewport(390, 844);
  await openTask(photos);
  await lineSays("2 ahead of it");
  const tall = await b.evaluate(`[...document.querySelectorAll('${LINE} button')].map((x) => x.getBoundingClientRect()).every((r) => r.width > 0 && r.left >= 0 && r.right <= innerWidth)`);
  ok(tall && (await b.evaluate(FITS)), "on a phone the line and its buttons fit");
  await w.shot("finish-line-phone.png");
  await b.viewport();

  // The page is closed; the pause ends; what fits goes in by itself, and the one that clashes is passed.
  await b.send("Page.navigate", { url: "about:blank" });
  await b.until("location.href === 'about:blank'", "the page to be closed");
  await post(`/api/projects/${pid}/pause`, { paused: false });
  await waitFor(async () => (await view(photos)).state === "merged", "the last to be in", 30000);
  // Its agent is asked to combine it first (pages-finish-combine.mjs); this one does not.
  await waitFor(async () => (await view(reply)).finish_line?.state === "left", "the one that clashes to leave", 30000);
  ok((await view(letter)).state === "merged" && (await view(reply)).state === "idle" && fs.readFileSync(`${w.repo}/a.txt`, "utf8").trim() === "letter",
    "with the page closed the line goes on, and passes the one that clashes");
  await b.goto(w.url);
  await w.open("overview");
  await b.wait(`[data-task="${reply}"][data-finish-line=left]`, 20000);
  const card = await b.text(`[data-task="${reply}"][data-finish-line=left]`);
  ok(/Did not go in/.test(card) && /Left the line: newer work in main changed the same file: a\.txt/.test(card), "what needs you has it, with the reason", card);
  await w.shot("finish-line-needs.png");

  await openTask(reply);
  await lineSays("Left the line: newer work in main changed the same file: a.txt");
  ok(/left the line/.test(await b.text("#t-state")) && await has(`${LINE} [data-line=combine]`), "the task says why, and offers to let the agent combine them", await b.text(LINE));
  await w.shot("finish-line-left.png");
  const main = await b.evaluate("[...document.querySelectorAll('.details-actions button.primary')].filter((x) => x.offsetParent).map((x) => x.innerText)");
  ok(/Left the line/.test(await b.text("#d-standing")) && JSON.stringify(main) === '["Let the agent combine them"]' && !(await b.evaluate("document.querySelector('#act-merge').hidden")),
    "beside the conversation it says that it left the line, and combining is the main button, with Finish still there", `${await b.text("#d-standing")} ${JSON.stringify(main)}`);
  await b.click("#act-combine");
  await b.gone(LINE, 15000);
  await waitFor(async () => (await get(`/api/tasks/${reply}`)).turns.length === 3, "the agent to combine them", 20000);
  ok(true, "one press has the agent combine them");

  // A finish whose commit cannot be checked: missing tip lets the person take it out; unreadable folder hides that button.
  const unread = await make("Lost folder", "e.txt", "lost");
  const tip = "0".repeat(40);
  await w.restart((home) => {
    const py = "import sqlite3,sys; c=sqlite3.connect(sys.argv[1]); " +
      "c.execute(\"INSERT INTO finish_line (task_id, project_id, pos, since, run, state, seen, tip, unread) VALUES (?, ?, 99, 1, 99, 'going', 's', ?, 0)\", (int(sys.argv[2]), int(sys.argv[3]), sys.argv[4])); " +
      "c.commit()";
    execFileSync("python3", ["-c", py, `${home}/workroom.db`, String(unread), String(pid), tip]);
  });
  await openTask(unread);
  await lineSays("take this task out of the line");
  ok(await has(`${LINE} [data-line=out]`) && !(await view(unread)).finish_line?.stays,
    "when the commit is missing from a readable folder, taking it out is offered", await b.text(LINE));
  const away = `${w.base}/repo-away`;
  fs.renameSync(w.repo, away);
  try {
    await openTask(unread);
    await lineSays("cannot be read now");
    const line = await b.text(LINE);
    ok(!(await has(`${LINE} [data-line=out]`)) && (await view(unread)).finish_line?.stays === true
      && line.includes(w.repo) && !/take this task out of the line/.test(line),
    "when the project folder cannot be read, taking it out is not offered and the path is named", line);
  } finally {
    fs.renameSync(away, w.repo);
  }
  await w.done();
} catch (e) { await w.done(e); }
