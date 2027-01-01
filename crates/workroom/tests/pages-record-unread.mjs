// seconds: 12
// fits: crates/workroom/web-app/src/views/Record.tsx crates/workroom/web-app/src/task/RecordPane.tsx crates/workroom/web-app/src/task/Review.tsx
// The record when the page cannot read it: the Record page, a task's Record tab and the steps beside its changes say that
// it could not be read, why, and offer to try again; what was read is shown. Only a record that the server read and found
// broken "does NOT check out".
//   node pages-record-unread.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-record-unread");
const { b, ok, get, post } = w;
const WHY = "the disk did not answer", BROKEN = /does NOT check out/;
// What the two reads are answered: nothing of ours (null), a refusal, or a record that is broken.
const refused = [500, { error: WHY }];
let entries = null, check = null;
b.listen((m) => {
  if (m.method !== "Fetch.requestPaused") return;
  const { requestId, request } = m.params;
  const now = new URL(request.url).pathname === "/api/record" ? entries : check;
  void (now ? b.send("Fetch.fulfillRequest", { requestId, responseCode: now[0], responseHeaders: [{ name: "content-type", value: "application/json" }], body: Buffer.from(JSON.stringify(now[1])).toString("base64") })
    : b.send("Fetch.continueRequest", { requestId })).catch(() => { /* the page that asked is gone */ });
});
const says = (css, words) => b.until(`document.querySelector(${JSON.stringify(css)})?.innerText.includes(${JSON.stringify(words)})`, `${css} to say ${words}`, 10000).then(() => true, () => false);
const has = (css) => b.evaluate(`!!document.querySelector(${JSON.stringify(css)})`);
const again = (css) => b.tap(`${css} [role=alert] button`);

try {
  const { id } = await post("/api/tasks", { project_id: w.project.id, title: "Write the notice", prompt: "writenow notice.txt Water is off.\nsay done" });
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length > 0; }, "the turn to end");
  await b.send("Fetch.enable", { patterns: [{ urlPattern: "*/api/record*", requestStage: "Request" }] });

  // --------------------------------------------------------------------------------------------- the Record page
  const PAGE = "#view-record", TABLE = "#record-all-body table";
  entries = check = refused;
  await w.open("record");
  const said = await says(PAGE, "The record could not be read"), both = await b.text(PAGE);
  ok(said && both.split(WHY).length === 2 && !BROKEN.test(both) && !(await has(TABLE)), "a record that could not be read is said as that, once, with why, and not as broken", both);
  for (const width of [320, 390, 820, 950, 1280, 1440]) {
    await b.viewport(width, 860, width < 500); await b.settle();
    ok(await w.fits(), `at ${width} px it fits the window`);
    await w.shot(`record-unread-${width}.png`);
  }
  await b.viewport();
  entries = null;
  await again(PAGE);
  await b.wait(TABLE, 10000).catch(() => {});
  const half = await b.text(PAGE);
  ok(await has(TABLE) && /Whether the record checks out could not be read/.test(half) && !BROKEN.test(half), "with the entries read and the check not, the entries are shown", half.slice(0, 400));
  await w.shot("record-unread-check.png");
  check = null; entries = refused;
  await again(PAGE);
  const other = await says(PAGE, "The entries could not be read");
  ok(other && await has("#verify-all-banner.ok") && !(await has(TABLE)), "with the check read and the entries not, what the check said is shown", await b.text(PAGE));
  entries = null;
  await again(PAGE);
  await b.wait(TABLE, 10000).catch(() => {});
  ok(await has(TABLE) && await has("#verify-all-banner.ok") && !(await has(`${PAGE} [role=alert]`)), "Try again reads both afresh", (await b.text(PAGE)).slice(0, 400));
  check = [200, { ok: false, problems: [{ problem: "entry 3 was changed" }] }];
  await w.open("overview"); await w.open("record");
  ok(await says("#verify-all-banner.bad", "The record does NOT check out: entry 3 was changed"), "a record that was read and is broken is said to be", await b.text(PAGE));

  // --------------------------------------------------------------------------- a task's Record tab, and beside its changes
  entries = check = refused;
  await b.goto(`${w.url}#task-${id}`); await b.reload();
  await b.wait("[data-tab=record]", 20000); await b.tap("[data-tab=record]");
  const tab = await says("#pane-record", "The record could not be read");
  ok(tab && !BROKEN.test(await b.text("#pane-record")), "a task's Record tab says so too", await b.text("#pane-record"));
  await w.shot("record-unread-tab.png");
  await b.tap("[data-tab=changes]");
  const steps = await says("#rv-record", "The newest steps could not be read"), chain = await says("#rv-record", "Whether the record checks out could not be read"), beside = await b.text("#rv-record");
  ok(steps && chain && !BROKEN.test(beside), "beside the changes neither is silent nor called broken", beside);
  await w.shot("record-unread-changes.png");
  entries = check = null;
  await b.tap("#rv-record button");
  ok(await says("#rv-record", "chain checks out") && await has("#rv-record [data-action]") && !(await has("#rv-record button")), "and its Try again reads both", await b.text("#rv-record"));
  await b.tap("[data-tab=record]"); await again("#pane-record");
  await b.wait("#record-body table", 10000).catch(() => {});
  ok(await has("#record-body table") && await has("#verify-banner.ok"), "so does the tab's", (await b.text("#pane-record")).slice(0, 300));
} catch (e) { await w.done(e); }
await w.done();
