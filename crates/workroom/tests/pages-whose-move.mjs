// seconds: 25
// fits: crates/workroom/src/engine/whose_move.rs crates/workroom/src/engine/done.rs crates/workroom/web-app/src/lib/move.ts crates/workroom/web-app/src/lib/words.ts crates/workroom/web-app/src/views/OtherMoves.tsx crates/workroom/web-app/src/task/MoveLine.tsx crates/workroom/web-app/src/task/done.tsx crates/workroom/web-app/src/shell/notify.ts
// Whose move it is, on the page. Ten tasks at rest of which two need the person: the page's title, the side column, the
// phone's tab bar, the Overview, Needs you, the task list and the project's page all say two, and show the other eight
// apart with who they wait for. A task that changed no file is closed with one button, and a message opens it again.
// Then the guard: the server's answer is changed on its way to the page, so that a place that counts or sorts for
// itself says something else than the server and fails here.
//   node pages-whose-move.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-whose-move");
const { b, ok, get, post } = w;
const pid = w.project.id;
const q = JSON.stringify;
// Started by the person, on the page, or by a script that says its name, as `workroom task --as NAME` does.
const start = async (title, prompt, name) => {
  const headers = { "content-type": "application/json", ...(name ? { "workroom-driver": `name:${name}` } : {}) };
  const send = async (p, body) => (await fetch(new URL(p, w.url), { method: "POST", headers, body: JSON.stringify(body) })).json();
  // It is that script's from the start: made and started under its name.
  const { id } = await send("/api/tasks", { project_id: pid, title, prompt });
  await send(`/api/tasks/${id}/start`, {});
  return id;
};
// Every number of what needs the person, wherever the page says one.
const numbers = () => b.evaluate(`({
  title: Number(/^\\((\\d+)\\) /.exec(document.title)?.[1] ?? 0), side: Number(document.querySelector("#needs-count").textContent),
  phone: Number(document.querySelector("#tab-needs-n").textContent), page: Number(document.querySelector("#needs-h-n")?.textContent ?? -1),
  overview: Number(document.querySelector("#needs-n")?.textContent ?? -1), line: Number(/(\\d+) needs? you/.exec(document.querySelector("#overview-sum")?.textContent ?? "")?.[1] ?? -1) })`);
const ids = (sel) => b.evaluate(`[...document.querySelectorAll(${q(sel)})].map((e) => Number(e.dataset.task)).sort((a, b) => a - b)`);
const sorted = (list) => q([...list].sort((x, y) => x - y));
const same = (a, c) => sorted(a) === sorted(c);
const view = async (name, sel) => { await b.evaluate(`location.hash = ${q(name)}`); await b.wait(sel, 15000); await b.settle(); };

