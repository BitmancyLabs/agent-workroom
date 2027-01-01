// seconds: 25
// fits: crates/workroom/web-app/src/views/SeveralAgents.tsx crates/workroom/web-app/src/views/NewTask.tsx crates/workroom/web-app/src/lib/newTaskRuns.ts
// Giving one task to several agents from the New task form: "Try with more than one agent" puts two lines in the agent
// menu's place, with a third and back to one; the same pick may stand twice, one takes another model, and what stands
// there is there again after a load of the page. Where it can't be used the form says why: a quick chat, and a project
// whose new tasks follow a workflow of the person's own. Started with a budget that lets two begin, the third says why it
// did not, and the others work. Pictures at four widths, light and dark, where nothing runs off the side.
//   node pages-tries-new.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { git, MENU_ITEM, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-tries-new");
const { b, ok, get, post, fits, pick } = w;
const literal = (text) => JSON.stringify(text).replace(/[<>\/\u2028\u2029]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const has = (css) => b.evaluate(`!!document.querySelector(${literal(css)})`);
const lines = () => b.evaluate("[...document.querySelectorAll('#task-attempts [data-line]')].map((e) => ['kind', 'model'].map((k) => e.querySelector(`[id$=-${k}]`).dataset.value).join('/')).join()");
const openForm = async () => { await b.click("#task-new"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 5000); };
const TITLE = "Write the letter to the neighbours about the garden, the hedge and the shared path behind the houses";

try {
  await w.open("overview");
  await openForm();
  // ------------------------------------------------------------------------------------- two lines, three, and one
  ok(await has("#task-several") && !(await has("#task-attempts")) && (await b.text("#task-start")) === "Start the task", "the form is for one agent until the person asks for more");
  await b.type("#task-title", TITLE);
  await b.type("#task-prompt", "say hello\nwaitfor go\nwritenow letter.txt Dear all");
  await b.click("#task-several");
  ok((await lines()) === "claude/,claude/" && !(await has("#task-kind")) && !(await has("#task-several")) && (await b.text("#task-start")) === "Start 2 attempts",
    "pressed, two lines stand in the agent menu's place, here twice the one agent there is, and Start says how many", await lines());
  ok((await b.text("#task-attempts-help")) === "Each one does the whole task and uses its own plan or budget. You choose which to keep.", "one sentence says what it means", await b.text("#task-attempts-help"));
  await b.click("#task-third");
  await pick("#try-2-model", "Haiku");
  ok((await lines()) === "claude/,claude/haiku,claude/" && (await b.text("#task-start")) === "Start 3 attempts" && !(await has("#task-third")), "a third can be added and no fourth, and each has its own model", await lines());
  // Which attempt a control is for is in its name, not only in where it stands.
  const names = await b.evaluate("[...document.querySelectorAll('#task-attempts [data-line] button')].map((e) => (e.getAttribute('aria-label') ?? e.textContent).trim())");
  ok(names.length >= 6 && names.every((n) => /attempt [123]/i.test(n)), "each control says which attempt it is for", JSON.stringify(names));

  // ----------------------------------------------------------------------------------- the draft, after a load
  await b.evaluate("sessionStorage.length");
  await b.reload();
  await openForm();
  ok((await b.evaluate("document.querySelector('#task-title').value")) === TITLE && (await b.evaluate("document.querySelector('#task-prompt').value")).startsWith("say hello") && (await lines()) === "claude/,claude/haiku,claude/",
    "after a load of the page the form has the words and the three lines again", await lines());

  // ------------------------------------------------------- with a project it changes too, and with that taken out again
  const login = `${w.base}/login`; fs.mkdirSync(login); git(login, "init", "-q", "-b", "main"); git(login, "commit", "-q", "--allow-empty", "-m", "first");
  const linked = (await post("/api/projects", { path: login, name: "Login", start_tracking: false })).id;
  await post(`/api/projects/${w.project.id}/together`, { projects: [linked] });
  await b.wait("#task-also", 10000);
  ok((await lines()) === "claude/,claude/haiku,claude/", "a project that could be changed too leaves the lines as they are", await lines());
  const other = async () => { await b.tap("#task-also"); await b.click(`[data-project="${linked}"][role=menuitemcheckbox]`, 10000); await b.key("Escape"); await b.gone("[role=menuitemcheckbox]", 5000); };
  await other();
  ok((await b.text("#task-only-one")) === "A task that changes several projects goes to one agent." && !(await has("#task-attempts")) && !(await has("#task-several")) && await has("#task-kind") && (await b.text("#task-start")) === "Start the task",
    "chosen, the form is for one agent and says why", await b.text("#task-only-one").catch(() => ""));
  await other();
  ok(!(await has("#task-only-one")) && (await lines()) === "claude/,claude/haiku,claude/" && (await b.text("#task-start")) === "Start 3 attempts", "taken out again, the three lines are there as before", await lines());

  // -------------------------------------------------------------------------------- where it can't be used
  await pick("#task-project", "No project: quick chat");
  ok(!(await has("#task-attempts")) && !(await has("#task-several")) && /quick chat is with one agent/.test(await b.text("#task-only-one")) && (await b.text("#task-create")) === "Start chat", "a quick chat says why it can't", await b.text("#task-only-one"));
  const own = `${w.base}/own`; fs.mkdirSync(own); git(own, "init", "-q", "-b", "main"); git(own, "commit", "-q", "--allow-empty", "-m", "first");
  const flow = await post("/api/projects", { path: own, start_tracking: false });
  await post("/api/orgs/default/workflows", { text: "schema: 1\nid: mine\nname: Mine\nstart: todo\nsteps:\n  - id: todo\n    name: To do\n    category: backlog\n    outcomes: { done: end }\n  - id: end\n    name: End\n    category: done\n" });
  await post(`/api/projects/${flow.id}/settings`, { key: "workflow", value: "mine" });
  await b.reload(); await openForm();
  await pick("#task-project", "own");
  await b.wait("#task-only-one", 10000);
  ok(/workflow of your own/.test(await b.text("#task-only-one")) && !(await has("#task-attempts")) && (await b.text("#task-start")) === "Start the task", "nor can a project on a workflow of the person's own, and the form says why", await b.text("#task-only-one"));
  await pick("#task-project", "repo");
  await b.wait("#task-attempts", 5000);

  // ----------------------------------------------------------------------------------------------- pictures
  for (const theme of ["light", "dark"]) {
    await b.evaluate(`localStorage.setItem('workroom.theme', ${literal(theme)})`);
    await b.reload(); await openForm(); await b.wait("#task-attempts", 5000);
    for (const [width, height] of [[2300, 1200], [950, 900], [710, 900], [390, 844]]) {
      await b.viewport(width, height, width < 641); await b.settle();
      const out = await b.evaluate("[...document.querySelectorAll('#task-form, #task-attempts, #task-attempts li, #task-attempts li > div')].filter((e) => e.scrollWidth > e.clientWidth + 1).map((e) => e.id || e.tagName)");
      ok((await fits()) && !out.length, `${width} px ${theme}: the form runs off nowhere`, JSON.stringify(out));
      await w.shot(`tries-new-${width}-${theme}.png`);
    }
    await b.viewport();
  }

  // --------------------------------------------------------------- the first taken away, back to one, and two again
  await b.click("[data-less='1']");
  ok((await lines()) === "claude/haiku,claude/", "a line can be taken away", await lines());
  await b.click("#task-one");
  ok(!(await has("#task-attempts")) && (await b.evaluate("document.querySelector('#task-model').dataset.value")) === "haiku", "back to one agent, the first line's choice stays");
  await b.click("#task-several");
  await b.click("#task-third");
  // The agent's own default is the first of the menu, whatever the agent calls it.
  await b.click("#try-3-model button"); await b.click(MENU_ITEM); await b.gone("[data-slot=popover-content]", 5000);
  ok((await lines()) === "claude/haiku,claude/haiku,claude/", "the same pick stands twice, beside another", await lines());

  // ---------------------------------------------------------------------- started, where a budget lets two begin
  await post("/api/budgets", { id: "two", scope: "org:default", measure: "turns", limit: 2, period: "total" });
  await b.click("#task-start");
  await b.wait("#attempts-cards [data-attempt='3']", 30000);
  const where = await b.evaluate("location.hash");
  ok(new RegExp(`^#attempts/${w.project.id}/\\d+$`).test(where), "started, the page of the work opens at its own address", where);
  const card = (n) => b.text(`#attempts-cards [data-attempt='${n}']`);
  await b.until("document.querySelector('[data-attempt=\"3\"]').dataset.says === 'could not start' && ['1','2'].every((n) => document.querySelector(`[data-attempt=\"${n}\"]`).dataset.says === 'working')", "two to work and the third to say it did not start", 30000);
  ok(/budget/i.test(await card(3)) && await has("[data-attempt='3'] [data-act=start]") && !(await has("[data-attempt='3'] [data-act=keep]")), "the one the budget refused says so by itself, and can be started later", await card(3));
  ok(/Haiku/.test(await card(1)) && /Haiku/.test(await card(2)) && !/Haiku/.test(await card(3)), "each says which model does it, the same pick twice among them", await card(1));
  const id = Number(where.split("/").pop());
  const made = await get(`/api/projects/${w.project.id}/tries/${id}`);
  ok(made.attempts.length === 3 && made.title === TITLE && made.attempts.map((a) => a.agent.model).join() === "haiku,haiku,", "the server has the three as they were picked", JSON.stringify(made.attempts.map((a) => a.agent)));
  await openForm();
  ok((await b.evaluate("document.querySelector('#task-prompt').value")) === "" && !(await has("#task-attempts")), "the next time the form is empty and for one agent");
  await b.click("#task-cancel");
  await post("/api/budgets/two/remove");
  await b.click("[data-attempt='3'] [data-act=start]");
  await b.until("document.querySelector('[data-attempt=\"3\"]').dataset.says === 'working'", "the third to work", 30000);
  ok(true, "with money again, it starts from the page");
  for (const a of made.attempts) w.go(a.task);
  await waitFor(async () => (await get(`/api/projects/${w.project.id}/tries/${id}`)).try?.choose, "all to end");

  // ------------------------------------------- a named agent in the draft, and Start before the agents have been read
  await post("/api/orgs/default/agents", { name: "Copywriter", kind: "claude", model: "opus", mode: "ask", instructions: "Write short sentences." });
  await b.reload(); await openForm();
  await b.type("#task-prompt", "say hello");
  await b.click("#task-several");
  await b.wait("#try-2-named", 10000);
  await pick("#try-2-named", "Copywriter");
  const off = await b.onLoad(`{ const f = window.fetch, held = new Promise((go) => { window.__agentsCome = go; });
    window.fetch = async (...a) => { if (/\\/api\\/projects\\/\\d+\\/agents/.test(String(a[0]?.url ?? a[0]))) { window.__asked = true; await held; } return f(...a); }; }`);
  await b.reload(); await openForm();
  await b.until("window.__asked && document.querySelectorAll('#task-attempts [data-line]').length === 2", "the form to have its two lines and to ask for the agents", 10000);
  ok(await b.evaluate("document.querySelector('#task-start').disabled && document.querySelector('#task-create').disabled"), "while the agents are read, a draft with a named agent is not started without it");
  await b.evaluate("window.__agentsCome()"); await off();
  await b.until("!document.querySelector('#task-start').disabled && document.querySelector('#try-2-named')?.dataset.value === 'copywriter'", "the agents to be read", 10000);
  await b.click("#task-start");
  await b.until(`/^#attempts\\//.test(location.hash) && location.hash !== ${literal(where)}`, "the page of the new work", 30000);
  const with_ = await get(`/api/projects/${w.project.id}/tries/${Number((await b.evaluate("location.hash")).split("/").pop())}`);
  ok(with_.attempts.map((a) => a.agent.named || "").join() === ",Copywriter", "read, the second attempt is that agent's", JSON.stringify(with_.attempts.map((a) => a.agent.named)));
} catch (e) { await w.done(e); }
await w.done();
