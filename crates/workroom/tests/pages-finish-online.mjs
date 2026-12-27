// seconds: 35
// fits: crates/workroom/web-app/src/task/FinishLine.tsx crates/workroom/web-app/src/views/settings/ProjectFinishBy.tsx crates/workroom/src/engine/finish_pull.rs crates/workroom/src/engine/pull_rules.rs crates/workroom/tests/fake_gh_pulls.py
// Finished work that goes online as a pull request, as a person sets and sees it: the choice is in the settings of a
// project with a copy on GitHub and of no other; Finish names the repository, the title and the change before anything
// is sent; the task says that it waits online, with the way there; what failed or was closed there is theirs again; and
// once somebody merged it, the task is finished by itself.
//   node pages-finish-online.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";

// gh is a stand-in on the PATH; its folder is GitHub (fake_gh_pulls.py says what can be done there).
const side = fs.mkdtempSync(path.join(os.tmpdir(), "pages-finish-online-")), bin = path.join(side, "bin");
const fake = path.join(path.dirname(fileURLToPath(import.meta.url)), "fake_gh_pulls.py");
fs.mkdirSync(bin);
fs.writeFileSync(path.join(bin, "gh"), `#!/bin/sh\nexec python3 '${fake}' '${side}' gh "$@"\n`, { mode: 0o755 });
const w = await startWorkroom("pages-finish-online", { env: { PATH: `${bin}:${process.env.PATH}`, WORKROOM_MACHINE_COMMANDS: "1", WORKROOM_TEST_PULL_LOOK_MS: "200" } });
const { b, ok, get, post, press } = w;
const pid = w.project.id, repo = w.project.path;
const LINE = "[data-place-in-line]", ASK = "[data-slot=alert-dialog-content]";
const git = (...args) => execFileSync("git", ["-C", repo, ...args]).toString().trim();
const there = (...args) => execFileSync("python3", [fake, side, ...args]);
const pulls = () => { try { return JSON.parse(fs.readFileSync(path.join(side, "pulls.json"), "utf8")); } catch { return []; } };
const view = async (id) => (await get(`/api/tasks/${id}`)).task;
const openTask = async (id) => { await b.goto(`${w.url}#task-${id}`); await b.wait(`#t-key[data-id="${id}"]`, 20000); await b.settle(); };
const lineSays = (words) => b.until(`document.querySelector('${LINE}')?.innerText.includes(${JSON.stringify(words)})`, `the line to say ${words}`, 20000);
const buttons = () => b.evaluate(`[...document.querySelectorAll('${LINE} [data-line]')].map((x) => x.innerText)`);
const make = async (title, file, text) => {
  const id = (await post("/api/tasks", { project_id: pid, title, prompt: `writenow ${file} ${text}` })).id;
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length; }, `${title} to be done`);
  return id;
};
const settings = async () => {
  await b.goto(`${w.url}?again=${Date.now()}#tasks`);
  await w.open("tasks");
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-after-finish, #ps-after", 10000);
};

