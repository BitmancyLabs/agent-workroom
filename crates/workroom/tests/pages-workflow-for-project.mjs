// seconds: 30
// fits: crates/workroom/web-app/src/views/newTaskGets.tsx crates/workroom/web-app/src/pages/workflows/List.tsx
// An organization with no workspace still shows which workflow its new tasks get once there is more than one, lets a task
// choose another, stays quiet when there is only the built-in one or the list cannot be read, and asks which project to use
// for a workflow when there are several.
//   node pages-workflow-for-project.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { git, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-workflow-for-project");
const { b, ok, get, post, pick, press } = w;
const q = JSON.stringify;
const has = (css) => b.evaluate(`!!document.querySelector(${q(css)})`);
const text = (css) => b.evaluate(`document.querySelector(${q(css)})?.innerText.replace(/\\s+/g, ' ').trim() ?? ''`);
const value = (css) => b.evaluate(`document.querySelector(${q(css)})?.dataset.value ?? null`);
const stands = (css, v) => b.until(`document.querySelector(${q(css)})?.dataset.value === ${q(v)}`, `${css} to stand on ${v || "nothing"}`, 10000);
const go = async (to, css) => { await b.goto(`${w.url}#${to}`); await b.reload(); await b.wait(css, 20000); await b.settle(); };
const org = "/api/orgs/default";
const flow = (id, name) => post(`${org}/workflows`, { text: `schema: 1\nid: ${id}\nname: ${name}\nstart: todo\nsteps:\n  - id: todo\n    name: To do\n    category: backlog\n  - id: end\n    name: End\n    category: done\n` });
const project = async (name) => {
  const dir = `${w.base}/${name}`; fs.mkdirSync(dir); git(dir, "init", "-q", "-b", "main"); git(dir, "commit", "-q", "--allow-empty", "-m", "first");
  return (await post("/api/projects", { path: dir, name, start_tracking: false })).id;
};
const openSettings = async (id) => { await go(`project/${id}`, "#pp-settings"); await b.click("#pp-settings"); await b.wait("#project-settings:not([hidden]) #ps-new-tasks", 10000); await b.settle(); };
const newTask = async (name) => { await b.click("#task-new"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 5000); await b.settle(); await pick("#task-project", name); await b.settle(); };
const askedFlows = (id) => b.until(`performance.getEntriesByType('resource').some((e) => e.name.includes('/api/projects/${id}/workflows'))`, `workflows list for project ${id}`, 10000);
const make = async (title) => {
  await b.type("#task-title", title); await b.type("#task-prompt", "say hello"); await b.click("#task-create");
  const row = await waitFor(async () => (await get("/api/state")).tasks.find((t) => t.title === title), `the task ${title}`, 20000);
  await b.gone("#task-dialog:not([hidden])", 10000);
  return (await get(`/api/tasks/${row.id}`)).task;
};

