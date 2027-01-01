// seconds: 25
// fits: crates/workroom/web-app/src/task/Crossings.tsx crates/workroom/src/engine/messages/crossing_person.rs
// A message to another project on the page: the card in Needs you and in the sender's conversation, with every word of the
// message as plain text; Allow, which waits until it is picked where the message goes; the project and the task changed by
// the person; Don't allow; and the same at a phone's width.
//   node pages-crossing.mjs WORKROOM [PICTURE-FOLDER]
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-crossing");
const { b, ok, get, post, turn } = w;
const idle = async (id) => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length > 0; };
const cards = async () => (await get("/api/state")).crossings;
const came = async (id) => (await get(`/api/tasks/${id}/messages`)).messages.filter((m) => m.dir === "in");
const wide = () => b.evaluate("document.documentElement.scrollWidth - document.documentElement.clientWidth");

async function project(name) {
  const repo = `${w.base}/${name}`;
  fs.mkdirSync(repo);
  const git = (...args) => execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", ...args], { cwd: repo, stdio: "ignore" });
  git("init", "-q", "-b", "main"); fs.writeFileSync(`${repo}/README.md`, "# x\n"); git("add", "-A"); git("commit", "-q", "-m", "first");
  return (await post("/api/projects", { path: repo, name, start_tracking: false })).id;
}
async function started(project_id, title) {
  const id = (await post("/api/tasks", { project_id, title, prompt: "say ready" })).id;
  await post(`/api/tasks/${id}/start`);
  await waitFor(() => idle(id), `${title} to start`);
  return id;
}
// Asks as an agent does, and gives the new card.
async function ask(task, call) {
  const had = new Set((await cards()).map((c) => c.id));
  await turn(task, `wr send_message ${JSON.stringify(call)}`);
  return waitFor(async () => (await cards()).find((c) => !had.has(c.id)), "the card");
}
const at = (c, where = "#needs-list") => `${where} .crossing[data-crossing="${c.id}"]`;
const off = (css) => b.evaluate(`document.querySelector(${JSON.stringify(css)}).disabled`);
const gone = (c, where) => b.until(`!document.querySelector(${JSON.stringify(at(c, where))})`, "the card to go", 10000);
// One of a list's choices, by its words, as a person picks it.
async function choose(css, words) {
  await b.click(css);
  const i = await waitFor(async () => {
    const n = (await b.evaluate("[...document.querySelectorAll('[role=option]')].map((o) => o.innerText)")).findIndex((o) => o.includes(words));
    return n < 0 ? null : n + 1;
  }, `the choice ${words}`);
  await b.evaluate(`document.querySelectorAll('[role=option]')[${i - 1}].setAttribute('data-want', '')`);
  await b.click("[role=option][data-want]");
  await b.until(`document.querySelector(${JSON.stringify(css)})?.innerText.includes(${JSON.stringify(words)})`, `${words} chosen`, 10000);
}

