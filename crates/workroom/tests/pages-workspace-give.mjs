// seconds: 60
// fits: crates/workroom/web-app/src/components/app/who-can-use.tsx crates/workroom/web-app/src/views/newTaskGets.tsx crates/workroom/web-app/src/views/NewTask.tsx crates/workroom/web-app/src/lib/newTaskRuns.ts crates/workroom/web-app/src/pages/org-workspaces.tsx crates/workroom/web-app/src/pages/AgentPanel.tsx crates/workroom/web-app/src/pages/Agents.tsx crates/workroom/web-app/src/lib/agentDraft.ts crates/workroom/web-app/src/lib/agentRuns.ts crates/workroom/web-app/src/pages/Workflows.tsx crates/workroom/web-app/src/pages/workflows/List.tsx crates/workroom/web-app/src/pages/workflows/NewWorkflow.tsx crates/workroom/web-app/src/pages/workflows/Editor.tsx crates/workroom/src/engine/given.rs
// A person who runs Marketing and Research gives a copy editor and a campaign's workflow to Marketing, and says there that
// its new tasks get both. A task made there without a choice runs as that agent on that workflow; the next one is made with
// neither; a project of Research is offered neither, and a line says that there are some. What cannot be is refused where it
// was pressed, by name. Then all of it is undone on the page. Before that: an organization with no workspace, which shows
// only the workflow choice in New task once it has another workflow, and none of the rest. No text editor is used, except by
// somebody else who makes a word wrong.
// The forms at every width are in pages-workspace-give-widths.mjs.
//   node pages-workspace-give.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import http from "node:http";
import { git, startWorkroom, waitFor } from "./kitpage.mjs";

const server = http.createServer((req, res) => { res.writeHead(200, { "content-type": "application/json" }); res.end('{"data":[{"id":"qwen"}]}'); });
const w = await startWorkroom("pages-workspace-give");
const { b, ok, get, post, pick, press } = w;
const q = JSON.stringify;
const has = (css) => b.evaluate(`!!document.querySelector(${q(css)})`);
const value = (css) => b.evaluate(`document.querySelector(${q(css)})?.dataset.value ?? null`);
const text = (css) => b.evaluate(`document.querySelector(${q(css)})?.innerText.replace(/\\s+/g, ' ').trim() ?? ''`);
const stands = (css, v) => b.until(`document.querySelector(${q(css)})?.dataset.value === ${q(v)}`, `${css} to stand on ${v || "nothing"}`, 10000);
const menu = async (css) => { await b.click(`${css} button`); await b.wait("[data-slot=popover-content]", 5000); await b.settle(); const all = await text("[data-slot=popover-content]"); await b.key("Escape"); await b.gone("[data-slot=popover-content]", 5000); return all; };
const go = async (hash, css) => { await b.goto(`${w.url}#${hash}`); await b.reload(); await b.wait(css, 20000); await b.settle(); };
const org = async () => (await get("/api/orgs")).orgs[0];
const bench = async (id) => (await org()).workspaces.find((x) => x.id === id);
const agent = async (id) => (await get("/api/orgs/default/agents")).agents.find((a) => a.id === id);
const flow = async (id) => (await get("/api/orgs/default/workflows")).workflows.find((x) => x.id === id);
const steps = (named) => `start: write\nsteps:\n  - id: write\n    name: Draft the text\n    category: active\n${named ? `    agent: ${named}\n` : ""}    on:\n      enter: [start_agent]\n    outcomes: {done: end}\n  - id: end\n    name: End\n    category: done\n`;
const newFlow = (id, name, more = "", named = "") => post("/api/orgs/default/workflows", { text: `schema: 1\nid: ${id}\nname: ${name}\n${more}${steps(named)}` });
const project = async (name, workspace) => {
  const dir = `${w.base}/${name}`; fs.mkdirSync(dir); git(dir, "init", "-q", "-b", "main"); git(dir, "commit", "-q", "--allow-empty", "-m", "first");
  return (await post("/api/projects", { path: dir, name, start_tracking: false, ...(workspace ? { workspace } : {}) })).id;
};
const agentForm = async (id) => { await go(`agents/default/${id}`, "#ag-form"); };
const flowSettings = async (id) => { await go(`workflows/default/${id}`, "#wf-details"); if (!(await has("#wf-name"))) { await b.click("#wf-details"); await b.wait("#wf-name", 5000); } };
const orgForm = async (id) => { await go("orgs", `[data-workspace=${id}] .workspace-edit`); await b.click(`[data-workspace=${id}] .workspace-edit`); await b.wait("#workspace-form", 5000); await b.settle(); };
const newTask = async (name) => { await b.click("#task-new"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 5000); await b.settle(); await pick("#task-project", name); await b.settle(); };
// Writes the task and presses `button`; gives the task that came of it.
const make = async (title, button) => {
  await b.type("#task-title", title); await b.type("#task-prompt", "say hello"); await b.click(button);
  const row = await waitFor(async () => (await get("/api/state")).tasks.find((t) => t.title === title), `the task ${title}`, 20000);
  return (await get(`/api/tasks/${row.id}`)).task;
};

