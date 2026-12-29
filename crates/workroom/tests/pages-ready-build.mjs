// seconds: 20
// fits: crates/workroom/src/engine/ready.rs crates/workroom/web-app/src/views/settings/ProjectCheck.tsx
// A build made ready for new tasks, as a person sets it up and sees it: the command in the project's settings, how the
// build went (one that fails, then one that works), what a new task says of it, and what a run says that waits for its copy.
//   node pages-ready-build.mjs WORKROOM [PICTURE-FOLDER]
import { execFileSync } from "node:child_process";
import { existsSync, rmSync, writeFileSync } from "node:fs";
import { startWorkroom, waitFor } from "./kitpage.mjs";

// While these files are there the copying of a build stands still after a piece (64 files), ahead and for a run.
const w = await startWorkroom("pages-ready-build", { env: (base) => ({ WORKROOM_TEST_SLOW_AHEAD: `${base}/ahead`, WORKROOM_TEST_SLOW_AHEAD_REST: `${base}/rest` }) });
const { b, ok, get, post } = w;
const pid = w.project.id;
const project = async () => (await get("/api/state")).projects.find((x) => x.id === pid);

try {
  const git = (...words) => execFileSync("git", ["-C", w.project.path, "-c", "user.name=t", "-c", "user.email=t@example.invalid", ...words]);
  writeFileSync(`${w.project.path}/.gitignore`, "out/\n");
  git("add", ".gitignore"); git("commit", "-qm", "what is built is left out");

  await w.open("tasks");
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-check-ready", 10000);
  ok(/The check above never uses it/.test(await b.text("#ps-check")) && !(await b.evaluate(`!!document.querySelector("#ps-check-ready-said")`)),
    "the settings say what it is for, and nothing of a build where none is asked for", await b.text("#ps-check"));
  await b.type("#ps-check-ready", "echo no such luck; exit 3");
  await b.click("#ps-check-save");
  await b.until(`/^Nothing is built yet: agents run tests of their own only/.test(document.querySelector("#ps-check-ready-said")?.textContent ?? "")`, "what it is still missing", 10000);
  ok(!(await project()).ready_said, "with no check nothing would use it, so nothing is built and the settings say so");
  const afAt = `${w.base}/af-at`, afGo = `${w.base}/af-go`;
  await post(`/api/projects/${pid}/after-finish`, { command: `touch '${afAt}'; until test -e '${afGo}'; do sleep 0.05; done; rm '${afAt}' '${afGo}'` });
  const ship = (await post("/api/tasks", { project_id: pid, title: "Ship", prompt: "writenow shipped.txt yes" })).id;
  await post(`/api/tasks/${ship}/start`);
  await waitFor(async () => (await get(`/api/tasks/${ship}`)).task.state === "idle", "the ship task to end");
  await post(`/api/tasks/${ship}/merge`, { head: (await get(`/api/tasks/${ship}/diff`)).head });
  await waitFor(async () => existsSync(afAt), "the command after Finish to stand at the gate");
  await b.type("#ps-check-quick", "true");
  await b.click("#ps-check-save");
  await b.until(`/^Not built yet: Workroom does it in the background, after the commands that wait already, and not while this project's command after Finish runs\\.$/.test(document.querySelector("#ps-check-ready-said")?.textContent ?? "")`, "the held sentence", 10000);
  writeFileSync(afGo, "");
  await b.until(`/^The last build did not work: it ended with 3/.test(document.querySelector("#ps-check-ready-said")?.textContent ?? "")`, "the build that failed", 40000);
  ok(await b.evaluate(`(() => { const d = document.querySelector("#ps-check-ready-said details"); return !d.open && /no such luck/.test(d.querySelector("pre").textContent); })()`),
    "a build that fails says so in the open settings by itself, with what it printed folded under it", await b.text("#ps-check-ready-said"));
  await w.shot("ready-build-failed.png");

  await b.type("#ps-check-ready", "mkdir -p out && touch $(seq -f out/%g 200) && echo built > out/all");
  await b.click("#ps-check-save");
  await b.until(`/^Ready: built .* in \\d+ s, 1 MB\\. New tasks start from a copy of it\\.$/.test(document.querySelector("#ps-check-ready-said")?.textContent ?? "")`, "the build", 40000);
  ok((await project()).quick_check === "true", "one that works says when it was built, how long it took and its size, and the other fields stay as they were");
  await w.shot("ready-build-made.png");

  const id = (await post("/api/tasks", { project_id: pid, title: "Uses it", prompt: 'wr run_check {"command": "cat out/all"}', mode: "accept-edits" })).id;
  await post(`/api/tasks/${id}/start`);
  await b.goto(`${w.url}#task-${id}`);
  await b.until(`/test runs start from a copy of the project's ready-made build/.test(document.querySelector("#stream")?.textContent ?? "")`, "the task to say so", 40000);
  await waitFor(async () => (await get(`/api/tasks/${id}`)).task.state === "idle", "the turn to end");
  ok((await get(`/api/tasks/${id}`)).events.some((e) => e.kind === "say" && /passed/.test(e.data.text) && /built/.test(e.data.text)), "a new task's conversation says that its test runs start from a copy, and they do");
  await w.shot("ready-build-task.png");

  for (const f of ["ahead", "rest"]) writeFileSync(`${w.base}/${f}`, "");
  const slow = (await post("/api/tasks", { project_id: pid, title: "Waits for it", prompt: 'wrs [["run_check", {"command": "cat out/all"}]]\nwrs [["wait_for", {"run": 1, "seconds": 60}]]', mode: "accept-edits" })).id;
  await post(`/api/tasks/${slow}/start`);
  await b.goto(`${w.url}#task-${slow}`);
  await b.until(`/asked for a check: it waits for this task’s copy of the ready-made build/.test(document.querySelector("#stream")?.textContent ?? "")`, "the wait to be said", 40000);
  await w.shot("ready-build-waits.png");
  for (const f of ["ahead", "rest"]) rmSync(`${w.base}/${f}`);
  await b.until(`/checked its work: all good/.test(document.querySelector("#stream")?.textContent ?? "")`, "the run to go on", 40000);
  ok(!/it waits for/.test(await b.text("#stream")), "a run whose copy is not whole yet says that it waits for it, and then runs", await b.text("#stream"));

  // The kept build is damaged, and the command fails by now: the one in its place fails too.
  await post(`/api/projects/${pid}/check-command`, { command: "", quick: "true", ready: "exit 4" });
  const said = async () => JSON.parse((await project()).ready_said);
  await waitFor(async () => /ended with 4/.test((await said()).why ?? ""), "the build that fails");
  writeFileSync(`${w.base}/data/check-builds/s${pid}/build/out/all`, "other\n");
  const finds = (await post("/api/tasks", { project_id: pid, title: "Finds the damage", prompt: 'wr run_check {"command": "test -e x || true"}', mode: "accept-edits" })).id;
  await post(`/api/tasks/${finds}/start`);
  await waitFor(async () => { const s = await said(); return s.damaged && s.commit; }, "the one in its place to fail");
  await w.open("tasks");
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.until(`/ended with 4.*Workroom tries again after .*\\d:\\d\\d.*, or when the project changes\\.$/.test(document.querySelector("#ps-check-ready-said p")?.textContent ?? "")`, "when it tries again", 10000);
  ok(!/the one before/.test(await b.text("#ps-check-ready-said")), "where a damaged build could not be replaced the settings say when Workroom tries again, and of no build before it", await b.text("#ps-check-ready-said"));
  await w.shot("ready-build-damaged.png");
} catch (e) { await w.done(e); }
await w.done();
