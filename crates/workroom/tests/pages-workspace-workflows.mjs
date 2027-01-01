// seconds: 20
// fits: crates/workroom/web-app/src/pages/Orgs.tsx crates/workroom/web-app/src/pages/Triggers.tsx crates/workroom/web-app/src/pages/triggerRules.ts crates/workroom/web-app/src/pages/Workflows.tsx crates/workroom/web-app/src/pages/workflows/List.tsx crates/workroom/web-app/src/lib/workflows.ts crates/workroom/src/engine/for_project.rs
// A press has a workflow that is for its Sales workspace. A person who moves a project into the press, makes a webhook or
// uses a workflow for a project is offered it only for a project of Sales, and reads what new tasks really get, and from where.
//   node pages-workspace-workflows.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { git, startWorkroom } from "./kitpage.mjs";

const w = await startWorkroom("pages-workspace-workflows");
const { b, ok, get, post, choose, pick, press, noDialog, fits } = w;
const text = (id, name, its = "") => `schema: 1\nid: ${id}\nname: ${name}\n${its ? `workspace: ${its}\n` : ""}start: todo\nsteps:\n  - id: todo\n    name: To do\n    category: backlog\n  - id: done\n    name: Done\n    category: done\n`;
const folder = `${w.base}/orgs/press`;
const put = (file, words) => { fs.mkdirSync(`${folder}/${file}`.replace(/\/[^/]*$/, ""), { recursive: true }); fs.writeFileSync(`${folder}/${file}`, words); };
const settings = (id) => get(`/api/projects/${id}/settings`);
// The words of a menu, opened as a person does; `choose` then picks from it, which closes it.
const menu = async (css) => { await b.click(css); await b.wait("[data-slot=popover-content]", 5000); await b.settle(); return b.text("[data-slot=popover-content]"); };

