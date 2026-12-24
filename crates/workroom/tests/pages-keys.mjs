// seconds: 25
// fits: crates/workroom/web-app/src/lib/keys.ts crates/workroom/web-app/src/lib/nextNeeds.ts crates/workroom/web-app/src/lib/replyBox.ts crates/workroom/web-app/src/shell/pageKeys.ts crates/workroom/web-app/src/chat/lastMessage.ts
// The keys for what people do all day, pressed as a person presses them: the next one that needs you (the oldest first,
// in every project of the open organization and none of another, in the conversation's place even with a page beside it),
// the reply box from wherever one is, and a new task. And the up arrow in an empty reply box: the last message again, or
// the one that waits to be sent, and nothing in a box with words. pages-keys-settings.mjs changes them in Settings.
//   node pages-keys.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { git, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-keys");
const { b, ok, get, post } = w;
const ED = "#main #composer [contenteditable]";
// A value as a literal of the code the browser runs: characters that could end a script or a line in it are escaped too.
const literal = (value) => JSON.stringify(value).replace(/[<>\/\u2028\u2029]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const press = async (key, modifiers = 0, code = key) => {
  const e = { key, code, modifiers, windowsVirtualKeyCode: { F2: 113, ArrowUp: 38, Escape: 27 }[key] };
  await b.send("Input.dispatchKeyEvent", { type: "rawKeyDown", ...e });
  await b.send("Input.dispatchKeyEvent", { type: "keyUp", ...e });
  await b.settle();
};
const CTRL = 2, SHIFT = 8;
const hash = () => b.evaluate("location.hash");
const isAt = (where) => b.until(`location.hash === ${literal(`#${where}`)}`, `the page at ${where}`, 10000);
const words = () => b.evaluate(`(document.querySelector(${literal(ED)})?.innerText ?? "").trim()`);
const writes = () => b.evaluate("!!document.activeElement?.closest('#composer .cm-input')");
const toastSays = (re) => b.until(`!document.querySelector("#toast").hidden && ${re}.test(document.querySelector("#toast").innerText)`, `the note ${re}`, 5000);
const repo = (name) => {
  const dir = `${w.base}/${name}`;
  fs.mkdirSync(dir); git(dir, "init", "-q", "-b", "main"); fs.writeFileSync(`${dir}/README.md`, `# ${name}\n`); git(dir, "add", "-A"); git(dir, "commit", "-q", "-m", "first");
  return dir;
};
const asks = async (project, title) => {
  const { id } = await post("/api/tasks", { project_id: project, title, prompt: `ask Which day for ${title}?|Friday|Saturday` });
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => (await get("/api/state")).tasks.find((t) => t.id === id)?.pending > 0, `${title} to ask`);
  return id;
};

try {
  await b.viewport(1440, 900, false);
  await w.open("overview");
  await press("F2"); await toastSays(/Nothing waits on you\./);
  ok(await hash() === "#overview", "with nothing waiting, F2 says so and goes nowhere", await hash());
  await press("F2", SHIFT); await toastSays(/no conversation open/);
  ok(true, "with no conversation open, Shift F2 says so");

  // ------------------------------------------------------------------------------------------- the next one that needs me
  // The oldest is another organization's. The open one's are in two projects, the older in the second.
  await post("/api/orgs", { name: "Letters desk" });
  const other = await post("/api/projects", { path: repo("letters"), start_tracking: false });
  await post(`/api/projects/${other.id}/settings`, { key: "org", value: "letters-desk" });
  const second = await post("/api/projects", { path: repo("garden"), start_tracking: false });
  const far = await asks(other.id, "Another organization's");
  const first = await asks(second.id, "The bulbs");
  const next = await asks(w.project.id, "The fair");
  const since = (await get("/api/state")).tasks.filter((t) => [first, next].includes(t.id)).sort((x, y) => x.state_ts - y.state_ts || x.id - y.id).map((t) => t.id);
  ok(since[0] === first && since[1] === next, "the second project's has waited longest", JSON.stringify(since));
  await w.open("board");
  await b.until(`document.querySelector("#needs-count")?.textContent.trim() === "2"`, "the count of what waits", 10000);
  await press("F2"); await isAt(`task-${first}`);
  ok(true, "F2 opens the one that has waited longest, of any project of the open organization");
  await b.wait(ED, 20000);
  await b.evaluate(`location.hash = ${literal(`#task-${first}?beside=board`)}`);
  await b.wait("#beside", 10000);
  await b.evaluate("document.querySelector('#beside').focus()");
  await press("F2");
  await b.until(`/^#task-${next}(\\?|$)/.test(location.hash)`, "the next task in the conversation's place", 10000);
  ok(!new RegExp(`beside=task`).test(await hash()), "pressed again, the next one opens in the conversation's place, not beside it", await hash());
  await press("F2"); await b.until(`/^#task-${first}(\\?|$)/.test(location.hash)`, "the first again", 10000);
  ok(await b.evaluate("localStorage.getItem('workroom.org')") !== "letters-desk" && !(await hash()).includes(`task-${far}`), "after the last it begins again, and never leaves the organization", await hash());

  // ------------------------------------------------------------------------------------------------------- the reply box
  const { id: chat } = await post("/api/tasks", { project_id: w.project.id, title: "Thank the volunteers", prompt: "say Ready." });
  await post(`/api/tasks/${chat}/start`);
  await waitFor(async () => (await get(`/api/tasks/${chat}`)).task.state === "idle", "the first turn");
  await b.goto(`${w.url}#task-${chat}`); await b.wait(ED, 20000); await b.settle();
  await b.evaluate("document.activeElement?.blur()");
  await press("F2", SHIFT);
  ok(await writes(), "Shift F2 puts the cursor in the reply box");
  await b.evaluate("document.querySelector('#jump').focus()"); await b.settle();
  await press("F2", SHIFT);
  ok(await writes() && await b.evaluate("document.querySelector('#jump-menu').hidden"), "from the box of Ctrl K too, whose list closes");
  await b.viewport(700, 860, false);
  await b.evaluate(`location.hash = ${literal(`#task-${chat}?beside=board`)}`);
  await b.until("!!document.querySelector('[data-place=main][inert]')", "the board over the conversation", 10000);
  await press("F2", SHIFT);
  await b.until("!!document.activeElement?.closest('#composer .cm-input') && /aside=/.test(location.hash)", "the cursor in the box behind it", 5000);
  ok(true, "with a page over the conversation, that one is put aside and the cursor is in the box");
  await b.viewport(1440, 900, false);
  await b.goto(`${w.url}#task-${chat}`); await b.wait(ED, 20000); await b.settle();

  // ---------------------------------------------------------------------------------------------------------- the up arrow
  await press("F2", SHIFT);
  await press("ArrowUp");
  await b.until(`document.querySelector(${literal(ED)}).innerText.trim() === "say Ready."`, "the last message", 5000);
  await b.send("Input.insertText", { text: " Again" }); await b.settle();
  ok(await words() === "say Ready. Again", "the up arrow in an empty box brings the last message back, the cursor behind it", await words());
  await press("ArrowUp");
  ok(await words() === "say Ready. Again", "in a box with words the up arrow changes none", await words());
  await b.write(ED, "");
  await press("ArrowUp", 0, "Numpad8");
  ok(await words() === "say Ready.", "the up arrow of a number pad does the same", await words());
  await b.write(ED, "say One\nwaitfor go"); await b.click("#followup-send");
  await b.until("!!document.querySelector('#cm-stop')?.checkVisibility()", "the turn to run", 10000);
  for (const text of ["say Two", "say Three"]) { await b.write(ED, text); await b.click("#followup-send"); await b.until(`[...document.querySelectorAll("#queue .qi[data-queued]:not([data-queued=sending])")].some((e) => e.innerText.includes(${literal(text)}))`, `${text} to wait`, 10000); }
  await press("F2", SHIFT); await press("ArrowUp");
  await b.wait("#queue .q-text", 5000);
  ok(await b.evaluate("document.activeElement?.matches('.q-text') && document.activeElement.value") === "say Three" && await words() === "",
    "while messages wait, the up arrow opens the last of them to change where it waits, and makes no copy of it", await b.text("#queue"));
  await press("ArrowUp");
  ok(await b.evaluate("document.querySelectorAll('#queue .q-text').length") === 1, "in the waiting message's own field the up arrow moves the cursor, as ever");
  await w.shot("up-arrow-waiting.png");
  await press("Escape");
  await w.go(chat);
  await waitFor(async () => { const v = await get(`/api/tasks/${chat}`); return v.task.state === "idle" && !v.queued?.length; }, "the messages to go in");
  await b.until("!document.querySelector('#queue .qi')", "the line to empty", 10000);
  await press("F2", SHIFT); await press("ArrowUp");
  ok(await words() === "say Three", "once they are sent, it brings back the last of them", await words());

  // ------------------------------------------------------------------------------------------------------------ a new task
  await press("F2", CTRL | SHIFT);
  await b.wait("#task-dialog:not([hidden]) #task-prompt", 10000);
  ok(true, "Ctrl Shift F2 opens New task, from the reply box too");
  const was = await hash();
  await press("F2"); await press("F2", SHIFT);
  ok(await hash() === was && await b.evaluate("!!document.activeElement?.closest('#task-dialog')"), "under an open window the keys move neither the page nor the cursor", await hash());
  await press("Escape");
  await b.until("document.querySelector('#task-dialog').hidden", "New task to close", 5000);
  ok(await b.evaluate("document.querySelector('#task-new').title") === "New task (Ctrl Shift F2)", "its button names its keys");
  await w.done();
} catch (e) { await w.done(e); }
