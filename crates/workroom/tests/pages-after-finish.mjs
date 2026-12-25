// seconds: 16
// After Finish: a project's own command that Workroom runs in the project folder once a task's work is finished, as a
// person sets it up and uses it: written in the project's settings, named in Finish's confirm before anything is
// merged, run with the merge's commit, and said in the task's conversation when it ends.
//   node pages-after-finish.mjs WORKROOM [PICTURE-FOLDER]
import { git, startWorkroom, waitFor } from "./kitpage.mjs";
import fs from "node:fs";

const w = await startWorkroom("pages-after-finish");
const { b, ok, get, post } = w;
const pid = w.project.id;
const COMMAND = 'echo "$WORKROOM_MERGE_COMMIT $WORKROOM_BASE $WORKROOM_TASK" > after.txt && echo built and restarted';

try {
  await w.open("tasks");
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-after-command", 10000);
  ok(/outside the sandbox/.test(await b.text("#ps-after")) && await b.evaluate("document.querySelector('#ps-after-save').disabled"),
    "a project's settings have After Finish, empty, saying where it runs", await b.text("#ps-after"));
  await b.type("#ps-after-command", COMMAND);
  await b.click("#ps-after-save");
  await waitFor(async () => (await get("/api/state")).projects.find((p) => p.id === pid)?.after_finish === COMMAND, "the command to be saved", 10000);
  const set = (await get("/api/record?limit=50")).entries.filter((e) => e.action === "project.after_finish");
  ok(set.length === 1 && set[0].actor === "person" && set[0].detail.command === COMMAND, "the command is kept on the project, and the record says who set it", JSON.stringify(set));
  await w.shot("after-finish-setting.png");

  // A task whose work is ready, finished from its page.
  const id = (await post("/api/tasks", { project_id: pid, title: "Ready to ship", prompt: "writenow shipped.txt yes" })).id;
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => (await get(`/api/tasks/${id}`)).task.state === "idle", "the task's turn to end");
  await b.goto(`${w.url}#task-${id}`);
  await b.wait(`#t-key[data-id="${id}"]`, 20000);
  await b.until("!document.querySelector('#act-merge').hidden", "Finish to be offered");
  await b.click("#act-merge");
  await b.wait("[data-slot=alert-dialog-content]", 10000);
  const asked = await b.text("[data-slot=alert-dialog-content]");
  ok(/Then Workroom runs this project's command for after Finish in the project folder, outside the sandbox/.test(asked) && asked.includes("after.txt"),
    "Finish's confirm names the command it runs after the merge, before anything is merged", asked);
  await w.shot("after-finish-confirm.png");
  await w.answer("Add to main");
  await b.until("document.querySelector('#t-state').textContent === 'in the project'", "the finish");
  await b.until("/ended well/.test(document.querySelector('#stream')?.textContent ?? '')", "the conversation to say the command ended");
  const said = await b.text("#stream");
  ok(/Running this project's own step after Finish/.test(said) && /set it in the project's settings/.test(said) && /ended well \(0\)/.test(said)
    && !/What it printed last/.test(said) && /built and restarted/.test(await b.evaluate("document.querySelector('#stream .after-end details.after-output').textContent")),
    "the conversation says this project's own step started and where it is set, that it ended well, and folds what it printed", said.slice(-600));
  const merged = git(w.repo, "rev-parse", "main").trim();
  ok(fs.readFileSync(`${w.repo}/after.txt`, "utf8").trim() === `${merged} main ${id}`,
    "it ran in the project folder, after the merge, told the merge commit, the base and the task", fs.readFileSync(`${w.repo}/after.txt`, "utf8"));
  const rec = (await get(`/api/record?task=${id}`)).entries.filter((e) => e.action.startsWith("task.after_finish"));
  ok(rec.map((e) => e.action).join(",") === "task.after_finish_start,task.after_finish" && rec[1].detail.result === "done" && rec[1].detail.exit_code === 0,
    "the record has its start and its end, with how it ended", JSON.stringify(rec));
  await w.shot("after-finish-done.png");

  // One that fails says so with a button to run it again; once the person fixed the command, the button runs it on the
  // same merge, and is offered no more.
  await post(`/api/projects/${pid}/after-finish`, { command: "echo opened https://github.com/acme/app/pull/7; echo push refused >&2; exit 1" });
  const id2 = (await post("/api/tasks", { project_id: pid, title: "Ship again", prompt: "writenow again.txt yes" })).id;
  await post(`/api/tasks/${id2}/start`);
  await waitFor(async () => (await get(`/api/tasks/${id2}`)).task.state === "idle", "the second task's turn to end");
  await post(`/api/tasks/${id2}/merge`, { head: (await get(`/api/tasks/${id2}/diff`)).head });
  await b.goto(`${w.url}#task-${id2}`);
  await b.wait(`#t-key[data-id="${id2}"]`, 20000);
  await b.wait("#stream .after-again .after-finish-again", 20000);
  const failedSaid = await b.text("#stream .after-again");
  ok(/^Finish merged the work here, but the project's step after Finish, .*, failed after \d+ s \(exit code 1\)/.test(failedSaid) && /It said last: push refused/.test(failedSaid)
    && /The pull request says which of its checks failed/.test(failedSaid)
    && /The agent does not know about this/.test(failedSaid) && await b.evaluate("!!document.querySelector('#stream .after-again .after-send')")
    && await b.evaluate("document.querySelector('#stream .after-again a.after-pull')?.href") === "https://github.com/acme/app/pull/7"
    && /Where it is set/.test(failedSaid) && await b.evaluate("!!document.querySelector('#stream .after-again details.after-output')"),
    "a step that failed says so in plain words, that the agent does not have it, links the pull request it opened, says where it is set, folds what it printed, and offers to send it to the agent or run it again", failedSaid);
  await b.click("#stream .after-again .after-settings");
  await b.wait("#project-settings:not([hidden]) #ps-after", 10000);
  ok(true, "Where it is set opens the project's settings at After Finish");
  await b.click("#ps-close");
  await w.shot("after-finish-failed.png");
  await post(`/api/projects/${pid}/after-finish`, { command: 'echo "$WORKROOM_MERGE_COMMIT" > again.txt && echo fixed' });
  await b.click("#stream .after-finish-again");
  await b.until("/ended well/.test(document.querySelector('#stream')?.textContent ?? '')", "the run again to end well", 20000);
  const merged2 = git(w.repo, "rev-parse", "main").trim();
  ok(fs.readFileSync(`${w.repo}/again.txt`, "utf8").trim() === merged2 && /after Finish again, on the merge/.test(await b.text("#stream"))
    && !(await b.evaluate("!!document.querySelector('#stream .after-finish-again')")),
    "Run it again runs the fixed command on the same merge, says so, and is offered no more", await b.text("#stream"));

  // Send it to the agent: what the step said goes to the agent as the person's message, which opens the task again.
  // The key is put together here, so that no scan stops on it.
  const KEY = "npm" + "_" + "q7Zk2Xw9Lm4Rt8Vb3Np6".repeat(2), UP = "#key-notice[open]", SEND = "#stream .after-again .after-send";
  await post(`/api/projects/${pid}/after-finish`, { command: `echo refused for ${KEY}: too old >&2; echo the tests failed: test_ship >&2; exit 2` });
  const id3 = (await post("/api/tasks", { project_id: pid, title: "Ship a third", prompt: "writenow third.txt yes" })).id;
  await post(`/api/tasks/${id3}/start`);
  await waitFor(async () => (await get(`/api/tasks/${id3}`)).task.state === "idle", "the third task's turn to end");
  await post(`/api/tasks/${id3}/merge`, { head: (await get(`/api/tasks/${id3}/diff`)).head });
  await b.goto(`${w.url}#task-${id3}`);
  await b.wait(`#t-key[data-id="${id3}"]`, 20000);
  await b.wait(SEND, 20000);
  // What it printed holds a key, and nobody has a box to take it out in: the button stays until the message was sent, and
  // sends it without the key at the next press.
  const sent = async () => (await get(`/api/tasks/${id3}`)).events.filter((e) => e.kind === "prompt" && e.data.by === "person").map((e) => e.data.text);
  const had = (await sent()).length;
  const stays = () => b.until(`!!document.querySelector("${SEND}:not(:disabled)") && !/you sent it to fix/.test(document.querySelector("#stream .after-again").textContent)`, "the button to stay", 5000).then(() => true, () => false);
  await b.click(SEND); await b.wait(UP, 10000);
  await b.key("Escape"); await b.gone(UP, 5000);
  ok(await stays() && (await sent()).length === had, "a key in what the step printed is noticed; not sent, the button stays and nothing says that the agent has it", await b.text("#stream .after-again"));
  await b.click(SEND); await b.wait(UP, 10000);
  await b.click(`${UP} button[value=out]`); await b.gone(UP, 5000);
  ok(await stays() && (await sent()).length === had, "so it does when the key was taken out", await b.text("#stream .after-again"));
  await b.click(SEND);
  await waitFor(async () => (await sent()).length === had + 1, "the failure sent to the agent", 20000);
  const sentText = (await sent()).at(-1);
  ok(!sentText.includes(KEY) && /refused for : too old/.test(sentText), "the next press sends the rest, without the key and without asking again", sentText.slice(0, 400));
  await b.until("/The agent has it: you sent it to fix/.test(document.querySelector('#stream .after-again')?.textContent ?? '')", "the block to say the agent has it", 10000);
  ok(/^The project's step after Finish failed\. Finish merged the work here/.test(sentText) && /the tests failed: test_ship/.test(sentText)
    && !(await b.evaluate("!!document.querySelector('#stream .after-again .after-send')")),
    "Send it to the agent sends what the step said, as the person's message, and the block then says the agent has it", sentText.slice(0, 400));

  // Emptied, nothing runs and the confirm says nothing of it.
  await b.goto(`${w.url}#tasks`);
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-after-command", 10000);
  await b.type("#ps-after-command", "");
  await b.click("#ps-after-save");
  await waitFor(async () => (await get("/api/state")).projects.find((p) => p.id === pid)?.after_finish === "", "the command to be taken away", 10000);
  ok(true, "the command can be taken away");
} catch (e) { await w.done(e); }
await w.done();
