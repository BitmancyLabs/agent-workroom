// seconds: 30
// fits: crates/workroom/web-app/src/task/MarkWords.tsx crates/workroom/web-app/src/task/MarkCells.tsx crates/workroom/web-app/src/task/Preview.tsx crates/workroom/web-app/src/task/Review.tsx
// fits: crates/workroom/web-app/src/task/marking.ts crates/workroom/web-app/src/task/ReplyTo.tsx crates/workroom/web-app/src/lib/marks.ts crates/workroom/web-app/src/lib/Markdown.tsx
// Places in a document marked and replied to where it is drawn: words of a Markdown file and of a Word document, a cell
// and a block of cells of a table and of a workbook's second sheet; with the mouse, with the keys alone and by touch; what
// the agent is told of them, the way back, and a file that changed since. Lines of the diff are in pages-mark-lines.mjs.
//   node pages-mark-places.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { docx, xlsx } from "./documents.mjs";
import { git, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-mark-places");
const { b, ok, get, post } = w;
// A value as a literal of the code the browser runs: characters that could end a script or a line in it are escaped too.
const literal = (value) => JSON.stringify(value).replace(/[<>\/\u2028\u2029]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const BOX = "#remark", BUTTON = "#reply-to", ED = "#followup [contenteditable]";
const texts = (sel) => b.evaluate(`[...document.querySelectorAll(${literal(sel)})].map((e) => e.innerText.trim())`);
const idle = (id, turns = 1) => waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length >= turns && v; }, `turn ${turns}`);
const lastPrompt = async (id) => (await get(`/api/tasks/${id}`)).events.filter((e) => e.kind === "prompt").at(-1).data;
const mouse = (type, { x, y }, more = {}) => b.send("Input.dispatchMouseEvent", { type, x, y, button: "left", buttons: type === "mouseReleased" ? 0 : 1, clickCount: 1, ...more });
const drag = async (a, z, modifiers = 0) => {
  await mouse("mousePressed", a, { modifiers }); for (let i = 1; i <= 5; i++) await mouse("mouseMoved", { x: a.x + ((z.x - a.x) * i) / 5, y: a.y + ((z.y - a.y) * i) / 5 }, { modifiers });
  await mouse("mouseReleased", z, { modifiers }); await b.settle();
};
// Where a word stands in the file as it is drawn: its first letter, or just after its last.
const wordAt = (word, end = false, scroll = true) => b.evaluate(`(() => {
  const t = document.createTreeWalker(document.querySelector("#preview .markable"), NodeFilter.SHOW_TEXT);
  while (t.nextNode()) { const i = t.currentNode.data.indexOf(${literal(word)}); if (i < 0) continue;
    if (${scroll}) t.currentNode.parentElement.scrollIntoView({ block: "center" });
    const r = document.createRange(); r.setStart(t.currentNode, i); r.setEnd(t.currentNode, i + ${literal(word)}.length); const q = r.getBoundingClientRect();
    return { x: ${end ? "q.right - 1" : "q.left + 1"}, y: q.top + q.height / 2 }; }
  return null; })()`);
const words = async (from, to) => { const a = await wordAt(from); await drag(a, await wordAt(to, true, false)); await b.wait(BUTTON, 5000); };
const cellSel = (spot, sheet = "") => `#preview table[data-grid="${sheet}"] tr[data-r="${spot.slice(1)}"] > [data-c="${spot.charCodeAt(0) - 64}"]`;
const cellAt = (spot, sheet) => b.evaluate(`(() => { const e = document.querySelector(${literal(cellSel(spot, sheet))}); e.scrollIntoView({ block: "nearest" }); const r = e.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; })()`);
const picked = () => texts("#preview .picked");
const file = async (name, wait) => { await b.evaluate("document.querySelector('#rv-files').scrollIntoView({ block: 'center' })"); await b.tap(`#rv-files [data-file="${name}"]`); await b.until(`document.querySelector("#rv-file").textContent === ${literal(name)} && !!document.querySelector(${literal(wait)})`, name, 10000); await b.settle(); };
const place = async () => { await b.wait(BOX, 20000); return b.text(`${BOX} blockquote + span`); };
const add = async (remark) => { if (remark) await b.type("#remark-words", remark); await b.tap("#remark-add"); await b.gone(BOX, 5000); };
const KEYS = { ArrowDown: 40, ArrowUp: 38, ArrowLeft: 37, ArrowRight: 39, Enter: 13, Home: 36, End: 35 };
const key = async (name, modifiers = 0) => {
  await b.send("Input.dispatchKeyEvent", { type: name === "Enter" ? "keyDown" : "rawKeyDown", key: name, code: name, windowsVirtualKeyCode: KEYS[name], modifiers, ...(name === "Enter" ? { text: "\r" } : {}) });
  await b.send("Input.dispatchKeyEvent", { type: "keyUp", key: name, code: name, windowsVirtualKeyCode: KEYS[name], modifiers }); await b.settle();
};
const SHIFT = 8;
const LETTER = [{ h: 1, text: "Our fence" }, "Dear neighbour,", "The fence is ours.", { h: 2, text: "Costs" }, "Paint is cheap.", { row: ["Green", "Sam"] }, "Thanks, Sam"];

