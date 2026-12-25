// seconds: 20
// fits: crates/workroom/web-app/src/pages/ProjectMemory.tsx
// Where each note of a project's memory came from, as a person sees it on the project's page: who wrote it, on which
// task, what its agent had read before, whether it may be out of date; "Still true"; and the days, in the settings.
//   node pages-note-origins.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";

const DAY = 86400;
let clock;
const w = await startWorkroom("pages-note-origins", { env: (base) => { fs.writeFileSync(clock = `${base}/clock`, "0"); return { WORKROOM_TEST_CLOCK_FILE: clock }; } });
const { b, ok, get, post } = w;
const pid = w.project.id;
const note = (name, text) => `wr memory_write ${JSON.stringify({ name, text })}`;
const origin = async (name) => (await get(`/api/projects/${pid}/memory`)).files.find((f) => f.name === name)?.origin;

async function turned(title, prompt) {
  const { id } = await post("/api/tasks", { project_id: pid, title, prompt });
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length > 0; }, `${title} to be done`);
  return id;
}
/** The line under a note in the list. */
const row = (name) => `document.querySelector('#pp-memory [data-memory="${name}"]')?.closest('li').querySelector('.memory-from')?.innerText ?? ''`;
const openNote = async (name) => { await b.click(`#pp-memory [data-memory="${name}"]`); await b.wait("#pp-memory-origin", 10000); };

try {
  const task = await turned("Price list 2027", ["ownfetch https://tides.example/prices", note("MEMORY.md", "- [Prices](prices.md)\n"), note("prices.md", "# Prices\n\nThey go up in May.\n")].join("\n"));
  await post(`/api/projects/${pid}/memory`, { name: "mine.md", text: "My own.\n" });
  const folder = `${w.base}/data/memory/${pid}`;
  fs.writeFileSync(`${folder}/before.md`, "From an earlier version.\n");

  await b.goto(`${w.url}#project/${pid}`);
  await b.wait('#pp-memory [data-memory="prices.md"]', 20000);
  ok(/^Written by the agent on “Price list 2027”, (just now|\d+ min ago) · written after reading the web$/.test(await b.evaluate(row("prices.md"))),
    "beside a note: its agent's task, when, and that it had read the web", await b.evaluate(row("prices.md")));
  ok(/^Written by you, /.test(await b.evaluate(row("mine.md"))), "a note of the person's own", await b.evaluate(row("mine.md")));
  ok(/^Not known who wrote it, last changed /.test(await b.evaluate(row("before.md"))), "a note nobody knows the writer of says so", await b.evaluate(row("before.md")));
  await w.shot("note-origins.png");

  // After its days: marked, and the person says that it is still true.
  fs.writeFileSync(`${clock}.new`, String(91 * DAY)); fs.renameSync(`${clock}.new`, clock);
  await b.goto(`${w.url}#overview`); await b.goto(`${w.url}#project/${pid}`);
  await b.until(`/may be out of date/.test(${row("prices.md")})`, "the mark of an old note", 20000);
  ok(!/out of date/.test(await b.evaluate(row("mine.md"))), "the person's own note is not marked");
  await openNote("prices.md");
  ok(!/tides\.example/.test(await b.text("#pp-memory-origin")), "the addresses are not shown before they are asked for");
  await b.click("#pp-memory-places");
  await b.until("/https:\\/\\/tides\\.example\\/prices/.test(document.querySelector('#pp-memory-origin').innerText)", "the address its agent had read", 10000);
  ok(true, "Details shows the address");
  await w.shot("note-origins-open.png");
  await b.viewport(390, 800); await b.settle();
  await w.shot("note-origins-phone.png");
  ok(await b.evaluate(FITS), "a phone's width holds it");
  ok(await b.evaluate("['#pp-memory-true', '#pp-memory-places'].every((s) => document.querySelector(s).getBoundingClientRect().height >= 40)"), "its buttons are big enough for a finger");
  await b.viewport(1280, 860); await b.settle();

  // A note that an agent changed meanwhile is not confirmed: the person has not read it.
  await turned("Changes it", note("prices.md", "# Prices\n\nThey go down in May.\n"));
  await b.click("#pp-memory-true");
  await b.until("/has changed since you opened it/.test(document.querySelector('#pp-memory-dialog')?.innerText ?? '')", "the refusal", 10000);
  ok((await origin("prices.md")).confirmed_ts === 0, "a note that changed since it was opened is not taken for the one read");
  await b.key("Escape");
  await b.until("!document.querySelector('#pp-memory-dialog')", "the note to close", 10000);
  await openNote("prices.md");
  await b.click("#pp-memory-true");
  await b.until("/you said it is still true/.test(document.querySelector('#pp-memory-origin')?.innerText ?? '')", "the person's word", 10000);
  const o = await origin("prices.md");
  ok(o.confirmed_ts > 0 && !o.old && o.after === "" && !/out of date|reading the web/.test(await b.text("#pp-memory-origin")), "Still true takes both marks off", JSON.stringify(o));

  // The task's name opens the task.
  await b.key("Escape");
  await b.until("!document.querySelector('#pp-memory-dialog')", "the note to close", 10000);
  await openNote("MEMORY.md");
  await b.click("#pp-memory-origin .memory-task");
  await b.until(`location.hash === "#task-${task}"`, "the task to open", 10000);
  ok(true, "the task's name in an open note opens the task");

  // The days, in the project's settings, opened over its page: 0 marks nothing, and the page behind says so at once.
  await b.goto(`${w.url}#project/${pid}`);
  await b.until(`/may be out of date/.test(${row("before.md")})`, "the mark of a note nobody confirmed", 20000);
  await b.click("#pp-settings");
  await b.wait("#ps-old-days", 10000);
  await b.evaluate("document.querySelector('#ps-old-notes').scrollIntoView({ block: 'center' })"); await b.settle();
  ok(await b.evaluate("document.querySelector('#ps-old-days').value === '90' && document.querySelector('#ps-old-save').disabled"), "a note is marked after 90 days unless the person says otherwise");
  await w.shot("note-origins-setting.png");
  await b.type("#ps-old-days", "0");
  await b.click("#ps-old-save");
  await waitFor(async () => !(await origin("before.md")).old, "no note to be marked", 10000);
  await b.until(`((said) => said && !/out of date/.test(said))(${row("before.md")})`, "the mark to go from the open page", 10000);
  ok(true, "at 0 no note is marked, also on the page that was open");
} catch (e) { await w.done(e); }
await w.done();
