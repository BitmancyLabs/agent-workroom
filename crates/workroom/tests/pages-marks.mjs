// seconds: 40
// fits: crates/workroom/web-app/src/lib/marks.ts crates/workroom/web-app/src/chat/marks.ts crates/workroom/web-app/src/chat/MarkChip.tsx crates/workroom/web-app/src/chat/drafts.ts
// fits: crates/workroom/web-app/src/task/marking.ts crates/workroom/web-app/src/task/ReplyTo.tsx crates/workroom/web-app/src/task/RemarkBox.tsx crates/workroom/web-app/src/task/SaidMarks.tsx
// fits: crates/workroom/web-app/src/task/showPlace.ts crates/workroom/web-app/src/components/app/remark.tsx crates/workroom/src/engine/composer/marks.rs
// Words marked in an agent's answer and replied to: the button beside them, the box for a remark, the chips above the
// reply box, what the conversation shows and what the agent is told. Kept over a load of the page, given back by a
// refused message and by the up arrow, with a key taken out, by the keyboard, at a phone's size and on a dark page.
// Lines of a change are in pages-mark-lines.mjs.
//   node pages-marks.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-marks");
const { b, ok, get, post } = w;
// A value as a literal of the code the browser runs: characters that could end a script or a line in it are escaped too.
const literal = (value) => JSON.stringify(value).replace(/[<>\/\u2028\u2029]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const ED = "#followup [contenteditable]", BOX = "#remark", BUTTON = "#reply-to";
const ANSWER = "#stream [data-kind=say][data-entry]";
const RESTS = "['ready for you', 'answer ready to read'].includes(document.querySelector('#t-state')?.textContent)";
const texts = (sel) => b.evaluate(`[...document.querySelectorAll(${literal(sel)})].map((e) => e.innerText.trim())`);
const inBox = () => b.evaluate(`(document.querySelector(${literal(ED)})?.innerText ?? "").trim()`);
const chips = async () => (await texts("#cm-chips .cm-chip.mark .cm-mark")).map((t) => t.replace(/\s*\n\s*/g, " | "));
const kept = (id) => b.evaluate(`sessionStorage.getItem(${literal(`workroom.draft.marks.${id}`)})`);
const events = async (id) => (await get(`/api/tasks/${id}`)).events;
const lastPrompt = async (id) => (await events(id)).filter((e) => e.kind === "prompt").at(-1).data;
const at = { x: 0, y: 0 };
const mouse = (type, x, y, more = {}) => b.send("Input.dispatchMouseEvent", { type, x, y, button: "left", buttons: type === "mouseReleased" ? 0 : 1, clickCount: 1, ...more });
// Where the first letter of `from` and the last of `to` stand in the first of `sel` that holds both.
const span = (sel, from, to) => b.evaluate(`(() => {
  for (const el of document.querySelectorAll(${literal(sel)})) {
    if (!el.textContent.includes(${literal(from)}) || !el.textContent.includes(${literal(to)})) continue;
    el.scrollIntoView({ block: "center" });
    const walk = document.createTreeWalker(el, NodeFilter.SHOW_TEXT), ends = [null, null];
    while (walk.nextNode()) {
      const n = walk.currentNode, a = n.data.indexOf(${literal(from)}), z = n.data.indexOf(${literal(to)});
      const spot = (i) => { const r = document.createRange(); r.setStart(n, i); r.setEnd(n, i + 1); return r.getBoundingClientRect(); };
      if (a >= 0 && !ends[0]) { const r = spot(a); ends[0] = { x: r.left + 1, y: r.top + r.height / 2 }; }
      if (z >= 0) { const r = spot(z + ${literal(to)}.length - 1); ends[1] = { x: r.right - 1, y: r.top + r.height / 2 }; }
    }
    return ends;
  }
  return null;
})()`);
// Marks words with the mouse, as a person does: from the first letter of `from` to the last of `to`.
const mark = async (from, to = from, sel = ANSWER) => {
  // Scrolled to by hand: the conversation stays at its end else.
  await b.evaluate("document.querySelector('#stream').dispatchEvent(new WheelEvent('wheel'))");
  await span(sel, from, to); await b.settle();
  const ends = await span(sel, from, to);
  if (!ends?.[0] || !ends[1]) throw new Error("the words to mark are not there");
  const [a, z] = ends;
  await mouse("mouseMoved", a.x, a.y, { button: "none", buttons: 0 });
  await mouse("mousePressed", a.x, a.y);
  for (let i = 1; i <= 6; i++) await mouse("mouseMoved", a.x + ((z.x - a.x) * i) / 6, a.y + ((z.y - a.y) * i) / 6);
  await mouse("mouseReleased", z.x, z.y);
  Object.assign(at, z);
  await b.settle();
};
const openBox = async (from, to) => { await mark(from, to); await b.tap(BUTTON); await b.wait(BOX, 20000); };
const add = async (from, to, remark = "") => { await openBox(from, to); if (remark) await b.write("#remark-words", remark).catch(() => b.type("#remark-words", remark)); await b.tap("#remark-add"); await b.gone(BOX, 5000); };
const shows = (sel) => b.visible(sel);
const send = () => b.click("#followup-send");
const rest = async (id, turns) => { await waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length >= turns; }, `turn ${turns}`); await b.until(RESTS, "the turn to end on the page", 20000); await b.settle(); };

