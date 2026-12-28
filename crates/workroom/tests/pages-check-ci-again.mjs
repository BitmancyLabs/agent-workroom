// seconds: 15
// fits: crates/workroom/web-app/src/views/settings/ProjectCheck.tsx crates/workroom/src/engine/check_ci.rs
// A project that checks in its CI on GitHub can have the CI run what failed once more, as a person sets and sees it:
// the switch is in the project's check settings once the check runs in CI, off until they turn it on; and a check
// that passed only the second time says so in the conversation, with what failed the first time. A check whose push is
// held says so in the task's line.
//   node pages-check-ci-again.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { startWorkroom, waitFor } from "./kitpage.mjs";

// gh is a stand-in on the PATH (fake_gh_again.py says what it does), and the project's remote on GitHub a
// repository beside it.
const side = fs.mkdtempSync(path.join(os.tmpdir(), "pages-check-ci-again-"));
const remote = path.join(side, "remote.git"), bin = path.join(side, "bin"), state = path.join(side, "state");
fs.mkdirSync(bin); fs.mkdirSync(state);
fs.copyFileSync(path.join(path.dirname(fileURLToPath(import.meta.url)), "fake_gh_again.py"), path.join(bin, "gh"));
fs.chmodSync(path.join(bin, "gh"), 0o755);
const w = await startWorkroom("pages-check-ci-again", { env: { PATH: `${bin}:${process.env.PATH}`, FAKE_GH_REMOTE: remote,
  FAKE_GH_LOG: path.join(side, "calls"), FAKE_GH_STATE: state, WORKROOM_MACHINE_COMMANDS: "1", WORKROOM_TEST_CI_LOOK_MS: "200", WORKROOM_TEST_CI_SHOWN_MS: "300" } });
const { b, ok, get, post } = w;
const pid = w.project.id, repo = w.project.path;
const git = (...args) => execFileSync("git", ["-C", repo, ...args]);
const url = "https://github.com/acme/widget.git";
execFileSync("git", ["init", "-q", "--bare", "-b", "main", remote]);
git("config", "user.name", "The Person"); git("config", "user.email", "person@example.invalid");
git("remote", "add", "origin", url); git("config", `url.${remote}.insteadOf`, url);
git("push", "-q", "origin", "main"); git("branch", "--set-upstream-to=origin/main", "main");
const project = async () => (await get("/api/state")).projects.find((x) => x.id === pid);
const there = (css) => b.evaluate(`!!document.querySelector('${css}')`);
const on = (css) => b.evaluate(`document.querySelector('${css}').checked`);

