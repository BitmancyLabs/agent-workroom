// seconds: 20
// The project's base behind its remote branch, as a person meets it: a task's conversation says a newer version is
// online, with a button that gets it; pressed, the project's main moves forward to origin's (a fast-forward, files and
// all), the task is updated from it, the conversation says so, and the button goes. Where work finished here and the
// newest version changed the same file, the page asks first, and sets that work aside. And Finish where main has newer
// work on the same file: one press has the agent combine the two, and Finish then goes through. Checked in git and the
// API.
//   node pages-base.mjs WORKROOM [PICTURE-FOLDER]
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import { git, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-base");
const { b, ok, get, post } = w;
const pid = w.project.id;

try {
  // origin: a bare repository the project follows; a second clone of it pushes two more commits.
  const origin = `${w.base}/origin.git`;
  git(w.base, "init", "-q", "--bare", "-b", "main", origin);
  git(w.repo, "remote", "add", "origin", origin);
  git(w.repo, "push", "-q", "-u", "origin", "main");
  const seed = `${w.base}/seed`;
  git(w.base, "clone", "-q", origin, seed);
  for (const n of [1, 2]) {
    fs.writeFileSync(`${seed}/from-origin-${n}.txt`, `${n}\n`);
    git(seed, "add", "-A"); git(seed, "commit", "-q", "-m", `more ${n}`);
  }
  git(seed, "push", "-q", "origin", "main");
  const tip = git(origin, "rev-parse", "main").trim();
  const before = git(w.repo, "rev-parse", "main").trim();

  const t = (await post("/api/tasks", { project_id: pid, title: "Behind", prompt: "say hello" })).id;
  await post(`/api/tasks/${t}/start`);
  await b.goto(`${w.url}#task-${t}`);
  await b.wait(".behind .base-update", 30000);
  ok(/A newer version of this project is online, with 2 changes/.test(await b.text(".behind .said-line")) && await b.text(".behind .base-update") === "Get the newest version"
    && !/origin|main|commit/.test(await b.text(".behind .said-line")),
    "the conversation says a newer version is online, in plain words, with a button that gets it", await b.text(".behind"));
  ok(git(w.repo, "rev-parse", "main").trim() === before, "nothing moved before the person pressed it");
  await waitFor(async () => (await get(`/api/tasks/${t}`)).task.state === "idle", "the task's first turn to end");
  await w.shot("base-behind.png");

  await b.click(".behind .base-update");
  await waitFor(async () => (await get(`/api/tasks/${t}`)).events.some((e) => e.kind === "note" && e.data?.base_updated), "the note that main was brought up to date");
  ok(git(w.repo, "rev-parse", "main").trim() === tip && fs.existsSync(`${w.repo}/from-origin-2.txt`) && git(w.repo, "status", "--porcelain").trim() === "",
    "pressed, the project's main is origin's, with its files, and nothing is left changed", git(w.repo, "status", "--porcelain"));
  const v = await get(`/api/tasks/${t}`);
  ok(v.task.base_sha === tip, "the task was updated from the newest main", `${v.task.base_sha} ${tip}`);
  await b.until("!document.querySelector('.behind .base-update')", "the button to go once the base is up to date", 10000);
  ok(/Brought in the newest version: 2 changes/.test(await b.text("#stream")) && /This task is on the newest version too/.test(await b.text("#stream")),
    "the conversation says what was done, and the button is gone", await b.text("#stream"));
  await w.shot("base-updated.png");

  // A task whose turn runs is brought up to date in place, without a stop or a new task: Update from main is offered
  // while it works, waits for the turn to end, and is made then. The conversation says each.
  const r = (await post("/api/tasks", { project_id: pid, title: "Busy", prompt: "waitfor go\nsay first done" })).id;
  await post(`/api/tasks/${r}/start`);
  await b.goto(`${w.url}#task-${r}`);
  await b.until("document.querySelector('#act-update')?.textContent === 'Update from main after this turn' && !document.querySelector('#act-update').hidden",
    "Update from main to be offered while the turn runs", 20000);
  // Update is offered before the agent has started. Notes in a row share one line, which shows the latest: pressed so
  // early, "Agent started" would take the place of the line looked for below. Its first words end that row.
  await b.until("/turn 1 of this conversation/.test(document.querySelector('#stream').innerText)", "the agent's first words", 20000);
  fs.writeFileSync(`${w.repo}/came-later.txt`, "later\n");
  git(w.repo, "add", "-A"); git(w.repo, "commit", "-q", "-m", "came later");
  const later = git(w.repo, "rev-parse", "main").trim();
  ok((await get(`/api/tasks/${r}`)).task.state === "working", "the turn still runs when the person presses it");
  await w.shot("update-while-working.png");
  await b.click("#act-update");
  await b.until("document.querySelector('#act-update')?.textContent === 'Update from main waits for this turn'", "the button to say the update waits", 10000);
  // The button follows the task and the line follows the conversation: either may reach the page first.
  await b.until("/Update from main waits for this turn to end/.test(document.querySelector('#stream').innerText)", "the conversation to say the update waits", 10000).catch(() => {});
  ok(/Update from main waits for this turn to end/.test(await b.text("#stream")), "the conversation says the update waits for the turn to end", await b.text("#stream"));
  ok((await get(`/api/tasks/${r}`)).task.base_sha !== later, "and it does wait: nothing is brought in while the turn runs");
  await w.go(r);
  await waitFor(async () => { const x = await get(`/api/tasks/${r}`); return x.task.state === "idle" && x.task.base_sha === later; }, "the update to be made when the turn ends", 60000);
  await b.until("/Merged main into the task's branch/.test(document.querySelector('#stream').innerText)", "the conversation to say the update was made", 10000);
  await b.until("document.querySelector('#act-update')?.textContent === 'Update from main'", "Update to be offered as before", 10000).catch(() => {});
  ok(fs.existsSync(`${(await get(`/api/tasks/${r}`)).task.worktree}/came-later.txt`) && await b.text("#act-update") === "Update from main",
    "when the turn ended, the task's work copy got the newer main, and Update is offered as before", await b.text("#act-update"));

  // A note written before notes carried what their button needs (a task from an older Workroom) gets the button too.
  const stale = "This project's main is 3 changes behind origin's main (fetched just now). The work starts from the older copy; update the project's main to start from the newest.";
  await w.restart((home) => execFileSync("python3", ["-c",
    "import sqlite3,sys,json; c=sqlite3.connect(sys.argv[1]); ts=c.execute('SELECT MAX(ts) FROM events').fetchone()[0]; "
    + "c.execute(\"INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (?, ?, 0, 'note', ?)\", (ts, int(sys.argv[2]), json.dumps({'text': sys.argv[3], 'warn': True}))); c.commit()",
    `${home}/workroom.db`, String(r), stale]));
  // origin moves on from the project's main (pushed there first), by one commit the project has not fetched.
  git(w.repo, "push", "-q", "origin", "main");
  git(seed, "pull", "-q", "--ff-only", "origin", "main");
  fs.writeFileSync(`${seed}/from-origin-3.txt`, "3\n");
  git(seed, "add", "-A"); git(seed, "commit", "-q", "-m", "more 3"); git(seed, "push", "-q", "origin", "main");
  const tip3 = git(origin, "rev-parse", "main").trim();
  await b.reload();
  await b.until("[...document.querySelectorAll('.behind')].some((n) => /3 changes behind/.test(n.innerText) && n.querySelector('.base-update'))",
    "the older note to have its button", 20000);
  ok(await b.evaluate("[...document.querySelectorAll('.behind')].find((n) => /3 changes behind/.test(n.innerText)).querySelector('.base-update').textContent") === "Get the newest version",
    "a note from an older Workroom, without the button's data, has the button too");
  await b.evaluate("[...document.querySelectorAll('.behind')].find((n) => /3 changes behind/.test(n.innerText)).querySelector('.base-update').click()");
  await waitFor(async () => (await get(`/api/tasks/${r}`)).task.base_sha === tip3, "the older note's button to update main and the task", 30000);
  ok(git(w.repo, "rev-parse", "main").trim() === tip3 && fs.existsSync(`${(await get(`/api/tasks/${r}`)).task.worktree}/from-origin-3.txt`),
    "pressed, it brings the project's main up to date with origin's, and the task from it", git(w.repo, "log", "--oneline", "-3"));

  // Work finished here that is not online, and a newest version that changed the same file another way: nothing can be
  // joined, so the page asks. "Leave it as it is" changes nothing; the other answer takes the newest version, keeps the
  // finished work on a branch, and brings the task along, which was started from the old copy.
  fs.writeFileSync(`${w.repo}/from-origin-3.txt`, "finished here\n");
  git(w.repo, "add", "-A"); git(w.repo, "commit", "-q", "-m", "Merge task T7: tidy the third file (Workroom)");
  const own = git(w.repo, "rev-parse", "main").trim();
  fs.writeFileSync(`${seed}/from-origin-3.txt`, "changed online\n");
  git(seed, "add", "-A"); git(seed, "commit", "-q", "-m", "third, online"); git(seed, "push", "-q", "origin", "main");
  const tip4 = git(origin, "rev-parse", "main").trim();
  const c = (await post("/api/tasks", { project_id: pid, title: "Clash", prompt: "say hello" })).id;
  await post(`/api/tasks/${c}/start`);
  await b.goto(`${w.url}#task-${c}`);
  await b.wait(".behind .base-update", 30000);
  await waitFor(async () => (await get(`/api/tasks/${c}`)).task.state === "idle", "the task's turn to end");
  await b.click(".behind .base-update");
  await b.wait('[role="alertdialog"]', 20000);
  const asked = await b.text('[role="alertdialog"]');
  ok(/tidy the third file/.test(asked) && !/Merge task T7/.test(asked) && /from-origin-3\.txt/.test(asked) && /set aside, not deleted/.test(asked),
    "the page asks before the newest version takes the place of finished work, and names that work and the file", asked);
  await w.shot("base-clash.png");
  ok(await b.text('[role="alertdialog"] button:first-of-type') === "Leave it as it is" && await b.text('[role="alertdialog"] button:last-of-type') === "Use the newest version",
    "the question's two answers say what each does");
  await b.click('[role="alertdialog"] button:first-of-type');
  await b.until(`!document.querySelector('[role="alertdialog"]')`, "the question to close", 10000);
  ok(git(w.repo, "rev-parse", "main").trim() === own && git(w.repo, "status", "--porcelain").trim() === "", "left as it is, nothing changed");
  await b.until("!document.querySelector('.behind .base-update').disabled", "the button to be there again", 10000);
  await b.click(".behind .base-update");
  await b.wait('[role="alertdialog"]', 20000);
  await b.click('[role="alertdialog"] button:last-of-type');
  await waitFor(async () => (await get(`/api/tasks/${c}`)).task.base_sha === tip4, "the task to be on the newest version", 30000);
  const moved = await get(`/api/tasks/${c}`);
  ok(git(w.repo, "rev-parse", "main").trim() === tip4 && git(w.repo, "rev-parse", `kept/main-${own.slice(0, 7)}`).trim() === own
    && fs.readFileSync(`${moved.task.worktree}/from-origin-3.txt`, "utf8") === "changed online\n" && moved.task.state === "idle",
    "chosen, the project and the task are on the newest version, and the finished work is kept", git(w.repo, "log", "--oneline", "--all", "-6"));
  await b.until("!document.querySelector('.behind .base-update')", "the button to go", 10000);
  ok(/set aside, not deleted/.test(await b.text("#stream")), "the conversation says where the finished work is", await b.text("#stream"));
  await w.shot("base-set-aside.png");

  // Finish, where the project got newer work on the file the task changed: the page says so and offers to have the
  // agent combine the two, in the same place. "Not now" changes nothing; the other answer starts the agent, and Finish
  // goes through after it. The same at every size.
  const f = (await post("/api/tasks", { project_id: pid, title: "Combine", prompt: "onclash both.txt both-sides\nwritenow both.txt task-side" })).id;
  await post(`/api/tasks/${f}/start`);
  await waitFor(async () => { const x = await get(`/api/tasks/${f}`); return x.task.state === "idle" && x.turns.length === 1; }, "the task's work");
  fs.writeFileSync(`${w.repo}/both.txt`, "main-side\n");
  git(w.repo, "add", "-A"); git(w.repo, "commit", "-q", "-m", "main writes the same file");
  const mainSide = git(w.repo, "rev-parse", "main").trim();
  const ASK = '[role="alertdialog"]';
  // Finish pressed, its own question answered with yes, and what comes after it.
  const finish = async () => {
    await b.until("!!document.querySelector('#act-merge') && !document.querySelector('#act-merge').hidden", "Finish to be offered", 20000);
    await b.click("#act-merge");
    await b.wait(ASK, 20000);
    await b.click(`${ASK} button:last-of-type`);
  };
  const combine = "/Newer work changed the same file/.test(document.querySelector('[role=\"alertdialog\"]')?.innerText ?? '')";
  await b.goto(`${w.url}#task-${f}`);
  for (const [width, height] of [[1440, 900], [950, 865], [710, 865], [390, 844]]) {
    await b.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 2, mobile: false });
    await b.reload();
    if (!(await b.evaluate("(() => { const e = document.querySelector('#act-merge'); return !!e && e.getBoundingClientRect().width > 0; })()"))) await b.settle();
    await finish();
    await b.until(combine, `the question at ${width}`, 20000);
    const inside = await b.evaluate(`(() => { const r = document.querySelector('${ASK}').getBoundingClientRect(); return r.left >= 0 && r.right <= innerWidth && r.top >= 0 && r.bottom <= innerHeight; })()`);
    const said = await b.text(ASK);
    ok(inside && await w.fits() && /both\.txt/.test(said) && /Nothing was added to main/.test(said) && !/conflict|branch|merge/i.test(said)
      && await b.text(`${ASK} button:last-of-type`) === "Let the agent combine them",
      `at ${width} px, Finish says newer work changed the same file, and offers to have the agent combine the two`, said);
    await w.shot(`finish-combine-${width}.png`);
    if (width !== 390) {
      await b.click(`${ASK} button:first-of-type`);
      await b.until(`!document.querySelector('${ASK}')`, "the question to close", 10000);
    }
  }
  ok(git(w.repo, "rev-parse", "main").trim() === mainSide && (await get(`/api/tasks/${f}`)).turns.length === 1, "Not now changes nothing and starts nothing");
  await b.click(`${ASK} button:last-of-type`);
  await waitFor(async () => { const x = await get(`/api/tasks/${f}`); return x.task.state === "idle" && x.turns.length === 2 && x.turns[1].state === "done"; }, "the agent to combine the two");
  await b.until("/The agent is combining the two versions/.test(document.querySelector('#stream').innerText)", "the conversation to say what the agent does", 10000);
  await w.shot("combined-390.png");
  await b.send("Emulation.setDeviceMetricsOverride", { width: 950, height: 865, deviceScaleFactor: 2, mobile: false });
  await b.reload();
  await finish();
  await waitFor(async () => (await get(`/api/tasks/${f}`)).task.state === "merged", "Finish to go through", 30000);
  ok(fs.readFileSync(`${w.repo}/both.txt`, "utf8") === "both-sides\n", "after it, Finish goes through, with both kept");
  await b.settle();
  await w.shot("combined-finished.png");
} catch (e) { await w.done(e); }
await w.done();
