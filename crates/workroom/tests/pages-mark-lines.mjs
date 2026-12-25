// seconds: 30
// fits: crates/workroom/web-app/src/task/MarkLines.tsx crates/workroom/web-app/src/task/Diff.tsx crates/workroom/web-app/src/task/Review.tsx crates/workroom/web-app/src/task/marking.ts
// fits: crates/workroom/web-app/src/task/ReplyTo.tsx crates/workroom/web-app/src/lib/marks.ts
// Lines of a task's change marked and replied to: with the mouse over their text, by a press on their numbers, and with
// the arrow keys; a line that was added, one that was taken out and one that did not change; lines of two files, and of
// another project; the way back to them, and lines that are gone. Marked words of an answer are in pages-marks.mjs.
//   node pages-mark-lines.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { git, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-mark-lines");
const { b, ok, get, post } = w;
// A value as a literal of the code the browser runs: characters that could end a script or a line in it are escaped too.
const literal = (value) => JSON.stringify(value).replace(/[<>\/\u2028\u2029]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const BOX = "#remark", BUTTON = "#reply-to", ED = "#followup [contenteditable]";
const texts = (sel) => b.evaluate(`[...document.querySelectorAll(${literal(sel)})].map((e) => e.innerText.trim())`);
const chips = async () => (await texts("#cm-chips .cm-chip.mark .cm-mark")).map((t) => t.replace(/\s*\n\s*/g, " | "));
const idle = (id, turns = 1) => waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length >= turns && v; }, `turn ${turns}`);
const lastPrompt = async (id) => (await get(`/api/tasks/${id}`)).events.filter((e) => e.kind === "prompt").at(-1).data;
// The row whose text (its sign first) is this, and a part of it.
const row = (code) => `[...document.querySelectorAll("#diff [data-line]")].find((r) => r.querySelector(".code").textContent === ${literal(code)})`;
const middle = (code, part) => b.evaluate(`(() => { const r = ${row(code)}; r.scrollIntoView({ block: "center" }); const e = r.querySelector(${literal(part)}).getBoundingClientRect(); return { x: e.left + Math.min(e.width / 2, 60), y: e.top + e.height / 2 }; })()`);
const mouse = (type, { x, y }, more = {}) => b.send("Input.dispatchMouseEvent", { type, x, y, button: "left", buttons: type === "mouseReleased" ? 0 : 1, clickCount: 1, ...more });
// A note at the foot of the page goes by itself after a while, and what is above it moves: a press aimed at the button just
// then lands on a line, which takes the marking away. So the note of the step before is put away first.
const noNote = async () => { await b.evaluate("document.querySelector('#toast').hidden = true"); await b.settle(); };
const number = async (code, modifiers = 0) => { await noNote(); const at = await middle(code, ".ln:nth-child(2)"); await mouse("mousePressed", at, { modifiers }); await mouse("mouseReleased", at, { modifiers }); await b.settle(); };
const over = async (from, to) => {
  await middle(from, ".code"); await b.settle();
  const a = await middle(from, ".code"), z = await b.evaluate(`(() => { const e = ${row(to)}.querySelector(".code").getBoundingClientRect(); return { x: e.left + 70, y: e.top + e.height / 2 }; })()`);
  await mouse("mousePressed", a); for (let i = 1; i <= 5; i++) await mouse("mouseMoved", { x: a.x + ((z.x - a.x) * i) / 5, y: a.y + ((z.y - a.y) * i) / 5 });
  await mouse("mouseReleased", z); await b.settle();
};
const picked = () => texts("#diff .picked .code");
const file = async (name) => { await b.tap(`#rv-files [data-file="${name}"]`); await b.until(`document.querySelector("#rv-file").textContent.includes(${literal(name.split(":").at(-1))})`, name, 5000); };
const add = async (remark) => { await b.tap(BUTTON); await b.wait(BOX, 20000); if (remark) await b.type("#remark-words", remark); await b.tap("#remark-add"); await b.gone(BOX, 5000); };
const key = async (name, modifiers = 0) => {
  const windowsVirtualKeyCode = { ArrowDown: 40, ArrowUp: 38, Enter: 13, Home: 36, End: 35 }[name];
  await b.send("Input.dispatchKeyEvent", { type: name === "Enter" ? "keyDown" : "rawKeyDown", key: name, code: name, windowsVirtualKeyCode, modifiers, ...(name === "Enter" ? { text: "\r" } : {}) });
  await b.send("Input.dispatchKeyEvent", { type: "keyUp", key: name, code: name, windowsVirtualKeyCode, modifiers }); await b.settle();
};