try {
  const work = await start("Price list", "writenow price.txt 1");
  const answer = await start("Why so slow", "say It is the disk.");
  const others = [];
  for (let i = 0; i < 7; i++) others.push(await start(`Review ${i}`, `say Review ${i} is done.`, "review-script"));
  others.push(await start("Broken review", "fail", "review-script"));
  const rest = await waitFor(async () => { const n = (await get("/api/state")).needs_you; return n.tasks.length + n.others.length === 10 && n; }, "ten tasks at rest");
  ok(rest.count === 2 && same(rest.tasks, [work, answer]) && same(rest.others, others), "the server says two of ten need the person", q(rest));

  // ------------------------------------------------------------------------------------------------ the ten tasks
  await w.open("overview");
  await b.wait("#overview-others [data-task]", 20000);
  const all2 = (n) => Object.values(n).every((x) => x === 2);
  await view("needs", "#needs-others [data-task]");
  await b.until("document.title.startsWith('(2)')", "the title", 5000).catch(() => {});
  const n = await numbers();
  ok(all2(n), "the title, the side column, the phone's tab bar, the Overview and Needs you all say two", q(n));
  ok(same(await ids("#needs-list .need"), [work, answer]) && same(await ids("#needs-others [data-task]"), others), "Needs you has the two as cards, and the eight apart below them");
  const row = await b.text(`#needs-others [data-task="${others[0]}"]`);
  ok(/Review 0/.test(row) && /Waiting for review-script for \d+[smh], last seen \d+[smh] ago/.test(row), "each of the eight says who it waits for, for how long, and since when that one was not heard of", row);
  for (const width of [1500, 900, 390]) {
    await b.viewport(width, 1000, width < 641);
    const at = await b.evaluate(`(() => { const top = (s) => document.querySelector(s).getBoundingClientRect(), main = document.querySelector("#main");
      return { turn: top("[data-group=turn]").bottom, read: top("[data-group=read]").top, readEnd: top("[data-group=read]").bottom, others: top("#needs-others").top, fits: main.scrollWidth <= main.clientWidth }; })()`);
    ok(at.turn <= at.read && at.readEnd <= at.others && at.fits, `at ${width} px the answer to read is below what is the person's turn, the others below that, and nothing runs off the side`, q(at));
    await w.shot(`whose-move-${width}.png`);
  }
  await b.viewport();
  await view("tasks", "#task-table [data-part]");
  ok(same(await ids("#task-table [data-part=you] tr[data-task]"), [work, answer]) && same(await ids("#task-table [data-part=others] tr[data-task]"), others), "the task list has the same two and the same eight, in parts of their own");
  ok(!/ready for you|answer ready/.test(await b.text("#task-table [data-part=others]")), "and says of none of the eight that it is ready for the person", await b.text("#task-table [data-part=others]"));
  await view(`project/${pid}`, "#pp-threads [data-group=maker]");
  ok(/^2 waiting on you$/.test(await b.text("#pp-waiting")) && same(await ids("#pp-threads li [data-group=maker]"), others), "the project's page says the same", await b.text("#pp-waiting"));

  // --------------------------------------------------------------------------------- closed with nothing to bring in
  await view(`task-${work}`, "#act-merge:not([hidden])");
  ok(await b.evaluate("document.querySelector('#act-done').hidden"), "a task with changes offers Finish, and not to be closed without them");
  await view(`task-${answer}`, "#act-done:not([hidden])");
  ok(await b.evaluate("document.querySelector('#act-merge').hidden") && (await b.text("#t-state")) === "answer ready to read", "one that changed nothing offers to be closed, and no Finish", await b.text("#t-state"));
  await view("needs", `#needs-list .need[data-task="${answer}"] .need-close`);
  await b.click(`#needs-list .need[data-task="${answer}"] .need-close`);
  await b.until(`!document.querySelector('#needs-list .need[data-task="${answer}"]') && document.title.startsWith('(1)')`, "the card to go", 10000).catch(() => {});
  const one = await numbers();
  ok(Object.values(one).every((x) => x === 1) && (await get(`/api/tasks/${answer}`)).task.state === "done", "closed from its card, it leaves every list and every count", q(one));
  await view(`task-${answer}`, "#stream");
  await b.until("/nothing to bring in/.test(document.querySelector('#t-state').textContent)", "the head to say how it ended", 10000).catch(() => {});
  ok((await b.text("#t-state")) === "closed, nothing to bring in" && /It is the disk\./.test(await b.text("#stream")), "its page says there was nothing to bring in, and its answer is still there", await b.text("#t-state"));
  await post(`/api/tasks/${answer}/prompt`, { text: "say Still the disk." });
  // The server's word that the new turn is over: the head can say the same for a moment before that turn begins.
  await waitFor(async () => { const v = await get(`/api/tasks/${answer}`); return v.task.state === "idle" && v.turns.length === 2 && v.turns[1].state === "done" && v.task.move.why === "answer"; }, "the reopened task's turn");
  await b.until("document.querySelector('#t-state').textContent === 'answer ready to read'", "the head to say so", 30000).catch(() => {});
  ok(/Still the disk\./.test(await b.text("#stream")) && (await b.text("#t-state")) === "answer ready to read", "a message opens it again", await b.text("#t-state"));

  // ------------------------------------------------------------ the guard: the page says what the server says, no more
  // The server's own words, with one changed on the way: 41 things need the person, of the tasks only a review does,
  // and what was the person's waits for somebody else.
  const [picked] = others, given = [work, answer];
  const forged = await get("/api/state");
  const move = (id) => forged.tasks.find((t) => t.id === id).move;
  forged.needs_you = { count: 41, tasks: [picked], others: given };
  const theirs = { ...move(picked) };
  for (const id of others) Object.assign(move(id), { who: "", level: "", words: "" });
  Object.assign(move(picked), { who: "you", level: "read", words: "" });
  for (const id of given) Object.assign(move(id), { ...theirs, why: move(id).why });
  await b.send("Fetch.enable", { patterns: [{ urlPattern: "*/api/state?*", requestStage: "Request" }] });
  b.listen((msg) => {
    if (msg.method !== "Fetch.requestPaused") return;
    void b.send("Fetch.fulfillRequest", { requestId: msg.params.requestId, responseCode: 200, responseHeaders: [{ name: "content-type", value: "application/json" }], body: Buffer.from(JSON.stringify(forged)).toString("base64") });
  });
  await b.evaluate("location.hash = 'overview'");
  await b.reload();
  await b.wait("#overview-others [data-task]", 20000);
  const cards = await ids("#needs-cards .need"), apart = await ids("#overview-others [data-task]");
  await view("needs", "#needs-list .need");
  const told = await numbers();
  // The title counts all organizations together; each other number is of the open one, where the server names one task.
  for (const [where, is] of Object.entries(told)) ok(is === (where === "title" ? 41 : 1), `${where}: the number is the server's, not one the page worked out`, String(is));
  ok(same(cards, [picked]) && same(apart, given), "the Overview lists the tasks the server names, in both groups", q([cards, apart]));
  ok(same(await ids("#needs-list .need"), [picked]) && same(await ids("#needs-others [data-task]"), given), "so does Needs you");
  await view("tasks", "#task-table [data-part]");
  ok(same(await ids("#task-table [data-part=you] tr[data-task]"), [picked]) && same(await ids("#task-table [data-part=others] tr[data-task]"), given), "so does the task list");
  await view(`project/${pid}`, "#pp-threads [data-group=maker]");
  ok(/^1 waiting on you$/.test(await b.text("#pp-waiting")) && same(await ids("#pp-threads li [data-group=maker]"), given), "and so does the project's page", q([await b.text("#pp-waiting"), await ids("#pp-threads li [data-group=maker]"), given]));
} catch (e) { await w.done(e); }
await w.done();