try {
  const letters = await project("letters");
  const other = w.project;

  // 1. Only the built-in workflow: nothing is shown in settings or New task.
  await openSettings(letters); await askedFlows(letters); await b.settle();
  ok(!(await has("#ps-gets")), "with only the built-in workflow, settings show no workflow line");
  await go("overview", "#task-new"); await newTask("letters"); await askedFlows(letters); await b.settle();
  ok(!(await has("#task-workflow")), "with only the built-in workflow, New task shows no workflow choice");
  await b.click("#task-cancel");
  await post(`/api/projects/${letters}/settings`, { key: "workflow", value: "simple" });
  await openSettings(letters); await askedFlows(letters); await b.wait("#ps-gets-workflow", 10000); await b.settle();
  ok((await has("#ps-gets-workflow")) && !/A task can name another in New task/.test(await text("#ps-gets")),
    "with only the built-in workflow named, settings show it without promising another choice", await text("#ps-gets"));
  await post(`/api/projects/${letters}/settings`, { key: "workflow", unset: true });

  // 2. A second workflow, named for letters.
  await flow("checked", "Written, then checked");
  await post(`/api/projects/${letters}/settings`, { key: "workflow", value: "checked" });
  await openSettings(letters); await b.wait("#ps-gets-workflow", 10000);
  ok((await text("#ps-gets-workflow")) === "New tasks get the workflow Written, then checked, this project’s own choice." && !(await has("#ps-gets-agent")) && !/workspace/i.test(await text("#ps-gets")),
    "letters settings show its own workflow without agent or workspace", await text("#ps-gets"));
  const simpleName = (await get(`${org}/workflows`)).workflows.find((x) => x.id === "simple").name;
  await openSettings(other.id); await b.wait("#ps-gets-workflow", 10000);
  ok((await text("#ps-gets-workflow")).includes(simpleName) && /the built-in one/.test(await text("#ps-gets-workflow")) && !(await has("#ps-gets-agent")) && !/workspace/i.test(await text("#ps-gets")),
    "the other project settings show the built-in workflow by name", await text("#ps-gets"));

  // 3. New task shows each project's workflow and sends workflow only when chosen.
  const unkeep = await b.onLoad("{ window.taskBodies = []; const f = window.fetch; window.fetch = (...a) => { const url = String(a[0]?.url ?? a[0]); const m = (a[1]?.method ?? a[0]?.method ?? 'GET').toUpperCase(); if (m === 'POST' && /\\/api\\/tasks(\\?|$)/.test(url) && typeof a[1]?.body === 'string') window.taskBodies.push(JSON.parse(a[1].body)); return f(...a); }; }");
  await go("overview", "#task-new"); await newTask("letters"); await stands("#task-workflow", "checked");
  ok(!/workspace/i.test(await text("#task-dialog")), "New task mentions no workspace", await text("#task-dialog"));
  await pick("#task-project", other.name); await stands("#task-workflow", "simple");
  await pick("#task-project", "letters"); await stands("#task-workflow", "checked");
  const unchosen = await make("Unchosen");
  const body1 = await b.evaluate("window.taskBodies.at(-1)");
  ok(!("workflow" in body1) && !("no_named_agent" in body1) && unchosen.workflow === "checked", "made without a choice, neither workflow nor no_named_agent is sent, and the task gets checked", q([body1, unchosen.workflow]));
  await newTask("letters"); await stands("#task-workflow", "checked");
  ok((await value("#task-workflow")) === "checked", "letters starts on checked", await value("#task-workflow"));
  await pick("#task-workflow", simpleName); await stands("#task-workflow", "simple");
  const chosen = await make("Chosen");
  const body2 = await b.evaluate("window.taskBodies.at(-1)");
  ok(body2.workflow === "simple" && chosen.workflow === "simple", "made with simple picked, workflow simple is sent and kept", q([body2, chosen.workflow]));
  await unkeep();

  // 4. The workflow list cannot be read: no choice, no alert, task can still be created.
  const unfail = await b.onLoad("{ window.failedFlows = 0; const f = window.fetch; window.fetch = (...a) => { if (/\\/api\\/projects\\/\\d+\\/workflows/.test(String(a[0]?.url ?? a[0]))) { window.failedFlows++; return Promise.resolve(new Response('{\"error\":\"not now\"}', { status: 500 })); } return f(...a); }; }");
  await go("overview", "#task-new"); await newTask("letters");
  await b.until("window.failedFlows >= 2", "the workflows list request to fail", 10000); await b.settle();
  ok(!(await has("#task-workflow")) && !(await has("#task-dialog [role=alert]")) && !(await b.evaluate("document.querySelector('#task-create').disabled")),
    "when the workflow list fails, New task has no choice, no alert, and Create can be pressed", q([await has("#task-workflow"), await text("#task-dialog [role=alert]"), await b.evaluate("document.querySelector('#task-create').disabled")]));
  await b.click("#task-cancel"); await unfail();

  // 5. Use for a project starts unselected with several projects.
  await go("workflows", "#wf-list [data-workflow=checked]");
  await b.tap("#wf-list [data-workflow=checked] [aria-label^='More for']");
  await press("Use for a project…", "[role=menuitem]");
  await b.wait("#wf-use button[aria-label^='Project:']", 10000);
  ok((await b.evaluate("document.querySelector('#wf-use button[aria-label^=\"Project:\"]')?.getAttribute('aria-label')")) === "Project: Choose",
    "with several projects, Use for a project starts with Project: Choose");
  await b.click("#wf-use-go"); await b.wait("#wf-use-missing", 5000);
  ok((await text("#wf-use-missing")) === "Choose the project first." && (await has("#wf-use")) && (await get(`/api/projects/${other.id}/settings`)).workflow === null,
    "pressing Use it without a project shows #wf-use-missing, keeps the dialog open, and sets nothing");
  await b.click("#wf-use button[aria-label^='Project:']"); await w.choose(other.name);
  await b.gone("#wf-use-missing", 5000);
  await b.click("#wf-use-go"); await b.gone("#wf-use", 10000);
  ok((await get(`/api/projects/${other.id}/settings`)).workflow === "checked",
    "choosing the other project and pressing Use it sets checked");
  ok((await get("/api/record/verify?fresh=1")).ok === true, "and the record checks from its first entry");
} catch (e) { await w.done(e); }
await w.done();
