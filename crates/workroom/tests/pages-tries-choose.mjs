// seconds: 25
// fits: crates/workroom/web-app/src/pages/Attempts.tsx crates/workroom/web-app/src/task/keepAttempt.tsx crates/workroom/web-app/src/shell/notify.ts
// The choice between several attempts at one task. None is kept, and the page of the work says so. Of two windows that
// choose at the same moment one wins, and the other is told what was decided. A project of plain documents is spoken of
// without git's words, and what changed is the documents. The keyboard alone chooses. With another organization open, a
// notification says that a choice waits there and names nothing, and the work's address shows nothing of it before that
// organization is opened.
//   node pages-tries-choose.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { openBrowser } from "./browser.mjs";
import { git, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-tries-choose");
const { b, ok, get, post } = w;
const literal = (text) => JSON.stringify(text).replace(/[<>\/\u2028\u2029]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const card = (n, css = "") => `#attempts-cards [data-attempt='${n}'] ${css}`.trim();
const ask = "[data-slot=alert-dialog-content]";
// Two attempts at a task of project `p`, started; `ended`: once both have ended.
async function work(p, title, prompt, ended = true) {
  const made = await post(`/api/projects/${p}/tries`, { title, prompt, mode: "accept-edits", attempts: [{ kind: "claude" }, { kind: "claude" }] });
  await post(`/api/projects/${p}/tries/${made.id}/start`);
  const path = `/api/projects/${p}/tries/${made.id}`;
  if (ended) await waitFor(async () => (await get(path)).try?.choose, `the attempts at ${title} to end`);
  return { path, at: `attempts/${p}/${made.id}`, t: made.attempts.map((a) => a.task) };
}
const show = async (page, at) => { await page.goto(`${w.url}#${at}`); await page.wait(card(2), 20000); await page.settle(); };
const confirm = (page, words) => page.evaluate(`[...document.querySelectorAll(${literal(`${ask} button`)})].find((e) => e.innerText.trim() === ${literal(words)}).click()`);
let second;

try {
  // -------------------------------------------------------------------------------------------- none is kept
  const none = await work(w.project.id, "Name the shop", "writenow name.txt Quince");
  await show(b, none.at);
  ok((await b.text("#attempts-stand")).match(/you can choose now/gi)?.length === 1, "with nothing under way the page says once that the person can choose", await b.text("#attempts-stand"));
  await b.click("#attempts-none"); await b.wait(ask, 5000);
  const said = await b.text(ask);
  ok(/Keep none of them\?/.test(said) && /Attempts 1 and 2 are discarded/.test(said) && !/still work/.test(said) && /can't be taken back/.test(said), "Keep none asks once, in plain words", said);
  await confirm(b, "Keep none");
  await b.until("document.querySelector('#attempts')?.dataset.state === 'none'", "the choice to show", 15000);
  ok(/None of these attempts was kept/.test(await b.text("#attempts-stand")) && !(await b.evaluate("!!document.querySelector('[data-act=keep], #attempts-none')")), "the page says what was decided, and offers no choice any more", await b.text("#attempts-stand"));

  // ------------------------------------------------------------------------- two windows at the same moment
  const both = await work(w.project.id, "Write the sign", "writenow sign.txt Open");
  second = await openBrowser(`${w.base}/second`);
  await second.goto(w.url); await second.evaluate("localStorage.setItem('workroom.setup', 'done')");
  await Promise.all([show(b, both.at), show(second, both.at)]);
  for (const [page, n] of [[b, 1], [second, 2]]) { await page.click(card(n, "[data-act=keep]")); await page.wait(ask, 5000); }
  await Promise.all([confirm(b, "Keep this one"), confirm(second, "Keep this one")]);
  const after = await waitFor(async () => { const v = await get(both.path); return v.state === "kept" && v; }, "a choice");
  const won = after.kept_task === both.t[0] ? b : second, lost = won === b ? second : b;
  await won.wait(`#t-key[data-id="${after.kept_task}"]`, 20000);
  await lost.until("document.querySelector('#attempts')?.dataset.state === 'kept'", "the other window to say what was decided", 15000);
  await lost.until("/the choice is made already/.test(document.body.innerText)", "the other window to be told", 10000).catch(() => {}); // its own answer comes by another way
  ok(/the choice is made already/.test(await lost.evaluate("document.body.innerText")) && new RegExp(`Attempt ${after.kept_task === both.t[0] ? 1 : 2} was kept`).test(await lost.text("#attempts-stand")),
    "of two windows one wins, and the other is told what was decided", await lost.text("#attempts-stand"));
  await second.close(); second = undefined;

  // ------------------------------------------------------------------ plain documents, chosen with the keyboard
  const folder = `${w.base}/letters`; fs.mkdirSync(folder); fs.writeFileSync(`${folder}/letter.md`, "Dear all\n");
  const docs = (await post("/api/projects", { path: folder, name: "Letters", keep_history: true })).id;
  const letter = await work(docs, "Write the letter", "writenow letter.md Dear friends and neighbours");
  await show(b, letter.at);
  await b.click(card(1, "[data-file='letter.md']"));
  await b.until(`/Dear friends/.test(document.querySelector(${literal(card(1, "#at-1-change"))})?.innerText ?? '')`, "the letter as it is now", 10000);
  const words = await b.text("#attempts");
  ok(/1 document/.test(words) && !/\b(branch|commit|merge|diff|git|repository)\b/i.test(words), "of documents it speaks without git's words, and a press shows the letter", words);
  // Tab reaches the choice of the second, and Enter presses it.
  await b.evaluate(`document.querySelector(${literal(card(2, "h2"))}).closest('article').querySelector('button').focus()`);
  for (let i = 0; i < 12 && !(await b.evaluate("document.activeElement.dataset.act === 'keep'")); i++) await b.key("Tab");
  const on = await b.evaluate("document.activeElement.getAttribute('aria-label')");
  await b.key("Enter"); await b.wait(ask, 5000);
  ok(on === "Keep this one: attempt 2" && await b.evaluate(`document.querySelector(${literal(ask)}).contains(document.activeElement)`), "the keyboard reaches the choice, and the question has it then", on);
  for (let i = 0; i < 4 && (await b.evaluate("document.activeElement.innerText")).trim() !== "Keep this one"; i++) await b.key("Tab");
  await b.key("Enter");
  await b.wait(`#t-key[data-id="${letter.t[1]}"]`, 20000);
  ok((await get(letter.path)).kept_task === letter.t[1], "and makes it");

  // -------------------------------------------------------------------------------------- another organization
  await post("/api/orgs", { name: "Night shift" });
  const repo = `${w.base}/night`; fs.mkdirSync(repo); git(repo, "init", "-q", "-b", "main"); git(repo, "commit", "-q", "--allow-empty", "-m", "first");
  const night = (await post("/api/projects", { path: repo, name: "Lanterns", start_tracking: false })).id;
  await post(`/api/projects/${night}/settings`, { key: "org", value: "night-shift" });
  await b.onLoad("window.__notes = []; localStorage.setItem('workroom.notify', 'on'); window.Notification = class { static permission = 'granted'; constructor(t, o) { window.__notes.push(`${t} ${o?.body ?? ''}`); } };");
  const away = await work(night, "Quokka lantern", "waitfor go\nwritenow lantern.txt lit", false);
  await b.goto(`${w.url}#overview`); await b.reload(); await b.settle();
  await b.click("#org-switch"); await b.click("[role=menuitem][data-org=default]");
  await b.until("/Default/.test(document.querySelector('#org-switch')?.innerText ?? '')", "the first organization to be open", 10000); await b.settle();
  for (const id of away.t) w.go(id);
  await b.until("window.__notes.some((n) => /ready for you/.test(n))", "the notification of the other organization", 60000);
  const notes = await b.evaluate("window.__notes");
  ok(notes.filter((n) => /^Work in another organization is ready for you/.test(n)).length === 1 && !notes.some((n) => /Quokka|lantern|attempt/i.test(n)), "that a choice waits in another organization is told once, and nothing of it is named", JSON.stringify(notes));
  ok(!/Quokka/.test(await b.evaluate("document.documentElement.outerHTML")), "nor does the page name it");
  // The attempt the choice was said of is given up: the choice is the same one, now said of the other attempt.
  const saidOf = async () => (await b.evaluate("fetch('/api/state', { headers: { 'workroom-org': 'default' } }).then((r) => r.json())")).attempts.filter((t) => t.move?.why === "choose").map((t) => t.id);
  const lead = (await saidOf())[0];
  // Every state the page reads from here on is looked at on its way.
  await b.evaluate("window.__states = []; { const f = window.fetch; window.fetch = async (...a) => { const r = await f(...a); if (String(a[0]?.url ?? a[0]).includes('/api/state')) window.__states.push(await r.clone().json()); return r; }; }");
  await post(`/api/tasks/${lead}/discard`, {});
  await b.until(`window.__states.some((s) => s.attempts?.some((t) => t.move?.why === 'choose' && t.id !== ${Number(lead)}))`, "the page to read that the choice is said of the other attempt", 30000); await b.settle();
  const again = await b.evaluate("window.__notes");
  ok(again.length === notes.length, "and it is not told again when the attempt it was said of is given up", JSON.stringify(again));
  await b.evaluate(`location.hash = ${literal(away.at)}`);
  await b.wait(card(2), 20000);
  ok(/Night shift/.test(await b.text("#org-switch")), "its address, opened by the person, opens that organization with it", await b.text("#org-switch"));
  // The address of a work that is not there, and that of this one under another project, say the same.
  for (const at of [`attempts/${w.project.id}/${away.at.split("/")[2]}`, `attempts/${w.project.id}/999`]) {
    await b.goto(`${w.url}#${at}`); await b.wait("#attempts [role=alert]", 15000);
    ok(/no such work/.test(await b.text("#attempts")) && !/Quokka/.test(await b.text("#attempts")), "an address under another project gives nothing away", await b.text("#attempts"));
  }
} catch (e) { await second?.close(); await w.done(e); }
await w.done();
