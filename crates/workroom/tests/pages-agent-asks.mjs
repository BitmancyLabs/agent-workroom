// seconds: 15
// fits: crates/workroom/web-app/src/pages/CardPanel.tsx crates/workroom/web-app/src/pages/Board.tsx crates/workroom/web-app/src/task/FlowBar.tsx
// An agent in a workflow's step that stands still until the person answers it: its card on the Board and the panel beside
// it say "Needs you" with no clock that runs, and the task's step line says that the agent waits for the answer, also with
// a check beside it. Once answered, all of them say that it works. One put aside says so, and who really works is Running.
//   node pages-agent-asks.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-agent-asks");
const { b, ok, get, post } = w;
const pid = w.project.id;
const step = (id, name, more) => `  - id: ${id}\n    name: ${name}\n    category: active\n${more}    on:\n      enter: [start_agent]\n      turn_end: [use_outcome]\n    outcomes:\n      done: end\n`;
const flow = (id, name, steps) => post("/api/orgs/default/workflows", { text: `schema: 1\nid: ${id}\nname: ${name}\nstart: make\nsteps:\n${steps}  - id: end\n    name: Finished\n    category: done\n` });
const make = async (title, prompt, workflow = "letters") => (await post("/api/tasks", { project_id: pid, title, prompt, workflow })).id;
const asked = (id) => waitFor(async () => (await get(`/api/tasks/${id}`)).permissions.length === 1, `the agent of item ${id} to ask`);
const CLOCK = "[title='How long it has been running']";
const card = (id) => b.evaluate(`(() => { const c = document.querySelector('[data-card="${id}"]'); return { words: c?.innerText ?? "", live: !!c?.querySelector(".wb-live"), clock: !!c?.querySelector(${JSON.stringify(CLOCK)}) }; })()`);
const cardSays = (id, words) => b.until(`document.querySelector('[data-card="${id}"]')?.innerText.includes(${JSON.stringify(words)})`, `the card of item ${id} to say ${words}`, 10000).then(() => true, () => false);
const line = () => b.evaluate("({ words: document.querySelector('#t-flow-why')?.innerText.trim() ?? '', live: !!document.querySelector('#t-flow-why .wb-live') })");
const lineSays = (words) => b.until(`document.querySelector('#t-flow-why')?.innerText.trim() === ${JSON.stringify(words)}`, words, 10000).then(() => true, () => false);

try {
  await flow("letters", "Letters", step("make", "Writing", ""));
  await flow("reading", "Reading", step("make", "Reading", "    access: read\n    beside: [run_check]\n"));
  const asks = await make("Write to the neighbours", "bash touch letter.txt\nwaitfor go\nsay OUTCOME: done");
  const works = await make("Sort the photos", "waitfor go\nsay OUTCOME: done");
  const later = await make("Pick a colour", "ask Which colour?|Red|Blue");
  await Promise.all([asked(asks), asked(later)]);
  await waitFor(async () => (await get(`/api/tasks/${works}`)).task.state === "working", "the other agent to work");
  await post(`/api/tasks/${later}/later`, {});

  // -------------------------------------------------------------------------------------- the Board and its panel
  await b.goto(`${w.url}#board?workflow=letters`);
  await b.wait(`[data-card="${asks}"]`, 20000);
  const needs = await cardSays(asks, "Needs you"), at = await card(asks);
  ok(needs && !/Running/.test(at.words) && !at.live && !at.clock, "the card of an agent that waits for an answer says Needs you, with no live mark and no clock that runs", JSON.stringify(at));
  const busy = await card(works);
  ok(/Running/.test(busy.words) && busy.live && busy.clock, "one whose agent works stays Running, with its clock", JSON.stringify(busy));
  const aside = await cardSays(later, "Put aside until something happens"), put = await card(later);
  ok(aside && !/Needs you|Running/.test(put.words) && !put.live && !put.clock, "one whose question the person put aside says that, and neither runs nor asks", JSON.stringify(put));
  for (const width of [320, 390, 820, 950, 1280, 1440]) {
    await b.viewport(width, 860, width < 500); await b.settle();
    ok(await w.fits(), `at ${width} px the Board fits the window`);
    await w.shot(`agent-asks-board-${width}.png`);
  }
  await b.viewport();
  await b.tap(`[data-card="${asks}"] a[href="#task-${asks}"]`);
  await b.wait(`#card-panel[data-card-panel="${asks}"] #cp-message`, 10000);
  const panel = await b.text("#card-panel header");
  ok(/Needs you/.test(panel) && !/Running/.test(panel) && /waits for your answer/i.test(await b.text("#cp-said h3")), "so does the panel beside the Board, which says what the agent waits for", `${panel} | ${await b.text("#cp-said h3")}`);
  await w.shot("agent-asks-panel.png");

  // ----------------------------------------------------------------------------------- the task's step line, answered
  await b.tap("#cp-open");
  const WAITS = "In this step its agent waits for your answer.", WORKS = "In this step its agent is working.";
  await b.wait(".perm-allow", 20000);
  const told = await lineSays(WAITS), still = await line();
  ok(told && !still.live, "the task's step line says that the agent waits for the answer, without the live mark", JSON.stringify(still));
  for (const width of [320, 390, 820, 950, 1280, 1440]) {
    await b.viewport(width, 860, width < 500); await b.settle();
    ok(await w.fits(), `at ${width} px the task fits the window`);
    await w.shot(`agent-asks-task-${width}.png`);
  }
  await b.viewport();
  await b.tap(".perm-allow");
  ok(await lineSays(WORKS) && (await line()).live, "once answered, it says that the agent works, with the live mark", JSON.stringify(await line()));
  await b.goto(`${w.url}#board?workflow=letters`);
  ok(await cardSays(asks, "Running") && (await card(asks)).clock, "and its card is Running again", JSON.stringify(await card(asks)));

  // --------------------------------------------------------------------------------------- with a check beside the agent
  await post(`/api/projects/${pid}/check-command`, { command: w.GATE });
  const both = await make("Read the letter", "ask Which colour?|Red|Blue\nwaitfor go\nsay OUTCOME: done", "reading");
  await asked(both); await w.atGate(both);
  await b.goto(`${w.url}#task-${both}`);
  const SAME = "and the project's check runs at the same time.";
  const two = await lineSays(`In this step its agent waits for your answer, ${SAME}`);
  ok(two && !(await line()).live, "with a check beside the agent the line says both", JSON.stringify(await line()));
  await b.tap(".q-option[data-label=Red]");
  ok(await lineSays(`In this step its agent is working, ${SAME}`), "and goes back to both running once the question is answered", JSON.stringify(await line()));
  // The agent has reported, and the step waits for the check alone: a message has the agent ask again meanwhile.
  await w.go(both);
  ok(await lineSays("In this step its agent has reported done, and it waits for the project's check."), "the agent has reported, and the step waits for the check", JSON.stringify(await line()));
  await post(`/api/tasks/${both}/prompt`, { text: "ask Which day?|One|Two" });
  ok(await lineSays("In this step its agent waits for your answer, and the item waits for the project's check.") && !(await line()).live, "asked again while the step waits for its check, the line says both", JSON.stringify(await line()));
} catch (e) { await w.done(e); }
await w.done();
