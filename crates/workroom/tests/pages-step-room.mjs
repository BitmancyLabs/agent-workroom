// seconds: 30
// fits: crates/workroom/web-app/src/task/RoomLine.tsx crates/workroom/web-app/src/pages/workflows/StepPanel.tsx crates/workroom/web-app/src/pages/workflows/fields.tsx crates/workroom/web-app/src/pages/workflows/WorkflowPanel.tsx crates/workroom/web-app/src/pages/workflows/StepAgent.tsx crates/workroom/web-app/src/pages/workflows/stepWords.ts
// How much of a workflow may be under way, as a person sets and sees it: a field for each of the two limits in the
// Workflows editor, empty where there is none and with no number suggested; "2 of 1" over a full column of the board;
// an item that waits for room, which says its place and why, asks nothing of the person, and goes on by their hand.
//   node pages-step-room.mjs WORKROOM [PICTURE-FOLDER]
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-step-room");
const { b, ok, get, post } = w;
const pid = w.project.id;
const TEXT = `schema: 1
id: letters
name: Letters
start: write          # where a letter begins

steps:
  - id: write
    name: Writing
    category: active
    on:
      enter: [start_agent]
      turn_end: [use_outcome]
    outcomes:
      done: desk
  - id: desk
    name: On my desk
    category: waiting
    on:
      enter: [wait_for_person]
    outcomes:
      sent: sent
  - id: sent
    name: Sent
    category: done
`;
const MAKER = `schema: 1
id: maker
name: Maker
start: make

steps:
  - id: make
    name: Making
    category: active
    on:
      enter:
        - create_items: [{title: The made letter, prompt: waitfor go, workflow: letters}]
  - id: end
    name: End
    category: done
`;
const node = (id) => `.react-flow__node[data-id="${id}"]`;
const file = async () => (await get("/api/orgs/default/workflows/letters")).text;
const item = (id) => get(`/api/tasks/${id}`);
const value = (css) => b.evaluate(`document.querySelector(${JSON.stringify(css)}).value + '|' + document.querySelector(${JSON.stringify(css)}).placeholder`);
// A field that is kept when it is left: typed, then Enter.
const fill = async (css, text) => { await b.type(css, text); await b.key("Enter"); };
const toStep = async (id) => { await b.evaluate(`document.querySelector(${JSON.stringify(node(id))}).click()`); await b.until(`document.querySelector('[data-panel=step] p.font-mono')?.innerText === ${JSON.stringify(id)}`, `the step ${id}`); };
const toWorkflow = async () => { await b.click("#wf-details"); await b.wait("#wf-stop-new"); };
const save = async () => { await b.click("#wf-save"); await b.until(`document.querySelector('#wf-save')?.innerText.includes('Saved')`, "the save"); };
const lane = (id) => b.evaluate(`document.querySelector('[data-lane="${id}"] header .wb-num')?.innerText ?? ''`);
const needs = () => b.evaluate("document.querySelector('#needs-count')?.textContent ?? ''");