try {
  const other = `${w.base}/login`; fs.mkdirSync(other); fs.writeFileSync(`${other}/session.txt`, "a day\n");
  git(other, "init", "-q", "-b", "main"); git(other, "add", "-A"); git(other, "commit", "-q", "-m", "first");
  const login = (await post("/api/projects", { path: other, name: "Login" })).id;
  fs.writeFileSync(`${w.repo}/prices.csv`, `item,price\nbread,2\ncake,5\n${Array.from({ length: 30 }, (_, i) => `line ${i},1`).join("\n")}\ntea,3\n`);
  // Named and written as git's own headings can be mistaken for: a name it quotes, and lines that begin with two dashes or pluses.
  fs.writeFileSync(`${w.repo}/café.sql`, "select 1;\n-- old remark\nselect 2;\nselect 4;\n");
  git(w.repo, "add", "-A"); git(w.repo, "commit", "-q", "-m", "prices");
  await post(`/api/projects/${w.project.id}/together`, { projects: [login] });
  const { id } = await post("/api/tasks", { project_id: w.project.id, title: "Prices", mode: "accept-edits", also: [login],
    prompt: "helper sed -i 's/cake,5/cake,6/;s/tea,3/tea,4/' prices.csv; sed -i '2s/.*/++ new remark/;s/select 2/select 3/' café.sql\nwritenow notes.txt first line\nwritenow ../more/login/session.txt a week\nsay done" });
  await post(`/api/tasks/${id}/start`);
  const head = (await idle(id)).task.head_sha;
  await b.viewport(1500, 900, false);
  await b.goto(`${w.url}#task-${id}`); await b.wait(ED, 20000);
  await b.click('#tabs [data-tab="changes"]'); await b.wait("#rv-files [data-file='prices.csv']", 20000);
  await file("prices.csv"); await b.tap(".rv-view [data-view=diff]"); await b.wait("#diff [data-line]", 10000);

  // ------------------------------------------------------------------------------------------- by the number, with Shift
  await number("-cake,5");
  ok((await picked()).join() === "-cake,5" && await b.visible(BUTTON), "a press on a line's number marks the line and brings the button", (await picked()).join());
  await number("+cake,6", 8);
  ok((await picked()).join() === "-cake,5,+cake,6", "with Shift, all from the one before", (await picked()).join());
  await w.shot("mark-lines-picked.png");
  await add("Too dear");
  ok((await chips()).join() === "-cake,5 +cake,6 | Too dear", "they stand above the reply box with what is said about them", (await chips()).join());
  ok((await picked()).length === 0, "and are marked no more");

  // ----------------------------------------------------------------------------------------------- over their text
  await over(" bread,2", "-cake,5");
  await b.wait(BUTTON, 5000).catch(() => {});
  ok(await b.visible(BUTTON), "marking over the text brings the button too");
  await b.tap(BUTTON); await b.wait(BOX, 5000);
  ok((await picked()).join() === "bread,2,-cake,5", "whole lines are taken, also where a part was marked, and stay shown", (await picked()).join());
  ok(/line 2, lines 2 to 3 before the change/.test(await b.text(BOX)) && /prices\.csv/.test(await b.text(BOX)), "the box says which", await b.text(BOX));
  await b.tap("#remark-add"); await b.gone(BOX, 5000);

  // ---------------------------------------------------------------------------------------------- with the arrow keys
  await b.evaluate("getSelection().removeAllRanges(); document.querySelector('#diff').scrollTop = 0; document.querySelector('#diff').focus()");
  await key("ArrowDown"); await key("End");
  const last = await b.evaluate(`document.getElementById(document.querySelector("#diff").getAttribute("aria-activedescendant"))?.querySelector(".code").textContent`);
  ok(last === "+tea,4" && (await picked()).join() === "+tea,4", "the arrow keys go from line to line, which a screen reader follows", `${last} ${(await picked()).join()}`);
  await key("ArrowUp", 8);
  ok((await picked()).join() === "-tea,3,+tea,4", "Shift takes more of them along", (await picked()).join());
  await key("Enter"); await b.wait(BOX, 5000);
  await b.send("Input.insertText", { text: "And tea" }); await key("Enter"); await b.gone(BOX, 5000);
  ok((await chips()).at(-1) === "-tea,3 +tea,4 | And tea", "Enter opens the box and Enter adds it, with no mouse", (await chips()).join(" / "));
  ok(await b.evaluate("document.activeElement?.id") === "diff", "the keyboard is back at the lines then", await b.evaluate("document.activeElement?.outerHTML.slice(0, 80)"));

  // ------------------------------------------------------------------------------------ a name with é, and lines like "-- x"
  await file("café.sql");
  const drawn = await b.evaluate("[...document.querySelectorAll('#diff [data-line]')].map((r) => [...r.children].map((e) => e.textContent).join('|')).join('\\n')");
  ok(drawn === "1|1| select 1;\n2||--- old remark\n3||-select 2;\n|2|+++ new remark\n|3|+select 3;\n4|4| select 4;", "a file whose name git quotes stands on its own, and a line that begins like git's heading is a line with its number", drawn);

  // -------------------------------------------------------------------------------------- another file, another project
  await file("notes.txt"); await number("+first line"); await add("");
  const its = `${login}:session.txt`;
  await file(its); await number("+a week"); await add("A month");
  await b.write(ED, "say Seen."); await b.click("#followup-send"); await idle(id, 2);
  const sent = (await lastPrompt(id)).marks;
  ok(JSON.stringify(sent.map((m) => [m.at.path, m.at.old ?? null, m.at.new ?? null, m.at.of ?? ""])) === JSON.stringify([["prices.csv", [3, 3], [3, 3], ""], ["prices.csv", [2, 3], [2, 2], ""], ["prices.csv", [34, 34], [34, 34], ""], ["notes.txt", null, [1, 1], ""], ["session.txt", null, [1, 1], "Login"]]),
    "each goes with its file, its lines before and after the change, and its project", JSON.stringify(sent.map((m) => m.at)));
  ok(sent[0].at.commit === head && sent[4].at.commit !== head && sent[0].words === "-cake,5\n+cake,6", "and the commit it was read at", JSON.stringify(sent[0]));

  // -------------------------------------------------------------------------------------------------- the way back
  await b.click('#tabs [data-tab="session"]'); await b.settle();
  const quote = (n) => `[...document.querySelectorAll("#stream .said-marks button")][${n}].click()`;
  await b.evaluate(quote(2));
  await b.until("CSS.highlights.has('found-words')", "the lines to be shown", 10000);
  const shown = await b.evaluate("(() => { const r = [...CSS.highlights.get('found-words')][0], s = r.getBoundingClientRect(), d = document.querySelector('#diff').getBoundingClientRect(); return [document.querySelector('#rv-file').textContent, r.toString().includes('tea,3'), r.toString().includes('tea,4'), s.top >= d.top && s.bottom <= d.bottom]; })()");
  ok(JSON.stringify(shown) === JSON.stringify(["prices.csv", true, true, true]), "a press on them in the conversation opens the file under Changes and shows the lines", JSON.stringify(shown));
  await w.shot("mark-lines-shown.png");
  await b.evaluate(quote(4));
  await b.until("document.querySelector('#rv-file').textContent === 'Login: session.txt'", "the other project's file", 5000).catch(() => {});
  ok(await b.text("#rv-file") === "Login: session.txt", "also in another project", await b.text("#rv-file"));

  // ------------------------------------------------------------------------------------------- one thing marked at a time
  await b.evaluate("getSelection().removeAllRanges()"); await number("+a week");
  await b.evaluate("(() => { const e = document.querySelector('#stream [data-kind=say][data-entry]'), t = document.createTreeWalker(e, NodeFilter.SHOW_TEXT).nextNode(); getSelection().setBaseAndExtent(t, 0, t, 4); })()");
  await b.until("!document.querySelector('#diff .picked') && document.querySelectorAll('#reply-to').length === 1", "one button", 5000).catch(() => {});
  ok((await picked()).length === 0 && (await texts(BUTTON)).length === 1, "words marked in the conversation take the place of the lines", `${(await picked()).join()} ${(await texts(BUTTON)).length}`);
  await number("+a week");
  await b.until("document.querySelectorAll('#diff .picked').length === 1 && document.querySelectorAll('#reply-to').length === 1", "one button", 5000).catch(() => {});
  ok((await picked()).join() === "+a week" && (await texts(BUTTON)).length === 1 && await b.evaluate("getSelection().isCollapsed"), "and lines the place of the words", `${(await picked()).join()} ${(await texts(BUTTON)).length}`);
  await b.evaluate("document.querySelector('#diff').focus()"); await b.key("Escape"); await b.settle();

  // Lines that are gone, and a file that is.
  await w.turn(id, "helper sed -i 's/tea,4/tea,3/' prices.csv; rm notes.txt");
  await b.until("!document.querySelector('#rv-files [data-file=\"notes.txt\"]') && !CSS.highlights.has('found-words')", "the page to follow", 10000);
  await b.evaluate(quote(2));
  await b.until("/not in the change any more/.test(document.body.innerText)", "the note", 5000).catch(() => {});
  ok(/not in the change any more/.test(await b.text("body")) && await b.text("#rv-file") === "prices.csv" && !(await b.evaluate("CSS.highlights.has('found-words')")), "lines that are gone are not shown elsewhere: the page says so", await b.text("#rv-file"));

  // The agent ends a turn while a remark is being written: the lines are drawn anew, and the words are not lost.
  await number("+cake,6"); await b.tap(BUTTON); await b.wait(BOX, 5000); await b.type("#remark-words", "Still writing");
  await w.turn(id, "writenow later.txt x");
  await b.until("document.querySelectorAll('#cm-chips .cm-chip.mark').length === 1", "the remark in the reply", 10000).catch(() => {});
  ok((await chips()).join() === "+cake,6 | Still writing" && !(await b.evaluate(`!!document.querySelector(${literal(BOX)})`)) && /What you were writing/.test(await b.text("body")), "what is being written as the change is read anew goes into the reply, and a note says so", (await chips()).join());
  await b.tap("#cm-chips .cm-chip.mark button:last-of-type");

  // -------------------------------------------------------------------------------------------------- a phone's size
  await b.viewport(390, 844); await b.settle();
  await b.evaluate(quote(0)); await b.until("!!document.querySelector('.info-open #diff [data-line]')", "the changes over the conversation", 5000); await b.settle();
  const there = await b.evaluate(`(() => { const r = ${row("+cake,6")}.getBoundingClientRect(); return r.top >= 0 && r.bottom <= innerHeight; })()`);
  ok(there && await w.fits(), "on a phone they come into view too, and fit it", String(there));
  await number("+cake,6"); await b.wait(BUTTON, 5000); await w.shot("mark-lines-phone.png");
  await add("Six it is");
  await b.until("/It is in your reply/.test(document.body.innerText)", "the note", 5000).catch(() => {});
  ok(/It is in your reply/.test(await b.text("body")) && JSON.parse(await b.evaluate(`sessionStorage.getItem(${literal(`workroom.draft.marks.${id}`)})`)).length === 1, "where the reply box cannot be seen, a note says where it went");

  await w.done();
} catch (e) { await b.shot("/tmp/lines-fail.png").catch(() => {}); await w.done(e); }