try {
  // ------------------------------------------------------------------------------------------------- no workspace at all
  // A second one that a task can run as: a model server of the person's own, as far as an account's check asks.
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  await post("/api/accounts", { id: "qwen-here", kind: "claude", label: "Qwen here", base_url: `http://127.0.0.1:${server.address().port}`, model: "qwen" });
  await post("/api/settings", { key: "agent.kinds", value: "qwen-here" }); await post("/api/consent", { hash: (await get("/api/consent")).hash });
  await post("/api/orgs/default/agents", { name: "Everybody's helper", kind: "claude", instructions: "Help." });
  await newFlow("campaign", "Campaign");
  await go("agents", "#ag-new"); await b.click("#ag-new"); await b.wait("#ag-form", 5000);
  ok(!(await has("#ag-who-can")) && !/who can use it/i.test(await text("#ag-form")), "with no workspace an agent's form asks nothing new");
  await flowSettings("campaign");
  ok(!(await has("#wf-who")) && !(await has("[data-for-workspace]")), "nor do a workflow's settings");
  await go("overview", "#task-new"); await b.click("#task-new"); await b.wait("#task-dialog:not([hidden]) #task-named", 10000); await stands("#task-workflow", "simple"); await b.settle();
  ok((await value("#task-workflow")) === "simple" && !(await has("#task-workflow-from")) && !(await has("#task-named-from")) && !(await has("#task-for-others")) && (await value("#task-named")) === "", "and New task shows only the workflow choice");
  await b.click("#task-cancel");

  // -------------------------------------------------------------------------------------- a copy editor, for Marketing
  for (const name of ["Marketing", "Research"]) await post("/api/orgs/default/workspaces", { name });
  const shop = await project("shop", "marketing"); await project("lab", "research");
  await go("agents?workspace=marketing", "#ag-new"); await b.click("#ag-new"); await b.wait("#ag-who-can", 10000);
  ok((await value("#ag-who-can")) === "marketing" && /starts as Marketing.s, because you are looking at Marketing/.test(await text("#ag-who-can-says")), "a new agent starts as the workspace's that is looked at, and says so", await text("#ag-who-can-says"));
  await b.type("#ag-name", "Copy editor"); await b.type("#ag-instructions", "Short words."); await b.click("#ag-save");
  await b.wait("[data-agent=copy-editor] [data-for-workspace=marketing]", 10000);
  ok((await text("[data-agent=copy-editor] [data-for-workspace]")) === "Marketing" && !(await has("[data-agent=everybody-s-helper] [data-for-workspace]")) && (await agent("copy-editor")).workspace === "marketing",
    "its card says Marketing, and that of everybody's says nothing", await text("[data-agent=copy-editor]"));
  ok(!/workspace:|marketing(?!’)/.test(await text("#ag-form")), "the form has no word of a file's in it", await text("#ag-form"));

  // ------------------------------------------------------------------------------------------ the campaign's workflow
  await flowSettings("campaign");
  ok(/Offered in every project/.test(await text("#wf-who-says")), "a workflow's settings say who can use it", await text("#wf-who-says"));
  await pick("#wf-who", "Marketing"); await b.click("#wf-save");
  await waitFor(async () => (await flow("campaign")).workspace === "marketing", "the workflow to be Marketing's", 10000);
  await go("workflows", "#wf-list [data-workflow=campaign]");
  ok((await text("[data-workflow=campaign] [data-for-workspace]")) === "Marketing", "given to Marketing there, its card says so");

  // ------------------------------------------------------------------------------ what Marketing's new tasks get
  await orgForm("marketing");
  ok((await value("#workspace-agent")) === "" && (await value("#workspace-workflow")) === "", "a workspace gives its new tasks nothing of its own at first");
  await pick("#workspace-agent", "Copy editor"); await pick("#workspace-workflow", "Campaign");
  await b.click("#workspace-form-save"); await b.gone("#workspace-form", 10000);
  const gives = await bench("marketing");
  ok(gives.agent === "copy-editor" && gives.workflow === "campaign", "both are chosen in the workspace's form, in one save", q(gives));
  await orgForm("research");
  const elsewhere = await menu("#workspace-agent");
  ok(!/Copy editor/.test(elsewhere) && /helper/.test(elsewhere) && /1 agent and 1 workflow of this organization are for other workspaces/.test(await text("#workspace-for-others")), "Research's form offers neither, and says that there are some", `${elsewhere} / ${await text("#workspace-for-others")}`);
  await press("Cancel"); await w.noDialog();

  // ------------------------------------------------------------------------- a task made there without choosing
  await go("overview", "#task-new"); await newTask("shop"); await stands("#task-named", "copy-editor"); await stands("#task-workflow", "campaign");
  ok(/Copy editor/.test(await text("#task-named")) && (await text("#task-named-from")) === "from Marketing" && (await text("#task-workflow-from")) === "from Marketing", "New task starts with what the task gets, by name, and says from where", await text("#task-form, #task-dialog"));
  const first = await make("Unasked", "#task-start");
  await waitFor(async () => (await get(`/api/tasks/${first.id}`)).turns.length > 0, "its turn", 20000);
  ok(first.named_agent === "copy-editor" && first.workflow === "campaign", "made without choosing, it runs as that agent on that workflow", q([first.named_agent, first.workflow]));

  // What the task would get cannot be read: nobody chose none, so it is not said for them. Nor is the program, or the model,
  // that the form keeps from an earlier task.
  const readable = await b.onLoad("{ window.unread = true; const f = window.fetch; window.fetch = (...a) => (window.unread && /\\/api\\/projects\\/\\d+\\/settings/.test(String(a[0]?.url ?? a[0])) ? Promise.resolve(new Response('{\"error\":\"not now\"}', { status: 500 })) : f(...a)); }");
  const ready = () => b.until("!document.querySelector('#task-create').disabled", "the form to be ready", 15000);
  await go("overview", "#task-new"); await newTask("lab"); await ready();
  await pick("#task-kind", "Qwen here"); await b.click("#task-cancel");
  await newTask("shop"); await ready(); await b.wait("#task-gets-unread", 10000);
  ok(/As ?Not known/.test(await text("#task-named")) && /could not be read/.test(await text("#task-gets-unread")), "where the page could not read what a task gets, the menu does not say none, but that it is not known", `${await text("#task-named")} / ${await text("#task-gets-unread")}`);
  ok((await value("#task-kind")) === "claude", "and the program of an earlier task is not chosen for this one", await value("#task-kind"));
  await w.shot("new-task-unread.png");
  const unread = await make("Not read", "#task-create");
  ok(unread.named_agent === "copy-editor", "the task still gets the workspace's agent", q([unread.named_agent, unread.agent_kind]));
  await b.gone("#task-dialog:not([hidden])", 10000);
  await newTask("shop"); await ready(); await b.wait("#task-gets-again", 10000);
  await b.evaluate("window.unread = false"); await b.click("#task-gets-again"); await stands("#task-named", "copy-editor");
  ok(!(await has("#task-gets-unread")) && (await text("#task-named-from")) === "from Marketing", "read with Try again, the form says what the task gets");
  await b.click("#task-cancel");
  await newTask("lab"); await stands("#task-kind", "qwen-here"); await pick("#task-kind", "Claude Code"); await b.click("#task-cancel");
  await readable(); await go("overview", "#task-new");

  // ------------------------------------------------------------------------------------------------- another with none
  await newTask("shop"); await stands("#task-named", "copy-editor");
  await pick("#task-named", "None"); await b.settle();
  ok((await value("#task-named")) === "" && !(await has("#task-named-from")), "none can be chosen, and then it is no longer from Marketing");
  await pick("#task-workflow", (await flow("simple")).name);
  ok(!(await has("#task-workflow-from")), "and so can another workflow");
  const second = await make("With none", "#task-create");
  ok(second.named_agent === "" && second.workflow === "simple", "the task has no named agent, and the workflow that was chosen", q([second.named_agent, second.workflow]));

  // --------------------------------------------------------------------------------------- in a project of Research
  await newTask("shop"); await stands("#task-named", "copy-editor"); await pick("#task-project", "lab"); await stands("#task-named", "");
  await b.wait("#task-for-others", 10000);
  const agents = await menu("#task-named"), flows = await menu("#task-workflow");
  ok(!/Copy editor/.test(agents) && !/Campaign/.test(flows) && /1 agent and 1 workflow of this organization are for other workspaces/.test(await text("#task-for-others")), "a project of Research finds neither, and a line says why", `${agents} / ${flows}`);
  const third = await make("In Research", "#task-create");
  ok(third.named_agent === "" && third.workflow === "simple", "and its task gets neither", q([third.named_agent, third.workflow]));
  // Several agents and back to one: nobody chose anything by that, so in shop the task gets what it would have got.
  const thereAndBack = async (between = async () => {}) => {
    await newTask("lab"); await stands("#task-named", ""); await b.click("#task-several"); await b.wait("#task-attempts", 5000);
    await between();
    await b.click("#task-one"); await b.wait("#task-named", 5000); await pick("#task-project", "shop"); await b.wait("#task-workflow-from", 10000); await b.settle();
  };
  await thereAndBack(); await stands("#task-named", "copy-editor");
  ok((await text("#task-named-from")) === "from Marketing", "a try with several agents taken back to one is no choice of none");
  await b.click("#task-cancel");
  await thereAndBack(() => pick("#try-1-named", "Everybody's helper"));
  ok((await value("#task-named")) === "everybody-s-helper", "one that was chosen among the several stays chosen", await value("#task-named"));
  await b.click("#task-cancel");

  // ------------------------------------------------------------------------------------------- what cannot be, by name
  await agentForm("copy-editor"); await pick("#ag-who-can", "Research"); await b.click("#ag-save");
  await b.wait("#ag-why", 10000);
  ok(/"Copy editor" cannot be for "Research"/.test(await text("#ag-why")) && /workspace "Marketing"/.test(await text("#ag-why")) && (await agent("copy-editor")).workspace === "marketing", "an agent that Marketing's new tasks get is not given to Research, and the form says what is in the way", await text("#ag-why"));
  await newFlow("proofs", "Proofs", "workspace: marketing\n", "copy-editor");
  await go("workflows", "#wf-list [data-workflow=proofs]"); await b.tap("#wf-list [data-workflow=proofs] [aria-label^='More for']"); await press("Copy", "[role=menuitem]");
  await b.wait("#wf-new-name", 10000); await b.type("#wf-new-name", "Proofs for all"); await b.wait("#wf-new-who", 10000);
  ok((await value("#wf-new-who")) === "marketing", "a copy starts as the workspace's of its original");
  await pick("#wf-new-who", "The whole organization"); await b.click("#wf-new-make"); await b.wait("#wf-new-instead", 10000);
  ok(/“Draft the text”/.test(await text("#wf-new-why")) && /only Marketing can use/.test(await text("#wf-new-why")) && !(await flow("proofs-for-all")), "a copy for everybody whose step names Marketing's agent is not made, and the step is named", await text("#wf-new-why"));
  await b.click("#wf-new-instead");
  const copy = await waitFor(async () => flow("proofs-for-all"), "the copy", 10000);
  ok(copy.workspace === "marketing" && copy.ok, "made for Marketing instead, with one press", q(copy));
  // Two workflows that make tasks on each other go together, with one press.
  const makes = (id, on) => post("/api/orgs/default/workflows", { text: `schema: 1\nid: ${id}\nname: The ${id}\nstart: split\nsteps:\n  - id: split\n    name: Split it\n    category: active\n    on:\n      enter:\n        - create_items: [{title: Next, workflow: ${on}}]\n    outcomes: {done: end}\n  - id: end\n    name: End\n    category: done\n` });
  await makes("ping", "pong"); await makes("pong", "ping");
  await flowSettings("ping"); await pick("#wf-who", "Marketing"); await b.click("#wf-save"); await b.wait("#wf-both", 10000);
  ok(/make tasks on each other/.test(await text("#wf-why")) && (await text("#wf-both")) === "Give both to Marketing" && !(await flow("ping")).workspace, "a workflow that makes tasks on another, as that does on it, is refused alone, with a way to give both", `${await text("#wf-why")} / ${await text("#wf-both")}`);
  await w.shot("give-both.png"); await b.click("#wf-both"); await b.gone("#wf-both", 10000);
  ok((await flow("ping")).workspace === "marketing" && (await flow("pong")).workspace === "marketing", "and one press gives both");
  for (const id of ["ping", "pong"]) await post(`/api/orgs/default/workflows/${id}/remove`);

  // ------------------------------------------------------------------- a word that somebody made wrong in a text editor
  const { file } = await agent("copy-editor"), was = fs.readFileSync(file, "utf8");
  fs.writeFileSync(file, was.replace("workspace: marketing", "workspace: research"));
  // On a workflow of the person's own a task goes to one agent, so for a try with several there is none here.
  await post("/api/orgs/default/workspaces/marketing", { workflow: "" });
  // The program picked for an earlier task is kept in the form, and is not what this one is started as.
  await go("overview", "#task-new"); await newTask("lab"); await pick("#task-kind", "Qwen here"); await b.click("#task-cancel");
  await newTask("shop"); await b.wait("#task-agent-problem", 10000);
  ok((await value("#task-kind")) === "claude", "where the workspace's agent cannot be used, no program is chosen in its place", await value("#task-kind"));
  await b.type("#task-title", "Kept"); await b.type("#task-prompt", "say hello"); await b.click("#task-create");
  await b.until("/Research/.test(document.querySelector('#toast-text')?.textContent ?? '')", "the refusal of the one task", 10000);
  ok(!(await get("/api/state")).tasks.some((t) => t.title === "Kept"), "and the task is refused with the reason", await text("#toast-text"));
  await b.click("#task-cancel"); await b.click("#toast-close");
  await newTask("lab"); await stands("#task-kind", "qwen-here"); await pick("#task-kind", "Claude Code"); await b.click("#task-cancel");
  await go("overview", "#task-new"); await newTask("shop"); await b.wait("#task-agent-problem", 10000);
  ok(/Research/.test(await text("#task-agent-problem")) && /Choose another, or none/.test(await text("#task-agent-problem")) && /Choose one/.test(await text("#task-named")), "New task says that the agent it would get cannot be used, and names no other in its place", await text("#task-agent-problem"));
  // Several agents, none of them named by the person: refused with the reason too, and back to one nothing is chosen.
  await b.type("#task-title", "Several"); await b.type("#task-prompt", "say hello"); await b.click("#task-several"); await b.wait("#task-attempts", 5000);
  await b.click("#task-create");
  await b.until("/Research/.test(document.querySelector('#toast-text')?.textContent ?? '')", "the refusal", 10000);
  ok(!(await get("/api/state")).tasks.some((t) => t.title === "Several"), "attempts that nobody chose an agent for are refused as one task is", await text("#toast-text"));
  await b.click("#task-one"); await b.wait("#task-named", 5000);
  ok(await has("#task-agent-problem"), "and back to one agent, the choice is still open");
  await pick("#task-named", "None");
  ok(!(await has("#task-agent-problem")) && (await value("#task-named")) === "", "none is chosen in so many words, and the reason goes");
  await b.click("#task-cancel");
  await orgForm("marketing"); await b.wait("#workspace-agent-wrong", 10000);
  ok(/Copy editor \(cannot be used\)/.test(await text("#workspace-agent")) && /Research/.test(await text("#workspace-agent-wrong")), "the workspace's form shows the word with why", await text("#workspace-agent-wrong"));
  await press("Cancel"); await w.noDialog();
  fs.writeFileSync(file, was); await post("/api/orgs/default/workspaces/marketing", { workflow: "campaign" });

  // ------------------------------------------------------------------------------------------------- all of it undone
  await post("/api/orgs/default/workflows/proofs/remove"); await post("/api/orgs/default/workflows/proofs-for-all/remove");
  await orgForm("marketing"); await pick("#workspace-agent", "None of its own"); await pick("#workspace-workflow", "None of its own");
  await b.click("#workspace-form-save"); await b.gone("#workspace-form", 10000);
  await agentForm("copy-editor"); await pick("#ag-who-can", "The whole organization"); await b.click("#ag-save");
  await waitFor(async () => !(await agent("copy-editor")).workspace, "the agent to be everybody's", 10000);
  await flowSettings("campaign"); await pick("#wf-who", "The whole organization"); await b.click("#wf-save");
  await waitFor(async () => !(await flow("campaign")).workspace, "the workflow to be everybody's", 10000);
  const after = await bench("marketing");
  ok(!after.agent && !after.workflow, "the workspace gives nothing of its own again", q(after));
  await go("overview", "#task-new"); await newTask("lab");
  ok(/Copy editor/.test(await menu("#task-named")) && /Campaign/.test(await menu("#task-workflow")) && !(await has("#task-for-others")) && (await value("#task-named")) === "", "undone, Research's projects are offered both, and nothing is for others");
  await b.click("#task-cancel");
  ok(!!shop && (await get("/api/record/verify?fresh=1")).ok === true, "and the record checks from its first entry");
} catch (e) { await w.done(e); }
await w.done();