try {
  await w.open("tasks");
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-check-command", 10000);
  ok(!(await there("#ps-check-ci-again")), "a check that runs on this machine has no switch for running in CI once more");
  await b.type("#ps-check-command", "sh check.sh");
  await b.click("#ps-check-ci");
  await b.wait("#ps-check-ci-again", 5000);
  const row = await b.evaluate("document.querySelector('#ps-check-ci-again').closest('.setting').innerText");
  ok(await on("#ps-check-ci-again") === false && /Run what failed in CI once more/.test(row) && /names a file the task changed/.test(row)
    && /still says what failed the first time/.test(row) && /What it costs/.test(row) && /Both runs together have the time a check may take/.test(row),
    "with the check in the project's CI, the settings offer to have what failed run once more: off, and they say what it does and what it costs", row);
  await b.click("#ps-check-save");
  await waitFor(async () => (await project())?.check_ci === "github", "the check in CI to be saved", 10000);
  ok((await project()).check_ci_again === "", "saving the check in CI turns nothing more on");
  // The saved settings are shown before the next click: one made before that would be lost.
  await b.until("document.querySelector('#ps-check-save')?.disabled === true && document.querySelector('#ps-check-ci')?.checked === true", "the saved check to be shown", 10000);
  await b.click("#ps-check-ci-again");
  await b.click("#ps-check-save");
  await waitFor(async () => (await project())?.check_ci_again === "once", "once more to be saved", 10000);
  ok(await on("#ps-check-ci-again") === true, "the person turns it on, and it stays on in the settings");
  for (const width of [1280, 390]) {
    await b.viewport(width, 844, width < 641); await b.settle();
    ok(await w.fits(), `the check's settings fit at ${width} px`);
  }
  await w.shot("check-ci-again-settings.png");
  await b.viewport(1280, 844, false);

  // GitHub refuses the ask for a right the key lacks: beside the switch it says so, and the bell has one notification.
  await post(`/api/projects/${pid}/check-command`, { command: "sh check.sh", fix_rounds: 0 });
  const no = (await post("/api/tasks", { project_id: pid, title: "Refused", prompt: "writenow calc.txt refused", mode: "accept-edits" })).id;
  await post(`/api/tasks/${no}/start`);
  await b.until(`/^GitHub refused this the last time, .*The key that gh uses on this computer .*"Actions: Read and write" for acme.widget/.test(document.querySelector("#ps-check-ci-again-refused")?.textContent ?? "")`,
    "the refusal beside the open setting", 60000);
  ok(await on("#ps-check-ci-again") === true, "after a refused ask the settings say so beside the switch, with what the key needs, and the switch stays on");
  for (const width of [1280, 390]) {
    await b.viewport(width, 844, width < 641); await b.settle();
    ok(await w.fits(), `the refusal beside the setting fits at ${width} px`);
  }
  await w.shot("check-ci-again-refused.png");
  await b.viewport(1280, 844, false);
  const told = (await get("/api/notices")).notices.filter((n) => /GitHub refused to run what failed in CI once more/.test(n.title));
  ok(told.length === 1 && told[0].open === `project/${pid}`, "and one notification tells of it, which opens the project", JSON.stringify(told));

  // A task whose check fails in CI with a line that names no file the task changed: it is run once more and passes.
  const id = (await post("/api/tasks", { project_id: pid, title: "Calc", prompt: "writenow calc.txt flaky", mode: "accept-edits" })).id;
  await post(`/api/tasks/${id}/start`);
  await b.goto(`${w.url}#task-${id}`); await b.wait("#stream", 20000);
  await b.until(`/The check passed/.test(document.querySelector('#stream')?.innerText ?? "")`, "the check's line in the conversation", 60000);
  const line = await b.evaluate(`[...document.querySelectorAll('#stream *')].map((e) => e.innerText ?? "").filter((t) => /^✓ The check passed/.test(t)).sort((x, y) => x.length - y.length)[0] ?? ""`);
  ok(/^✓ The check passed: only the second time\. The first time, 1 check did not pass \(page\), and the project's CI ran it once more/.test(line),
    "a check that passed only when run once more says so in the conversation, and what failed the first time", line);
  for (const width of [1280, 390]) {
    await b.viewport(width, 844, width < 641); await b.settle();
    ok(await w.fits(), `the task with that check fits at ${width} px`);
  }
  await w.shot("check-ci-again-task.png");
  await b.viewport(1280, 844, false);
  await b.goto(`${w.url}#tasks`);
  await b.wait(`#project-table tr[data-project="${pid}"] .project-settings-open`, 20000);
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-check-ci-again", 10000);
  await b.until("!document.querySelector('#ps-check-ci-again-refused')", "the refusal to go, now that GitHub took an ask", 10000);

  // While the person's push hook holds the work back, the task's line says so, and no more once the hook lets go.
  await b.viewport(1280, 844, false);
  const held = path.join(side, "hold-push"), hook = path.join(repo, ".git", "hooks", "pre-push");
  fs.writeFileSync(held, "");
  fs.writeFileSync(hook, `#!/bin/sh\nwhile [ -e '${held}' ]; do sleep 0.05; done\n`, { mode: 0o755 });
  const sends = (await post("/api/tasks", { project_id: pid, title: "Held push", prompt: "writenow calc.txt before", mode: "accept-edits" })).id;
  await post(`/api/tasks/${sends}/start`);
  await b.goto(`${w.url}#task-${sends}`); await b.wait("#stream", 20000);
  const words = "sending the work online (your push hooks run first), since ";
  await b.until(`document.querySelector("#t-check")?.textContent.includes(${JSON.stringify(words)})`, "the held push in the task's line", 60000);
  ok(/^check running: /.test(await b.text("#t-check")), "a check whose push is held says on the task's page that it sends the work, and since when", await b.text("#t-check"));
  await w.shot("check-ci-stretch.png");
  fs.rmSync(held);
  await b.until(`/check passed/.test(document.querySelector("#t-check")?.textContent ?? "")`, "the check to pass", 60000);
  ok(!(await b.text("#t-check")).includes("sending the work"), "let go, the line says how the check ended and no more of the push", await b.text("#t-check"));
} catch (e) { fs.rmSync(side, { recursive: true, force: true }); await w.done(e); }
fs.rmSync(side, { recursive: true, force: true });
await w.done();
