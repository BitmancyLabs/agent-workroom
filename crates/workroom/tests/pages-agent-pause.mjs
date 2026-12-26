// seconds: 30
// fits: crates/workroom/web-app/src/pages/AgentPause.tsx crates/workroom/web-app/src/task/RoomLine.tsx crates/workroom/web-app/src/task/RunsAs.tsx crates/workroom/web-app/src/task/FlowBar.tsx
// Pausing one agent everywhere, as a person does it on a phone: the box says how many of its turns run and offers two
// ways, its card says how many still run and how much waits, a task that waits says so and is not among what needs you,
// and Start again lists it all and lets it go. The same boxes are looked at at every width.
//   node pages-agent-pause.mjs WORKROOM [PICTURE-FOLDER]
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-agent-pause");
const { b, ok, get, post } = w;
const pid = w.project.id;
const card = '#view-agents .ag-card[data-agent="ada"]';
const task = (id) => get(`/api/tasks/${id}`);
const said = (v, words) => v.events.some((e) => e.kind === "say" && e.data.text === words);
const make = async (title, prompt, more = {}) => {
  const { id } = await post("/api/tasks", { project_id: pid, title, prompt, agent: "ada", ...more });
  await post(`/api/tasks/${id}/start`);
  return id;
};
const begun = async (title) => {
  const id = await make(title, "say begun\nwaitfor go\nsay ended");
  await waitFor(async () => said(await task(id), "begun"), `${title} to begin`);
  return id;
};
// In the window whole, with nothing of it cut off, and each button and choice big enough for a finger.
const usable = (css) => b.evaluate(`(() => {
  const box = document.querySelector(${JSON.stringify(css)}), r = box.getBoundingClientRect();
  const inside = r.left >= 0 && r.right <= innerWidth + 1 && box.scrollWidth <= box.clientWidth + 1;
  const small = [...box.querySelectorAll('button:not([aria-label]):not([data-slot=dialog-close]), label')].map((e) => e.getBoundingClientRect()).filter((x) => x.width && x.height < 24);
  const sideways = [...box.querySelectorAll('*')].filter((e) => /auto|scroll/.test(getComputedStyle(e).overflowX) && e.scrollWidth > e.clientWidth + 1);
  return ${FITS} && inside && !small.length && !sideways.length;
})()`);
const open = async (id) => { await b.goto(`${w.url}#task-${id}`); await b.wait(`#t-key[data-id="${id}"]`, 20000); };

