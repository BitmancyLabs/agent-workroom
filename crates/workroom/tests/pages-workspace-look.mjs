// seconds: 35
// fits: crates/workroom/web-app/src/components/app/change-there.tsx crates/workroom/web-app/src/components/app/who-can-use.tsx crates/workroom/web-app/src/views/newTaskGets.tsx crates/workroom/web-app/src/pages/Triggers.tsx crates/workroom/web-app/src/pages/Orgs.tsx crates/workroom/src/engine/for_project.rs
// A person looks at Marketing alone on Agents and on Workflows: its own first, then everybody's, and how many are left out,
// with one press to all. A project's settings say what its new tasks get and from where. A schedule that would make nothing
// says what to change, and leads there. A move that is refused leads to what stands in its way: the project's workflow, a
// webhook, its coordinator. Before that: an organization with no workspace, which has none of it.
//   node pages-workspace-look.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { git, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-workspace-look");
const { b, ok, get, post, pick, press } = w;
const q = JSON.stringify;
const has = (css) => b.evaluate(`!!document.querySelector(${q(css)})`);
const text = (css) => b.evaluate(`document.querySelector(${q(css)})?.innerText.replace(/\\s+/g, ' ').trim() ?? ''`);
const value = (css) => b.evaluate(`document.querySelector(${q(css)})?.dataset.value ?? null`);
const hash = () => b.evaluate("location.hash");
const go = async (to, css) => { await b.goto(`${w.url}#${to}`); await b.reload(); await b.wait(css, 20000); await b.settle(); };
const agents = () => b.evaluate("[...document.querySelectorAll('#named-agents [data-agent]')].map((e) => e.dataset.agent)");
const flows = () => b.evaluate("[...document.querySelectorAll('#wf-list [data-workflow]')].map((e) => e.dataset.workflow)");
const settings = (id) => get(`/api/projects/${id}/settings`);
const org = "/api/orgs/default";
const flow = (id, name, more = "", after = "") => post(`${org}/workflows`, { text: `schema: 1\nid: ${id}\nname: ${name}\n${more}start: todo\nsteps:\n  - id: todo\n    name: To do\n    category: backlog\n  - id: end\n    name: End\n    category: done\n${after}` });
const project = async (name, workspace) => {
  const dir = `${w.base}/${name}`; fs.mkdirSync(dir); git(dir, "init", "-q", "-b", "main"); git(dir, "commit", "-q", "--allow-empty", "-m", "first");
  return (await post("/api/projects", { path: dir, name, start_tracking: false, workspace })).id;
};
const openSettings = async (id) => { await go(`project/${id}`, "#pp-settings"); await b.click("#pp-settings"); await b.wait("#project-settings:not([hidden]) #ps-new-tasks", 10000); await b.settle(); };

