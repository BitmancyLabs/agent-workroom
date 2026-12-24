// seconds: 25
// fits: crates/workroom/web-app/src/lib/beside.ts crates/workroom/web-app/src/shell/Beside.tsx crates/workroom/web-app/src/shell/AsideButton.tsx crates/workroom/web-app/src/hooks/use-narrow.ts
// Another page beside a task's conversation (pages-page-beside.mjs has the mouse on a wide window): by the keyboard alone,
// from Ctrl K, over the conversation as a sheet on a narrow window and a phone, and for the open organization only.
//   node pages-beside-small.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-beside-small");
const { b, ok, get, post } = w;
const ED = "#main #composer [contenteditable]";
// A value as a literal of the code the browser runs: characters that could end a script or a line in it are escaped too.
const q = (value) => JSON.stringify(value).replace(/[<>\/\u2028\u2029]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const hash = () => b.evaluate("location.hash");
const inBox = () => b.evaluate(`(document.querySelector(${q(ED)})?.innerText ?? "").trim()`);
const shown = (css) => b.evaluate(`!!document.querySelector(${q(css)})?.checkVisibility({ visibilityProperty: true })`);
const box = (css) => b.evaluate(`(() => { const r = document.querySelector(${q(css)}).getBoundingClientRect(); return { left: Math.round(r.left), right: Math.round(r.right), top: Math.round(r.top), bottom: Math.round(r.bottom), width: Math.round(r.width) }; })()`);
const at = () => b.evaluate("(() => { const e = document.activeElement; return e.id || e.getAttribute('aria-label') || e.tagName; })()");
const isBeside = (place) => b.until(`location.hash.endsWith(${q(`?beside=${place}`)}) && !!document.querySelector("#beside")?.checkVisibility({ visibilityProperty: true })`, `${place} beside the conversation`, 10000);
const isAside = () => b.until(`/\\?aside=/.test(location.hash) && !!document.querySelector("#t-aside")`, "a page put aside", 10000);
const alone = () => b.until(`!/\\?/.test(location.hash) && !document.querySelector("#beside")`, "the conversation alone", 10000);
// A key as a person presses it, with Ctrl held or not.
const CODES = { Enter: 13, Escape: 27, Tab: 9, ArrowLeft: 37, ArrowRight: 39, Home: 36, End: 35, k: 75 };
const press = async (key, ctrl = false) => {
  const e = { key, code: key === "k" ? "KeyK" : key, modifiers: ctrl ? 2 : 0, windowsVirtualKeyCode: CODES[key] };
  await b.send("Input.dispatchKeyEvent", { type: ctrl || key !== "Enter" ? "rawKeyDown" : "keyDown", ...e, ...(key === "Enter" && !ctrl ? { text: "\r" } : {}) });
  await b.send("Input.dispatchKeyEvent", { type: "keyUp", ...e });
  await b.settle();
};
// Tab until the keyboard is on `css`.
const tabTo = async (css, most = 60) => {
  for (let i = 0; i < most; i++) { if (await b.evaluate(`!!document.activeElement?.matches(${q(css)})`)) return true; await press("Tab"); }
  return false;
};

try {
  const { id } = await post("/api/tasks", { project_id: w.project.id, title: "Plan the spring fair", prompt: "say Ready." });
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => (await get(`/api/tasks/${id}`)).task.state === "idle", "the first turn");
  await b.viewport(1440, 900, false);
  await b.goto(`${w.url}#task-${id}`);
  await b.wait(ED, 20000); await b.settle();
  await b.write(ED, "say Book the hall for May");

  // ------------------------------------------------------------------------------------- the keyboard alone
  await b.evaluate("document.querySelector('#side [data-view=board]').focus()");
  await press("Enter", true); await isBeside("board");
  ok(await at() === "beside", "Ctrl Enter on a row opens its page beside, and the keyboard goes along", await at());
  ok(await tabTo("#beside-full", 3) && await tabTo("#beside-aside", 2), "Tab reaches its buttons first");
  await press("Enter"); await isAside();
  ok(await at() === "t-aside", "put aside, the keyboard is on the button that brings it back", await at());
  await press("Enter"); await isBeside("board");
  ok(await at() === "beside", "Enter there brings it back, with the keyboard in it", await at());
  await b.evaluate("document.querySelector('#beside-divider').focus()");
  const was = (await box("#beside")).width;
  await press("ArrowLeft"); await press("ArrowLeft");
  const now = (await box("#beside")).width;
  ok(now === was + 48 && Number(await b.evaluate("document.querySelector('#beside-divider').getAttribute('aria-valuenow')")) === now, "the arrow keys make it wider, and the line says how wide", `${was} to ${now}`);
  await press("Home");
  ok((await box("#beside")).width === 360, "Home makes it as narrow as it goes", String((await box("#beside")).width));
  await b.evaluate("document.querySelector('#beside').focus()");
  await press("Escape"); await alone();
  ok(await b.evaluate("document.activeElement?.matches('#side [data-view=board]')"), "Escape closes it, and the keyboard is back on the row it came from", await at());
  ok(await tabTo("#side .open-beside[data-beside=board]", 2), "the row's own button is the next stop of Tab, and shows");
  await press("Enter"); await isBeside("board");
  await press("Escape"); await alone();
  ok(await inBox() === "say Book the hall for May", "the half-written reply is untouched by all of it", await inBox());

  // ------------------------------------------------------------------------------------- Ctrl K
  await press("k", true);
  await b.until("!document.querySelector('#jump-menu').hidden", "the Ctrl K list", 5000);
  ok(/Ctrl Enter/.test(await b.text("[data-jump-beside]")), "on a task, Ctrl K says that Ctrl Enter opens beside");
  await b.type("#jump", "accounts");
  await b.until("document.querySelector('#jump-menu [aria-selected=true]')?.dataset.command === 'Accounts'", "Accounts to be marked", 5000);
  await press("Enter", true); await isBeside("accounts");
  ok(true, "Ctrl Enter in Ctrl K opens the marked page beside");

  // ------------------------------------------------------------------------------------- a team chat, narrow and wide
  for (const name of ["Planner", "Writer"]) await post("/api/orgs/default/agents", { name, kind: "claude" });
  const room = (await post("/api/rooms", { org: "default", agents: ["planner", "writer"], name: "The spring fair" })).room.id;
  await b.viewport(1920, 900, false);
  await b.evaluate(`location.hash = "task-${id}?beside=team/${room}"`);
  await b.reload(); await isBeside(`team/${room}`); // The page read the list of team chats before this one was made.
  await b.wait("#beside #room-text", 10000);
  const divider = async (key) => { await b.evaluate("document.querySelector('#beside-divider').focus()"); await press(key); };
  await divider("Home");
  await b.until("!!document.querySelector('#beside #room-back') && !document.querySelector('#beside #rooms-list')", "the team chat alone", 5000);
  await b.type("#beside #room-text", "Who books the hall?");
  await divider("End");
  await b.until("!document.querySelector('#beside #room-back') && !!document.querySelector('#beside #rooms-list')", "the list beside the team chat", 5000);
  ok(await b.evaluate("document.querySelector('#beside #room-text').value") === "Who books the hall?", "made wider, the list of team chats comes beside the open one, and the half-written message stays");
  await divider("Home");
  await b.wait("#beside #room-back", 5000);
  await b.click("#beside #room-back"); await isBeside("team");
  await b.wait("#beside #rooms-list", 5000);
  ok(await b.evaluate(`!!document.querySelector("#beside [data-room='${room}']")`) && !(await shown("#beside #room")), "as narrow as it goes, the way back leads from the open team chat to the list, still beside");
  await b.evaluate("document.querySelector('#beside-divider').dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))");
  await b.evaluate(`location.hash = "task-${id}?beside=accounts"`); await isBeside("accounts");

  // ------------------------------------------------------------------- a narrow window: a sheet over the conversation
  await b.viewport(900, 900, false);
  await b.until("!!document.querySelector('[data-beside-scrim]')", "the page to lie over the conversation", 5000);
  let sheet = await box("#beside"), places = await box("#places");
  ok(sheet.right === places.right && sheet.left > places.left && await b.evaluate("document.querySelector('[data-place=main]').inert"), "on a narrow window it lies over the conversation from the right, which waits under it", JSON.stringify({ sheet, places }));
  await w.shot("beside-narrow.png");
  await b.evaluate("(() => { const r = document.querySelector('#places').getBoundingClientRect(); document.elementFromPoint(r.left + 10, r.top + 200).click(); })()");
  await isAside();
  ok(!(await b.evaluate("document.querySelector('[data-place=main]').inert")) && await shown("#t-aside"), "a click beside the sheet puts it aside, and the conversation is there again");

  // ------------------------------------------------------------------------------------- a phone
  await b.viewport(390, 844);
  await b.evaluate(`location.hash = "task-${id}"`); await alone(); await b.wait(ED, 10000);
  await b.tap("#tab-more");
  await b.wait("#side .open-beside[data-beside=usage], [data-mobile=true] .open-beside[data-beside=usage]", 5000); await b.settle();
  ok(await b.evaluate("getComputedStyle(document.querySelector('.open-beside[data-beside=usage]')).opacity") === "1", "on a phone each row shows its button, with nothing to hover");
  await b.tap(".open-beside[data-beside=usage]"); await isBeside("usage"); await b.settle();
  sheet = await box("#beside"); places = await box("#places");
  ok(sheet.width === places.width && sheet.bottom === places.bottom && sheet.top > places.top && sheet.top < places.top + 40, "it opens over the conversation as a sheet, as wide as the phone", JSON.stringify({ sheet, places }));
  ok(await w.fits(), "nothing runs off the phone's side");
  await w.shot("beside-phone.png");
  await b.tap("#beside-aside"); await isAside();
  ok(await inBox() === "say Book the hall for May", "put aside, the conversation shows with its half-written reply", await inBox());
  await w.shot("beside-phone-aside.png");
  await b.tap("#t-aside"); await isBeside("usage");
  await b.evaluate("history.back()"); await isAside();
  await b.tap("#t-aside-close"); await alone();
  ok(!(await b.evaluate("!!document.querySelector('#t-aside')")), "its × closes it for good");

  // ------------------------------------------------------------------------------------- the open organization only
  await b.viewport(1440, 900, false);
  const org = (await post("/api/orgs", { name: "Letters desk" })).id ?? (await get("/api/orgs")).orgs.find((o) => o.name === "Letters desk").id;
  await b.reload(); await b.wait("#org-switch", 20000);
  await b.evaluate(`location.hash = ${q(`task-${id}?beside=agents/${org}`)}`);
  await b.until(`location.hash === "#task-${id}" && !document.querySelector("#beside")`, "the page of another organization to be refused", 10000);
  ok(true, "a page of another organization does not open beside a task of this one");
  await b.evaluate(`location.hash = "task-${id}?beside=board"`); await isBeside("board");
  await b.click("#org-switch"); await b.click(`[role=menuitem][data-org=${q(org)}]`);
  await b.until("!document.querySelector('#beside')", "the page beside to close", 10000);
  ok(!/beside/.test(await hash()), "changing the organization closes what is beside", await hash());} catch (e) { await w.done(e); }
await w.done();
