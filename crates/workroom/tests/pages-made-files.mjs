// seconds: 25
// The files of a project that a command writes, as a person sets them and sees them used: named in the project's
// settings with their command, and then two tasks that both changed one finished one after the other, with one line in
// the conversation and no agent asked; and what the page says when the command does not work.
//   node pages-made-files.mjs WORKROOM [PICTURE-FOLDER]
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-made-files");
const { b, ok, get, post } = w;
const pid = w.project.id;
const COMMAND = "cat a.txt b.txt | tr '\\n' ' ' > both.txt";
const git = (...a) => execFileSync("git", ["-C", w.repo, "-c", "user.name=t", "-c", "user.email=t@example.invalid", ...a]).toString();
const project = async () => (await get("/api/state")).projects.find((p) => p.id === pid);

/** A task whose agent changed `file` and the made file. */
async function changed(title, file, text) {
  const { id } = await post("/api/tasks", { project_id: pid, title, prompt: `writenow ${file} ${text}\nwritenow both.txt ${text} only`, mode: "accept-edits" });
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length > 0; }, `${title} to be done`);
  return id;
}
async function openTask(id) {
  await b.goto(`${w.url}#task-${id}`);
  await b.wait(`#t-key[data-id="${id}"]`, 20000);
}
async function openMade() {
  await b.goto(`${w.url}#tasks`);
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-made-command", 10000);
}