try {
  const repo = w.project.id, name = w.project.name;
  const dir = `${w.base}/shop`; fs.mkdirSync(dir); git(dir, "init", "-q", "-b", "main"); fs.writeFileSync(`${dir}/README.md`, "# x\n"); git(dir, "add", "-A"); git(dir, "commit", "-q", "-m", "first");
  await post("/api/orgs", { name: "Press" });
  put("workspaces/sales/workspace.md", "---\nschema_version: 1\nname: Sales\nworkflow: letter\n---\n");
  put("workflows/letter.yaml", text("letter", "Sales letter", "sales"));
  put("workflows/open.yaml", text("open", "Open letter"));
  const shop = (await post("/api/projects", { path: dir, org: "press", workspace: "sales" })).id;
  // The project names a workflow of its own organization, whose id the press has too, for Sales.
  await post("/api/orgs/default/workflows", { text: text("letter", "House letter") });
  await post(`/api/projects/${repo}/settings`, { key: "workflow", value: "letter" });

  // A webhook of the project makes items on a workflow that it could not use in the press: the move is refused at the project.
  const row = `[data-project="${repo}"]`, toasted = () => b.evaluate("document.querySelector('#toast:not([hidden]) #toast-text')?.textContent ?? ''");
  const refused = async (how) => {
    await b.wait(`${row} [data-change=webhook]`, 10000);
    const said = await b.text(`${row} .project-refused`);
    ok(/the webhook "inbox"/.test(said) && !/webhook/.test(await toasted()) && (await settings(repo)).org === "default", `refused ${how}, the reason is at the project alone, with the way to the webhook`, `${said} / ${await toasted()}`);
  };
  await post("/api/hooks", { id: "inbox", project_id: repo, workflow: "letter" });
  await w.open("orgs"); await b.reload(); await b.wait(`${row} .project-org button`, 20000);
  await pick(`${row} .project-org`, "Press"); await b.wait("#org-move button[aria-label^='Workflow for its new tasks']", 10000);
  await b.click("#org-move-go"); await b.gone("#org-move", 10000); await refused("with a workflow picked for it");
  await w.shot("refused-org.png");
  await post(`/api/projects/${repo}/settings`, { key: "workflow", unset: true });
  await b.click(`${row} .project-refused-close`); await b.gone(`${row} .project-refused`, 5000);
  await pick(`${row} .project-org`, "Press"); await refused("at once");
  await post("/api/hooks/inbox/remove"); await b.gone(`${row} .project-refused`, 10000);
  ok(true, "and it goes when the webhook is out of the way");
  await post(`/api/projects/${repo}/settings`, { key: "workflow", value: "letter" });

  // A project names the workflow that is the press's default too: that one is picked, and shown as picked.
  await post(`/api/projects/${repo}/settings`, { key: "workflow", value: "simple" });
  await b.reload(); await b.wait(`${row} .project-org button`, 20000); await pick(`${row} .project-org`, "Press");
  await b.wait("#org-move button[aria-label^='Workflow for its new tasks']", 10000); await b.settle();
  const shown = await b.evaluate("document.querySelector(\"#org-move button[aria-label^='Workflow for its new tasks']\").innerText"), form = await b.text("#org-move");
  const usual = (await get("/api/orgs/press/workflows")).workflows.find((x) => x.id === "simple").name;
  ok(shown.includes(usual) && !/Choose/.test(shown), "a workflow that the other organization has by the same id, as its default, is shown as picked", shown);
  ok(!/is not Press/.test(form) && /workflow of their own where it is now/.test(form), "and the form does not say that it is not there to give", form);
  await press("Cancel"); await noDialog();
  await post(`/api/projects/${repo}/settings`, { key: "workflow", value: "letter" });

  // Moved to the press.
  await w.open("orgs"); await b.reload(); await b.wait(`[data-project="${repo}"] .project-org button`, 20000);
  await pick(`[data-project="${repo}"] .project-org`, "Press");
  await b.wait("#org-move button[aria-label^='Workflow for its new tasks']", 10000);
  const first = await b.evaluate("document.querySelector(\"#org-move button[aria-label^='Workflow for its new tasks']\").innerText");
  const offered = await menu("#org-move button[aria-label^='Workflow for its new tasks']");
  ok(/None/.test(first) && /Open letter/.test(offered) && !/Sales letter/.test(offered), "a move offers what a project in no workspace may use, and picks none of another by itself", `${first} / ${offered}`);
  await choose("Open letter");
  // Its file is given to Sales while the form is open: what was picked can not be set any more.
  put("workflows/open.yaml", text("open", "Open letter", "sales"));
  await b.click("#org-move-go");
  await b.until("/Open letter.*only in projects of the workspace/s.test(document.querySelector('#toast-text')?.textContent ?? '')", "the refusal", 10000);
  const kept = await settings(repo);
  ok(kept.org === "default" && kept.workflow === "letter", "where that workflow can not be set the project has not moved and has kept its own", JSON.stringify([kept.org, kept.workflow]));
  await b.until("/None/.test(document.querySelector(\"#org-move button[aria-label^='Workflow for its new tasks']\")?.innerText ?? '')", "the form to read what may be used again", 10000);
  put("workflows/open.yaml", text("open", "Open letter"));
  await b.click("#org-move-go"); await b.gone("#org-move", 10000);
  const moved = await settings(repo);
  ok(moved.org === "press" && moved.workflow === null, "with none picked it moves, and names none", JSON.stringify([moved.org, moved.workflow]));

  // A webhook, in the press.
  await b.evaluate("localStorage.setItem('workroom.org', 'press')"); await b.reload(); await w.open("triggers");
  await b.click("#hook-add"); await b.wait("#hook-form", 10000);
  const PROJECT = "#hook-form button[aria-label^='Project:']", FLOW = "#hook-form button[aria-label^='Workflow:']";
  const forProject = async (which, usual) => {
    await b.click(PROJECT); await choose(which);
    await b.until(`!document.querySelector("${FLOW}")?.disabled`, "the workflow menu");
    const all = await menu(FLOW);
    ok(usual.test(all), `the webhook's form names what new tasks of ${which} get`, all);
    return all;
  };
  ok(/Sales letter[^]*Open letter|Open letter[^]*Sales letter/.test(await forProject("shop", /now: Sales letter \(from its workspace\)/)), "a project of Sales is offered its workflow and everybody's");
  await choose("Sales letter");
  const other = await forProject(name, /now: \S.* \(built in\)/);
  ok(/Open letter/.test(other) && !/Sales letter|cannot be used/.test(other) && /usual workflow/.test(await b.evaluate(`document.querySelector("${FLOW}").innerText`)),
    "another project is not, and what was picked for the first is let go", other);
  await choose("The project’s usual workflow"); await w.shot("webhook-form.png");
  await press("Cancel"); await noDialog();

  // A link to a webhook, from a page that kept the list of before: the form has what the webhook is now.
  await post("/api/hooks", { id: "inbox", project_id: shop, title: "/before" });
  await b.reload(); await b.wait("[data-hook=inbox]", 20000);
  await b.goto(`${w.url}#workflows`); await b.wait("#wf-list", 10000);
  await post("/api/hooks/inbox", { title: "/after" });
  await b.goto(`${w.url}#triggers?hook=inbox`); await b.wait("#hook-form", 10000);
  const titles = await b.evaluate("[...document.querySelectorAll('#hook-form input')].map((e) => e.value)");
  ok(titles.includes("/after") && !titles.includes("/before"), "a webhook opened by a link is as it is now, not as the page had it", JSON.stringify(titles));
  await press("Cancel"); await noDialog();

  // The projects' settings are read slowly, and then not at all: the form does not say that no project may use it.
  const HELD = "{ window.gate = 'hold'; const f = window.fetch; window.fetch = async (...a) => { if (/\\/api\\/projects\\/\\d+\\/settings/.test(String(a[0]?.url ?? a[0])) && window.gate !== 'open') { while (window.gate === 'hold') await new Promise((r) => setTimeout(r, 50)); if (window.gate === 'fail') return new Response('{\"error\":\"not now\"}', { status: 500 }); } return f(...a); }; }";
  const readable = await b.onLoad(HELD);
  await w.open("workflows"); await b.reload(); await b.wait("#wf-list [data-workflow=open]", 20000);
  await b.tap("#wf-list [data-workflow=open] [aria-label^='More for']"); await press("Use for a project…", "[role=menuitem]"); await b.wait("#wf-use", 10000); await b.settle();
  const slow = await b.evaluate("document.querySelector('#wf-use').outerHTML");
  ok(/Reading which projects may use it/.test(slow) && !/No project here/.test(slow), "while the projects' settings are read, the form says that it reads", await b.text("#wf-use"));
  await b.evaluate("window.gate = 'fail'");
  await b.until("/could not be read/.test(document.querySelector('#wf-use')?.innerText ?? '')", "the form to say that they could not be read", 20000);
  ok(!/No project here/.test(await b.text("#wf-use")), "and where they cannot be, it says that", await b.text("#wf-use"));
  await b.evaluate("window.gate = 'open'"); await press("Try again", "#wf-use button"); await b.wait("#wf-use button[aria-label^='Project:']", 10000);
  await press("Cancel"); await noDialog(); await readable();

  // A workflow used for a project.
  await w.open("workflows");
  const useFor = async (id) => {
    await b.wait(`#wf-list [data-workflow=${id}]`, 10000); await b.tap(`#wf-list [data-workflow=${id}] [aria-label^='More for']`);
    await press("Use for a project…", "[role=menuitem]"); await b.wait("#wf-use button[aria-label^='Project:']", 10000);
    return menu("#wf-use button[aria-label^='Project:']");
  };
  const everyone = await useFor("open");
  ok(new RegExp(`${name}\\s+now: \\S.* \\(built in\\)`).test(everyone) && /shop\s+now: Sales letter \(from its workspace\)/.test(everyone), "everybody's workflow is offered to both projects, each with what it gets now and from where", everyone);
  await choose("shop"); await b.click("#wf-use-go"); await b.gone("#wf-use", 10000);
  const its = await useFor("letter");
  ok(/shop\s+now: Open letter \(the project's own\)/.test(its) && !its.includes(name), "the one for Sales is offered to its project only, which says that it has its own now", its);
  await choose("shop"); await b.viewport(390, 844); await b.settle();
  ok(await fits(), "it fits a phone"); await w.shot("use-for-phone.png");
  ok(/Back to Sales’s workflow/.test(await b.text("#wf-use")), "and the way back is to the workflow of its workspace, by name", await b.text("#wf-use"));
} catch (e) { ok(false, "the checks ran to their end", e.stack ?? String(e)); }
await w.done();
