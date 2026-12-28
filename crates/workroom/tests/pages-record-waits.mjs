// seconds: 12
// fits: crates/workroom/src/recorder* crates/workroom/web-app/src/shell/NotWritten.tsx crates/workroom/web-app/src/lib/record* crates/workroom/web-app/src/task/RecordPane.tsx crates/workroom/web-app/src/task/Review.tsx
// The record while it cannot be written, as a person meets it: the button at the top and the Record page say how many
// steps wait, a red line over every page says when they stand nowhere but in memory, and once it works again each is
// shown with when it happened, all without reading the page again. A task's Record tab too.
//   node pages-record-waits.mjs WORKROOM [PICTURE-FOLDER]
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import { startWorkroom, waitFor } from "./kitpage.mjs";

// No daily backup, which is made seconds after a start and is a step too: it would wait with the ones counted here.
const w = await startWorkroom("pages-record-waits", { env: { WORKROOM_BACKUP_KEEP: "0" } });
const { b, ok, get, post } = w;
const home = `${w.base}/data`;
const SIZES = [[1280, 860], [950, 865], [390, 844]];

// The record's own table takes nothing while this is there, as when another program holds the database.
const refuse = (on) => execFileSync("python3", ["-c",
  "import sqlite3,sys; c=sqlite3.connect(sys.argv[1], timeout=20); c.execute(sys.argv[2]); c.commit()", `${home}/workroom.db`,
  on ? "CREATE TRIGGER busy BEFORE INSERT ON ledger_intent BEGIN SELECT RAISE(FAIL, 'database is locked'); END" : "DROP TRIGGER busy"]);
const pill = () => b.evaluate("document.querySelector('#record-pill').title");
const waits = (n) => b.until(`document.querySelector('#record-pill')?.title === '${n} still to be written down'`, `${n} to be said to wait`, 15000);

try {
  const ids = [];
  for (const title of ["One", "Two", "Three"]) ids.push((await post("/api/tasks", { project_id: w.project.id, title, prompt: "say hi" })).id);
  await w.open("record");
  await b.until("document.querySelector('#record-pill')?.title === 'Record verified'", "the record to be checked", 15000);

  refuse(true);
  await post(`/api/tasks/${ids[0]}/archive`);
  await waits("1 step");
  await post(`/api/tasks/${ids[1]}/archive`);
  await waits("2 steps");
  ok(true, "the button at the top says how many steps wait, as they do");
  await b.until("/2 steps that happened are not in the record yet/.test(document.querySelector('#verify-all-banner')?.innerText)", "the open Record page to say it", 10000);
  const banner = await b.text("#verify-all-banner");
  ok(/The record checks out/.test(banner) && /as soon as it can/.test(banner) && !(await b.evaluate("!!document.querySelector('#record-not-written')")),
    "the open Record page says so, that what is there checks out, and that nothing is asked of the person", banner);
  for (const [width, height] of SIZES) {
    await b.viewport(width, height, width < 500);
    await b.settle();
    ok(await w.fits(), `at ${width} px it fits the window`);
    await w.shot(`record-waits-${width}.png`);
  }
  await b.viewport();

  // Where the steps wait cannot be written either (a folder stands where its new copy goes): they are in memory only.
  fs.mkdirSync(`${home}/record/waiting.ndjson.new`);
  await post(`/api/tasks/${ids[2]}/archive`);
  await b.wait("#record-not-written", 15000);
  ok(/Steps are not being written down: 3 steps/.test(await b.text("#record-not-written")) && await pill() === "Steps are not being written down",
    "when they stand only in memory a red line says so, over whatever page is open", await b.text("#record-not-written"));
  await b.goto(`${w.url}#overview`);
  await b.wait("#record-not-written", 15000);
  for (const [width, height] of SIZES) {
    await b.viewport(width, height, width < 500);
    await b.settle();
    ok(await w.fits(), `at ${width} px the line fits the window`);
    await w.shot(`record-not-written-${width}.png`);
  }
  await b.viewport();
  await w.open("record");
  fs.rmdirSync(`${home}/record/waiting.ndjson.new`);

  refuse(false);
  await waitFor(async () => (await get("/api/record?limit=50")).entries.filter((e) => e.action === "task.archive").length === 3, "the steps to go in", 20000);
  await b.until("document.querySelector('#record-pill')?.title === 'Record verified' && !document.querySelector('#record-not-written')", "the page to say all is written", 15000);
  await b.until("document.querySelectorAll('#record-all-body tr[data-action=\"task.archive\"]').length === 3", "the open Record page to show them", 10000);
  const rows = await b.evaluate("[...document.querySelectorAll('#record-all-body tr[data-action=\"task.archive\"]')].map((r) => r.innerText)");
  ok(rows.every((r) => /written down later/.test(r)), "once it works again all three are there, each marked as written down later", rows.join(" | "));
  await b.click("#record-all-body tr[data-action=\"task.archive\"] summary");
  const more = await b.text("#record-all-body tr[data-action=\"task.archive\"] .r-raw");
  ok(/This happened at .+ and was written down at .+, because the record could not be written sooner\./.test(more) && !/"id"|late/.test(more),
    "opened, one says when it happened and when it was written down, in plain words", more);
  await w.shot("record-written-later.png");

  // The Record tab of the task it happened to says the same, and no longer once it is written.
  await b.goto(`${w.url}#task-${ids[0]}`);
  await b.wait("[data-tab=record]", 10000); await b.click("[data-tab=record]"); await b.wait("#verify-banner.ok", 10000);
  refuse(true);
  await post(`/api/tasks/${ids[0]}/archive`, { archived: false });
  await b.until("/not in the record yet/.test(document.querySelector('#verify-banner:not(.ok)')?.textContent)", "the open Record tab to say that a step waits", 15000);
  refuse(false);
  await b.until("!!document.querySelector('#verify-banner.ok')", "the open Record tab to say that all is written", 15000);
  ok(/Brought back from the archive/.test(await b.text("#record-body")), "a task's open Record tab says when a step waits, and shows it once it is written", await b.text("#record-body"));

  // Beside its changes stand the newest steps of the record: such a step comes there too.
  await b.click("[data-tab=changes]"); await b.wait("#rv-record [data-action='task.archive']", 10000);
  const shown = await b.evaluate("document.querySelectorAll('#rv-record [data-action=\"task.archive\"]').length");
  refuse(true);
  await post(`/api/tasks/${ids[0]}/archive`);
  await waits("1 step");
  refuse(false);
  await b.until(`document.querySelectorAll('#rv-record [data-action="task.archive"]').length === ${shown + 1}`, "the newest steps beside the changes to show it", 15000);
  ok(true, "the newest steps beside a task's changes show it too, once it is written");
} catch (e) { await w.done(e); }
await w.done();
