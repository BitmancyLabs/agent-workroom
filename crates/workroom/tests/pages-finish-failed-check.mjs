// seconds: 30
// fits: crates/workroom/web-app/src/task/finish.tsx crates/workroom/web-app/src/lib/recordWords.ts
// The question before Finish, of work whose check did not pass on it: it names the check first. Where that failed on this
// version, it leads to "Run the check", and the work goes in once that has passed; the other way takes the work in as it
// is, and the conversation and the record say so then. Of work whose check passed it says nothing of a check. A check
// that fails while the question stands open keeps the work out.
//   node pages-finish-failed-check.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import path from "node:path";
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";

// A check that ends as the test says, once it is told.
const TOLD = 'touch at-gate; until test -s go; do sleep 0.05; done; said=$(cat go); rm at-gate go; test "$said" = pass';

const w = await startWorkroom("pages-finish-failed-check");
const { b, ok, get, post } = w;
const pid = w.project.id;
const ASK = "[data-slot=alert-dialog-content]";
const resting = (id, turns) => waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length === turns; }, "the agent to be done");
const make = async (title, file) => {
  const id = (await post("/api/tasks", { project_id: pid, title, prompt: `writenow ${file} one`, mode: "accept-edits" })).id;
  await post(`/api/tasks/${id}/start`);
  await resting(id, 1);
  return id;
};
const checked = async (id, command, state) => {
  await post(`/api/projects/${pid}/check-command`, { command, when: "asked", fix_rounds: 0 });
  await post(`/api/tasks/${id}/check`);
  await waitFor(async () => (await get(`/api/tasks/${id}`)).check?.state === state, `the check to have ${state}`);
};
// Finish, pressed on the task's page: what it asks.
const asks = async (id) => {
  await b.goto(`${w.url}#task-${id}`);
  await b.wait(`#t-key[data-id="${id}"]`, 20000);
  await b.until("!document.querySelector('#act-merge').hidden", "Finish to be offered");
  await b.click("#act-merge");
  await b.wait(ASK, 10000);
  return b.text(ASK);
};

try {
  const letter = await make("Write the letter", "a.txt");
  await checked(letter, "exit 1", "failed");
  const failed = await asks(letter);
  ok(/^Add this task's work to main\?\s+The project's check failed on this version\. It can run again first: press “Run the check” in the task's details, and finish once it has passed\. Only what that check finds counts\. Or Finish takes the work in as it is, although its check failed\. The task's work as you read it/.test(failed),
    "the question before Finish names the failed check first, and both ways on, a new check before the other", failed);
  await w.shot("finish-failed-check.png");
  await b.viewport(390, 844);
  ok(await b.evaluate(FITS), "on a phone the question fits");
  await w.shot("finish-failed-check-phone.png");
  await b.viewport();
  await w.answer("Not yet");
  await b.gone(ASK, 10000);

  await post(`/api/tasks/${letter}/prompt`, { text: "writenow a.txt two" });
  await resting(letter, 2);
  const earlier = await asks(letter);
  ok(/The project's check has not run since an earlier version, where it failed\. Finish takes/.test(earlier), "after more work it says that the check has not run since", earlier);
  await w.answer("Not yet");
  await b.gone(ASK, 10000);

  await checked(letter, "exit 1", "failed");
  await waitFor(async () => (await get(`/api/tasks/${letter}/diff`)).not_passed?.current, "the check of this version");
  await asks(letter);
  await w.answer("Add to main");
  await b.until("/It was finished although its check failed\\./.test(document.querySelector('#stream')?.innerText ?? '')", "the conversation to say it", 15000);
  ok(true, "Finish took it in, and the conversation says that its check failed");
  await w.open("record");
  await b.until("/Finished into main, with its check failed/.test(document.querySelector('#record-all-body')?.innerText)", "the record to say it", 15000);
  ok(true, "so does the record's sentence");

  // The button that the question names, and Finish while that check runs: only what it finds counts.
  const bill = await make("Pay the bill", "c.txt");
  await checked(bill, "exit 1", "failed");
  await post(`/api/projects/${pid}/check-command`, { command: TOLD, when: "asked", fix_rounds: 0 });
  const taken = () => fs.existsSync(path.join(w.project.path, "c.txt"));
  const inLine = async () => {
    const named = /press “Run the check” in the task's details/.test(await asks(bill));
    await w.answer("Not yet");
    await b.gone(ASK, 10000);
    await w.press("Run the check", "#details button");
    const work = await w.atGate(bill);
    await asks(bill);
    await w.answer("Add to main");
    await b.until("/In line to finish: waits for its check/.test(document.querySelector('[data-place-in-line]')?.innerText ?? '')", "the task to wait for its check", 15000);
    return [work, named && !taken()];
  };
  let [work, waits] = await inLine();
  fs.writeFileSync(`${work}/go`, "fail");
  await waitFor(async () => (await get(`/api/tasks/${bill}`)).task.finish_line?.state === "left", "the task to leave the line");
  ok(waits && !taken() && (await get(`/api/tasks/${bill}`)).task.state === "idle", "a check that fails again lets nothing in");
  [work, waits] = await inLine();
  fs.writeFileSync(`${work}/go`, "pass");
  await waitFor(async () => (await get(`/api/tasks/${bill}`)).task.state === "merged", "the work to go in");
  ok(waits && taken() && !(await get(`/api/tasks/${bill}/diff`)).not_passed, "once the check has passed, the work goes in by itself");

  // The check fails while the question stands open, which says nothing against the work: what the person was not told
  // keeps the work out, and the next question says it.
  const plan = await make("Write the plan", "e.txt");
  await post(`/api/tasks/${plan}/check`);
  const at = await w.atGate(plan);
  const open = await asks(plan);
  fs.writeFileSync(`${at}/go`, "fail");
  await waitFor(async () => (await get(`/api/tasks/${plan}`)).check?.state === "failed", "the check to fail");
  await w.answer("Add to main");
  await b.until("/Not finished: its check did not pass\\. It ended after you looked/.test(document.querySelector('#toast')?.innerText ?? '')", "the page to say why", 15000);
  const stays = (await get(`/api/tasks/${plan}`)).task;
  ok(!/check failed/.test(open) && stays.state === "idle" && stays.finish_line?.state !== "waits" && !fs.existsSync(path.join(w.project.path, "e.txt")),
    "a check that fails while the question is open keeps the work out, and the page says why", open);
  const told = await asks(plan);
  ok(/^Add this task's work to main\?\s+The project's check failed on this version\./.test(told), "the next question names the failed check", told);
  await w.answer("Add to main");
  await waitFor(async () => (await get(`/api/tasks/${plan}`)).task.state === "merged", "the work to go in");
  ok(true, "told of it, the person takes the work in all the same");

  // The project has no check any more: nothing to run again.
  const note = await make("Write the note", "d.txt");
  await checked(note, "exit 1", "failed");
  await post(`/api/projects/${pid}/check-command`, { command: "", when: "asked", fix_rounds: 0 });
  const none = await asks(note);
  ok(/failed on this version\. Finish takes the work in all the same\./.test(none) && !/Run the check/.test(none), "without a check in the project the question offers no new one", none);
  await w.answer("Not yet");
  await b.gone(ASK, 10000);

  const reply = await make("Write the reply", "b.txt");
  await checked(reply, "echo fine", "passed");
  const passed = await asks(reply);
  ok(/The task's work as you read it/.test(passed) && !/check/.test(passed), "of work whose check passed the question says nothing of a check", passed);
  await w.done();
} catch (e) { await w.done(e); }
