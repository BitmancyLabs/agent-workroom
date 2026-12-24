// seconds: 25
// fits: crates/workroom/web-app/src/lib/beside.ts crates/workroom/web-app/src/shell/Beside.tsx crates/workroom/web-app/src/shell/AsideButton.tsx crates/workroom/web-app/src/shell/PlaceView.tsx
// Another page beside a task's conversation, on a wide window, with the mouse: opened from its row in the side column
// (the small button, or a click with Ctrl held) while a plain click still goes there; made wider and narrower; put aside
// and brought back as it was left; closed; opened in full. The address says it, so a reload and Back do what a person
// expects. The conversation keeps its place, and the half-written reply its words. pages-beside-small.mjs has the
// keyboard, a narrow window, a phone and the organizations; pages-page-beside-later.mjs a page that is not here yet.
//   node pages-page-beside.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-page-beside");
const { b, ok, get, post } = w;
const ED = "#composer [contenteditable]", STREAM = "#main #stream";
// A value as a literal of the code the browser runs: characters that could end a script or a line in it are escaped too.
const q = (value) => JSON.stringify(value).replace(/[<>\/\u2028\u2029]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const hash = () => b.evaluate("location.hash");
const inBox = () => b.evaluate(`(document.querySelector(${q(ED)})?.innerText ?? "").trim()`);
const shown = (css) => b.evaluate(`!!document.querySelector(${q(css)})?.checkVisibility({ visibilityProperty: true })`);
const wide = (css) => b.evaluate(`Math.round(document.querySelector(${q(css)})?.getBoundingClientRect().width ?? 0)`);
const isBeside = (place) => b.until(`location.hash === ${q(`#task-${fair}?beside=${place}`)} && !!document.querySelector("#beside")?.checkVisibility({ visibilityProperty: true })`, `${place} beside the conversation`, 10000);
const isAside = (place) => b.until(`location.hash === ${q(`#task-${fair}?aside=${place}`)} && !!document.querySelector("#t-aside")`, `${place} put aside`, 10000);
const alone = () => b.until(`location.hash === ${q(`#task-${fair}`)} && !document.querySelector("#beside")`, "the conversation alone", 10000);
// A click with Ctrl held, as a person makes it.
async function ctrlClick(css) {
  const at = await b.evaluate(`(() => { const e = document.querySelector(${q(css)}); e.scrollIntoView({ block: "center" }); const r = e.getBoundingClientRect(); return { x: r.left + r.width / 3, y: r.top + r.height / 2 }; })()`);
  for (const type of ["mousePressed", "mouseReleased"]) await b.send("Input.dispatchMouseEvent", { type, ...at, button: "left", buttons: type === "mousePressed" ? 1 : 0, clickCount: 1, modifiers: 2 });
  await b.settle();
}
let fair;

try {
  const lines = Array.from({ length: 60 }, (_, i) => `say Point ${i + 1} of the fair: who brings the tables, and when they come.`).join("\n");
  const make = async (title, prompt) => {
    const { id } = await post("/api/tasks", { project_id: w.project.id, title, prompt });
    await post(`/api/tasks/${id}/start`);
    await waitFor(async () => (await get(`/api/tasks/${id}`)).task.state === "idle", `${title}'s first turn`);
    return id;
  };
  let thanks;
  [fair, thanks] = await Promise.all([make("Plan the spring fair", `writenow fair.md tables\n${lines}`), make("Thank the volunteers", "say Ready.")]);
  await b.viewport(1440, 900, false);
  await b.goto(`${w.url}#task-${fair}`);
  await b.wait(ED, 20000); await b.settle();

  // ------------------------------------------------------------------------------------- the way in
  await b.write(ED, "say Book the hall for May");
  // Read in the middle: the wheel, as a hand turns it, then a place part of the way up.
  const mid = await b.evaluate(`(() => { const r = document.querySelector(${q(STREAM)}).getBoundingClientRect(); return { x: r.left + 60, y: r.top + 80 }; })()`);
  await b.send("Input.dispatchMouseEvent", { type: "mouseWheel", ...mid, deltaX: 0, deltaY: -1500 });
  await b.settle();
  const first = () => b.evaluate(`(() => { const s = document.querySelector(${q(STREAM)}), top = s.getBoundingClientRect().top; const words = /Point (\\d+) of/g; const walk = document.createTreeWalker(s, NodeFilter.SHOW_TEXT);
    for (let n = walk.nextNode(); n; n = walk.nextNode()) for (const m of n.textContent.matchAll(words)) { const r = document.createRange(); r.setStart(n, m.index); r.setEnd(n, m.index + m[0].length); if (r.getBoundingClientRect().bottom > top) return Number(m[1]); } return 0; })()`);
  const reading = await first();
  ok(reading > 1 && reading < 60, "the conversation is read somewhere in its middle", String(reading));

  const opener = "#side .open-beside[data-beside=board]";
  await b.wait(opener, 5000);
  // A browser with no mouse, as one run by a test may say it is, shows the buttons always.
  await b.pointAt("#jump");
  ok((await b.evaluate(`getComputedStyle(document.querySelector(${q(opener)})).opacity === (matchMedia("(hover: none)").matches ? "1" : "0")`)), "a row's button for beside stays out of sight until the row is pointed at, where there is a mouse");
  await b.pointAt("#side [data-view=board]");
  await b.until(`getComputedStyle(document.querySelector(${q(opener)})).opacity === "1"`, "the button to show", 3000);
  ok(!(await b.evaluate(`!!document.querySelector('#side .open-beside[data-beside="task-${fair}"]')`)), "the open task's own row has none");
  await b.tap(opener);
  await isBeside("board");
  ok(await shown(ED) && await shown("#beside-view[data-view=board]"), "the button opens the page beside the conversation, and both show", await hash());
  ok(await inBox() === "say Book the hall for May", "the half-written reply is still there", await inBox());
  ok(Math.abs(await first() - reading) <= 1, "the conversation is where it was read", `${reading} then ${await first()}`);
  ok(await b.evaluate("document.querySelector('#beside').contains(document.activeElement)"), "the page beside has the keyboard");
  await w.shot("beside-board.png");
  // Finish: the details have no room now, so the task's head has it.
  ok(await b.evaluate("!!document.querySelector('#main .details') && !document.querySelector('#main .details').checkVisibility()") && await shown("#main #t-finish"), "with the details out of the way, Finish is in the task's head");
  // Titles of many lengths, so that the head's first line is full after any of its parts.
  const apart = await b.evaluate(`(() => {
    const title = document.querySelector("#main #t-title").firstChild, was = title.nodeValue, out = [];
    const box = (css) => document.querySelector("#main " + css).getBoundingClientRect();
    for (let n = 4; n <= 90; n++) {
      title.nodeValue = "Plan the fair with the neighbours ".repeat(3).slice(0, n);
      const f = box("#t-finish"), p = box("#t-panel"), h = box(".task-head");
      if (Math.abs(f.top + f.bottom - p.top - p.bottom) > 4 || Math.abs(h.right - p.right) > 2 || p.left < f.right || p.left - f.right > 16) out.push(n);
    }
    title.nodeValue = was;
    return out;
  })()`);
  ok(apart.length === 0, "however long the title is, Finish and the details' button stand together at the right end of the head", `not with ${apart.length} lengths: ${apart.join(" ")}`);
  await b.tap("#main #t-finish"); await b.wait("[data-slot=alert-dialog-content]", 5000);
  await b.key("Escape"); await b.gone("[data-slot=alert-dialog-content]", 5000);
  ok(await shown("#beside"), "Escape in the question Finish asks closes the question, not the page beside");

  // ------------------------------------------------------------------------------------- wider, narrower
  const before = await wide("#beside");
  await b.drag("#beside-divider", { dx: -120, dy: 0 });
  const wider = await wide("#beside");
  ok(Math.abs(wider - before - 120) <= 4, "dragging the line to the left makes it wider", `${before} to ${wider}`);
  await b.drag("#beside-divider", { dx: 900, dy: 0 });
  ok(await wide("#beside") === 360, "it gets no narrower than a page can be", String(await wide("#beside")));
  await b.drag("#beside-divider", { dx: -1200, dy: 0 });
  ok(await wide("[data-place=main]") >= 400, "and leaves the conversation its room", String(await wide("[data-place=main]")));
  ok(await b.evaluate("document.scrollingElement.scrollWidth <= innerWidth"), "nothing runs off the window's side");
  await b.drag("#beside-divider", { dx: 200, dy: 0 });
  const chosen = await wide("#beside");

  // ------------------------------------------------------------------------- put aside, brought back, as it was
  await b.click("#side .open-beside[data-beside=tools]"); await isBeside("tools");
  await b.until("document.querySelector('#beside-main').scrollHeight > document.querySelector('#beside-main').clientHeight + 200", "a long page", 10000);
  await b.evaluate("document.querySelector('#beside-main').scrollTop = 150");
  const scrolled = await b.evaluate("document.querySelector('#beside-main').scrollTop");
  await b.tap("#beside-aside"); await isAside("tools");
  ok(!(await shown("#beside")) && (await b.text("#t-aside")).trim() === "Tools", "put aside, it is out of sight, and a button with its name stands above the reply box", await b.text("#t-aside"));
  ok(await b.evaluate(`document.querySelector("#t-aside").getBoundingClientRect().bottom <= document.querySelector("#composer").getBoundingClientRect().top + 1`), "above the reply box, not on it");
  ok(await wide("[data-place=main]") === await wide("#places") && await shown("#main .details"), "the conversation has the whole width again, with its details");
  await w.shot("beside-put-aside.png");
  await b.tap("#t-aside"); await isBeside("tools");
  ok(await b.evaluate("document.querySelector('#beside-main').scrollTop") === scrolled, "brought back, it is scrolled where it was left", `${scrolled}, ${await b.evaluate("document.querySelector('#beside-main').scrollTop")}`);
  ok(await wide("#beside") === chosen, "at the width it had");
  await ctrlClick(`#side .project-open[data-project="${w.project.id}"]`); await isBeside(`project/${w.project.id}`);
  await b.type("#beside-main #pp-say-text", "Paint the fence");
  await b.tap("#beside-aside"); await isAside(`project/${w.project.id}`);
  await b.tap("#t-aside"); await isBeside(`project/${w.project.id}`);
  ok(await b.evaluate("document.querySelector('#beside-main #pp-say-text').value") === "Paint the fence", "and what was typed in a page put aside is there when it comes back");
  await b.click("#beside-main #pp-team-chats .pp-edit"); await b.wait("#team-form", 10000); await b.key("Escape"); await b.gone("#team-form", 5000); await isBeside(`project/${w.project.id}`);
  ok(await shown("#beside-main #pp-name") && await shown(ED), "a new team chat asked for there and closed leads back to the project, still beside the conversation", await hash());
  await post(`/api/projects/${w.project.id}/files`, { name: "tables.md", data: Buffer.from("# Who brings the tables\n").toString("base64") });
  await b.click("#beside-main #pp-tab-files"); await b.click("#beside-main [data-file='tables.md'] .pp-file-open"); await b.wait("#pp-open-file .preview", 10000); await b.key("Escape"); await b.gone("#pp-open-file", 5000);
  ok(await shown("#beside-main #pp-files"), "Escape in a project's file opened there closes the file, not the page beside");
  await b.click("#side .open-beside[data-beside=tools]"); await isBeside("tools");

  // ------------------------------------------------------------------------------------- reload and Back
  await b.reload(); await b.wait(ED, 20000); await isBeside("tools");
  ok(await wide("#beside") === chosen, "a reload shows the same page beside the same task, as wide as before");
  ok(await inBox() === "say Book the hall for May", "and the half-written reply", await inBox());
  await b.tap("#beside-aside"); await isAside("tools");
  await b.reload(); await b.wait("#t-aside", 20000);
  ok(!(await shown("#beside")), "a page put aside is still aside after a reload, with its button");
  await b.evaluate("history.back()"); await isBeside("tools");
  ok(true, "Back brings back what was put aside");
  await b.tap("#beside-close"); await alone();
  await b.evaluate("history.back()"); await isBeside("tools");
  ok(await inBox() === "say Book the hall for May", "Back opens a closed page beside again, and the reply is untouched");

  // ------------------------------------------------------------------- links in it, another task, open in full
  await ctrlClick(`#side .tnav[data-task="${thanks}"]`); await isBeside(`task-${thanks}`);
  await b.wait(`#beside #t-key[data-id="${thanks}"]`, 10000);
  ok(await b.evaluate(`document.querySelector("#main #t-key").dataset.id === "${fair}"`), "a click with Ctrl held opens another task beside this one");
  ok(await b.evaluate("document.querySelectorAll('#t-aside').length") === 0 && await shown("#beside #composer [contenteditable]"), "with its own reply box");
  await b.write("#beside #composer [contenteditable]", "say A card each"); await b.key("Escape");
  ok(await shown("#beside"), "Escape in a reply box does not close the page beside");
  ok(await inBox() === "say Book the hall for May", "each task's box keeps its own words", await inBox());
  await w.shot("beside-task.png");
  await ctrlClick("#side [data-view=tasks]"); await isBeside("tasks");
  await b.wait(`#beside tr[data-task="${thanks}"]`, 10000);
  ok(await b.evaluate("document.querySelectorAll('#task-table').length") === 1, "a page that is kept drawn while another shows is drawn once");
  await b.tap(`#beside tr[data-task="${thanks}"] .t-title`); await isBeside(`task-${thanks}`);
  ok(true, "what is opened in the page beside opens there: the conversation stays");
  await b.click("#side .open-beside[data-beside=goals]"); await b.until("/beside=goals/.test(location.hash) && !!document.querySelector('#beside-view[data-view=goals]')", "Goals beside", 10000);
  await b.tap("#beside-full");
  await b.until("/^#goals/.test(location.hash) && !document.querySelector('#beside') && !document.querySelector('#view-goals').hidden", "Goals in full", 10000);
  ok(true, "opened in full, it takes the conversation's place");
  await b.evaluate("history.back()"); await b.wait("#beside-view[data-view=goals]", 10000); await b.wait(ED, 10000);
  ok(await inBox() === "say Book the hall for May", "Back shows both again, with the half-written reply", await inBox());

  // ------------------------------------------------------------------------------------- a plain click
  await b.tap("#side [data-view=usage]");
  await b.until("location.hash === '#usage' && !document.querySelector('#beside')", "Usage in full", 5000);
  ok(!(await b.evaluate("!!document.querySelector('#side .open-beside')")), "a plain click goes there, as before; and with no task open no row offers beside");
} catch (e) { await w.done(e); }
await w.done();