try {
  await post("/api/orgs/default/workflows", { text: TEXT });
  await post("/api/orgs/default/workflows", { text: MAKER });

  // ------------------------------------------------------------------------------------------- the editor
  await b.goto(`${w.url}#workflows/default/letters`);
  await b.wait(node("desk"), 20000);
  await b.settle();
  await toWorkflow();
  ok((await value("#wf-stop-new")) === "|No limit", "the workflow's limit is empty, and no number is suggested", await value("#wf-stop-new"));
  await fill("#wf-stop-new", "2");
  await toStep("desk");
  ok((await value("#wf-max-items")) === "|No limit", "so is a step's", await value("#wf-max-items"));
  await fill("#wf-max-items", "3");
  await save();
  ok((await file()) === TEXT.replace("name: Letters\n", "name: Letters\nstop_new_when_waiting: 2\n").replace("    category: waiting\n", "    category: waiting\n    max_items: 3\n"),
    "both are written into the file, each on a line of its own, and nothing else changed", await file());
  await w.shot("step-room-editor.png");
  await fill("#wf-max-items", "1");
  await toWorkflow();
  await fill("#wf-stop-new", "5");
  await save();
  ok(/^stop_new_when_waiting: 5$/m.test(await file()) && /^ {4}max_items: 1$/m.test(await file()), "a limit is changed where it stands", await file());
  await toStep("desk");
  await fill("#wf-max-items", "0");
  await b.wait("[data-panel=step] [role=alert]", 10000);
  ok(/max_items/.test(await b.text("[data-panel=step] [role=alert]")) && /1 to 100/.test(await b.text("[data-panel=step] [role=alert]")), "a number that is no limit is refused by its step, with why", await b.text("[data-panel=step] [role=alert]"));
  await fill("#wf-max-items", "");
  await toStep("sent");
  ok(!(await b.evaluate("!!document.querySelector('#wf-max-items')")), "a final step has no such field");
  await toWorkflow();
  await fill("#wf-stop-new", "");
  await save();
  ok((await file()) === TEXT, "emptied, both are out of the file, which is as it was", await file());

  // ------------------------------------------------------------------------------------------- the board
  const set = async (text) => post("/api/orgs/default/workflows/letters", { text, base_sha: (await get("/api/orgs/default/workflows/letters")).sha });
  await set(TEXT.replace("    category: waiting\n", "    category: waiting\n    max_items: 1\n"));
  const make = async (title, prompt = "outcome done") => (await post("/api/tasks", { project_id: pid, title, prompt, workflow: "letters" })).id;
  const one = await make("The first letter");
  await waitFor(async () => (await item(one)).workflow.waiting, "the first to be on the desk");
  const held = [];
  for (const title of ["The second letter", "The third letter"]) {
    held.push(await make(title));
    await waitFor(async () => (await item(held.at(-1))).task.line, `${title} to wait for room`);
  }
  await b.goto(`${w.url}#board?workflow=letters`);
  await b.wait(`[data-card="${held[1]}"] [data-in-line]`, 20000);
  ok((await lane("desk")) === "1 of 1" && (await lane("write")) === "2", "the full column says how many of how many, the others only how many", JSON.stringify([await lane("desk"), await lane("write")]));
  const said = await b.text(`[data-card="${held[1]}"] [data-in-line]`);
  ok(said === "Waiting for room in On my desk: 1 ahead of it · At most 1 item may be there at once. It waits for you.", "a card that waits for room says its place and why", said);
  ok((await needs()) === "1", "only the letter on the desk is counted as needing the person", await needs());
  await w.shot("step-room-board.png");

  // The item itself: the same words, and what can be done.
  await b.goto(`${w.url}#task-${held[1]}`);
  await b.wait("[data-place-in-line]", 20000);
  const place = await b.text("[data-place-in-line]");
  ok(/1 ahead of it/.test(place) && /Let it go first/.test(place) && !/out of the line|Start it now/.test(place) && !(await b.evaluate("!!document.querySelector('#t-note.bad')")),
    "its page says the same, offers to let it go first, and shows no error", place);
  ok((await b.text("#d-standing")) === "Waiting for room in On my desk: 1 ahead of it", "and so do its Details", await b.text("#d-standing"));
  await w.shot("step-room-item.png");
  await b.click("[data-line=first]");
  await b.until("/it is next/.test(document.querySelector('[data-place-in-line]')?.innerText ?? '')", "it to be next", 10000);
  ok(!(await b.evaluate("!!document.querySelector('[data-line=first]')")), "let go first, it is next, and there is no more to let go");
  await b.viewport(390, 800); await b.settle();
  ok(await b.evaluate(FITS), "a phone's width holds it");
  await w.shot("step-room-item-phone.png");
  await b.viewport(1280, 860); await b.settle();
  // By the person's hand it goes on all the same: the step's outcome, chosen.
  await b.click("#t-flow [data-outcome=done]");
  await b.wait("#t-flow-choose");
  await b.click("#t-flow-choose");
  await waitFor(async () => (await item(held[1])).task.step === "desk", "it to be on the desk");
  await b.goto(`${w.url}#board?workflow=letters`);
  await b.until(`document.querySelector('[data-lane="desk"] header .wb-num')?.innerText === '2 of 1'`, "the column to say so", 20000).catch(() => {});
  ok((await lane("desk")) === "2 of 1", "what the person moves goes into a full step", await lane("desk"));

  // ------------------------------------------------------------------------------------------- nothing new begins
  await set(TEXT.replace("name: Letters\n", "name: Letters\nstop_new_when_waiting: 2\n"));
  await waitFor(async () => (await item(held[0])).task.step === "desk", "the last one to go, with the step's limit gone");
  await post("/api/tasks", { project_id: pid, title: "Make one", prompt: "make", workflow: "maker" });
  const made = await waitFor(async () => (await get("/api/state")).tasks.find((t) => t.title === "The made letter" && t.line), "the made letter to wait");
  await b.goto(`${w.url}#task-${made.id}`);
  await b.wait("[data-place-in-line]", 20000);
  const starts = await b.text("[data-place-in-line]");
  ok(/^Waiting to start: it is next · 3 items wait for you, and nothing new starts while 2 or more do\./.test(starts) && /Start it now/.test(starts) && !/out of the line|Let it go first/.test(starts),
    "a new item that may not begin says why, and can be started", starts);
  ok(/It has not begun: it starts by itself once its workflow has room for it/.test(await b.text("#stream")), "and its page says that it begins by itself", await b.text("#stream"));
  await w.shot("step-room-new.png");
  await b.click("[data-line=now]");
  await waitFor(async () => (await item(made.id)).turns.length === 1, "its turn");
  ok(!(await item(made.id)).task.line, "the person starts it without waiting");
} catch (e) { await w.done(e); }
await w.done();