try {
  fs.writeFileSync(`${w.repo}/letter.docx`, docx(LETTER));
  git(w.repo, "add", "-A"); git(w.repo, "commit", "-q", "-m", "letter");
  const { id } = await post("/api/tasks", { project_id: w.project.id, title: "Plans", mode: "accept-edits", prompt: "writenow new.txt x\nsay done" });
  await post(`/api/tasks/${id}/start`);
  const copy = (await idle(id)).task.worktree;
  fs.writeFileSync(`${copy}/plan.md`, "---\nowner: Sam\n---\n# Plan\n\nWe paint the **fence** in May.\n\n## Costs\n\nPaint costs ten a tin,\nand we need two.\n\n- Brushes are there.\n- Rollers are not.\n\n| Item | Cost |\n| --- | --- |\n| Tins | 20 |\n\n```sh\nbake --hot\nwait 30\n```\n\n<p>Stands alone</p>\n\n## " + "a".repeat(199) + "😀 end\n\nUnder a long one.\n");
  fs.writeFileSync(`${copy}/letter.docx`, docx([LETTER[0], LETTER[1], "The fence is yours.", ...LETTER.slice(3)]));
  fs.writeFileSync(`${copy}/prices.csv`, `item,price,due\n"bread, white",2,May\ncake,,June\n${Array.from({ length: 30 }, (_, i) => `line ${i},1,-`).join("\n")}\n`);
  fs.writeFileSync(`${copy}/costs.xlsx`, xlsx([["Item", "Cost"], ["Rent", 1200]], { May: [["Item", "Cost", "Paid"], ["Food", 300, "yes"], ["Power", 90, "no"], ["C:\\a", "x\\|y", ""]] }));
  await post(`/api/tasks/${id}/prompt`, { text: "say written" });
  const head = (await idle(id, 2)).task.head_sha;
  await b.viewport(1500, 900, false);
  await b.goto(`${w.url}#task-${id}`); await b.wait(ED, 20000);
  await b.click('#tabs [data-tab="changes"]'); await b.wait("#rv-files [data-file='plan.md']", 20000);

  // --------------------------------------------------------------------------------------------------- a Markdown file
  await file("plan.md", "#preview .preview-md h2");
  await words("costs ten", "a tin");
  await w.shot("mark-places-words.png");
  await b.tap(BUTTON);
  ok(await place() === "plan.md, lines 10 to 11, under “Costs”", "a paragraph under a heading is named by its heading and its lines in the file", await place());
  ok(await b.text(`${BOX} blockquote`) === "costs ten a tin", "and exactly the marked words are taken", await b.text(`${BOX} blockquote`));
  await add("Too dear");
  await words("fence", "need two");
  await b.tap(BUTTON);
  ok(await place() === "plan.md, lines 6 to 11, under “Plan”" && await b.text(`${BOX} blockquote`) === "fence in May.\nCosts\nPaint costs ten a tin,\nand we need two", "over two paragraphs, from the first to the last", `${await place()} ${await b.text(`${BOX} blockquote`)}`);
  await b.key("Escape"); await b.gone(BOX, 5000);
  await words("Rollers", "not");
  await b.tap(BUTTON); ok(await place() === "plan.md, line 14, under “Costs”", "an item of a list has its own line", await place()); await b.key("Escape"); await b.gone(BOX, 5000);
  await words("Tins", "20");
  await b.tap(BUTTON); ok(await place() === "plan.md, line 18, under “Costs”" && await b.text(`${BOX} blockquote`) === "Tins | 20", "and so has a row of a table, its cells kept apart", `${await place()} ${await b.text(`${BOX} blockquote`)}`);
  await b.key("Escape"); await b.gone(BOX, 5000);
  const named = async (from, to) => { await words(from, to); await b.tap(BUTTON); const said = `${await place()} | ${await b.text(`${BOX} blockquote`)}`; await b.key("Escape"); await b.gone(BOX, 5000); return said; };
  const others = [await named("owner", "Sam"), await named("wait", "30"), await named("Stands", "alone")];
  ok(others.join("\n") === "plan.md, lines 1 to 3 | owner\nSam\nplan.md, line 22, under “Costs” | wait 30\nplan.md, line 25, under “Costs” | Stands alone",
    "the names above the text, a line of code and HTML that stands by itself have their places too", others.join("\n"));
  // A heading cut in the middle of a sign of two halves would be refused with the whole message.
  await words("Under a", "long one"); await b.tap(BUTTON); await b.wait(BOX, 5000); await add("Long heading");
  const long = JSON.parse(await b.evaluate(`sessionStorage.getItem(${literal(`workroom.draft.marks.${id}`)})`)).at(-1);
  ok(JSON.stringify(long).includes("a😀\"") , "a long heading is cut between two signs", JSON.stringify(long).slice(0, 400));
  await b.tap("#cm-chips .cm-chip.mark:last-child button:last-of-type");
  await b.evaluate("getSelection().removeAllRanges()");

  // ------------------------------------------------------------------------------------------ a document, the keys alone
  await file("letter.docx", "#preview .preview-doc p.add");
  await b.evaluate("document.querySelector('#preview .markable').focus()");
  await key("Home"); await key("ArrowDown"); await key("ArrowDown", SHIFT); await key("ArrowDown", SHIFT);
  await b.wait(BUTTON, 5000); await key("Enter");
  ok(await place() === "letter.docx, paragraphs 2 to 3, under “Our fence”" && await b.text(`${BOX} blockquote`) === "Dear neighbour,\nThe fence is yours.", "with the keys alone, paragraph after paragraph of a Word document; what the change took out is not among them",
    `${await place()} ${await b.text(`${BOX} blockquote`)}`);
  await b.send("Input.insertText", { text: "Kinder" }); await key("Enter"); await b.gone(BOX, 5000);
  ok(await b.evaluate("document.activeElement?.classList.contains('markable')"), "the keyboard is back at the document then", await b.evaluate("document.activeElement?.outerHTML.slice(0, 80)"));
  const gone = await b.evaluate("(() => { const e = document.querySelector('#preview .preview-doc [data-gone] del'); getSelection().selectAllChildren(e); return e.textContent; })()");
  await b.wait(BUTTON, 5000); await b.tap(BUTTON);
  ok(gone === "The fence is ours." && await place() === "letter.docx, under “Our fence”, taken out by the change", "by itself it can be replied to", await place());
  await b.key("Escape"); await b.gone(BOX, 5000); await b.evaluate("getSelection().removeAllRanges()");

  // ---------------------------------------------------------------------------------------------------- a table's cells
  await file("prices.csv", cellSel("B3"));
  const at = await cellAt("B2"); await mouse("mousePressed", at); await mouse("mouseReleased", at); await b.wait(BUTTON, 5000);
  ok((await picked()).join() === "2", "a press marks a cell", (await picked()).join());
  await b.tap(BUTTON); ok(await place() === "prices.csv, B2", "which is named as a spreadsheet names it", await place()); await b.key("Escape"); await b.gone(BOX, 5000); await b.key("Escape"); await b.gone(BUTTON, 5000);
  await drag(await cellAt("C3"), await cellAt("A2"));
  ok((await picked()).join("|") === "bread, white|2|May|cake||June" && await b.evaluate("getSelection().isCollapsed"), "a drag marks a block, also upwards", (await picked()).join("|"));
  await w.shot("mark-places-cells.png");
  const copied = await b.evaluate("(() => { const d = new DataTransfer(), e = new ClipboardEvent('copy', { clipboardData: d, bubbles: true, cancelable: true }); document.querySelector('#preview table').dispatchEvent(e); return d.getData('text/plain'); })()");
  ok(copied === "bread, white\t2\tMay\ncake\t\tJune", "and is copied as a spreadsheet copies it", copied);
  await b.tap(BUTTON);
  ok(await place() === "prices.csv, A2 to C3" && await b.text(`${BOX} blockquote`) === "bread, white | 2 | May\ncake | (empty) | June", "the reply holds it as a small table", await b.text(`${BOX} blockquote`));
  await add("June is late");
  ok((await picked()).length === 0, "and then nothing is marked any more");

  // ------------------------------------------------------------------------------------------- a second sheet, by the keys
  await file("costs.xlsx", cellSel("C3", "May"));
  await b.evaluate("document.querySelector('#preview table[data-grid=May]').focus()");
  await key("ArrowDown"); await key("ArrowDown"); await key("ArrowRight"); await key("ArrowDown", SHIFT); await key("ArrowRight", SHIFT);
  const follows = await b.evaluate("document.getElementById(document.querySelector('#preview table[data-grid=May]').getAttribute('aria-activedescendant'))?.textContent");
  ok((await picked()).join() === "300,yes,90,no" && follows === "no", "the arrow keys go from cell to cell, Shift takes a block, and a screen reader follows", `${(await picked()).join()} ${follows}`);
  await key("Enter");
  ok(await place() === "costs.xlsx, sheet May, B2 to C3", "the second sheet is named", await place());
  await b.send("Input.insertText", { text: "Pay it" }); await key("Enter"); await b.gone(BOX, 5000);

  const at4 = await cellAt("A4", "May"); await drag(at4, await cellAt("B4", "May")); await b.wait(BUTTON, 5000); await b.tap(BUTTON); await b.wait(BOX, 5000);
  ok(await b.text(`${BOX} blockquote`) === "C:\\a | x\\\\\\|y", "a cell that holds the sign between two cells is told apart from two", await b.text(`${BOX} blockquote`));
  await b.key("Escape"); await b.gone(BOX, 5000); await b.key("Escape"); await b.settle();

  // ----------------------------------------------------------------------------------------------- what the agent is told
  fs.appendFileSync(`${copy}/plan.md`, "\nOne more line.\n");
  await b.write(ED, "say Seen."); await b.click("#followup-send");
  const next = (await idle(id, 3)).task.head_sha;
  const sent = (await lastPrompt(id)).marks;
  ok(sent.length === 4 && sent.every((m) => m.at.commit === head) && JSON.stringify(sent.map((m) => m.at.rows ?? m.at.lines ?? m.at.paragraphs)) === "[[10,11],[2,3],[2,3],[2,3]]" && sent[3].at.sheet === "May" && sent[2].at.sheet === undefined,
    "each goes with its place and the version that was read", JSON.stringify(sent.map((m) => m.at)));

  // ----------------------------------------------------------------------- the agent ends a turn while a remark is written
  await b.until(`document.querySelector("#pane-changes").innerText.includes(${literal(`Finish ${next.slice(0, 7)}`)}) && !!document.querySelector("#preview table[data-grid=May]")`, "the file as it is after that turn", 10000);
  await b.evaluate("document.querySelector('#preview table[data-grid=May]').focus()"); await key("ArrowDown"); await key("Enter"); await place();
  await b.send("Input.insertText", { text: "Still writing" });
  fs.writeFileSync(`${copy}/other.txt`, "x\n"); await post(`/api/tasks/${id}/prompt`, { text: "say other" }); await idle(id, 4);
  await b.until("document.querySelectorAll('#cm-chips .cm-chip.mark').length === 1", "the remark in the reply", 10000).catch(() => {});
  ok(/Item\s+Still writing/.test((await texts("#cm-chips .cm-chip.mark .cm-mark")).join()) && /What you were writing/.test(await b.text("body")), "what is being written as the file is read anew goes into the reply, and a note says so", (await texts("#cm-chips .cm-chip.mark .cm-mark")).join());
  await b.tap("#cm-chips .cm-chip.mark button:last-of-type");

  // -------------------------------------------------------------------------------------------------------- the way back
  await b.click('#tabs [data-tab="session"]'); await b.settle();
  const quote = (n) => `[...document.querySelectorAll("#stream .said-marks button")][${n}].click()`;
  await b.evaluate(quote(0));
  await b.until("document.querySelector('#rv-file')?.textContent === 'plan.md' && CSS.highlights.has('found-words')", "the words to be shown", 10000);
  const shown = await b.evaluate("[...CSS.highlights.get('found-words')][0].toString()");
  ok(shown.replace(/\s+/g, " ") === "costs ten a tin", "a press on the words in the conversation opens the document and shows them", shown);
  await b.evaluate(quote(3));
  await b.until("document.querySelectorAll('#preview table[data-grid=May] .picked').length === 4", "the cells to be shown", 10000);
  ok((await picked()).join() === "300,yes,90,no", "and on cells, their sheet with them marked", (await picked()).join());
  await b.evaluate(quote(1));
  await b.until("document.querySelector('#rv-file').textContent === 'letter.docx' && CSS.highlights.has('found-words')", "the paragraphs", 10000);

  // ------------------------------------------------------------------------------------------------- changed since then
  fs.writeFileSync(`${copy}/prices.csv`, "item,price,due\nbread,3,May\ncake,4,June\n"); fs.writeFileSync(`${copy}/plan.md`, "# Plan\n\nNothing of it.\n");
  await post(`/api/tasks/${id}/prompt`, { text: "say changed" }); await idle(id, 5); await b.settle();
  await b.evaluate(quote(2));
  await b.until("/These cells have changed since/.test(document.body.innerText)", "the note", 10000).catch(() => {});
  ok(/These cells have changed since/.test(await b.text("body")) && (await picked()).join() === "bread,3,May,cake,4,June", "cells that say something else now are shown with a word about it", (await picked()).join());
  await b.evaluate(quote(0));
  await b.until("/These words are not in the file any more/.test(document.body.innerText)", "the note", 10000).catch(() => {});
  ok(/These words are not in the file any more/.test(await b.text("body")) && await b.text("#rv-file") === "plan.md", "words that are gone are not shown elsewhere");

  // --------------------------------------------------------------------------------------------- a phone's size, by touch
  // The note of the step before is put away: going by itself, it moves what is above it from under a finger.
  await b.evaluate("document.querySelector('#toast').hidden = true"); await b.viewport(390, 844); await b.settle();
  await b.evaluate(quote(3)); await b.until("!!document.querySelector('.info-open #preview table[data-grid=May] .picked')", "the cells over the conversation", 10000); await b.settle();
  const touch = (enabled) => b.send("Emulation.setTouchEmulationEnabled", { enabled });
  await b.finger(cellSel("A2", "May")); await touch(true); await b.settle();
  ok((await picked()).join() === "Food" && await b.visible(".cell-grip"), "a tap marks a cell, with a handle at its corner", (await picked()).join());
  await b.finger(cellSel("C3", "May")); await b.settle();
  ok(await b.evaluate("(() => { const t = document.querySelector('#preview [data-sheet=May]'); return t.scrollHeight <= t.clientHeight && t.scrollWidth <= t.clientWidth; })()"), "and in the table's last corner it makes nothing scroll");
  await b.finger(cellSel("A2", "May")); await b.settle();
  const from = await b.evaluate("(() => { const r = document.querySelector('.cell-grip').getBoundingClientRect(); return { x: r.right - 8, y: r.bottom - 8 }; })()"), to = await cellAt("B3", "May");
  await b.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [from] });
  for (let i = 1; i <= 4; i++) await b.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: [{ x: from.x + ((to.x - from.x) * i) / 4, y: from.y + ((to.y - from.y) * i) / 4 }] });
  await b.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] }); await b.settle();
  ok((await picked()).join() === "Food,300,Power,90" && await w.fits(), "which takes a block along", (await picked()).join());
  await w.shot("mark-places-phone.png");
  await b.tap(BUTTON); ok(await place() === "costs.xlsx, sheet May, A2 to B3", "to be replied to as any other", await place());
  await add("By touch"); await touch(false);
  await b.finger(cellSel("A1", "May")); await b.settle(); const one = (await picked()).join();
  await b.finger(cellSel("A1", "May")); await b.settle();
  ok(one === "Item" && (await picked()).length === 0, "a second tap takes the marking off");

  await w.done();
} catch (e) { await b.shot("/tmp/places-fail.png").catch(() => {}); await w.done(e); }