const LONG = ["Mix the flour with two cups of water.", "Let it rest for an hour, then bake it.", "", "- First the oven", "- Then the tin", "", "```", "bake --hot", "wait 30", "```", "", "Enjoy it warm."].join("\\n");
try {
  const { id } = await post("/api/tasks", { project_id: w.project.id, title: "Bread", prompt: `md ${LONG}` });
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => (await get(`/api/tasks/${id}`)).task.state === "idle", "the first turn");
  const other = (await post("/api/tasks", { project_id: w.project.id, title: "Other", prompt: "say Nothing." })).id;
  await b.goto(`${w.url}#task-${id}`);
  await b.wait(ANSWER, 20000); await b.until(RESTS, "the first turn on the page", 20000);

  // ------------------------------------------------------------------------------------------------- one mark, sent now
  ok(!(await shows(BUTTON)), "with nothing marked there is no button");
  await mark("two cups"); await b.wait(BUTTON, 5000).catch(() => {});
  ok(await shows(BUTTON) && (await texts(BUTTON)).join() === "Reply to this", "words marked in an answer bring “Reply to this”", (await texts(BUTTON)).join());
  const near = await b.evaluate(`document.querySelector(${literal(BUTTON)}).getBoundingClientRect().toJSON()`);
  ok(Math.abs(near.top - at.y) < 60 && Math.abs(near.left - at.x) < 200, "beside the words", JSON.stringify({ near, at }));
  await w.shot("marks-button.png");
  await mouse("mousePressed", at.x, at.y + 150); await mouse("mouseReleased", at.x, at.y + 150);
  ok(await b.gone(BUTTON, 5000).then(() => true, () => false), "a press beside them takes the button away");
  await mark("Bread", "Bread", "#t-title");
  ok(!(await b.evaluate(`!!document.querySelector(${literal(BUTTON)})`)), "other words of the page bring no button");
  await b.evaluate("getSelection().removeAllRanges()");

  await b.write(ED, "say Thanks.");
  await openBox("two cups");
  ok(await b.evaluate("document.activeElement?.id") === "remark-words" && (await texts(`${BOX} blockquote`)).join() === "two cups", "the button opens a box that shows the words, with the cursor in the remark", (await texts(BOX)).join());
  await b.type("#remark-words", "Make it four");
  await w.shot("marks-remark.png");
  await b.tap("#remark-send"); await b.gone(BOX, 5000);
  await rest(id, 2);
  const first = await lastPrompt(id);
  ok(first.text === "say Thanks." && first.marks?.length === 1 && first.marks[0].words === "two cups" && first.marks[0].remark === "Make it four",
    "Send sends the mark at once with what is typed in the reply box", JSON.stringify(first));
  ok(await inBox() === "" && (await chips()).length === 0 && (await kept(id)) === null, "and the box is empty then");
  const said = (await texts("#stream .msg.you")).at(-1);
  ok(/two cups[\s\S]*Make it four[\s\S]*say Thanks\./.test(said) && !/quot|commit|> /i.test(said), "the conversation shows the words and the remark above the message, not what the agent was told", said);

  // ------------------------------------------------------------------------------------- several, over paragraphs, a list and code
  await add("cups", "rest for", "Which one?");
  await add("First the", "wait 30");
  await add("Enjoy", "warm");
  ok((await chips()).length === 3 && (await chips())[0].startsWith("cups of water. Let it rest for") && (await chips())[0].endsWith("Which one?"), "three places stand above the reply box, each with its first words and its remark", (await chips()).join(" / "));
  const held = JSON.parse(await kept(id));
  ok(held[0].words === "cups of water.\nLet it rest for" && held[1].words === "First the oven\nThen the tin\nbake --hot\nwait 30", "their words keep the lines of paragraphs, of a list and of code, without the page's own buttons", JSON.stringify(held.map((m) => m.words)));
  ok((await texts("#cm-chips + *, .cm-root [role=status]")).some((t) => t === "3 places you marked go with this message"), "a screen reader is told how many go", (await texts(".cm-root [role=status]")).join());
  await w.shot("marks-chips.png");

  // A chip opens: its remark is changed, its place shown, and it is taken out.
  await b.tap("#cm-chips .cm-chip.mark:nth-of-type(2) .cm-mark"); await b.wait(BOX, 5000);
  await b.type("#remark-words", "Hotter"); await b.key("Escape"); await b.gone(BOX, 5000);
  ok((await chips())[1].endsWith("Hotter") && JSON.parse(await kept(id))[1].remark === "Hotter", "a remark is changed in its chip", (await chips()).join(" / "));
  await b.evaluate("document.querySelector('#stream').scrollTop = 0");
  await b.tap("#cm-chips .cm-chip.mark:nth-of-type(2) .cm-mark"); await b.wait(BOX, 5000);
  // Not waiting for the page to rest: the place is shown for three seconds only.
  await b.evaluate(`document.querySelector(${literal(`${BOX} [data-go]`)}).click()`); await b.gone(BOX, 5000);
  await b.until("CSS.highlights.has('found-words')", "the place to be shown", 5000).catch(() => {});
  const marked = await b.evaluate("(() => { const h = CSS.highlights.get('found-words'); return h ? [...h][0].toString().replace(/\\s+/g, ' ').trim() : ''; })()");
  ok(/^First the oven.*wait 30$/.test(marked), "a press on the words goes back to them in the conversation, across a list and code", marked);
  await b.tap("#cm-chips .cm-chip.mark:nth-of-type(3) .cm-mark"); await b.wait(BOX, 5000);
  await b.tap("#remark-remove"); await b.gone(BOX, 5000);
  ok((await chips()).length === 2, "and taken out there", (await chips()).join(" / "));

  // ------------------------------------------------------------------------------------------------ kept over a load
  await b.write(ED, "say Both.");
  await b.reload(); await b.wait(ED, 20000);
  await b.until("document.querySelectorAll('#cm-chips .cm-chip.mark').length === 2", "the chips after a load", 5000).catch(() => {});
  ok((await chips()).length === 2 && (await chips())[1].endsWith("Hotter") && await inBox() === "say Both.", "words and marks are there after the page loads again", `${(await chips()).join(" / ")} | ${await inBox()}`);

  // ----------------------------------------------------------------------------------------------- refused, it comes back
  await b.until(RESTS, "the task to rest", 20000);
  await b.write(ED, "/nosuch please"); await send();
  await b.until("document.querySelectorAll('#cm-chips .cm-chip.mark').length === 2", "the chips after the refusal", 5000).catch(() => {});
  ok((await chips()).length === 2 && await inBox() === "/nosuch please", "a refused message comes back with its marks", `${(await chips()).join(" / ")} | ${await inBox()}`);
  await b.write(ED, "say Both."); await send(); await rest(id, 3);
  const both = await lastPrompt(id);
  ok(both.marks.map((m) => m.remark).join() === "Which one?,Hotter", "sent, both are in one message", JSON.stringify(both));

  // The up arrow brings the last message back with its marks.
  await b.evaluate(`document.querySelector(${literal(ED)}).focus()`); await b.key("ArrowUp");
  await b.until("document.querySelectorAll('#cm-chips .cm-chip.mark').length === 2", "the chips of the last message", 5000).catch(() => {});
  ok((await chips()).length === 2 && await inBox() === "say Both.", "the up arrow brings the last message back with its marks", `${(await chips()).join(" / ")} | ${await inBox()}`);
  for (let i = 0; i < 2; i++) { await b.tap("#cm-chips .cm-chip.mark > button:last-of-type"); }
  await b.write(ED, "");

  // -------------------------------------------------------------------- on a slow line, with another task looked at meanwhile
  await b.until(RESTS, "the task to rest", 20000);
  await add("Enjoy", "warm", "How warm?");
  await b.write(ED, "say Slow.");
  await b.evaluate("(() => { const real = window.fetch; window.fetch = async (to, how) => { if (String(to?.url ?? to).endsWith('/prompt')) { window.fetch = real; await new Promise((go) => { window.letGo = go; }); } return real(to, how); }; })()");
  await send(); await b.until("!!window.letGo", "the message to be on its way", 5000);
  await b.evaluate(`location.hash = ${literal(`#task-${other}`)}`); await b.until("document.querySelector('#t-title')?.innerText.includes('Other')", "the other task", 10000);
  await b.evaluate(`location.hash = ${literal(`#task-${id}`)}`); await b.wait(ANSWER, 10000); await b.wait(ED, 10000); await b.settle();
  const back = [(await chips()).length, await inBox()];
  await b.evaluate("window.letGo()"); await rest(id, 4);
  ok(back.join() === "0," && (await chips()).length === 0 && (await kept(id)) === null && (await lastPrompt(id)).marks.length === 1, "a mark on its way is not in the box again when the person comes back to the task", `${back.join()} ${(await chips()).join()}`);

  // ------------------------------------------------------------------------------------------ while the agent writes on
  await post(`/api/tasks/${id}/prompt`, { text: "say Alpha one.\nwaitfor go\nsay Beta two.\nsay Gamma three.\nwaitfor go" });
  await b.until(`[...document.querySelectorAll(${literal(ANSWER)})].some((e) => e.innerText.includes("Alpha one"))`, "the first words", 20000);
  await b.settle();
  await mark("Alpha one"); await b.wait(BUTTON, 5000);
  const before = await b.evaluate(`document.querySelector(${literal(BUTTON)})?.getBoundingClientRect().top ?? -1`);
  await w.go(id);
  await b.until(`[...document.querySelectorAll(${literal(ANSWER)})].some((e) => e.innerText.includes("Gamma three"))`, "the next words", 20000);
  await b.settle();
  const after = await b.evaluate(`document.querySelector(${literal(BUTTON)})?.getBoundingClientRect().top ?? -1`);
  ok(before > 0 && before === after && await b.evaluate("getSelection().toString()") === "Alpha one", "words marked while the agent writes on neither jump nor vanish as more comes", `${before} ${after}`);
  await b.tap(BUTTON); await b.wait(BOX, 5000); await b.type("#remark-words", "Why one?"); await b.tap("#remark-send"); await b.gone(BOX, 5000);
  await b.wait("#queue .qi[data-queued]:not(.sending)", 10000);
  ok(/1 marked place/.test((await texts("#queue .qi")).join()), "a message with a mark waits like any other, and says that it has one", (await texts("#queue .qi")).join());
  await b.tap("#queue .q-edit"); await b.wait("#queue .q-text", 5000); await b.type("#queue .q-text", "say Waited."); await b.tap("#queue .q-save"); await b.gone("#queue .q-text", 5000);
  await w.go(id); await rest(id, 6);
  const waited = await lastPrompt(id);
  ok(waited.text === "say Waited." && waited.marks?.[0].words === "Alpha one" && waited.marks[0].remark === "Why one?", "changed while it waited, it goes with its mark", JSON.stringify(waited));

  // ---------------------------------------------------------------------------------------------------- a key in a mark
  // Put together here, so that no scan of this repository stops on one.
  const NPM = `${"npm"}_${"q7Zk2Xw9Lm4Rt8Vb3Np6".repeat(2)}`;
  await add("Gamma three", "Gamma three", `Use ${NPM} there`);
  await b.write(ED, "say Used."); await send(); await b.wait("#key-notice[open]", 10000);
  const notice = await b.text("#key-notice[open]");
  ok(/remark/.test(notice) && !notice.includes(NPM), "a key in a remark brings the notice, which says where it is and not the key", notice.replace(NPM, "KEY"));
  await b.click("#key-notice[open] button[value=out]"); await b.gone("#key-notice[open]", 5000);
  await b.until("document.querySelectorAll('#cm-chips .cm-chip.mark').length === 1", "the chip", 5000).catch(() => {});
  ok((await chips()).join() === "Gamma three | Use there" || /Gamma three \| Use\s+there/.test((await chips()).join()), "taken out, the chip has the rest", (await chips()).join().replace(NPM, "KEY"));
  await send(); await rest(id, 7);
  ok(!JSON.stringify(await get(`/api/tasks/${id}`)).includes(NPM), "and the key went nowhere");

  // ------------------------------------------------------------------------------------------------------ the keyboard
  // Marked with Shift and the arrows, as a person does who browses the page with a cursor (F7) or a screen reader.
  await b.evaluate(`(() => { const el = [...document.querySelectorAll(${literal(ANSWER)})].find((e) => e.innerText.includes("Gamma three")); const n = document.createTreeWalker(el, NodeFilter.SHOW_TEXT).nextNode(); document.activeElement?.blur(); getSelection().setBaseAndExtent(n, 0, n, 5); })()`);
  await b.wait(BUTTON, 5000);
  const chord = { key: "F2", code: "F2", windowsVirtualKeyCode: 113, modifiers: 2 };
  await b.send("Input.dispatchKeyEvent", { type: "rawKeyDown", ...chord }); await b.send("Input.dispatchKeyEvent", { type: "keyUp", ...chord });
  await b.wait(BOX, 5000);
  await b.send("Input.insertText", { text: "By hand" }); await b.key("Enter"); await b.gone(BOX, 5000);
  ok((await chips()).join() === "Gamma | By hand", "Ctrl F2 opens the box for the marked words, and Enter adds it", (await chips()).join());
  ok(await b.evaluate(`document.querySelector(${literal(BUTTON)}) === null`), "the button is gone then");

  // ------------------------------------------------------------------------------------------- a phone, and a dark page
  await b.media([{ name: "prefers-color-scheme", value: "dark" }]);
  await b.viewport(390, 844); await b.send("Emulation.setTouchEmulationEnabled", { enabled: true }); await b.settle();
  await b.evaluate(`(() => { const el = [...document.querySelectorAll(${literal(ANSWER)})].find((e) => e.innerText.includes("two cups")); el.scrollIntoView({ block: "center" }); const n = document.createTreeWalker(el, NodeFilter.SHOW_TEXT).nextNode(); getSelection().setBaseAndExtent(n, 4, n, 20); })()`);
  await b.wait(BUTTON, 5000);
  const clear = await b.evaluate(`(() => { const a = document.querySelector(${literal(BUTTON)}).getBoundingClientRect(), s = getSelection().getRangeAt(0).getBoundingClientRect(); return { gap: a.top - s.bottom, height: a.height, right: innerWidth - a.right, left: a.left }; })()`);
  ok(clear.gap > 80 && clear.height >= 40 && clear.right >= 0 && clear.left >= 0, "on a phone the button stands away from the words, clear of the browser's handles and menu", JSON.stringify(clear));
  await w.shot("marks-phone-button.png");
  await b.finger(BUTTON); await b.wait(BOX, 5000);
  const top = await b.evaluate(`document.querySelector(${literal(BOX)}).getBoundingClientRect().toJSON()`);
  ok(top.top < 40 && top.left >= 0 && top.right <= 390 && await w.fits(), "and the box at the top, where no keyboard covers it", JSON.stringify(top));
  ok((await w.contrast(`${BOX} blockquote`)) >= 4.5, "its words are easy to read on a dark page", String(await w.contrast(`${BOX} blockquote`)));
  await w.shot("marks-phone-box.png");
  await b.finger("#remark-add"); await b.gone(BOX, 5000);
  ok((await chips()).length === 2, "added there too", (await chips()).join(" / "));
  await w.shot("marks-phone-chips.png");

  await w.done();
} catch (e) { await b.shot("/tmp/marks-fail.png").catch(() => {}); await w.done(e); }