try {
  await post("/api/orgs/default/agents", { name: "Ada", about: "Counts the stock", kind: "claude", instructions: "Count twice." });
  await post("/api/orgs/default/agents", { name: "Bea", about: "Reads", kind: "claude", instructions: "Read." });
  const one = await begun("Count the doors"), two = await begun("Count the shelves in the long hall by the river");
  await b.viewport(390, 844, true);

  // ------------------------------------------------------------------------------------------------------- pausing
  await w.open("agents");
  await b.click(`${card} .ag-pause`);
  await b.wait("#agent-pause #pause-runs", 10000);
  ok((await b.text("#pause-runs")) === "2 turns of it run now, in 2 tasks." && await b.evaluate("document.querySelector('#pause-stop').checked && !document.querySelector('#pause-finish').checked"),
    "the box says how many of its turns run in how many tasks, with \"Stop now\" chosen", await b.text("#agent-pause"));
  ok(await usable("#agent-pause"), "and is whole at phone width");
  await w.shot("agent-pause-phone.png");
  for (const [width, height, name] of [[1440, 900, "wide"], [950, 865, "half"], [710, 865, "narrow"]]) {
    await b.viewport(width, height, false);
    await b.settle();
    ok(await usable("#agent-pause"), `and at ${width} px`);
    await w.shot(`agent-pause-${name}.png`);
  }
  await b.viewport(390, 844, true);
  await b.click("#pause-finish");
  await b.click("#pause-yes");
  await w.noDialog();
  await b.wait(`${card} [data-slot=still-runs]`, 10000);
  ok(/^Paused since/.test(await b.text(`${card} [data-slot=agent-paused]`)) && (await b.text(`${card} [data-slot=still-runs]`)) === "2 turns still run." && !(await b.evaluate(`!!document.querySelector('${card} .ag-pause')`)),
    "with \"Let running turns finish\" its card says since when it is paused and how many still run", await b.text(card));
  ok(await usable(card), "and the card is whole at phone width");
  await w.shot("agent-paused-card-phone.png");
  await w.go(one);
  await b.until(`document.querySelector('${card} [data-slot=still-runs]')?.innerText.trim() === '1 turn still runs.'`, "the card to say that one is left", 20000);
  ok(said(await task(one), "ended"), "one ends as ever, and the card follows by itself");
  await b.click(`${card} .ag-stop-now`);
  await b.until(`!document.querySelector('${card} [data-slot=still-runs]')`, "no turn to run", 20000);
  await b.until(`document.querySelector('${card} [data-slot=waits]')?.innerText.trim() === '1 thing waits for it.'`, "what waits to be counted", 20000);
  ok((await task(two)).turns[0].state === "stopped", "\"Stop now\" on the card stops the one that is left");

  // ------------------------------------------------------------------------------------------------ a task that waits
  await open(two);
  await b.until("/Waiting for its agent/.test(document.body.innerText)", "the task to say that it waits for its agent", 20000);
  const page = await b.evaluate("document.body.innerText");
  ok(/You paused Ada at/.test(page) && await b.evaluate("!!document.querySelector('[data-line=agents]')") && !/Start it now anyway/.test(page) && await b.evaluate(FITS), "a task that waits says who is paused and since when, whole at phone width", page.slice(0, 900));
  await w.shot("agent-paused-task-phone.png");
  await b.write("#followup [contenteditable]", "say written-meanwhile");
  await b.click("#followup-send");
  await waitFor(async () => (await task(two)).queued.length === 1, "the message to wait");
  const state = await get("/api/state");
  ok(!state.needs_you.tasks.includes(two), "and it is not among what needs you", JSON.stringify(state.needs_you.tasks));

  // One in a step of a workflow: the step says so, and can be left.
  await post("/api/orgs/default/workflows", { text: "schema: 1\nid: count\nname: Count\nstart: todo\n\nsteps:\n  - id: todo\n    name: To do\n    category: backlog\n  - id: work\n    name: Work\n    category: active\n    agent: ada\n    on:\n      enter:\n        - start_agent\n    outcomes:\n      done: end\n  - id: end\n    name: End\n    category: done\n" });
  const step = (await post("/api/tasks", { project_id: pid, title: "In a step", prompt: "say hello", workflow: "count" })).id;
  await post(`/api/tasks/${step}/move`, { step: "work" });
  await open(step);
  await b.until("document.querySelector('#t-flow-why')?.innerText.trim() === 'This step waits for its agent, which you paused.'", "the step to say what it waits for", 20000);
  ok(await b.evaluate("!!document.querySelector('#t-flow-move')"), "a step whose agent is paused says so, and the item can be moved to another");

  // The Agent menu takes one task from the paused agent.
  const given = await make("Count it without her", "say without-ada");
  await open(given);
  await b.wait("#cm-agent", 20000);
  await b.until("/Ada/.test(document.body.innerText)", "the task to say whose it is", 20000);
  await b.click("#cm-agent");
  await b.wait("[data-menu=agent] [data-agent]", 5000);
  const menu = await b.text("[data-menu=agent]");
  await b.click("[data-menu=agent] [data-agent]");
  await b.wait("[data-slot=alert-dialog-content]", 5000);
  const asked = await b.text("[data-slot=alert-dialog-content]");
  ok(/without Ada/.test(menu) && /Ada stays paused/.test(asked) && /limits on tools/.test(asked) && await usable("[data-slot=alert-dialog-content]"), "its Agent menu offers the same account without the paused agent, and says what goes with that agent", `${menu} | ${asked}`);
  await w.shot("agent-paused-switch-phone.png");
  await w.answer("Switch");
  await waitFor(async () => said(await task(given), "without-ada"), "the task to go on");
  ok(true, "confirmed, that task goes on");

  // --------------------------------------------------------------------------------------------------- starting again
  await open(two);
  await b.wait("[data-line=agents]", 20000);
  await b.click("[data-line=agents]");
  await b.wait(`${card} .ag-again`, 20000);
  await b.click(`${card} .ag-again`);
  await b.wait("#agent-pause #again-stopped", 10000);
  const lists = await b.evaluate("['#again-stopped', '#again-waiting'].map((s) => [...document.querySelectorAll(s + ' [data-task]')].map((e) => +e.dataset.task))");
  lists[1].sort((x, y) => x - y);  // two that came in the same second have no order
  ok(JSON.stringify(lists) === JSON.stringify([[two], [two, step]]) && await b.evaluate("document.querySelector('#again-all').checked") && /Go on with everything/.test(await b.text("#agent-pause")),
    "the box to start it again lists the stopped turn and what waits, each with its task", JSON.stringify(lists));
  ok(await usable("#agent-pause"), "and is whole at phone width");
  await w.shot("agent-again-phone.png");
  await b.click("#again-yes");
  await w.noDialog();
  await b.wait(`${card} .ag-pause`, 20000);
  await w.go(two);
  await waitFor(async () => { const v = await task(two); return said(v, "ended") && said(v, "written-meanwhile"); }, "the stopped turn and the message to go");
  await waitFor(async () => said(await task(step), "hello"), "the step to go");
  ok((await task(two)).turns.length === 3, "started again, everything goes on");

  // One that is removed while it is paused is still there to be started again.
  await post("/api/orgs/default/agents/bea/pause", { how: "stop" });
  await post("/api/orgs/default/agents/bea/remove");
  await open(two);
  await w.open("agents");
  await b.wait('#agents-paused-gone [data-gone="bea"] .ag-again', 20000);
  ok(!(await b.evaluate("!!document.querySelector('.ag-card[data-agent=\"bea\"]')")) && await usable("#agents-paused-gone"), "an agent removed while it is paused is listed apart, whole at phone width");
  await b.click('#agents-paused-gone [data-gone="bea"] .ag-again');
  await b.wait("#again-nothing", 10000);
  await b.click("#again-yes");
  await b.gone("#agents-paused-gone", 20000);
  ok(true, "and can be started again there");
  await w.done();
} catch (e) {
  await w.done(e);
}
