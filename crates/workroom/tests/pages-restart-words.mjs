// seconds: 15
// fits: crates/workroom/src/engine/waits.rs crates/workroom/web-app/src/lib/words.ts
// What the page says of a task whose turn waits for a restart of Workroom, held back for it or cut by it: in its head,
// above the reply box, in its details and in its project's list, that Workroom is restarting or was restarted for an
// update and that the task goes on by itself, and nothing of a usage limit.
//   node pages-restart-words.mjs WORKROOM [PICTURE-FOLDER]
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-restart-words");
const { b, ok, get, post, restartNow, checkAtGate } = w;
const start = async (title, prompt) => {
  const t = (await post("/api/tasks", { project_id: w.project.id, title, prompt })).id;
  await post(`/api/tasks/${t}/start`);
  return t;
};
// The program in a folder of its own, so that an update can replace the file under the running one.
const dir = path.join(w.base, "program"), from = path.dirname(path.resolve(w.bin)), bin = path.join(dir, "workroom");
fs.mkdirSync(dir);
for (const f of ["workroom", "workroom-fence"]) fs.copyFileSync(path.join(from, f), path.join(dir, f));

async function says(task, words, what, group) {
  await b.goto(`${w.url}#overview`); await b.goto(`${w.url}#task-${task}`); await b.wait("#t-note", 20000);
  await b.until(`document.querySelector("#t-note").innerText.includes(${JSON.stringify(words)})`, `${what}: ${words}`, 10000);
  const pill = await b.evaluate(`[...document.querySelectorAll("#task .pill")].map((x) => x.innerText).join(" | ")`);
  const all = [await b.text("#t-note"), pill, await b.evaluate(`document.querySelector("#d-standing").textContent`)];
  ok(all[0].includes("goes on by itself") && /goes on after the restart/.test(all[1]) && all[2].includes(words) && !/limit|resting|not started|process|service/i.test(all.join(" ")),
    `${what}: its head, its note and its details say so`, JSON.stringify(all));
  await w.shot(`restart-words-${task}.png`);
  await b.goto(`${w.url}#project/${w.project.id}`); await b.wait(`.pp-task[data-task="${task}"]`, 20000);
  await b.until(`/goes on after the restart/.test(document.querySelector('.pp-task[data-task="${task}"]')?.innerText ?? "")`, `${what}: its row in the project's list`, 10000);
  const under = await b.evaluate(`document.querySelector('.pp-task[data-task="${task}"]').dataset.group`);
  ok(under === group, `${what}: so does its project's list, in the group it belongs to`, under);
}

try {
  await w.restart(undefined, bin);
  const long = await start("Long work", "sleepfirst 90\nsay went on after it");
  await waitFor(async () => (await get(`/api/tasks/${long}`)).events.some((e) => e.kind === "say"), "the agent to have begun");
  // A check that runs, which the restart waits for: with turns alone it would happen at once.
  await checkAtGate("Checked work");
  fs.copyFileSync(path.join(from, "workroom"), `${bin}.new`); fs.chmodSync(`${bin}.new`, 0o755); fs.renameSync(`${bin}.new`, bin);
  const { run } = (await post("/api/restart")).restart;
  const late = await start("Comes late", "say started after all");
  await says(late, "Workroom is restarting for an update.", "a task held back, never started", "new");

  // The cut turn's start is put off, so that what the page says until then can be read.
  execFileSync("python3", ["-c", `import sqlite3, sys
con = sqlite3.connect(sys.argv[1], timeout=20)
con.execute("CREATE TRIGGER put_off AFTER INSERT ON resume_after_limit BEGIN UPDATE resume_after_limit SET at = at + 100000 WHERE session_id = NEW.session_id; END")
con.commit()`, `${w.base}/data/workroom.db`]);
  await restartNow();
  await waitFor(async () => { try { return (await get("/api/restart")).run !== run && (await get(`/api/tasks/${long}`)).task.state === "idle"; } catch { return false; } }, "Workroom to have started again", 40000);
  await says(long, "Workroom was restarted for an update.", "a turn the update cut", "quiet");
} catch (e) { await w.done(e); }
await w.done();