try {
  const shop = await project("Printshop"), notes = await project("Notebook");
  const plan = await started(w.project.id, "Rename the plan");
  const press = await started(shop, "Clean the press"), ink = await started(shop, "Order ink"), diary = await started(notes, "Keep the diary");

  // ------------------------------------------------------------------------ nothing is picked where it is not plain
  const long = `The plan is **renamed**. <!-- hidden --> [read](http://x.example)\n${Array.from({ length: 30 }, (_, i) => `line ${i + 1}`).join("\n")}\nthe very last line`;
  const first = await ask(plan, { project: "Printshop", text: long, needs_reply: true });
  await w.open("needs");
  await b.wait(at(first), 10000);
  let words = await b.text(at(first));
  ok(/Message to another project/.test(words) && /For the project it calls “Printshop”/.test(words) && /Rename the plan/.test(words) && /asks for an answer/.test(words)
    && /will be told this project's name/.test(words), "the card says who sends it, where to, that it asks for an answer, and what the other agent is told", words);
  ok(await off(`${at(first)} .crossing-allow`) && /Choose whose agent gets it/.test(words) && await b.evaluate(`document.querySelector('${at(first)} .crossing-project').innerText.includes('Printshop')`),
    "with two open tasks in the project none is picked, and Allow waits", words);
  ok(/\*\*renamed\*\*/.test(words) && /<!-- hidden -->/.test(words) && /\[read\]\(http:\/\/x\.example\)/.test(words) && !(await b.evaluate(`!!document.querySelector('${at(first)} .msg-text *')`)),
    "its words are plain text: marks, a comment and a link's address all show", words);
  const looks = await b.evaluate(`(() => { const t = document.querySelector('${at(first)} .msg-text'), s = getComputedStyle(t);
    return { joined: s.fontVariantLigatures, calt: s.fontFeatureSettings, lines: t.closest('[data-folded]').clientHeight / parseFloat(s.lineHeight), most: Math.min(12, Math.floor(innerHeight * 0.28 / 20)) }; })()`);
  ok(looks.joined === "none" && looks.calt === '"calt" 0', "its signs are shown as they are, none joined into another", JSON.stringify(looks));
  ok(looks.lines === looks.most && looks.lines > 5, "folded, it shows up to twelve lines", JSON.stringify(looks));
  await b.click(`${at(first)} .need-more`);
  const shown = await b.evaluate(`(() => { const t = document.querySelector('${at(first)} .msg-text'), box = t.closest('[style*="max-height"]'); return { all: t.textContent, cut: !!box }; })()`);
  ok(shown.all === long && !shown.cut, "Show all shows every word of it", JSON.stringify(shown).slice(0, 300));
  // The asking item waits for the person a moment after its row says idle, and the page reads that a moment later still.
  const st = await waitFor(async () => { const s = await get("/api/state"); return s.needs_you.tasks.includes(plan) && s; }, "the task that asked to wait for the person");
  await b.until(`document.querySelector("#needs-count")?.textContent.trim() === "${st.needs_you.count}"`, "the side column to have read it", 15000).catch(() => {});
  const count = Number((await b.text("#needs-count")).trim());
  ok(count === st.needs_you.count && count === st.needs_you.tasks.length + 1, "the side column counts it", `${count} ${JSON.stringify(st.needs_you)}`);
  await w.shot("crossing-card.png");

  // ------------------------------------------------------------------------ the person says where, and allows it
  await choose(`${at(first)} .crossing-task`, "Order ink");
  await b.click(`${at(first)} .crossing-allow`);
  await gone(first);
  ok((await came(ink)).map((m) => m.text).join() === long && !(await came(press)).length, "Allow gives it to the task that was picked, word for word");
  await waitFor(async () => (await came(ink))[0].state === "delivered" && await idle(ink), "the question to start its agent");

  // ------------------------------------------------------------------------ another project than the guess
  const second = await ask(plan, { project: "the notebook", text: "For the press after all" });
  await b.wait(at(second), 10000);
  ok(/Keep the diary/.test(await b.text(at(second))) && !(await off(`${at(second)} .crossing-allow`)), "with one open task in the one project meant, both are picked", await b.text(at(second)));
  await choose(`${at(second)} .crossing-project`, "Printshop");
  ok(await off(`${at(second)} .crossing-allow`), "another project picked, the task is asked for again");
  await choose(`${at(second)} .crossing-task`, "Clean the press");
  await b.click(`${at(second)} .crossing-allow`);
  await gone(second);
  ok((await came(press)).length === 1 && !(await came(diary)).length, "it goes where the person said, not where Workroom guessed");

  // ------------------------------------------------------------------------ in the sender's conversation, not allowed
  const third = await ask(plan, { project: "Nobody knows", text: "Is there anybody" });
  await b.goto(`${w.url}#task-${plan}`);
  await b.wait(at(third, "#asks"), 20000);
  words = await b.text(at(third, "#asks"));
  ok(/Choose a project/.test(words) && await off(`${at(third, "#asks")} .crossing-allow`), "the sender's conversation has the card; of an unknown project nothing is picked", words);
  await b.click(`${at(third, "#asks")} .crossing-refuse`);
  await gone(third, "#asks");
  ok(!(await cards()).length && (await get("/api/record")).entries.some((e) => e.action === "message.refuse" && e.actor === "person"), "Don't allow closes it, in the record as the person's");
  await b.until("/Asked to send a message to another project, “Nobody knows”/.test(document.querySelector('#stream')?.innerText ?? '')", "the call in words", 10000);

  // ------------------------------------------------------------------------ a phone
  await b.viewport(390, 844);
  const fourth = await ask(plan, { project: "Printshop", text: `From a phone ${"x".repeat(300)}` });
  await b.wait(at(fourth, "#asks"), 20000);
  ok(await wide() <= 0, "on a phone the conversation with a card is not wider than the screen", `${await wide()}px too wide`);
  await w.open("needs");
  await b.wait(at(fourth), 10000);
  ok(await wide() <= 0, "nor is Needs you", `${await wide()}px too wide`);
  await choose(`${at(fourth)} .crossing-project`, "Notebook");
  await w.shot("crossing-phone.png");
  await b.click(`${at(fourth)} .crossing-allow`);
  await gone(fourth);
  ok((await came(diary)).length === 1, "on a phone the destination can be changed and the message allowed");
  const fifth = await ask(plan, { project: "Notebook", text: "Not this one" });
  await b.wait(at(fifth), 10000);
  await b.click(`${at(fifth)} .crossing-refuse`);
  await gone(fifth);
  ok((await came(diary)).length === 1 && !(await cards()).length, "and one not allowed");
  await b.viewport();
} catch (e) {
  await w.done(e);
}
await w.done();
