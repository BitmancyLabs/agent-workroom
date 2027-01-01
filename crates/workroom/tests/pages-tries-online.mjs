// seconds: 15
// fits: crates/workroom/web-app/src/task/FinishBar.tsx crates/workroom/web-app/src/task/TaskView.tsx crates/workroom/web-app/src/task/offers.ts crates/workroom/tests/fake_gh_pulls.py
// Attempts in a project whose finished work goes online as a pull request: before the choice an attempt offers "Keep this
// one" where Finish stands and says nothing of a pull request; the one that is kept is finished as any task there is.
//   node pages-tries-online.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { startWorkroom, waitFor } from "./kitpage.mjs";

// gh is a stand-in on the PATH; its folder is GitHub (fake_gh_pulls.py says what can be done there).
const side = fs.mkdtempSync(path.join(os.tmpdir(), "pages-tries-online-")), bin = path.join(side, "bin");
const fake = path.join(path.dirname(fileURLToPath(import.meta.url)), "fake_gh_pulls.py");
fs.mkdirSync(bin);
fs.writeFileSync(path.join(bin, "gh"), `#!/bin/sh\nexec python3 '${fake}' '${side}' gh "$@"\n`, { mode: 0o755 });
const w = await startWorkroom("pages-tries-online", { env: { PATH: `${bin}:${process.env.PATH}`, WORKROOM_MACHINE_COMMANDS: "1", WORKROOM_TEST_PULL_LOOK_MS: "200" } });
const { b, ok, get, post } = w;
const pid = w.project.id, ASK = "[data-slot=alert-dialog-content]";
const git = (...args) => execFileSync("git", ["-C", w.project.path, ...args]);
const pulls = () => { try { return JSON.parse(fs.readFileSync(path.join(side, "pulls.json"), "utf8")); } catch { return []; } };
const seen = (css) => b.evaluate(`!!document.querySelector(${JSON.stringify(css)})?.offsetParent`);

try {
  const online = path.join(side, "online.git"), url = "https://github.com/acme/widget.git";
  execFileSync("git", ["init", "-q", "--bare", "-b", "main", online]);
  git("remote", "add", "origin", url); git("config", `url.${online}.insteadOf`, url);
  git("push", "-q", "-u", "origin", "main");
  await post(`/api/projects/${pid}/finish-by`, { online: true, rules: false });

  const made = await post(`/api/projects/${pid}/tries`, { title: "Write the letter", prompt: "writenow letter.txt dear", mode: "accept-edits", attempts: [{ kind: "claude" }, { kind: "claude" }] });
  const at = `/api/projects/${pid}/tries/${made.id}`, [a] = made.attempts.map((x) => x.task);
  await post(`${at}/start`);
  await waitFor(async () => (await get(at)).try?.choose, "both to end");
  await b.goto(`${w.url}#task-${a}`);
  await b.wait(`#t-key[data-id="${a}"]`, 20000);
  await b.until("!!document.querySelector('#act-keep')?.offsetParent", "Keep this one to be offered", 20000);
  ok((await b.text("#act-keep")) === "Keep this one" && !(await seen("#act-merge")), "an attempt offers Keep this one where Finish stands");
  const details = await b.text("#main");
  await b.click('[data-tab="changes"]');
  await b.wait(".finish-bar", 10000);
  await b.until("/1 file changed/.test(document.querySelector('#diff-head')?.innerText ?? '')", "the change", 20000);
  const changes = await b.text("#main");
  ok(/Keep this one/.test(await b.text(".finish-bar")) && !/pull request|send online/i.test(details + changes), "and says nothing of a pull request before it is kept", await b.text(".finish-bar"));
  await w.shot("tries-online-open.png");
  const head = (await get(`/api/tasks/${a}/diff`)).head;
  const no = await post(`/api/tasks/${a}/merge`, { head }).then(() => "", (e) => e.message);
  ok(/Not finished: this task is one of 2 attempts/.test(no) && !/pull request/.test(no) && pulls().length === 0, "asked for all the same, nothing is sent online, and the words are about the choice", no);

  await b.click("#fin-keep");
  await w.answer("Keep this one");
  await b.until("/send online/.test(document.querySelector('.finish-bar')?.innerText ?? '') || /^Finish/.test(document.querySelector('#fin-merge')?.innerText ?? '')", "Finish to be offered", 20000);
  await b.click("#fin-merge"); await b.wait(ASK, 10000);
  ok(/Send this task's work to acme\/widget\?/.test(await b.text(ASK)), "once it is kept, Finish asks to send it online");
  await w.answer("Open the pull request");
  await b.until("/Waits online/.test(document.querySelector('[data-place-in-line]')?.innerText ?? '')", "it to wait online", 20000);
  ok(pulls().length === 1, "and its pull request is opened, the one of the kept attempt alone");
  execFileSync("python3", [fake, side, "merge", String(pulls()[0].number)]);
  await waitFor(async () => (await get(`/api/tasks/${a}`)).task.state === "merged", "it to be finished", 30000);
  ok(true, "merged there, it is finished");
} catch (e) { fs.rmSync(side, { recursive: true, force: true }); await w.done(e); }
fs.rmSync(side, { recursive: true, force: true });
await w.done();