try {
  for (const [f, t] of [["a.txt", "a0\n"], ["b.txt", "b0\n"], ["both.txt", "a0 b0 "]]) fs.writeFileSync(`${w.repo}/${f}`, t);
  git("add", "a.txt", "b.txt", "both.txt"); git("commit", "-q", "-m", "sources");

  await w.open("tasks");
  // Most projects have no such files: until something is set, only the heading and one line are in sight.
  await openMade();
  const seen = (css) => b.evaluate(`document.querySelector('${css}').checkVisibility()`);
  const folded = await b.text("#ps-made");
  ok(/^Files a command writes\s+For projects where a program writes some of the files\. Most projects don't need this\.$/.test(folded.trim())
    && !(await seen("#ps-made-files")) && !(await seen("#ps-made-save")), "with nothing set, the card is folded to its heading and one plain line", folded);
  await b.evaluate("document.querySelector('#ps-made').scrollIntoView({ block: 'center' })");
  await w.shot("made-files-folded.png");
  await b.type("#ps-find", "lock file"); await b.settle();
  ok(await seen("#ps-made-files") && await seen("#ps-made-command"), "the settings' search finds it and opens it");
  await b.evaluate("document.querySelector('#ps-find').select()"); await b.type("#ps-find", ""); await b.settle();
  ok(await seen("#ps-made-fold > summary") && !(await seen("#ps-made-files")), "with the search emptied it is folded again");
  await b.click("#ps-made-fold > summary"); await b.settle();
  const card = await b.text("#ps-made");
  ok(await seen("#ps-made-files") && /without asking the agent/.test(card) && /Only you can set it, never an agent/.test(card)
    && !/Most projects don't need this/.test(card) && !/no network/.test(card) && await b.evaluate("document.querySelector('#ps-made-save').disabled"),
    "a click opens it: one short paragraph, then the two fields", card);
  await b.click("#ps-made-more > summary"); await b.settle();
  ok(/no network/.test(await b.text("#ps-made-more")), "the rest is behind More about this", await b.text("#ps-made-more"));
  await b.type("#ps-made-files", "both.txt");
  await b.click("#ps-made-save");
  await b.wait("#ps-made [role=alert]", 5000);
  ok(/name the command that writes these files too/.test(await b.text("#ps-made [role=alert]")), "files without a command are not saved, and the card says what is missing", await b.text("#ps-made"));
  await b.type("#ps-made-command", COMMAND);
  await b.click("#ps-made-save");
  await waitFor(async () => (await project())?.made_command === COMMAND, "the files to be saved", 10000);
  ok((await project()).made_files === "both.txt", "the files and the command are kept on the project", JSON.stringify(await project()));
  await b.evaluate("document.querySelector('#ps-made').scrollIntoView({ block: 'start' })");
  await w.shot("made-files-setting.png");
  await b.click("#ps-close");

  // Two tasks from the same start, finished one after the other with the button.
  const one = await changed("Changes a", "a.txt", "a1");
  const two = await changed("Changes b", "b.txt", "b1");
  for (const id of [one, two]) {
    await openTask(id);
    await b.click("#act-merge");
    await w.answer("Add to main");
    await waitFor(async () => (await get(`/api/tasks/${id}`)).task.state === "merged", `task ${id} to be finished`, 30000);
  }
  ok(fs.readFileSync(`${w.repo}/both.txt`, "utf8") === "a1 b1 " && (await get(`/api/tasks/${two}`)).turns.length === 1,
    "both go in one after the other: the made file is made of both, and no agent was asked", fs.readFileSync(`${w.repo}/both.txt`, "utf8"));
  const LINE = "[...document.querySelectorAll('#stream *')].find((e) => !e.children.length && /so Workroom combined the rest and wrote it again with/.test(e.textContent))";
  await b.until(`!!${LINE}`, "the sentence in the conversation", 10000);
  ok(/This task and main had both changed both\.txt, so Workroom combined the rest and wrote it again with/.test(await b.evaluate(`${LINE}.textContent`))
    && await b.evaluate(`${LINE}.checkVisibility()`),
    "the conversation says in one sentence what Workroom did, in sight without opening anything", await b.text("#stream"));
  await w.shot("made-files-finished.png");

  // Another task's check has the machine's only place: Finish says on the task's page what it waits for, then goes.
  const [five, six] = [await changed("Changes a, waits", "a.txt", "a5"), await changed("Changes b, waits", "b.txt", "b5")];
  await openTask(five);
  await b.click("#act-merge"); await w.answer("Add to main");
  await waitFor(async () => (await get(`/api/tasks/${five}`)).task.state === "merged", "the first of these to be finished", 30000);
  fs.writeFileSync(`${w.base}/settings.toml`, '[machine]\ncommands = "1"\n');
  const holds = await changed("Holds the place", "c.txt", "c");
  await post(`/api/projects/${pid}/check-command`, { command: w.GATE });
  await post(`/api/tasks/${holds}/check`);
  await waitFor(async () => (await get(`/api/tasks/${holds}`)).check?.state === "running", "the check to take the place", 20000);
  await w.atGate(holds);
  await openTask(six);
  await b.click("#act-merge"); await w.answer("Add to main");
  await b.until("/The command that writes files again waits for room: it is next · this machine runs 1 heavy command at once\\. It starts by itself/.test(document.querySelector('[data-place-in-line]')?.innerText ?? '')",
    "the page to say what Finish waits for", 15000);
  await w.shot("made-files-wait.png");
  await w.openGate(holds);
  await waitFor(async () => (await get(`/api/tasks/${six}`)).task.state === "merged", "the waiting Finish to go by itself", 40000);
  await b.gone("[data-place-in-line]", 10000);
  ok(fs.readFileSync(`${w.repo}/both.txt`, "utf8") === "a5 b5 ", "a Finish that waits for room says so on the task's page, and goes by itself");
  await post(`/api/projects/${pid}/check-command`, { command: "" });
  fs.writeFileSync(`${w.base}/settings.toml`, "");

  // The command does not work: the page says why, and offers the agent.
  await openMade();
  await b.until(`document.querySelector('#ps-made-command').value === ${JSON.stringify(COMMAND)}`, "the saved command in its field");
  await b.type("#ps-made-command", "echo no such tool; exit 3");
  await b.click("#ps-made-save");
  await waitFor(async () => /exit 3/.test((await project())?.made_command), "the other command to be saved", 10000);
  await b.click("#ps-close");
  const three = await changed("Changes a again", "a.txt", "a2");
  const four = await changed("Changes b again", "b.txt", "b2");
  await openTask(three);
  await b.click("#act-merge"); await w.answer("Add to main");
  await waitFor(async () => (await get(`/api/tasks/${three}`)).task.state === "merged", "the third to be finished", 30000);
  await openTask(four);
  await b.click("#act-merge"); await w.answer("Add to main");
  await b.until("/were not written again/.test(document.querySelector('[role=alertdialog]')?.textContent ?? '')", "the page to say what went wrong", 30000);
  const asked = await b.text("[role=alertdialog]");
  ok(/both\.txt/.test(asked) && /it ended with 3/.test(asked) && /Nothing was added to main/.test(asked) && /Let the agent see to it/.test(asked),
    "when the command fails the page says why, that nothing was added, and offers the agent", asked);
  await w.shot("made-files-failed.png");
  await w.answer("Not now");
  ok((await get(`/api/tasks/${four}`)).task.state === "idle", "said no to, the task is as it was");

  // Emptied: as before there was one.
  await openMade();
  await b.type("#ps-made-files", ""); await b.type("#ps-made-command", "");
  await b.click("#ps-made-save");
  await waitFor(async () => (await project())?.made_command === "", "the files to be taken away", 10000);
  ok((await project()).made_files === "", "the files can be taken away");
} catch (e) { await w.done(e); }
await w.done();
