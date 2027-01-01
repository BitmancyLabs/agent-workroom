// seconds: 20
// fits: crates/workroom/src/engine/new_copy.rs crates/workroom/src/engine/copy_unread.rs crates/workroom/web-app/src/task/conversation.ts crates/workroom/web-app/src/task/Conversation.tsx
// A task whose folder git can't read, as a person gets it going again: they write to it, read what is wrong, open Details,
// press "Go on in a new copy" and see the agent's answer. While the project itself is away there is no such button.
//   node pages-new-copy.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-new-copy");
const { b, ok, get, post } = w;
const GO = "#stream .new-copy-go", LINE = "#stream .event.warn:has(.new-copy-go)";
const buttons = () => b.evaluate("document.querySelectorAll('#stream .new-copy-go').length");

try {
  for (const [name, width, height, phone] of [["wide", 1440, 900, false], ["narrow", 390, 844, true]]) {
    await b.viewport(width, height, phone);
    const t = (await post("/api/tasks", { project_id: w.project.id, title: `Not to be read, ${name}`, prompt: `writenow ${name}.txt x` })).id;
    await post(`/api/tasks/${t}/start`);
    const view = () => get(`/api/tasks/${t}`);
    await waitFor(async () => { const v = await view(); return v.task.state === "idle" && v.turns.length === 1; }, "the turn to end");
    const wt = (await view()).task.worktree, repo = w.repo, away = `${repo}-away`;
    fs.rmSync(`${wt}/.git`);
    fs.renameSync(repo, away);
    await b.goto(`${w.url}#task-${t}`);
    await b.wait("#followup [contenteditable]", 20000);
    await b.write("#followup [contenteditable]", "say here-again");
    await b.click("#followup-send");
    await b.until("/The project's folder can't be read/.test(document.querySelector('#stream')?.innerText ?? '')", "the line about the project", 15000);
    ok(await buttons() === 0, `${name}: no button while the project is away`);
    fs.renameSync(away, repo);

    await b.wait(GO, 20000);
    const said = await b.text(LINE);
    ok(said.includes(`This task's folder can't be read as a git copy any more: ${wt}.`) && said.includes('"Go on in a new copy"') && !said.includes("fatal"), `${name}: once it is back, the sentence says what is wrong and names the button`, said);
    ok(await buttons() === 1, `${name}: one button`);
    await b.click(`${LINE} summary`);
    await b.until("!!document.querySelector('#stream .event.warn:has(.new-copy-go) details[open] .said-text')?.getClientRects().length", "Details to open");
    ok((await b.text(`${LINE} .said-text`)).trim().length > 0 && await w.fits(), `${name}: Details has git's words, and nothing is cut off`);
    await w.shot(`new-copy-${name}.png`);

    await b.click(GO);
    const answers = `[...document.querySelectorAll("#stream [data-kind=say]")].map((e) => e.innerText).join("\\n")`;
    await waitFor(async () => (await b.evaluate(answers)).includes("here-again"), "the agent's answer", 30000);
    const text = await b.text("#stream");
    ok(await buttons() === 0, `${name}: the agent has answered, and the button is gone`);
    const at = text.match(/Its folder from before is at (\S+): files that were not saved are only in there/)?.[1];
    ok(at && fs.existsSync(`${at}/${name}.txt`) && fs.existsSync(`${wt}/.git`) && !/discarded/i.test(text), `${name}: the conversation says where the old folder is, and nothing of a Discard`, text.slice(-900));
    ok(await w.fits(), `${name}: and that line fits`);
    await w.shot(`new-copy-${name}-after.png`);
  }
  await w.done();
} catch (e) { await w.done(e); }
