// seconds: 25
// fits: crates/workroom/web-app/src/task/Sides.tsx crates/workroom/web-app/src/chat/drafts.ts crates/workroom/web-app/src/lib/beside.ts
// A side question, as a person asks it: on a wide window beside the working task, on a narrow one and on a phone in a
// sheet over it. What it costs is said first; the answer comes with its cost and goes into the task's reply box as a
// quote below what is typed there; it is asked further, stopped, listed on the task and discarded.
//   node pages-aside.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-aside");
const { b, ok, get, post } = w;
const ED = "#main #composer [contenteditable]";
// A value as a literal of the code the browser runs: characters that could end a script or a line in it are escaped too.
const q = (value) => JSON.stringify(value).replace(/[<>\/\u2028\u2029]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const inBox = () => b.evaluate(`(document.querySelector(${q(ED)})?.innerText ?? "").trim()`);
const shown = (css) => b.evaluate(`!!document.querySelector(${q(css)})?.checkVisibility({ visibilityProperty: true })`);
const words = (css) => b.evaluate(`document.querySelector(${q(css)})?.innerText ?? ""`);
const says = (css, text, what) => b.until(`(document.querySelector(${q(css)})?.innerText ?? "").includes(${q(text)})`, what, 20000);
const isAside = () => b.until(`/\\?aside=/.test(location.hash) && !!document.querySelector("#t-aside")`, "the side questions put aside", 10000);
// Nothing of it runs off its side, and its reply box is whole and in the window.
const fits = () => b.evaluate(`(() => { const s = document.querySelector("#beside").getBoundingClientRect(), a = document.querySelector("#side-ask").getBoundingClientRect(), m = document.querySelector("#beside-main");
  return document.scrollingElement.scrollWidth <= innerWidth && m.scrollWidth <= m.clientWidth + 1 && a.left >= s.left && a.right <= s.right + 1 && a.bottom <= innerHeight + 1; })()`);
const ask = async (text) => { await b.type("#side-text", text); await b.tap("#side-send"); };

try {
  const { id } = await post("/api/tasks", { project_id: w.project.id, title: "Plan the spring fair", prompt: "writenow fair.md tables\nsay The hall is booked for the first Saturday in May." });
  const sides = `/api/tasks/${id}/sides`;
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => (await get(`/api/tasks/${id}`)).task.state === "idle", "the first turn");
  await post(`/api/tasks/${id}/prompt`, { text: "waitfor go\nsay The volunteers are asked." });
  await b.viewport(1440, 900, false);
  await b.goto(`${w.url}#task-${id}`);
  await b.wait(ED, 20000); await b.settle();
  await b.write(ED, "say Keep this");

  // ------------------------------------------------------------------------ wide: beside the working task
  await b.tap("#t-ask-aside"); await b.wait("#beside #side-told", 10000);
  const told = await words("#side-told");
  ok(await b.evaluate("location.hash") === `#task-${id}?beside=side/${id}` && await shown(ED), "Ask on the side opens beside the conversation", await b.evaluate("location.hash"));
  ok(/first question costs more than the next ones/.test(told) && /cheap to read again/.test(told) && /as of the last commit/.test(told) && !/\$/.test(told),
    "before the first question it says what that costs, and which files are read", told);
  await b.tap("#side-send");
  ok(/Write your question first/.test(await words("#side-refused")), "with nothing written it says what is missing");
  await ask("say Two tables are missing.\nsay Ask the school for them.");
  await b.wait("#side-stream .side-add", 20000);
  const answer = await words("#side-stream");
  ok(/Two tables are missing/.test(answer) && /Cost: \$0\.001/.test(await words("#side-stream .side-cost")), "the answer comes, with what it cost under it", answer);
  ok((await get(`/api/tasks/${id}`)).task.state === "working" && !/Two tables/.test(await words("#main #stream")), "the task works on, and its conversation has nothing of it");
  ok(await fits(), "all of it fits beside the task at 1440 px");
  // The button keeps its words as long as they take no line more in the head, and has its icon alone where they would.
  const label = () => shown("#t-ask-aside span"), high = () => b.evaluate(`document.querySelector("#main .task-head").offsetHeight`);
  const titled = async (title) => { await b.evaluate(`document.querySelector("#main #t-title").firstChild.data = ${q(title)}`); await b.settle(); };
  let title = "Spring fair";
  await titled(title);
  const oneLine = await high();
  ok(await label() && /^Ask on the side$/.test((await words("#t-ask-aside")).trim()), "beside the open page the button in the task's head keeps its words", `${await high()}`);
  while (await label() && title.length < 60) await titled(title += "l");
  ok(!(await label()) && await high() === oneLine && await shown("#t-ask-aside svg"), "with a title that leaves no room for them it is its icon alone, on the same line", `${title} ${await high()} ${oneLine}`);
  await titled("Spring fair");
  ok(await label(), "and the words come back with the room");
  await titled("Plan the spring fair");
  await w.shot("aside-wide.png");
  await b.tap(".side-add");
  await b.until(`(document.querySelector(${q(ED)})?.innerText ?? "").includes("> ")`, "the quote in the reply box", 5000);
  const quote = await inBox();
  // The stand-in says first which turn it is.
  ok(/^say Keep this\s+> turn 3 .*\s+>\s+> Two tables are missing\.\s+>\s+> Ask the school for them\.$/.test(quote) && await shown("#beside"), "Add to the task puts it in the reply box as a quote, below what was typed", JSON.stringify(quote));
  ok((await get(`/api/tasks/${id}`)).queued.length === 0 && (await get(`/api/tasks/${id}`)).turns.length === 2, "and sends nothing");
  await b.until(`(document.querySelector("#main #d-sides") || {}).textContent?.includes("Side questions (1)")`, "the side question in the task's details", 10000);
  ok(true, "the task's details list its side questions");
  await w.go(id);
  await says("#main #stream", "The volunteers are asked.", "the task's answer");

  // A touch screen: Enter makes a new line, as in the task's reply box; with Ctrl it asks.
  const enter = async (modifiers) => { for (const type of ["keyDown", "keyUp"]) await b.send("Input.dispatchKeyEvent", { type, key: "Enter", code: "Enter", windowsVirtualKeyCode: 13, modifiers, ...(type === "keyDown" && !modifiers ? { text: "\r" } : {}) }); await b.settle(); };
  const typed = () => b.evaluate(`document.querySelector("#side-text").value`), asked = async () => (await get(`${sides}/${(await get(sides)).sides[0].id}`)).turns.length;
  ok(await shown("#side-hint") && /Enter asks/.test(await words("#side-hint")), "with a mouse the line below the box says that Enter asks", await words("#side-hint"));
  await b.send("Emulation.setTouchEmulationEnabled", { enabled: true });
  await b.until(`matchMedia("(pointer: coarse)").matches`, "a touch screen", 5000);
  ok(await shown("#side-hint") && /^The task does not see any of this\.$/.test((await words("#side-hint")).trim()), "on a touch screen it does not", await words("#side-hint"));
  await b.type("#side-text", "say One line"); await enter(0);
  ok(await typed() === "say One line\n" && await asked() === 1, "there Enter makes a new line and asks nothing", JSON.stringify(await typed()));
  await enter(2); await b.until(`document.querySelectorAll("#side-stream [data-turn]").length === 2`, "the question asked with Ctrl Enter", 10000);
  await b.wait("#side-text", 20000);
  ok(await asked() === 2 && await typed() === "", "and with Ctrl it asks");
  await b.send("Emulation.setTouchEmulationEnabled", { enabled: false });

  // --------------------------------------------------------- narrow: a sheet; asked further, stopped, asked again
  await b.viewport(820, 900, false); await b.settle();
  ok(await shown("#beside") && await fits() && await b.evaluate(`document.querySelector("[data-place=main]").inert`), "on a narrow window it is a sheet over the conversation");
  await ask("waitfor go\nsay Too late.");
  await b.wait("#side-stop", 20000);
  await b.until(`document.querySelectorAll("#side-stream [data-turn]").length === 3`, "the third question", 10000);
  ok(!(await shown("#side-ask")), "while it answers there is a Stop in place of the box");
  await w.shot("aside-narrow.png");
  await b.tap("#side-stop"); await b.gone("#side-stop", 20000);
  ok(!/Too late/.test(await words("#side-stream .msg.agent:last-of-type")) && await shown("#side-ask"), "stopped, it can be asked again");

  // --------------------------------------------------------------------------- a phone: the sheet from the bottom
  await b.viewport(390, 844, true); await b.settle();
  ok(await shown("#beside") && await fits(), "on a phone it fits too");
  await b.tap("#side-back"); await b.wait("#side-list", 10000);
  ok(/Two tables are missing/.test(await words("#side-list")) && /3 questions/.test(await words("#side-list")) && await fits(), "All lists the task's side questions, each with how often it was asked", await words("#side-list"));
  await ask("say Bring your own cup.");
  await b.wait("#side-stream .side-add", 20000);
  await w.shot("aside-phone.png");
  await b.tap(".side-add"); await isAside();
  ok(/> Bring your own cup\.$/.test(await inBox()) && !(await shown("#beside")) && await shown(ED), "there Add to the task puts the sheet aside, so the reply box is seen", await inBox());
  await b.tap("#t-ask-aside"); await b.wait("#beside #side-stream .side-add", 10000);
  ok(await shown("#beside") && /Bring your own cup/.test(await words("#side-stream")), "and Ask on the side brings it back as it was left");
  await b.tap("#side-discard"); await b.wait("[data-slot=alert-dialog-content]", 5000);
  await b.tap("[data-slot=alert-dialog-content] [data-slot=button]:last-of-type");
  await b.until(`document.querySelectorAll("#side-list [data-side]").length === 1`, "the list without it", 10000);
  ok((await get(sides)).sides.length === 1, "discarded, it is gone from the task");

  // ----------------------------------------------------------------------------- cut by a restart, asked again
  const side = (await get(sides)).sides[0].id;
  await post(`${sides}/${side}/ask`, { text: "say After all." });
  await waitFor(async () => !(await get(`${sides}/${side}`)).running, "the third answer");
  await post(`${sides}/${side}/ask`, { text: "waitfor go\nsay Never." });
  await w.restart();
  await b.viewport(1440, 900, false);
  await b.goto(`${w.url}#task-${id}?beside=side/${id}/${side}`); await b.reload();
  await b.wait("#side-again", 20000);
  ok(/restarted before this was answered/.test(await words("#side-stream")), "an answer that a restart cut says so, and offers to ask again", await words("#side-stream"));
  await b.tap("#side-again"); await b.wait("#side-stop", 20000);
  ok(true, "Ask again asks it again");
  await b.tap("#side-stop"); await b.gone("#side-stop", 20000);
  // In full, in place of the task: the answer waits in the task's box.
  await b.tap("#beside-full"); await b.wait("#main #side-stream .side-add", 10000);
  ok(/Side questions about\s+Plan the spring fair/.test(await words("#view-side h1")), "in full it says which task it is about");
  await b.evaluate(`document.querySelector("#main .side-add").scrollIntoView({ block: "center" })`);
  await b.tap("#main .side-add");
  await b.until(`location.hash === ${q(`#task-${id}`)} && (document.querySelector(${q(ED)})?.innerText ?? "").includes("Two tables are missing")`, "the task with the quote in its box", 10000);
  ok(true, "Add to the task goes to the task, with the quote in its box");
} catch (e) {
  ok(false, "the checks could run to their end", `${e.stack ?? e}\n${await b.evaluate("location.hash + ' ' + (document.querySelector('#beside')?.innerText ?? '').slice(0, 900)").catch(() => "")}`);
}
await w.done();