try {
  // A project with no copy online: nothing is said of it anywhere.
  await settings();
  await b.settle();
  ok(!(await b.evaluate("!!document.querySelector('#ps-by')")), "a project with no copy online has no such choice");

  const online = path.join(side, "online.git"), url = "https://github.com/acme/widget.git";
  execFileSync("git", ["init", "-q", "--bare", "-b", "main", online]);
  git("config", "user.name", "Pat"); git("config", "user.email", "pat@example.invalid");
  git("remote", "add", "origin", url); git("config", `url.${online}.insteadOf`, url);
  git("push", "-q", "-u", "origin", "main");
  // The sign-in of gh may only look there; the one git has for the repository may open pull requests.
  fs.writeFileSync(path.join(side, "key"), "what-git-signs-in-with");
  git("config", "credential.helper", "!f() { echo username=pat; echo password=what-git-signs-in-with; }; f");
  await settings();
  await b.wait("#ps-by-online", 10000);
  const choices = await b.evaluate("[...document.querySelectorAll('#ps-by-online option')].map((o) => o.innerText)");
  const card = await b.text("#ps-by");
  ok(JSON.stringify(choices) === '["It goes into the project","It goes online, and somebody merges it there","It goes online, and GitHub merges it once its rules are met"]' && (await b.evaluate("document.querySelector('#ps-by-online').value")) === ""
    && /acme\/widget/.test(card) && /Workroom never merges it/.test(card), "one with a copy on GitHub has it, off, and it says what it does and where", card);
  await b.type("#ps-by-online", "online");
  ok(/sign-in of gh.*or, where that one may not, with the one git uses for acme\/widget/.test(await b.text("#ps-by-key")), "chosen, it says whose sign-in is used before it is saved", await b.text("#ps-by-key"));
  await b.click("#ps-by-save");
  await waitFor(async () => (await get("/api/state")).projects.find((x) => x.id === pid).finish_by === "pull_request", "the choice to be saved", 20000);
  await b.until("document.querySelector('#ps-by-save')?.disabled && document.querySelector('#ps-combine-goes')?.disabled", "the saved choice to be shown", 10000);
  await b.until("/may not\\.$/.test(document.querySelector('#ps-by-key')?.innerText ?? '')", "the settings to say whose sign-in is used", 10000);
  ok(/acme\/widget .*with the sign-in git uses there/.test(await b.text("#ps-by-key")), "where only git's sign-in may open them it is used, and the settings say so", await b.text("#ps-by"));
  ok(/only work you have seen is sent/.test(await b.text("#ps-combine")), "combined work is always shown first then, and that card says why");
  await b.evaluate("document.querySelector('#ps-by').scrollIntoView({ block: 'center' })");
  await w.shot("finish-online-settings.png");
  await b.click("#ps-close");

  const letter = await make("Write the letter", "letter.txt", "dear");
  await openTask(letter);
  await b.until("!document.querySelector('#act-merge').hidden", "Finish to be offered");
  ok(await b.text("#act-merge") === "Finish: send online", "Finish says that it sends the work online", await b.text("#act-merge"));
  await b.click("#act-merge");
  await b.wait(ASK, 10000);
  const asked = await b.text(ASK);
  ok(/Send this task's work to acme\/widget\?/.test(asked) && (await b.evaluate(`document.querySelector("${ASK} [data-online-title]").value`)) === "Write the letter" && /1 file changed/.test(asked) && /into main/.test(asked)
    && /project folder stays as it is until somebody merges it there/.test(asked), "the question names the repository, the title and the change, and what happens here", asked);
  // The title and the text are the person's to change, and it says what they do there.
  const says = (sel) => b.evaluate(`document.querySelector('${ASK} ${sel}')?.${sel.includes("online-t") ? "value" : "innerText"} ?? ""`);
  ok(/Nobody wrote anything for it yet/.test(await says("[data-whose]")) && /^Finished in Workroom, item T/.test(await says("[data-online-text]")), "it says that nobody wrote the words, and what they are");
  await b.type(`${ASK} [data-online-title]`, "A letter to all [skip ci]");
  await press("Open the pull request", `${ASK} button`);
  await b.until(`/keeps the repository's checks from running/.test(document.querySelector('${ASK} [data-online-why]')?.innerText ?? "")`, "the refusal to be said in the question");
  ok(pulls().length === 0, "a title that would keep the checks from running is refused where it is written");
  await b.type(`${ASK} [data-online-title]`, "A letter to all");
  await b.type(`${ASK} [data-online-text]`, "Closes #12, thanks @ann");
  await b.until(`/Closes #12 when it is merged/.test(document.querySelector('${ASK} [data-online-does]')?.innerText ?? "") && !document.querySelector('${ASK} [data-online-why]')`, "it to say what the words do");
  ok(/Tells @ann/.test(await says("[data-online-does]")), "what the words do online is said before they are sent", await says("[data-online-does]"));
  // Closed without an answer, it keeps what was typed.
  await press("Not yet", `${ASK} button`);
  await b.until(`!document.querySelector('${ASK}')`, "the question to close");
  await b.click("#act-merge");
  await b.wait(ASK, 10000);
  ok(await says("[data-online-title]") === "A letter to all" && /typed here before/.test(await says("[data-whose]")), "what was typed is there again");
  ok(pulls().length === 0, "nothing is sent before the answer");
  await w.shot("finish-online-ask.png");
  await press("Open the pull request", `${ASK} button`);
  await lineSays("Waits online");
  const link = await b.evaluate(`document.querySelector('${LINE} [data-line=pull]')?.href`);
  ok(pulls().length === 1 && link === pulls()[0].url && /Somebody merges it there/.test(await b.text(LINE)) && await b.evaluate("document.querySelector('#act-merge').hidden"),
    "sent, the task says that it waits online, with the way there, and offers Finish no more", `${link} ${await b.text(LINE)}`);
  ok(pulls()[0].title === "A letter to all" && pulls()[0].body === "Closes #12, thanks @ann", "with the title and the text that stood there", JSON.stringify(pulls()[0]));
  ok(!fs.existsSync(path.join(repo, "letter.txt")) && /Waits online/.test(await b.text("#t-state")), "the project's folder has nothing of it yet");
  await w.shot("finish-online-waits.png");

  // Where a list of tasks is: it waits for nobody here.
  await b.goto(`${w.url}#project/${pid}`);
  await b.wait(`.pp-task[data-group=online][data-task="${letter}"]`, 20000);
  ok(/Waits online/.test(await b.text(`.pp-task[data-task="${letter}"]`)) && (await get("/api/state")).needs_you.tasks.length === 0, "the project's page has it in a group of its own, and it needs nothing of the person");

  // A check that failed there is theirs to see to; more work goes to the same pull request.
  there("say", "7", "checks", "FAILURE");
  await openTask(letter);
  await lineSays("A check failed online");
  ok((await get("/api/state")).needs_you.tasks.includes(letter), "a check that failed there needs the person");
  await b.goto(w.url); await w.open("overview");
  await b.wait(`[data-task="${letter}"][data-finish-line=online]`, 20000);
  const needs = await b.text(`[data-task="${letter}"][data-finish-line=online]`);
  ok(/Waits for you online/.test(needs) && /A check failed online\. Look there at what failed/.test(needs), "Needs you says what it is", needs);
  there("say", "7", "checks", "SUCCESS");
  await post(`/api/tasks/${letter}/prompt`, { text: "writenow second.txt more" });
  await waitFor(async () => { const v = await get(`/api/tasks/${letter}`); return v.task.state === "idle" && v.turns.length === 2; }, "the second turn");
  await openTask(letter);
  await lineSays("An earlier part of it is online");
  await b.click(`${LINE} [data-line=finish]`);
  await b.wait(ASK, 10000);
  ok(/Add this to pull request #7\?/.test(await b.text(ASK)), "finished again, it asks to add to the same one", await b.text(ASK));
  await press("Add to it", `${ASK} button`);
  await lineSays("Waits online");
  ok(pulls().length === 1, "and it does");

  // Phone, tablet and a wide window: whole.
  for (const [width, height] of [[390, 844], [950, 865], [1440, 900]]) {
    await b.viewport(width, height, width < 641); await b.settle();
    const out = await b.evaluate(`[...document.querySelectorAll('${LINE} [data-line]')].filter((x) => { const r = x.getBoundingClientRect(); return !r.width || r.left < 0 || r.right > innerWidth; }).length`);
    ok(out === 0 && await b.evaluate(FITS), `its place and its buttons are whole at ${width} wide`);
    await w.shot(`finish-online-${width}.png`);
  }
  await b.viewport();

  // Closed there without a merge: it did not go in, and can be finished again.
  const reply = await make("Write the reply", "reply.txt", "yes");
  await post(`/api/tasks/${reply}/merge`, { head: (await view(reply)).head_sha, online: "acme/widget" });
  await waitFor(async () => (await view(reply)).finish_line?.state === "online", "the second to be sent");
  there("close", "8", "ann");
  await openTask(reply);
  await lineSays("Closed by ann online, not merged");
  ok(JSON.stringify(await buttons()) === '["Open pull request #8","Finish it again"]' && /Closed by ann online/.test(await b.text("#t-state")), "one that was closed there says by whom, and can be finished again", JSON.stringify(await buttons()));
  await w.shot("finish-online-closed.png");

  // Taken back by the person.
  await openTask(letter);
  await b.click(`${LINE} [data-line="online-back"]`);
  await b.gone(LINE, 15000);
  ok(pulls()[0].state === "CLOSED" && (await view(letter)).state === "idle", "taken back, its pull request is closed and the task keeps its work");
  await b.until("!document.querySelector('#act-merge').hidden", "Finish to be offered again");
  await b.click("#act-merge"); await b.wait(ASK, 10000); await press("Open the pull request", `${ASK} button`);
  await lineSays("Waits online");
  there("merge", String(pulls().at(-1).number), "squash", "ann");
  await waitFor(async () => (await view(letter)).state === "merged", "the merged one to be finished", 30000);
  await b.until("/was merged online by ann/.test(document.querySelector('#stream').innerText)", "the conversation to say who merged it", 15000);
  ok(fs.existsSync(path.join(repo, "letter.txt")) && fs.existsSync(path.join(repo, "second.txt")), "merged there, the work is in the project's folder and the task is finished by itself");
  await w.shot("finish-online-in.png");

  // A task that changed another project too can't go in so: its page says why, and what to do, before anything is asked.
  const docs = path.join(side, "docs");
  fs.mkdirSync(docs); fs.writeFileSync(path.join(docs, "guide.txt"), "one\n");
  const inDocs = (...args) => execFileSync("git", ["-C", docs, "-c", "user.name=Pat", "-c", "user.email=pat@example.invalid", ...args]);
  inDocs("init", "-q", "-b", "main"); inDocs("add", "-A"); inDocs("commit", "-q", "-m", "first");
  const other = (await post("/api/projects", { path: docs, name: "Docs" })).id;
  await post(`/api/projects/${pid}/together`, { projects: [other] });
  const two = (await post("/api/tasks", { project_id: pid, title: "Change both", mode: "accept-edits", also: [other], prompt: "writenow ../more/docs/guide.txt two" })).id;
  await post(`/api/tasks/${two}/start`);
  await waitFor(async () => { const v = await get(`/api/tasks/${two}`); return v.task.state === "idle" && v.turns.length; }, "the task in both to be done");
  await openTask(two);
  await b.click("[data-tab=\"changes\"]"); await b.wait("#fin-not-online", 10000);
  const told = await b.text("#fin-not-online"), before = pulls().length;
  ok(/^This task also changed the project "Docs"/.test(told) && /choose "It goes into the project"/.test(told), "of a task that changed two projects its page says why it can't go in as a pull request, and the way on", told);
  await b.click("#act-merge");
  await b.until("/several projects can't go in/.test(document.body.innerText) && !document.querySelector('[data-slot=alert-dialog-content]')", "Finish to say the same, and ask nothing", 10000);
  ok(pulls().length === before && (await view(two)).state === "idle" && fs.readFileSync(path.join(docs, "guide.txt"), "utf8") === "one\n", "nothing was sent, and nothing went into either project");
  await w.shot("finish-online-several.png");

  // Turned off with one open: more of it goes to the same pull request, and only another task goes into the project.
  const plan = await make("Write the plan", "plan.txt", "one");
  await post(`/api/tasks/${plan}/merge`, { head: (await view(plan)).head_sha, online: "acme/widget" });
  await waitFor(async () => (await view(plan)).finish_line?.state === "online", "the plan to be sent");
  const number = String((await view(plan)).finish_line.number);
  await post(`/api/projects/${pid}/finish-by`, { online: false });
  await post(`/api/tasks/${plan}/prompt`, { text: "writenow plan2.txt two" });
  await waitFor(async () => { const v = await get(`/api/tasks/${plan}`); return v.task.state === "idle" && v.turns.length === 2; }, "the plan's second turn");
  await openTask(plan);
  await lineSays("An earlier part of it is online");
  ok(/send online/.test(await b.text("#act-merge")), "with the setting off, what came since still goes to its pull request", await b.text("#act-merge"));
  await b.click(`${LINE} [data-line=finish]`); await b.wait(ASK, 10000); await press("Add to it", `${ASK} button`);
  await lineSays("Waits online");

  // Merged into another branch there: the task says so, and the person can stop waiting for it.
  there("onto", number, "next"); there("merge", number, "squash", "ann");
  await lineSays("Merged online, but not into main");
  ok(JSON.stringify(await buttons()) === JSON.stringify([`Open pull request #${number}`, "Finish it again", "Stop waiting for it"]), "one merged into another branch can be finished again or let go", JSON.stringify(await buttons()));
  await w.shot("finish-online-elsewhere.png");
  await b.click(`${LINE} [data-line="online-back"]`);
  await b.gone(LINE, 15000);
  await b.until("/Finish: add to main/.test(document.querySelector('#act-merge')?.innerText)", "Finish to go into the project again");
  ok((await view(plan)).state === "idle", "let go of, the task has its work, and Finish goes into the project as the setting says");

  // GitHub merges it by itself: the choice says what it waits for there, Finish says who merges, and a message to the
  // task's agent stops it until the person lets it go on.
  await settings();
  await b.wait("#ps-by-online", 10000);
  await b.type("#ps-by-online", "rules");
  await b.until("/shows no rules for main/.test(document.querySelector('#ps-by-rules')?.innerText)", "the choice to say that there are no rules", 10000);
  ok(/merged there at once, without waiting/.test(await b.text("#ps-by-rules")), "a branch with no rules on GitHub is merged at once, and the choice says so before it is saved", await b.text("#ps-by-rules"));
  fs.writeFileSync(path.join(side, "rules"), '["REQUIRED_STATUS_CHECKS", "PULL_REQUEST"]');
  await settings();
  await b.wait("#ps-by-online", 10000);
  await b.type("#ps-by-online", "rules");
  await b.until("/the checks it asks for have passed, and somebody has approved it/.test(document.querySelector('#ps-by-rules')?.innerText)", "the choice to say what GitHub waits for", 10000);
  await b.type("#ps-by-hold", "../prices.csv");
  await b.click("#ps-by-save");
  await b.until("/is not a file or a folder of the project/.test(document.querySelector('#ps-by')?.innerText)", "the refusal of a file that is not the project's", 10000);
  await b.type("#ps-by-hold", "prices.csv\ncontracts/");
  await b.evaluate("document.querySelector('#ps-by').scrollIntoView({ block: 'center' })");
  await w.shot("finish-online-rules.png");
  await b.click("#ps-by-save");
  await waitFor(async () => (await get("/api/state")).projects.find((x) => x.id === pid).finish_merge === "rules", "the choice to be saved", 20000);
  await b.click("#ps-close");
  // Work that changes a file which a person merges: the question says so, and GitHub does not merge it by itself.
  const prices = await make("Raise the prices", "prices.csv", "12");
  await openTask(prices);
  await b.until("!document.querySelector('#act-merge').hidden", "Finish to be offered");
  // Before anything is pressed: by the line that says where it stands, on a phone too, and by the Finish under Changes.
  const WHO = "A person merges it online, because it changes prices.csv.";
  for (const [width, height] of [[1440, 900], [390, 844]]) {
    await b.viewport(width, height, width < 641); await b.wait("#t-person-merges", 10000); await b.settle();
    const seen = await b.evaluate("(() => { const r = document.querySelector('#t-person-merges').getBoundingClientRect(); return r.width > 0 && r.left >= 0 && r.right <= innerWidth && r.bottom <= innerHeight; })()");
    ok(seen && await b.text("#t-person-merges") === WHO && await b.evaluate(FITS), `a ready task says that a person merges it, and for which file, at ${width} wide`, await b.text("#t-person-merges"));
    await w.shot(`finish-online-person-merges-${width}.png`);
  }
  await b.viewport();
  await b.click("[data-tab=\"changes\"]"); await b.wait("#fin-person-merges", 10000);
  ok(await b.text("#fin-person-merges") === WHO, "and so it does by the Finish under Changes", await b.text("#fin-person-merges"));
  await b.click("[data-tab=\"session\"]"); await b.settle();
  await b.click("#act-merge"); await b.wait(ASK, 10000);
  const held = await b.text(ASK);
  ok(/It changes prices\.csv, which a person merges in this project/.test(held) && /until somebody merges it there/.test(held) && !/GitHub merges it by itself/.test(held), "work that changes such a file is merged by a person, and the question says why", held);
  await w.shot("finish-online-held-file.png");
  await press("Not yet", `${ASK} button`);
  // Its check failed: the question that sends work online names both ways on too.
  const command = (c) => post(`/api/projects/${pid}/check-command`, { command: c, when: "asked", fix_rounds: 0 });
  await command("exit 1");
  await post(`/api/tasks/${prices}/check`);
  await waitFor(async () => (await get(`/api/tasks/${prices}`)).check?.state === "failed", "the check to fail");
  await b.click("#act-merge"); await b.wait(ASK, 10000);
  const again = await b.text(ASK);
  ok(/check failed on this version\. It can run again first: press “Run the check”/.test(again) && /Or Finish sends the work as it is, although its check failed\./.test(again), "of work whose check failed it says that the check can run again first", again);
  await w.shot("finish-online-failed-check.png");
  await press("Not yet", `${ASK} button`);
  await command("");
  // Sent, the task still says who merges it; once its checks there have passed it needs the person, and says why.
  await b.click("#act-merge"); await b.wait(ASK, 10000); await press("Open the pull request", `${ASK} button`);
  await lineSays("Waits online");
  const priced = String(pulls().at(-1).number);
  ok((await b.text(LINE)).includes(WHO) && !(await get("/api/state")).needs_you.tasks.includes(prices), "sent, it says that a person merges it, and nothing is to be done yet", await b.text(LINE));
  there("say", priced, "checks", "SUCCESS");
  const MINE = "Waits for a person to merge it online, because it changes prices.csv";
  await lineSays(MINE);
  for (const [width, height] of [[1440, 900], [390, 844]]) {
    await b.viewport(width, height, width < 641);
    await openTask(prices); await lineSays(MINE);
    ok(JSON.stringify(await buttons()) === JSON.stringify([`Open pull request #${priced}`, "Take it back"]) && await b.evaluate(FITS), `its page says so and has the way there, and no button that merges it, at ${width} wide`, JSON.stringify(await buttons()));
    await w.shot(`finish-online-person-${width}.png`);
    await b.goto(`${w.url}?needs=${width}`); await w.open("overview");
    const card = `[data-task="${prices}"][data-finish-line=online]`;
    await b.wait(card, 20000);
    const mine = await b.text(card);
    ok(/Waits for you online/.test(mine) && mine.includes(`${MINE}.`) && await b.evaluate(FITS), `and so does Needs you at ${width} wide`, mine);
    await w.shot(`finish-online-person-needs-${width}.png`);
  }
  await b.viewport();
  const note = await make("Write the note", "note.txt", "hello");
  await openTask(note);
  await b.until("!document.querySelector('#act-merge').hidden", "Finish to be offered");
  await b.until("!!document.querySelector('#d-files .f')", "its change to be read", 10000);
  ok(!(await b.evaluate("!!document.querySelector('#t-person-merges')")), "one that changes no such file says nothing of it");
  await b.click("#act-merge"); await b.wait(ASK, 10000);
  ok(/GitHub merges it by itself once the rules of the repository are met, or at once where it has none/.test(await b.text(ASK)), "the question says that GitHub merges it by itself", await b.text(ASK));
  await w.shot("finish-online-rules-ask.png");
  fs.writeFileSync(path.join(side, "state"), "BLOCKED");
  await press("Open the pull request", `${ASK} button`);
  await lineSays("GitHub merges it once its rules are met");
  await waitFor(async () => pulls().at(-1).auto === "squash", "GitHub to be told", 20000);
  await post(`/api/tasks/${note}/prompt`, { text: "say what you wrote" });
  await waitFor(async () => !pulls().at(-1).auto, "GitHub to be told not to", 20000);
  await waitFor(async () => { const v = await get(`/api/tasks/${note}`); return v.task.state === "idle" && v.turns.length === 2; }, "the answer");
  await lineSays("GitHub does not merge it by itself now");
  ok(/you wrote to its agent/.test(await b.text(LINE)) && (await buttons()).includes("Have GitHub merge it"), "written to, it is not merged by itself any more, and the task says why", await b.text(LINE));
  await w.shot("finish-online-held.png");
  await b.click(`${LINE} [data-line="online-rules"]`);
  await lineSays("GitHub merges it once its rules are met");
  await waitFor(async () => pulls().at(-1).auto === "squash", "GitHub to be told again", 20000);
  // Somebody adds to it there: it is not merged by itself until that is in the task and was finished here.
  const its = String(pulls().at(-1).number);
  there("add", its, "theirs.txt", "from bob");
  await lineSays("Somebody added to it online");
  ok(!pulls().at(-1).auto && JSON.stringify(await buttons()) === JSON.stringify([`Open pull request #${its}`, "Bring it up to date", "Take it back"]), "what others added stops it, and the task offers to bring that in", JSON.stringify(await buttons()));
  await w.shot("finish-online-added.png");
  await b.click(`${LINE} [data-line=update]`);
  await b.until(`!!document.querySelector('${LINE} [data-line=finish]')`, "what they added to be in the task", 20000);
  await b.click(`${LINE} [data-line=finish]`); await b.wait(ASK, 10000); await press("Add to it", `${ASK} button`);
  await waitFor(async () => pulls().at(-1).auto === "squash", "GitHub to be told of all of it", 20000);
  there("met", its);
  await waitFor(async () => (await view(note)).state === "merged", "it to be finished once the rules are met", 30000);
  ok(fs.readFileSync(path.join(repo, "note.txt"), "utf8").trim() === "hello", "its rules met, GitHub merged it, and it is in the project");
  ok(fs.existsSync(path.join(repo, "theirs.txt")), "with what was added there and read here");
  fs.rmSync(side, { recursive: true, force: true });
  await w.done();
} catch (e) { fs.rmSync(side, { recursive: true, force: true }); await w.done(e); }
