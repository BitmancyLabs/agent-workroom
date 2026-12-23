// seconds: 25
// The two panels beside the page, hidden and shown as in Claude's app. The side column on the left hides from the
// button at the top bar's left or Ctrl B, takes no Tab while hidden, and stays as it was left after a reload. A task's
// details on the right hide from the button in the task's head or Ctrl Alt B, and stay as left too. Where the page is
// too narrow for the details beside the conversation, they no longer go under it: they open over it from the right, from
// the same button, and close from Close, Escape or a tap beside them. A phone keeps its Info sheet. The details are cards:
// where the task stands and its next step first, Finish above the fold, and the branch, base and work copy folded under
// Details for developers.
//   node pages-panels.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-panels");
const { b, ok, get, post } = w;

// A key pressed as a person presses it, with Ctrl (2) and Alt (1) held: the browser makes the events.
const press = async (code, key, { ctrl = false, alt = false } = {}) => {
  const modifiers = (ctrl ? 2 : 0) | (alt ? 1 : 0);
  const keyCode = code.startsWith("Key") ? code.charCodeAt(3) : { Escape: 27 }[code] ?? 0;
  await b.send("Input.dispatchKeyEvent", { type: "rawKeyDown", key, code, modifiers, windowsVirtualKeyCode: keyCode });
  await b.send("Input.dispatchKeyEvent", { type: "keyUp", key, code, modifiers, windowsVirtualKeyCode: keyCode });
  await b.settle();
};
// A tap with the mouse at a point of the window.
const tap = async (x, y) => {
  for (const type of ["mousePressed", "mouseReleased"]) await b.send("Input.dispatchMouseEvent", { type, x, y, button: "left", buttons: type === "mousePressed" ? 1 : 0, clickCount: 1 });
  await b.settle();
};
// A selector as a string literal of the code the browser runs: characters that could end a script or a line in it are
// escaped too.
const literal = (text) => JSON.stringify(text).replace(/[<>\/\u2028\u2029]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const box = (css) => b.evaluate(`(() => { const e = document.querySelector(${literal(css)}); if (!e) return null; const r = e.getBoundingClientRect(); const s = getComputedStyle(e);
  return { left: Math.round(r.left), right: Math.round(r.right), top: Math.round(r.top), bottom: Math.round(r.bottom), width: Math.round(r.width), height: Math.round(r.height), shown: s.display !== "none" && r.width > 0 && e.checkVisibility() }; })()`);
const sideState = () => b.evaluate("document.querySelector('[data-slot=sidebar][data-state]')?.dataset.state");
const sideInert = () => b.evaluate("!!document.querySelector('#side')?.inert");

try {
  const t = await post("/api/tasks", { project_id: w.project.id, title: "Sort the spring photos into albums", prompt: "say done" });
  await b.viewport(1280, 900, false);
  await b.goto(`${w.url}#task-${t.id}`);
  await b.wait(`#t-key[data-id="${t.id}"]`, 20000);

  // ---------------------------------------------------------------------------------------- the Ctrl K list
  // It opens over the conversation: at every point of it, what a person sees and clicks is the list itself.
  await press("KeyK", "k", { ctrl: true });
  await b.until("!document.querySelector('#jump-menu').hidden && document.querySelectorAll('#jump-menu [role=option]').length > 3", "the Ctrl K list");
  const under = await b.evaluate(`(() => { const m = document.querySelector("#jump-menu"), r = m.getBoundingClientRect(); let all = 0, hidden = 0;
    for (let x = r.left + 12; x < r.right - 12; x += 16) for (let y = r.top + 12; y < r.bottom - 12; y += 16) { all++; if (!m.contains(document.elementFromPoint(x, y))) hidden++; }
    return { all, hidden }; })()`);
  ok(under.all > 100 && under.hidden === 0, "on a task, the Ctrl K list is in front of the conversation", JSON.stringify(under));
  await w.shot("ctrl-k-on-a-task.png");
  await press("Escape", "Escape");
  await b.evaluate("document.activeElement?.blur()");

  // ------------------------------------------------------------------------------------------ the side column
  ok(await sideState() === "expanded" && (await box("#side-toggle"))?.shown && (await b.evaluate("document.querySelector('#side-toggle').getAttribute('aria-expanded')")) === "true",
    "a first visit shows the side column, with a button at the top bar's left that says it hides it");
  ok(/Hide the side column \(Ctrl B\)/.test(await b.evaluate("document.querySelector('#side-toggle').title")), "the button names its keys, Ctrl B");
  await b.click("#side-toggle");
  await b.until("document.querySelector('[data-slot=sidebar]').dataset.state === 'collapsed'", "the side column to hide");
  await b.until("document.querySelector('#side').getBoundingClientRect().right <= 0", "the side column to slide off");
  const wideMain = await box("[data-slot=sidebar-inset]");
  ok(wideMain.left === 0 && wideMain.width === 1280, "hidden, the side column gives the page the whole window's width", JSON.stringify(wideMain));
  ok(await sideInert(), "a hidden side column takes no Tab: its links are not reached from the keyboard");
  await b.reload();
  await b.wait(`#t-key[data-id="${t.id}"]`, 20000);
  ok(await sideState() === "collapsed", "after a reload the side column is still hidden, as it was left");
  await press("KeyB", "b", { ctrl: true });
  await b.until("document.querySelector('[data-slot=sidebar]').dataset.state === 'expanded'", "Ctrl B to show the side column");
  ok(!(await sideInert()) && /Hide/.test(await b.evaluate("document.querySelector('#side-toggle').title")), "Ctrl B shows it again, and the button says it hides it");

  // -------------------------------------------------------------------- the details beside a wide conversation
  await b.wait(".details", 10000);
  let details = await box(".details"), conv = await box(".task-main");
  ok(details.shown && details.left >= conv.right - 1, "on a wide page the task's details sit beside the conversation, on its right", JSON.stringify({ details, conv }));
  ok(/Hide the details \(Ctrl Alt B\)/.test(await b.evaluate("document.querySelector('#t-panel').title")), "the task's head has a button that hides the details and names its keys");
  await b.click("#t-panel");
  await b.until("getComputedStyle(document.querySelector('.details')).display === 'none'", "the details to hide");
  const frame = await box("#task");
  conv = await box(".task-main");
  ok(conv.width === frame.width, "hidden, the details leave the whole width to the conversation", JSON.stringify({ conv, frame }));
  await b.reload();
  await b.wait(`#t-key[data-id="${t.id}"]`, 20000);
  ok(!(await box(".details")).shown, "after a reload the details are still hidden, as they were left");
  await press("KeyB", "b", { ctrl: true, alt: true });
  await b.until("getComputedStyle(document.querySelector('.details')).display !== 'none'", "Ctrl Alt B to show the details");
  ok(await sideState() === "expanded", "Ctrl Alt B shows the details and leaves the side column as it was");
  await w.shot("panels-wide.png");
  // The panel's tabs, as Claude Code's panes: the conversation stays where it is while the changes, the record or
  // the messages are read beside it.
  ok(await b.evaluate("!!document.querySelector('#details > #tabs') && !document.querySelector('.task-main #tabs')"),
    "beside the conversation, the tabs are at the top of the panel, not above the conversation");
  ok(/^Overview/.test(await b.text("#details [data-tab=session]")), "the panel's first tab is Overview", await b.text("#details [data-tab=session]"));
  const narrowPanel = (await box(".details")).width;
  await b.click("[data-tab=changes]");
  await b.wait("#details #pane-changes:not([hidden])", 10000);
  details = await box(".details"); conv = await box("#pane-session");
  ok(conv.shown && details.left >= conv.right - 1 && details.width > narrowPanel + 100,
    "Changes opens in the panel, made wider, and the conversation stays beside it", JSON.stringify({ details, conv, narrowPanel }));
  ok(!(await box("#d-now")).shown && (await box("#t-panel")).shown, "the cards give the panel to the changes, and the panel's button stays");
  await press("KeyB", "b", { ctrl: true, alt: true });
  await b.until("getComputedStyle(document.querySelector('.details')).display === 'none'", "Ctrl Alt B to hide the panel");
  ok((await box("#pane-session")).shown && !(await b.evaluate("!!document.querySelector('.task-main #tabs')")),
    "hidden, the panel takes its tabs with it: the conversation stays, and no other tabs appear above it");
  conv = await box(".task-main"); let frameNow = await box("#task");
  ok(conv.width === frameNow.width, "hidden while on Changes, the panel leaves the whole width to the conversation, no empty column", JSON.stringify({ conv, frameNow }));
  await press("KeyB", "b", { ctrl: true, alt: true });
  await b.wait("#details #pane-changes:not([hidden])", 10000);
  ok((await box("#pane-session")).shown, "shown again, the panel has Changes and the conversation is back beside it");
  await b.click("[data-tab=session]");
  await b.until(`document.querySelector('.details').getBoundingClientRect().width <= ${narrowPanel + 1}`, "Overview to narrow the panel again");
  ok((await box("#d-now")).shown, "Overview shows the cards again, at the panel's usual width");

  // ------------------------------------------------- a narrow page: the details open over the conversation
  // 900 px with the side column open leaves the page 644 px: too little for the conversation and the details side by side.
  await b.viewport(900, 1000, false);
  await b.until("getComputedStyle(document.querySelector('.details')).display === 'none'", "the details to leave the conversation's side");
  conv = await box(".task-main");
  const narrowFrame = await box("#task");
  ok(conv.width === narrowFrame.width && conv.bottom >= narrowFrame.bottom - 1,
    "on a narrow page the conversation keeps the whole frame: the details do not push it up or go under it", JSON.stringify({ conv, narrowFrame }));
  ok(await b.evaluate("document.querySelector('#main').scrollHeight <= document.querySelector('#main').clientHeight + 1"),
    "the page around the conversation does not scroll: the conversation scrolls on its own, with the reply box under it");
  ok((await box("#t-panel")).shown && /Show the details/.test(await b.evaluate("document.querySelector('#t-panel').title")), "the same button offers to show the details");
  await b.click("#t-panel");
  await b.until("getComputedStyle(document.querySelector('.details')).display !== 'none'", "the details to open over the conversation");
  details = await box(".details");
  ok(details.right === narrowFrame.right && details.top === narrowFrame.top && details.left > narrowFrame.left && details.width <= 320,
    "open, the details are a panel at the frame's right, over the conversation", JSON.stringify({ details, narrowFrame }));
  ok(await b.evaluate("getComputedStyle(document.querySelector('.details')).position") === "absolute", "the panel is laid over the conversation, not in a row after it");
  ok(await b.evaluate("!!document.querySelector('#details > #tabs') && !document.querySelector('.task-main #tabs')"),
    "over a narrow page the panel has the same tabs as beside a wide one, and the conversation has none above it");
  await w.shot("panels-narrow-open.png");
  await b.click("[data-tab=changes]");
  await b.wait("#details #pane-changes:not([hidden])", 10000);
  details = await box(".details");
  ok(details.width > 320 && details.right === narrowFrame.right, "Changes widens the panel over a narrow page too", JSON.stringify({ details, narrowFrame }));
  await b.click("#details-close");
  await b.until("getComputedStyle(document.querySelector('.details')).display === 'none'", "Close to close the panel on Changes");
  conv = await box(".task-main");
  ok(conv.width === narrowFrame.width, "closed on Changes over a narrow page, the conversation keeps the whole width", JSON.stringify({ conv, narrowFrame }));
  await b.click("#t-panel");
  await b.wait("#details #pane-changes:not([hidden])", 10000);
  await b.click("[data-tab=session]");
  await press("Escape", "Escape");
  await b.until("getComputedStyle(document.querySelector('.details')).display === 'none'", "Escape to close the details");
  ok(true, "Escape closes the details opened over the conversation");
  await b.click("#t-panel");
  await b.until("getComputedStyle(document.querySelector('.details')).display !== 'none'", "the details to open again");
  await tap(narrowFrame.left + 20, narrowFrame.top + 200);
  await b.until("getComputedStyle(document.querySelector('.details')).display === 'none'", "a tap beside the details to close them");
  ok(true, "a tap on the conversation beside the details closes them");
  await b.click("#t-panel");
  await b.until("getComputedStyle(document.querySelector('.details')).display !== 'none'", "the details to open again");
  ok((await box("#details-close")).shown, "the details opened over the conversation have a Close button");
  await b.click("#details-close");
  await b.until("getComputedStyle(document.querySelector('.details')).display === 'none'", "Close to close the details");
  ok(true, "Close closes them");
  // Opening them over a narrow page does not change what a wide one shows.
  await b.viewport(1280, 900, false);
  await b.until("getComputedStyle(document.querySelector('.details')).display !== 'none' && getComputedStyle(document.querySelector('.details')).position !== 'absolute'", "the details to sit beside the conversation again");
  ok(true, "back on a wide page the details sit beside the conversation again, as they were left there");
  // With the side column hidden, 900 px is wide enough for both.
  await b.click("#side-toggle");
  await b.viewport(900, 1000, false);
  await b.until("document.querySelector('[data-slot=sidebar]').dataset.state === 'collapsed'", "the side column to hide");
  details = await box(".details");
  conv = await box(".task-main");
  ok(details.shown && details.left >= conv.right - 1, "at 900 px with the side column hidden, the details sit beside the conversation", JSON.stringify({ details, conv }));
  await b.click("#side-toggle");

  // ------------------------------------------- the details as cards: what to do first, developer facts folded
  const done = await post("/api/tasks", { project_id: w.project.id, title: "Write the album notes", prompt: "writenow notes.md the albums\nsay Wrote the notes." });
  await post(`/api/tasks/${done.id}/start`);
  await waitFor(async () => ((await get(`/api/tasks/${done.id}`)).task.state === "idle" ? true : null), "the turn to end", 60000);
  await b.viewport(1280, 900, false);
  await b.goto(`${w.url}#task-${done.id}`);
  await b.wait("#d-review", 20000);
  const firstCard = await b.evaluate("document.querySelector('#details section')?.id");
  ok(firstCard === "d-now", "the details open with where the task stands and what to do next", firstCard);
  ok(/Waiting for you to look it over/.test(await b.text("#d-standing")), "it says where the task stands in a sentence", await b.text("#d-standing"));
  const finishBox = await box("#act-merge"), panel = await box(".details");
  ok(finishBox.shown && finishBox.bottom < panel.top + 260, "Finish is at the top of the details, not under the fold", JSON.stringify({ finishBox, panel }));
  const folded = await b.text("#details");
  ok(!(await box("#d-worktree")).shown && !/\b(branch|base)\b/i.test(folded),
    "the branch, the base and the work copy's folder are folded under Details for developers", folded.split("\n").filter((l) => /\b(branch|base)\b/i.test(l)).join(" | "));
  await b.click("#d-dev > summary");
  ok((await box("#d-worktree")).shown && /Branch/.test(await b.text("#d-dev")), "Details for developers opens to show them", await b.text("#d-dev"));
  ok(/notes\.md/.test(await b.text("#d-files")) && /\+1 −0 · 1 file/.test(await b.text("#d-status")), "the Changes card lists what changed", await b.text("#d-status"));
  await b.click("#d-review");
  await b.until("document.querySelector('[data-tab=changes]').classList.contains('on')", "Review changes to open the Changes tab");
  await b.wait("#details #pane-changes:not([hidden])", 10000);
  ok((await box("#pane-session")).shown, "Review changes opens Changes in the panel, beside the conversation");
  await b.click("[data-tab=session]");

  // ------------------------------------------------------------- a phone: the same panel, from the same button
  await b.viewport(390, 844, true);
  await b.until("!!document.querySelector('#t-panel') && document.querySelector('#t-panel').getBoundingClientRect().width > 0", "the panel button on a phone");
  ok((await box("#t-panel")).shown && !(await b.evaluate("!!document.querySelector('#t-info')")), "a phone has the same panel button as a computer, and no Info button of its own");
  ok(!(await b.evaluate("!!document.querySelector('.task-main #tabs')")), "a phone has no tabs above the conversation either");
  await b.click("#t-panel");
  await b.until("getComputedStyle(document.querySelector('.details')).display !== 'none'", "the button to open the panel");
  details = await box(".details");
  ok(details.right >= 389 && details.top <= 1 && details.height > 700 && /^Overview/.test(await b.text("#details #tabs")),
    "on a phone the panel opens from the right over the conversation, with the same tabs", JSON.stringify(details));
  await b.click("#details-close");
} catch (e) { await w.done(e); }
await w.done();
