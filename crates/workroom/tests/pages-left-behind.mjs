// seconds: 35
// fits: crates/workroom/web-app/src/task/finish.tsx crates/workroom/src/engine/not_kept.rs crates/workroom/src/engine/finish_line.rs
// A turn whose work Workroom could not bring back, as a person meets it: the conversation says what helps, and the
// question before Finish says first that not all is in it and where the rest is. "Not yet" changes nothing; going on
// finishes the task. On a wide and a narrow window.
//   node pages-left-behind.mjs WORKROOM [PICTURE-FOLDER]
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { startWorkroom, waitFor } from "./kitpage.mjs";

// gh is a stand-in on the PATH; its folder is GitHub (fake_gh_pulls.py). Nothing is sent there.
const side = fs.mkdtempSync(path.join(os.tmpdir(), "pages-left-behind-")), bin = path.join(side, "bin"), hub = path.join(side, "online.git");
fs.mkdirSync(bin);
fs.writeFileSync(path.join(bin, "gh"), `#!/bin/sh\nexec python3 '${path.join(path.dirname(fileURLToPath(import.meta.url)), "fake_gh_pulls.py")}' '${side}' gh "$@"\n`, { mode: 0o755 });
const w = await startWorkroom("pages-left-behind", { env: { PATH: `${bin}:${process.env.PATH}`, WORKROOM_MACHINE_COMMANDS: "1" } });
const { b, ok, get, post } = w;
const git = (...args) => execFileSync("git", ["-C", w.project.path, ...args]);
execFileSync("git", ["init", "-q", "--bare", "-b", "main", hub]);
git("config", "user.name", "Pat"); git("config", "user.email", "pat@example.invalid");
git("remote", "add", "origin", "https://github.com/acme/widget.git"); git("config", `url.${hub}.insteadOf`, "https://github.com/acme/widget.git");
const online = async (on) => { git("push", "-q", "-u", "origin", "main"); await post(`/api/projects/${w.project.id}/finish-by`, { online: on }); };
const ASK = "[data-slot=alert-dialog-content]";
const SHUT = "helper mkdir shut && chmod 000 shut";
const LEFT = /Not all of what the agent wrote was brought back \(.*shut.*\)\. Those files are in (\S+)\. /;
const stream = (words) => b.until(`${words}.test(document.querySelector('#stream')?.innerText ?? '')`, `the conversation to say ${words}`, 15000);

try {
  for (const [name, width, height, phone] of [["wide", 1440, 900, false], ["narrow", 390, 844, true]]) {
    await b.viewport(width, height, phone);
    const make = async (title, ...prompts) => {
      const [prompt, ...more] = prompts;
      const id = (await post("/api/tasks", { project_id: w.project.id, title: `${title}, ${name}`, prompt, mode: "accept-edits" })).id;
      const rests = (n) => waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length === n; }, "the turn to end");
      await post(`/api/tasks/${id}/start`);
      await rests(1);
      for (const [i, text] of more.entries()) { await post(`/api/tasks/${id}/prompt`, { text }); await rests(i + 2); }
      return id;
    };
    // Finish, pressed on the task's page: what it asks.
    const asks = async (id) => {
      await b.goto(`${w.url}#task-${id}`);
      // The task's panel, open or not, is as at a first look.
      await b.reload();
      await b.wait("#followup [contenteditable]", 20000);
      const inSight = "!!document.querySelector('#act-merge')?.getClientRects().length";
      await b.settle();
      if (await b.evaluate("document.querySelector('#t-panel')?.getAttribute('aria-expanded') === 'false'")) await b.click("#t-panel");
      await b.until(inSight, "Finish to be in sight", 15000);
      await b.click("#act-merge");
      await b.wait(ASK, 10000);
      return b.text(ASK);
    };
    // All of the question is inside the window and none of its words are cut off.
    const whole = () => b.evaluate(`(() => {
      const e = document.querySelector(${JSON.stringify(ASK)}), r = e.getBoundingClientRect();
      return r.left >= 0 && r.right <= innerWidth && r.top >= 0 && r.bottom <= innerHeight && [e, ...e.querySelectorAll("*")].every((x) => x.scrollWidth <= x.clientWidth + 1 || getComputedStyle(x).display === "inline");
    })()`);

    const id = await make("Write the letter", `writenow ${name}.txt one`, `writenow more-${name}.txt two\n${SHUT}`);
    await b.goto(`${w.url}#task-${id}`);
    await stream("/Not brought back: .*In the agent's own copy shut is closed\\. Ask the agent in a message to open it again/");
    ok(await w.fits(), `${name}: the conversation says what helps, and it fits`);
    await w.shot(`left-behind-said-${name}.png`);

    const asked = await asks(id);
    const at = asked.match(LEFT)?.[1];
    ok(/^Add this task's work to main\?\s+Not all of what the agent wrote/.test(asked) && /Finish takes the work in without them\. The task's work as you read it/.test(asked) && fs.existsSync(`${at}/more-${name}.txt`),
      `${name}: the question before Finish says first what is not in it, and names the folder it is in`, asked);
    ok(await whole() && await w.fits(), `${name}: none of the question is cut off`);
    await w.shot(`left-behind-finish-${name}.png`);
    await w.answer("Not yet");
    await b.gone(ASK, 10000);
    ok((await get(`/api/tasks/${id}`)).task.state === "idle" && !fs.existsSync(`${w.project.path}/${name}.txt`), `${name}: "Not yet" changes nothing`);
    await asks(id);
    await w.answer("Add to main");
    await waitFor(async () => (await get(`/api/tasks/${id}`)).task.state === "merged", "the work to go in");
    await b.goto(`${w.url}#task-${id}`);
    await stream("/Merged .*Not all of what the agent wrote was brought back/");
    ok(fs.existsSync(`${w.project.path}/${name}.txt`) && !fs.existsSync(`${w.project.path}/more-${name}.txt`) && fs.existsSync(`${at}/more-${name}.txt`), `${name}: going on finishes it, and the conversation says it too`);

    const plain = await make("All back", `writenow plain-${name}.txt x`);
    const usual = await asks(plain);
    ok(/^Add this task's work to main\?\s+The task's work as you read it/.test(usual), `${name}: with nothing left behind the question is as it was`, usual);
    await w.answer("Not yet");
    await b.gone(ASK, 10000);

    // Work that goes online: said before it is sent.
    await online(true);
    const sent = await make("Goes online", `writenow sent-${name}.txt x`, `writenow more.txt two\n${SHUT}`);
    const send = await asks(sent);
    ok(/^Send this task's work to acme\/widget\?\s+Not all of what the agent wrote/.test(send) && /Finish sends the work without them\. A pull request into main is opened/.test(send) && await w.fits(), `${name}: before work is sent online the question says it too`, send);
    await w.shot(`left-behind-online-${name}.png`);
    await w.answer("Not yet");
    await b.gone(ASK, 10000);
    await online(false);
  }
  await w.done();
} catch (e) { await w.done(e); }
fs.rmSync(side, { recursive: true, force: true });
