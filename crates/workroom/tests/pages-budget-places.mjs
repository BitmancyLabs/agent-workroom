// seconds: 30
// fits: crates/workroom/web-app/src/pages/Usage.tsx crates/workroom/web-app/src/pages/budgetRules.ts crates/workroom/web-app/src/lib/budgets.ts crates/workroom/web-app/src/components/app/budgets-of.tsx crates/workroom/web-app/src/views/settings/ProjectBudgets.tsx crates/workroom/web-app/src/pages/org-workspaces.tsx crates/workroom/src/budgets/places.rs crates/workroom/src/engine/budgets.rs
// A person who runs a tea company gives Marketing a limit and one project another: from a workspace's row on the
// Organizations page and from the project's settings, each by its name. They see what is used where they look for it,
// change a limit, are stopped in words that name the thing, and find neither in another organization.
//   node pages-budget-places.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { git, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-budget-places");
const { b, ok, get, post, fits, pick } = w;
const q = JSON.stringify;
const repo = (dir, name) => { const at = `${w.base}/${dir}`; fs.mkdirSync(at, { recursive: true }); git(at, "init", "-q", "-b", "main"); fs.writeFileSync(`${at}/README.md`, "# x\n"); git(at, "add", "-A"); git(at, "commit", "-q", "-m", "first"); return { path: at, name }; };
const has = (css) => b.evaluate(`!!document.querySelector(${q(css)})`);
const text = (css) => b.evaluate(`document.querySelector(${q(css)})?.innerText.replace(/\\s+/g, ' ').trim() ?? ''`);
const reads = (css, words) => b.until(`(document.querySelector(${q(css)})?.innerText ?? '').replace(/\\s+/g, ' ').includes(${q(words)})`, `${css} to say ${words}`, 15000);
const budget = async (id) => (await get("/api/budgets")).budgets.find((x) => x.id === id);
const chosen = (name) => b.evaluate(`document.querySelector('#budget-form [aria-label^="${name}:"]')?.getAttribute('aria-label') ?? ''`);
const segment = (name, value) => b.click(`#budget-form [data-name=${name}][data-value=${value}]`);
const row = (id) => `#budget-list li[data-budget=${id}]`;
const listed = () => b.evaluate("[...document.querySelectorAll('#budget-list li[data-budget]')].map((e) => e.dataset.budget).join()");
const fill = async (limit) => { await segment("measure", "turns"); await b.type("#budget-form [name=limit]", limit); };
const more_ = async () => { await b.click("#budget-more"); await b.wait("#budget-form [name=id]", 5000); await b.settle(); };
const menu = (id) => `${row(id)} button[aria-label^="More for "]`;
const goes = async (where, css) => { await b.evaluate(`location.hash = ${q(where)}`); await b.wait(css, 20000); await b.settle(); };
const save = async () => { await b.click("#budget-form-save"); await b.gone("#budget-form", 10000); };
// No word of a settings file on the page: what is drawn, not what an address or a list's row says of itself.
const plain = async (where) => { const seen = await b.evaluate("document.querySelector('#app').innerText"); ok(!/(workspace|project|org):[a-z/]/.test(seen), `${where} says no word of the settings file`, /.{0,40}(workspace|project|org):[a-z/].{0,40}/.exec(seen)?.[0]); };

