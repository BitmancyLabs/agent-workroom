// seconds: 25
// fits: crates/workroom/web-app/src/task/StartFrom.tsx crates/workroom/web-app/src/task/startFrom.ts crates/workroom/web-app/src/lib/newTask.ts crates/workroom/web-app/src/views/NewTask.tsx crates/workroom/web-app/src/lib/newTaskRuns.ts
// Start a new task from here, as a person does it: the button on a message of theirs, with the mouse, the keyboard and by
// touch; the New task form with that message's words and files, and what goes along; and the line in each of the two tasks
// that leads to the other one, with a button that archives the first.
//   node pages-start-from.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

// A computer with a mouse: this browser has no pointer of its own.
const w = await startWorkroom("pages-start-from", { browserArgs: ["--blink-settings=primaryHoverType=2,availableHoverTypes=2,primaryPointerType=4,availablePointerTypes=4"] });
const { b, ok, get, post } = w;
// A value as a literal of the code the browser runs: characters that could end a script or a line in it are escaped too.
const q = (value) => JSON.stringify(value).replace(/[<>\/\u2028\u2029]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const words = (css) => b.evaluate(`document.querySelector(${q(css)})?.innerText ?? ""`);
const value = (css) => b.evaluate(`document.querySelector(${q(css)}).value`);
const seen = (css) => b.evaluate(`(() => { const e = document.querySelector(${q(css)}); return !!e && Number(getComputedStyle(e).opacity) > 0.9; })()`);
const FORM = "#task-dialog:not([hidden])";

try {
  const rest = (id, turns) => waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length === turns; }, `turn ${turns} of task ${id}`);
  const { id } = await post("/api/tasks", { project_id: w.project.id, title: "Plan the spring fair", prompt: "writenow fair.md tables\nsay The hall is booked." });
  await post(`/api/tasks/${id}/start`); await rest(id, 1);
  await post(`/api/tasks/${id}/prompt`, { text: "say Six tables.\nwritenow fair.md six tables", attachments: [{ name: "guests.txt", text: "Ada\nBen\n" }] }); await rest(id, 2);
  await post(`/api/tasks/${id}/prompt`, { text: "say Done." }); await rest(id, 3);
  const said = (await get(`/api/tasks/${id}`)).events.filter((e) => e.kind === "prompt").map((e) => e.id);
  const button = (n) => `#stream [data-entry="${said[n]}"] > .start-from`;

  // ------------------------------------------------------------------------------------------------- with the mouse
  await b.viewport(1440, 900, false);
  await b.goto(`${w.url}#task-${id}`); await b.wait(button(1), 20000); await b.settle();
  ok(await b.evaluate("document.querySelectorAll('#stream .start-from').length") === 3, "each of the person's messages has the button, the first too");
  ok(!(await seen(button(1))), "it is out of the way until the message is pointed at");
  const at = await b.evaluate(`(() => { const r = document.querySelector(${q(`[data-entry="${said[1]}"]`)}).getBoundingClientRect(); return [r.left + 20, r.top + 8]; })()`);
  await b.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at[0], y: at[1] });
  await b.until(`Number(getComputedStyle(document.querySelector(${q(button(1))})).opacity) > 0.9`, "the button", 5000).catch(() => {});
  ok(await seen(button(1)), "and there then");
  await w.shot("start-from-button.png");
  await b.tap(button(1)); await b.wait(`${FORM} #task-from`, 10000); await b.settle();
  ok(await value("#task-prompt") === "say Six tables.\nwritenow fair.md six tables" && await value("#task-title") === "" && /guests\.txt/.test(await words("#task-chips")),
    "the New task form opens with the message's words and its file", `${await value("#task-prompt")} ${await words("#task-chips")}`);
  ok(/^Goes on from before your second message in Plan the spring fair\./.test(await words("#task-from")) && /stays done/.test(await words("#task-from"))
    && /copy of the conversation/.test(await words("#task-from-talk")) && /cheap to read again/.test(await words("#task-from-talk")), "it says where it goes on from, what stays done, and how its agent knows the conversation", await words("#task-from"));
  ok(!(await b.evaluate("!!document.querySelector('#task-project button:enabled, button#task-project:enabled')")) && !(await b.visible("#task-several")), "in the same project, for one agent");
  await w.shot("start-from-form.png");
  ok(await w.fits(), "all of it fits at 1440 px");

  // Closed and opened by itself again, the form knows nothing of it.
  await b.tap("#task-cancel"); await b.gone(FORM, 5000);
  await b.tap("#task-new"); await b.wait(FORM, 5000); await b.settle();
  ok(!(await b.visible("#task-from")) && await value("#task-prompt") === "", "the next new task starts empty", await value("#task-prompt"));
  await b.tap("#task-cancel"); await b.gone(FORM, 5000);

  // ---------------------------------------------------------------------------------------------- with the keyboard
  await b.evaluate(`document.querySelector(${q(button(1))}).focus()`);
  ok(await b.evaluate(`document.activeElement.getAttribute("aria-label")`) === "Start a new task from here" && await seen(button(1)), "the keyboard reaches it, it shows then and has a name");
  await b.key("Enter"); await b.wait(`${FORM} #task-from`, 10000); await b.settle();
  await b.type("#task-prompt", "say Eight tables.\nwritenow fair.md eight tables"); await b.type("#task-title", "Eight tables");
  await b.tap("#task-start");
  const made = await waitFor(async () => (await get("/api/state")).tasks.find((t) => t.title === "Eight tables"), "the new task");
  await b.until(`location.hash.startsWith("#task-${made.id}")`, "its page", 10000); await rest(made.id, 1);
  await b.wait("#stream .begun a", 10000);
  ok(/^Goes on from before your second message in Plan the spring fair\./.test(await words("#stream .begun")), "the new task says where it came from", await words("#stream .begun"));
  ok(/turn 2 of this conversation/.test(await words("#stream")) && !/Six tables/.test(await words("#stream")), "its agent goes on in the copy");
  await w.shot("start-from-new.png");
  await b.tap("#stream .begun-archive");
  await waitFor(async () => (await get(`/api/tasks/${id}`)).task.archived_ts > 0, "the first task archived");
  await b.gone("#stream .begun-archive", 10000);
  ok((await get(`/api/tasks/${id}`)).task.archived_ts > 0, "one press archives the first one, and the button goes");
  await b.tap("#stream .begun a"); await b.until(`location.hash.startsWith("#task-${id}")`, "the first task's page", 10000);
  await b.until(`/You began a new task from before your second message/.test(document.querySelector("#stream").innerText)`, "its line", 10000);
  ok(/Eight tables/.test(await words("#stream .begun")) && !(await b.visible("#stream .begun-archive")), "the first one says where the new one is", await words("#stream .begun"));
  ok((await b.evaluate(`[...document.querySelectorAll("#d-links [data-as]")].map((e) => e.dataset.as + e.innerText).join()`)).startsWith("gone_on_inGone on in"), "and has it among its links", await words("#d-links"));

  // ------------------------------------------------------------------------- a message that went into a running turn
  await post(`/api/tasks/${made.id}/prompt`, { text: "say Asking around.\nwaitfor go\nwritenow asked.md yes\nwaitfor go" });
  await b.goto(`${w.url}#task-${made.id}`);
  await waitFor(async () => (await get(`/api/tasks/${made.id}`)).turns.at(-1).state === "running", "the second turn");
  await post(`/api/tasks/${made.id}/prompt`, { text: "say And chairs?" });
  await w.go(made.id);
  const steered = await waitFor(async () => (await get(`/api/tasks/${made.id}`)).events.find((e) => e.kind === "prompt" && e.data.steered), "the message in the turn");

  // ------------------------------------------------------------------------------------------------------- a phone
  await b.viewport(390, 844, true); await b.send("Emulation.setTouchEmulationEnabled", { enabled: true }); await b.settle();
  const into = `#stream [data-entry="${steered.id}"] > .start-from`;
  await b.wait(into, 10000);
  const size = await b.evaluate(`(() => { const r = document.querySelector(${q(into)}).getBoundingClientRect(); return [r.width, r.height, innerWidth - r.right]; })()`);
  ok(await seen(into) && size[0] >= 40 && size[1] >= 40 && size[2] >= 0, "on a phone the button is there without pointing, large enough for a finger", size.join());
  await w.shot("start-from-phone.png");
  await b.tap(into); await b.wait(`${FORM} #task-from`, 10000); await b.settle();
  ok(/begins before that turn, which you began with “say Asking around”\./.test(await words("#task-from")) && /at work now/.test(await words("#task-from-talk")), "for a message that went into a turn it says before which", await words("#task-from"));
  ok(await w.fits(), "the form fits on a phone");
  await w.shot("start-from-form-phone.png");
  await b.evaluate("document.querySelector(\"#task-cancel\").click()"); await b.gone(FORM, 5000);
  await w.go(made.id); await rest(made.id, 2);

  // ----------------------------------------------------------------------------------------- where there is no button
  const chat = await post("/api/chats", { title: "A question", prompt: "say Hello." });
  await post(`/api/tasks/${chat.id}/start`).catch(() => {});
  await b.goto(`${w.url}#task-${chat.id}`); await b.wait("#stream .msg.you", 20000); await b.settle();
  ok(!(await b.evaluate("!!document.querySelector('#stream .start-from')")), "a quick chat has none");
  await w.done();
} catch (e) { await w.shot("start-from-failed.png"); await w.done(e); }