try {
  // ------------------------------------------------------------------------------------------------- no workspace at all
  await post(`${org}/agents`, { name: "Helper", kind: "claude", instructions: "Help." });
  await go("agents", "[data-agent=helper]");
  ok(!(await has("#view-agents .workspace-choice")) && !(await has("#ag-left-out")), "with no workspace the Agents page has no choice of one");
  await go("workflows", "#wf-list");
  ok(!(await has("#view-workflows .workspace-choice")) && !(await has("#wf-left-out")), "nor has Workflows");
  await openSettings(w.project.id);
  ok(!(await has("#ps-gets")), "and a project's settings are as they were");

  // ------------------------------------------------------------------------------------------- Marketing and Research
  for (const name of ["Marketing", "Research"]) await post(`${org}/workspaces`, { name });
  await post(`${org}/agents`, { name: "Analyst", kind: "claude", instructions: "Count.", workspace: "research" });
  await post(`${org}/agents`, { name: "Tidy copy editor", kind: "claude", instructions: "Short words.", workspace: "marketing" });
  await flow("a-study", "Study", "workspace: research\n");
  await flow("open", "Open letter");
  await flow("spring", "Spring campaign", "workspace: marketing\n", "schedules:\n  - id: tick\n    cron: \"0 0 1 1 *\"\n    title: Each time\n    project: letters\n");
  await post(`${org}/workspaces/marketing`, { agent: "tidy-copy-editor", workflow: "spring" });
  const shop = await project("shop", "marketing"), lab = await project("lab", "research");

  await go("agents", "#view-agents .workspace-choice");
  ok((await agents()).length === 3 && !(await has("#ag-left-out")), "Agents begins with all of the organization's", q(await agents()));
  await pick("#view-agents .workspace-choice", "Marketing"); await b.wait("#ag-left-out", 5000);
  ok(q(await agents()) === q(["tidy-copy-editor", "helper"]), "with Marketing chosen its own comes first, then everybody's", q(await agents()));
  ok(/^1 agent for another workspace is not shown\. ?Show all/.test(await text("#ag-left-out")), "and a line says how many are left out", await text("#ag-left-out"));
  await b.click("[data-agent=helper] .ag-open"); await b.wait("#ag-panel", 5000);
  await b.reload(); await b.wait("#ag-panel", 20000); await b.settle();
  ok((await agents()).length === 2, "with an agent open, and after a reload, the page still looks at Marketing", await hash());
  await w.shot("agents-of-marketing.png");
  await b.click("[data-view=workflows]"); await b.wait("#wf-left-out", 10000);
  const its = await flows();
  ok(its[0] === "spring" && its.includes("open") && its.includes("simple") && !its.includes("a-study"), "the choice goes along to Workflows, which lists them the same way", q(its));
  ok(/New tasks get this/.test(await text("[data-workflow=spring]")) && !/New tasks get this/.test(await text("[data-workflow=simple]")), "and marks the one that Marketing's new tasks get", await text("[data-workflow=spring]"));
  await b.click("[data-workflow=open] button"); await b.wait("#wf-details", 10000);
  ok(/workspace=marketing/.test(await hash()), "an open workflow keeps it for the way back", await hash());
  await go("workflows?workspace=marketing", "#wf-left-out"); await b.click("#wf-left-out"); await b.gone("#wf-left-out", 5000);
  ok((await flows()).includes("a-study") && !/workspace=/.test(await hash()), "one press shows all", q(await flows()));

  // ------------------------------------------------------------------------------------------- what new tasks get
  await openSettings(shop); await b.wait("#ps-gets", 5000);
  ok(/agent Tidy copy editor, from Marketing/.test(await text("#ps-gets-agent")) && /workflow Spring campaign, from Marketing/.test(await text("#ps-gets-workflow")), "a project's settings say what new tasks get, and that it is from Marketing", await text("#ps-gets"));
  ok(/What you choose for this project comes first/.test(await text("#ps-gets")) && !/workspace:|tidy-copy/.test(await text("#ps-gets")), "and that the project's own choice comes first, with no id in it", await text("#ps-gets"));
  await w.shot("project-settings.png");
  await post(`/api/projects/${shop}/settings`, { key: "workflow", value: "spring" });
  await post(`/api/projects/${shop}/new-tasks`, { kind: "claude", model: "", effort: "" });
  await openSettings(shop);
  ok(/no named agent/.test(await text("#ps-gets-agent")) && /this project.s own choice/.test(await text("#ps-gets-workflow")), "where the project says it itself, that is what they say", await text("#ps-gets"));
  await post(`/api/projects/${shop}/new-tasks`, { kind: "", model: "", effort: "" });
  await go(`project/${shop}`, "#pp-new-tasks-given");
  ok(/Tidy copy editor, from Marketing/.test(await text("#pp-new-tasks")), "the project's page names the agent too", await text("#pp-new-tasks"));

  // ----------------------------------------------------------------------------------- a schedule that makes nothing
  await post(`/api/projects/${lab}/settings`, { key: "intake", value: "letters" });
  await go("triggers", "[data-schedule] [data-mend=project]");
  ok(/offered only in projects of the workspace "Marketing"/.test(await text("[data-schedule] [role=note]")) && /Put lab in that workspace/.test(await text("[data-mend=project]")), "a schedule says why it would make nothing, and what to change", await text("[data-schedule]"));
  await w.shot("schedule.png");
  await b.click("[data-change=project]"); await b.wait("#project-settings:not([hidden]) #ps-workspace-pick", 10000); await b.settle();
  await pick("#ps-workspace", "Marketing");
  await waitFor(async () => (await settings(lab)).workspace === "marketing", "the project to be in Marketing", 10000);
  await go("triggers", "[data-schedule]"); await b.gone("[data-mend]", 10000);
  ok(!(await has("[data-schedule] [role=note]")), "led there and put in Marketing, its schedule has nothing wrong");
  // Somebody gives Marketing's agent to Research in a text editor: what new tasks there get cannot be used.
  const file = (await get(`${org}/agents`)).agents.find((a) => a.id === "tidy-copy-editor").file, was = fs.readFileSync(file, "utf8");
  fs.writeFileSync(file, was.replace("workspace: marketing", "workspace: research"));
  await post("/api/hooks", { id: "inbox", project_id: shop, workflow: "spring" });
  await go("triggers", "[data-schedule] [data-mend=workspace]");
  ok(/Tidy copy editor/.test(await text("[data-schedule] [role=note]")) && (await get("/api/schedules")).schedules[0].fires === false, "a schedule whose agent the workspace does not have says so too", await text("[data-schedule] [role=note]"));
  ok(await has("[data-hook=inbox] [data-mend=workspace]"), "and so does a webhook", await text("[data-hook=inbox]"));
  await b.click("[data-schedule] [data-change=workspace]"); await b.wait("#workspace-form #workspace-agent-wrong", 10000);
  ok(/Edit Marketing/.test(await text("#workspace-form")), "which leads to Marketing's form");
  await press("Cancel"); await w.noDialog();
  await go(`project/${shop}`, "#pp-new-tasks-problem");
  ok(/Tidy copy editor/.test(await text("#pp-new-tasks")) && /is refused/.test(await text("#pp-new-tasks")) && !/default agent/.test(await text("#pp-new-tasks")), "and the project's page says that new tasks are refused", await text("#pp-new-tasks"));
  fs.writeFileSync(file, was);
  // The workspace's own file is made wrong: it has no form, so none is offered.
  const folder = file.replace(/\/agents\/[^/]*$/, ""), bench = `${folder}/workspaces/marketing/workspace.md`, right = fs.readFileSync(bench, "utf8");
  fs.writeFileSync(bench, right.replace("name: Marketing", "name: Marketing\nrules.odd: ask"));
  await post("/api/hooks", { id: "door", project_id: shop, workflow: "open" });
  await go("triggers", "[data-hook=door] [role=note]");
  ok(/Put that workspace right, or choose for the project itself/.test(await text("[data-hook=door] [role=note]")) && !(await has("[data-hook=door] [data-mend]")), "a webhook in a workspace that cannot be used says what to do, with no button to a form that is not there", await text("[data-hook=door]"));
  await openSettings(shop); await b.wait("#ps-gets", 5000);
  ok(!(await has("#ps-gets [data-change=workspace]")), "nor is there one in the project's settings");
  fs.writeFileSync(bench, right);
  // The workflow a project names is deleted outside the page.
  await post(`/api/projects/${lab}/settings`, { key: "workflow", value: "open" });
  const gone = `${folder}/workflows/open.yaml`, letter = fs.readFileSync(gone, "utf8"); fs.unlinkSync(gone);
  await openSettings(lab); await b.click("#ps-gets [data-change=workflow]");
  await b.until("/is not there any more/.test(document.querySelector('#toast-text')?.textContent ?? '')", "the page to say that it is gone", 10000);
  ok(/Use for a project/.test(await text("#toast-text")) && !(await has("#wf-use")), "a project's workflow that is gone is said to be, with how to pick another", await text("#toast-text"));
  fs.writeFileSync(gone, letter);

  // ------------------------------------------------------------------------------------------- a move that is refused
  const row = `[data-project="${shop}"]`;
  const moveOnOrgs = async () => { await go("orgs", `${row} .project-workspace button`); await pick(`${row} .project-workspace`, "Research"); };
  await moveOnOrgs(); await b.wait(`${row} [data-change=workflow]`, 10000);
  ok(/names the workflow/.test(await text(`${row} .project-refused`)) && !/workroom config/.test(await text(`${row} .project-refused`)), "a refused move says at the project what is in its way, with no command in it", await text(`${row} .project-refused`));
  await w.shot("refused-move.png");
  await b.click(`${row} [data-change=workflow]`); await b.wait("#wf-use button[aria-label^='Project:']", 10000);
  await b.until("/shop/.test(document.querySelector('#wf-use')?.innerText ?? '')", "the form to stand on the project", 10000);
  ok(/Spring campaign/.test(await text("#wf-use")), "it leads to the project's workflow, on the page where that is chosen", await text("#wf-use"));
  await press("Back to the default"); await b.gone("#wf-use", 10000);
  ok((await settings(shop)).workflow === null, "where it is taken back");

  // The webhook next, this time from the project's settings.
  const moveInSettings = async () => { await openSettings(shop); await pick("#ps-workspace", "Research"); };
  await moveInSettings(); await b.wait("#ps-workspace [data-change=webhook]", 10000);
  await b.click("#ps-workspace [data-change=webhook]"); await b.wait("#hook-form", 10000);
  ok(/Edit inbox/.test(await text("#hook-form")) && !(await has("#project-settings:not([hidden])")), "a webhook in the way is opened", await text("#hook-form"));
  await b.wait("#hook-form button[aria-label^='Workflow:']:not([disabled])", 10000);
  await b.click("#hook-form button[aria-label^='Workflow:']"); await w.choose("Open letter"); await press("Save"); await b.gone("#hook-form", 10000);

  // And its coordinator.
  await post(`/api/projects/${shop}/coordinator`, { on: true, agent: "tidy-copy-editor", may: "propose" });
  await moveInSettings(); await b.wait("#ps-workspace [data-change=coordinator]", 10000);
  await b.click("#ps-workspace [data-change=coordinator]"); await b.settle();
  await b.until("(() => { const r = document.querySelector('#ps-coordinator').getBoundingClientRect(); return r.top >= 0 && r.top < innerHeight; })()", "the coordinator's part to be in view", 10000);
  await pick("#ps-coordinator [data-key='coordinator.agent']", "Helper"); await b.click("#ps-lead-save");
  await waitFor(async () => (await get("/api/state")).projects.find((p) => p.id === shop).lead_agent === "helper", "the coordinator to run as another", 20000);
  await moveOnOrgs();
  await waitFor(async () => (await settings(shop)).workspace === "research", "the project to be in Research", 10000);
  ok(!(await has(`${row} .project-refused`)) && (await value(`${row} .project-workspace [data-value]`)) !== "marketing", "with each put right on the page, the project moves");
  ok((await get("/api/record/verify?fresh=1")).ok === true, "and the record checks from its first entry");
} catch (e) { await w.done(e); }
await w.done();
