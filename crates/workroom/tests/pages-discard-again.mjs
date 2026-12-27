// seconds: 15
// fits: crates/workroom/src/engine/discard_keeps.rs crates/workroom/web-app/src/task/conversation.ts crates/workroom/web-app/src/shell/toast.tsx
// A task whose work can't be saved, as a person gets rid of it: Discard is refused, with the folder, why, and what the next
// press does, all of it to be read; pressed again it goes through, and the conversation says where the folder is.
//   node pages-discard-again.mjs WORKROOM [PICTURE-FOLDER]
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-discard-again");
const { b, ok, get, post } = w;
const note = `(document.querySelector("#toast").hidden ? "" : document.querySelector("#toast-text")?.textContent ?? "")`;
const SAYS = "If you discard the task again and this is still in the way, that folder is set aside with everything in it, and the task is discarded.";

try {
  for (const [name, width, height, phone] of [["wide", 1440, 900, false], ["narrow", 390, 844, true]]) {
    await b.viewport(width, height, phone);
    const t = (await post("/api/tasks", { project_id: w.project.id, title: `Not to be saved, ${name}`, prompt: `writenow ${name}.txt x` })).id;
    await post(`/api/tasks/${t}/start`);
    const view = () => get(`/api/tasks/${t}`);
    await waitFor(async () => { const v = await view(); return v.task.state === "idle" && v.turns.length === 1; }, "the turn to end");
    const wt = (await view()).task.worktree;
    fs.mkdirSync(`${wt}/own`); fs.writeFileSync(`${wt}/own/in.txt`, "in\n");
    execFileSync("git", ["init", "-q", `${wt}/own`]);
    const discard = async () => {
      await b.goto(`${w.url}#task-${t}`);
      const inSight = "!!document.querySelector('#act-discard')?.getClientRects().length";
      await b.wait("#followup [contenteditable]", 20000);
      if (phone && !await b.evaluate(inSight)) await b.click("#t-panel");
      await b.until(inSight, "Discard to be in sight", 10000);
      await b.click("#act-discard");
      await w.answer("Discard task");
    };
    await discard();
    await b.until(`/^nothing was discarded/i.test(${note})`, "the refusal", 10000);
    const said = await b.evaluate(note);
    ok(said.includes(`The task's folder is ${wt}.`) && said.includes("'own/'") && said.endsWith(SAYS), `${name}: the refusal names the folder and why, and says what the next press does`, said);
    const whole = await b.evaluate(`(() => {
      const e = document.querySelector("#toast-text"), r = e.getBoundingClientRect();
      return e.scrollHeight <= e.clientHeight + 1 && e.scrollWidth <= e.clientWidth + 1 && r.top >= 0 && r.left >= 0 && r.bottom <= innerHeight && r.right <= innerWidth;
    })()`);
    ok(whole && await w.fits(), `${name}: none of it is cut off`, await b.evaluate("JSON.stringify(document.querySelector('#toast-text').getBoundingClientRect())"));
    await w.shot(`discard-again-${name}.png`);
    ok(fs.existsSync(`${wt}/own/in.txt`) && (await view()).task.state === "idle", `${name}: nothing is gone`);

    await discard();
    await b.until(`${note} === "Task discarded."`, "the second answer", 10000);
    await b.goto(`${w.url}#task-${t}`);
    await b.until("/The task's folder was set aside with everything in it/.test(document.querySelector('#stream')?.innerText ?? '')", "the conversation to say so", 10000);
    const at = (await b.text("#stream")).match(/is now at (\S+)\. Take from it/)?.[1];
    ok(at && !fs.existsSync(wt) && fs.readFileSync(`${at}/own/in.txt`, "utf8") === "in\n", `${name}: pressed again it goes through, and the file is in the folder the conversation names`, at);
    ok(await w.fits(), `${name}: and that line fits`);
    await w.shot(`discard-again-${name}-after.png`);
  }
  await w.done();
} catch (e) { await w.done(e); }
