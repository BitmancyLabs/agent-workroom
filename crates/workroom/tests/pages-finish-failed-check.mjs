// seconds: 15
// fits: crates/workroom/web-app/src/task/finish.tsx crates/workroom/web-app/src/lib/recordWords.ts
// The question before Finish, of work whose check did not pass on it: it names the check first, and Finish still takes
// the work in. The conversation and the record say so then. Of work whose check passed it says nothing of a check.
//   node pages-finish-failed-check.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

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
  ok(/^Add this task's work to main\?\s+The project's check failed on this version\. Finish takes the work in all the same\. The task's work as you read it/.test(failed),
    "the question before Finish names the failed check first", failed);
  await w.shot("finish-failed-check.png");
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

  const reply = await make("Write the reply", "b.txt");
  await checked(reply, "echo fine", "passed");
  const passed = await asks(reply);
  ok(/The task's work as you read it/.test(passed) && !/check/.test(passed), "of work whose check passed the question says nothing of a check", passed);
  await w.done();
} catch (e) { await w.done(e); }