try {
  const add = async (p) => (await post("/api/projects", { path: p.path, name: p.name })).id;
  const letters = await add(repo("newsletter")), one = await add(repo("a/shop")), two = await add(repo("b/shop"));
  await post("/api/orgs/default/workspaces", { name: "Marketing" }); await post("/api/orgs/default/workspaces", { name: "Research" });
  const put = (project, value) => post(`/api/projects/${project}/settings`, { key: "workspace", value });
  await put(letters, "marketing"); await put(one, "research");
  await post("/api/orgs", { name: "The press" });
  const start = async (project, title) => { const id = (await post("/api/tasks", { project_id: project, title, prompt: "say done" })).id; await post(`/api/tasks/${id}/start`); await waitFor(async () => (await get(`/api/tasks/${id}`)).task.state === "idle", `${title} to end`); return id; };
  const task = await start(letters, "Write the letter");
  await b.viewport(1280, 900, false);

  // For a workspace, from its row on the Organizations page.
  await w.open("orgs"); const line = "[data-org=default] [data-workspace=marketing]";
  await reads(line, "No budget for Marketing yet.");
  await b.click(`${line} .budget-set`); await b.wait("#budget-form", 10000); await b.settle();
  ok(await chosen("Workspace") === "Workspace: Marketing" && await b.evaluate("location.hash") === "#usage", "from its row the form opens with the workspace chosen, by name", await chosen("Workspace"));
  const asks = await text("#budget-form");
  ok(/What it counts.*Limit/.test(asks) && !/\bId\b|[Ll]ower-case/.test(asks), "the form asks what is counted, then how much, and for no id", asks);
  await fill("2"); await w.shot("form-1280.png"); await save();
  await reads(row("marketing-month"), "Workspace Marketing");
  ok(!(await text(row("marketing-month"))).includes("marketing-month"), "the list does not show the id Workroom made", await text(row("marketing-month")));
  const label = await b.evaluate(`document.querySelector(${q(menu("marketing-month"))}).getAttribute('aria-label')`);
  ok(label === "More for the budget for the workspace Marketing, 2 turns a month", "its menu calls it by what it counts and how much", label);
  ok((await budget("marketing-month")).scope === "workspace:default/marketing", "it is added for the workspace");

  // For one project, from its settings.
  await goes(`project/${letters}`, "#pp-settings"); await b.click("#pp-settings"); await b.wait("#ps-budgets .budget-set", 10000);
  await reads("#ps-budgets", "Workspace Marketing: 1 of 2 turns a month used");
  await b.click("#ps-budgets .budget-set"); await b.wait("#budget-form", 10000); await b.settle();
  ok(await chosen("Project") === "Project: newsletter", "from its settings the form opens with the project chosen", await chosen("Project"));
  await fill("20"); await more_(); await b.type("#budget-form [name=id]", "letter-month"); await save();
  await reads(row("letter-month"), "Project newsletter");
  ok(!(await text(row("letter-month"))).includes(w.base), "its row has no folder", await text(row("letter-month")));

  // Two of one name are told apart by their folders, in the form and in the list.
  await b.click("#budget-add"); await b.wait("#budget-form", 5000); await b.settle(); await segment("scope", "project");
  await b.click('#budget-form [aria-label^="Project:"]'); await b.wait("[data-slot=command-item]", 5000);
  const items = await b.evaluate("[...document.querySelectorAll('[data-slot=popover-content] [data-slot=command-item]')].map((e) => e.innerText.trim())");
  ok(items.filter((x) => x.startsWith("shop") && /\/(a|b)\/shop$/.test(x)).length === 2 && items.includes("newsletter"), "the form shows a folder only beside a name that two projects share", q(items));
  await b.evaluate("[...document.querySelectorAll('[data-slot=popover-content] [data-slot=command-item]')].find((e) => e.innerText.includes('/a/shop')).click()");
  await fill("9"); await save();
  await reads(row("shop-month"), "/a/shop");

  // The organization's own limit in the same measure and period is said beside both.
  await post("/api/budgets", { id: "all-month", scope: "org:default", measure: "turns", limit: 50, period: "month" });
  await w.open("usage"); await b.reload();
  for (const id of ["marketing-month", "letter-month"]) await reads(row(id), "Default’s budget of 50 turns a month counts these turns too: whichever is used up first stops the work.");
  ok(!(await has(`${row("all-month")} [data-above]`)), "and not beside the organization's own");
  // Its month in a time zone where a month begins at another moment is not theirs.
  await post("/api/budgets/all-month", { tz: "Pacific/Kiritimati" }); await b.reload(); await reads(row("all-month"), "Pacific/Kiritimati");
  ok(!(await has("#budget-list [data-above]")), "nor where its month is another time zone's");
  await post("/api/budgets/all-month", { tz: "" }); await b.reload(); await b.wait(row("all-month"), 20000);
  await plain("Usage");

  // One workspace on show: what holds its work, its own first, and how many are left out.
  await pick("#view-usage .workspace-choice", "Marketing"); await reads("#budgets-left-out", "1 other is left out.");
  ok(await listed() === "marketing-month,letter-month,all-month", "with Marketing on show its budget is first, then its project's, then the organization's", await listed());
  await b.click("#budget-add"); await b.wait("#budget-form", 5000); await b.settle();
  ok(await chosen("Workspace") === "Workspace: Marketing", "and a new one starts with Marketing", await chosen("Workspace"));
  await b.key("Escape"); await b.gone("#budget-form", 5000);
  await pick("#view-usage .workspace-choice", "All workspaces"); await b.until("!document.querySelector('#budgets-left-out')", "all of them", 5000);

  // The breakdown by both.
  await b.click("#usage-breakdown button"); await w.choose("By workspace"); await reads("#usage-breakdown", "Marketing");
  await b.click("#usage-breakdown button"); await w.choose("By project"); await reads("#usage-breakdown", "newsletter");

  // At every width.
  for (const dark of [false, true]) {
    await b.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: dark ? "dark" : "light" }] });
    await b.evaluate(`document.documentElement.classList.toggle('dark', ${dark})`);
    for (const [width, height, phone] of [[1720, 1100, false], [1280, 900, false], [820, 1100, false], [390, 844, true]]) {
      await b.viewport(width, height, phone);
      for (const [view, css] of [["usage", row("marketing-month")], ["orgs", line]]) {
        await b.evaluate(`location.hash = ${q(view)}`); await b.wait(`${css}`, 20000); await b.settle();
        await b.evaluate(`document.documentElement.classList.toggle('dark', ${dark})`);
        await b.evaluate(`document.querySelector(${q(css)}).scrollIntoView({ block: 'center' })`); await b.settle();
        ok(await fits(), `at ${width} wide${dark ? ", dark" : ""}, ${view} is no wider than the window`);
        await w.shot(`${view}-${width}${dark ? "-dark" : ""}.png`);
      }
      await b.evaluate("location.hash = 'usage'"); await b.wait("#budget-add", 10000); await b.click("#budget-add"); await b.wait("#budget-form", 5000); await b.settle(); await segment("scope", "workspace"); await b.settle();
      ok(await fits(), `at ${width} wide${dark ? ", dark" : ""}, nor is the form`); await w.shot(`form-${width}${dark ? "-dark" : ""}.png`);
      await more_(); await b.evaluate("document.querySelector('#budget-form [name=id]').scrollIntoView({ block: 'center' })"); await b.settle();
      ok(await fits(), `at ${width} wide${dark ? ", dark" : ""}, nor with More open`); await w.shot(`form-more-${width}${dark ? "-dark" : ""}.png`);
      await b.key("Escape"); await b.gone("#budget-form", 5000);
    }
  }
  await b.evaluate("document.documentElement.classList.remove('dark')"); await b.viewport(1280, 900, false);

  // What is used stays true where it is shown: in settings opened again after a turn, and on a page that is open as one
  // ends. Nothing here loads the page anew or changes a budget on it.
  const more = async () => { const had = (await get(`/api/tasks/${task}`)).turns.length; await post(`/api/tasks/${task}/prompt`, { text: "say more" }); await waitFor(async () => { const v = await get(`/api/tasks/${task}`); return v.turns.length > had && v.task.state === "idle"; }, "one more turn to end"); };
  await goes(`project/${letters}`, "#pp-settings"); await b.click("#pp-settings"); await reads("#ps-budgets", "Workspace Marketing: 1 of 2 turns a month used");
  await b.click("#ps-close"); await b.until("document.querySelector('#project-settings').hidden", "the settings to close", 5000);
  await more(); await b.click("#pp-settings"); await reads("#ps-budgets", "Workspace Marketing: 2 of 2 turns a month used");
  ok(/Stopped/.test(await text("#ps-budgets")), "a project's settings opened again say what a turn used meanwhile", await text("#ps-budgets"));
  await b.click("#ps-close"); await goes("orgs", line); await reads(line, "Workspace Marketing: 2 of 2 turns a month used");
  await post("/api/budgets/marketing-month/allow", { turns: 1 }); await more(); await reads(line, "Workspace Marketing: 3 of 2 turns a month used");
  ok(true, "the Organizations page says it as the turn ends");

  // Changed on the page; then stopped, in words that name the workspace.
  await w.open("usage"); await b.click(menu("marketing-month")); await b.click("#budget-edit-marketing-month", 5000); await b.wait("#budget-form", 5000); await b.settle();
  await more_(); await w.shot("edit-1280.png");
  const id = await b.evaluate("(() => { const e = document.querySelector('#budget-form [name=id]'); return `${e.value} ${e.readOnly}`; })()");
  ok(id === "marketing-month true", "Edit shows its id under More, and does not let it be changed", id);
  ok(await chosen("Workspace") === "Workspace: Marketing", "Edit shows what it counts", await chosen("Workspace"));
  await b.type("#budget-form [name=limit]", "1"); await save();
  await waitFor(async () => (await budget("marketing-month")).limit === 1, "the new limit"); await reads(row("marketing-month"), "Stopped");
  await goes(`task-${task}`, `#t-key[data-id="${task}"]`);
  await b.write("#composer [contenteditable]", "say more"); await b.click("#followup-send");
  await reads("#toast", "the budget for the workspace Marketing (1 turn this month) is used up");
  const refused = await text("#toast");
  ok(!/workspace:|\/newsletter|marketing-month/.test(refused) && /raise its limit under Usage and budgets/.test(refused), "a stop names the workspace, not its id or a folder, and where its limit is raised", refused);
  await w.open("orgs"); await reads(line, "Workspace Marketing: 3 of 1 turn a month used"); ok(/Stopped/.test(await text(line)), "and its row says that it stopped", await text(line));

  // One of an account and one of a workflow have the names a person gave those, and two accounts of one name their ids beside it.
  await post("/api/accounts", { id: "work", kind: "claude", label: "Work plan" }); await post("/api/accounts", { id: "work-2", kind: "claude", label: "Work plan", login_dir: "~/logins/work-2" });
  await post("/api/orgs/default/workflows", { text: "schema: 1\nid: post\nname: Sort the post\nstart: todo\n\nsteps:\n  - id: todo\n    name: To do\n    category: backlog\n  - id: finished\n    name: Finished\n    category: done\n" });
  for (const [id, scope] of [["work-week", "account:work"], ["post-week", "workflow:default/post"]]) await post("/api/budgets", { id, scope, measure: "turns", limit: 40, period: "week" });
  await w.open("usage"); await b.reload(); await reads(row("work-week"), "Account Work plan"); await reads(row("post-week"), "Workflow Sort the post");
  const names = await text(row("work-week")) + await text(row("post-week"));
  ok(!/work-week|post-week|default\/post/.test(names), "neither row says an id", names);
  await post("/api/budgets", { id: "work-2-week", scope: "account:work-2", measure: "turns", limit: 40, period: "week" });
  await b.reload(); await reads(row("work-2-week"), "Account Work plan work-2");
  for (const id of ["work-week", "work-2-week", "post-week"]) await post(`/api/budgets/${id}/remove`, {});
  await w.open("orgs");

  // Taken away: the page says first what becomes of its budget.
  await post(`/api/projects/${one}/settings`, { key: "workspace", value: "" });
  await post("/api/budgets", { id: "research-week", scope: "workspace:default/research", measure: "turns", limit: 7, period: "week" });
  await b.reload(); await reads("[data-workspace=research]", "of 7 turns a week");
  await b.click("[data-workspace=research] .workspace-remove"); await b.wait("[role=alertdialog]", 5000); await b.settle();
  ok(/budget for Research \(7 turns a week\) stays .* counts nothing from then on/.test(await text("[role=alertdialog]")), "a workspace that goes says what its budget does from then on", await text("[role=alertdialog]"));
  await w.answer("Remove it"); await waitFor(async () => (await budget("research-week"))?.gone, "the workspace to go and its budget to stay");

  // In the other organization there is none of them.
  await b.evaluate("localStorage.setItem('workroom.org', 'the-press')"); await w.open("usage"); await b.reload(); await b.wait("#budget-list", 20000);
  await reads("#budgets-elsewhere", "for other organizations");
  const there = await b.evaluate("document.querySelector('#view-usage').innerText");
  ok(await listed() === "" && !/Marketing|newsletter|shop/.test(there), "another organization shows neither, by name or folder", there.slice(0, 400));

  // That organization is removed, with a budget of its own and one of its workspace: with the built-in one alone left they
  // are listed there, say so, and are changed and removed as any other.
  await post("/api/orgs/the-press/workspaces", { name: "Printing" });
  await post("/api/budgets", { id: "print-week", scope: "workspace:the-press/printing", measure: "turns", limit: 7, period: "week" });
  await post("/api/budgets", { id: "press-week", scope: "org:the-press", measure: "turns", limit: 9, period: "week" });
  await post("/api/orgs/the-press/remove", {});
  await b.evaluate("localStorage.setItem('workroom.org', 'default')"); await w.open("usage"); await b.reload();
  await reads(row("print-week"), "there is no organization the-press any more: this budget counts nothing");
  await reads(row("press-week"), "there is no organization the-press any more: this budget counts only tasks that were made in it");
  const change = async (id) => { await b.click(menu(id)); await b.click(`#budget-edit-${id}`, 5000); await b.wait("#budget-form", 5000); await b.settle(); };
  await change("print-week"); const was = [await chosen("Organization"), await chosen("Workspace")]; await b.type("#budget-form [name=limit]", "8"); await save();
  const kept = await budget("print-week");
  ok(was.join() === "Organization: the-press,Workspace: printing" && kept.limit === 8 && kept.scope === "workspace:the-press/printing", "one of a removed organization's workspace says what it counted, and its limit is changed", `${was} ${JSON.stringify(kept)}`);
  await post("/api/budgets/print-week/allow?org=default", { turns: 1 });
  await change("press-week"); await b.click('#budget-form [aria-label^="Organization:"]'); await b.wait("[data-slot=command-item]", 5000); await b.click("[data-slot=popover-content] [data-slot=command-item]"); await save();
  ok((await budget("press-week")).scope === "org:default", "and one of the organization itself is made to count the one that is left", JSON.stringify(await budget("press-week")));
  await b.click(menu("print-week")); await b.click("#budget-remove-print-week", 5000); await b.wait("[role=alertdialog]", 5000);
  await reads("[role=alertdialog]", "Remove the budget for the workspace printing, 8 turns a week?"); await w.answer("Remove budget");
  await waitFor(async () => !(await budget("print-week")), "the budget of a workspace of a removed organization to go");
} catch (e) { await w.done(e); }
await w.done();
