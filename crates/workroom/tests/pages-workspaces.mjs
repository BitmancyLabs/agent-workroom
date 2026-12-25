// seconds: 25
// fits: crates/workroom/web-app/src/pages/org-workspaces.tsx crates/workroom/web-app/src/shell/ByWorkspace.tsx crates/workroom/web-app/src/lib/workspaces.ts crates/workroom/web-app/src/views/settings/ProjectWorkspace.tsx crates/workroom/web-app/src/pages/Orgs.tsx
// A person who runs a tea company adds a workspace, calls it Marketing, and puts two projects in it: from the
// Organizations page, a project's settings, and as a project is added. Before there is one, nothing speaks of them.
//   node pages-workspaces.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { git, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-workspaces");
const { b, ok, get, post, fits, pick } = w;
const LONG = "Everything we send to shops, cafes and hotels in the north";
const repo = (name) => { const dir = `${w.base}/${name}`; fs.mkdirSync(dir); git(dir, "init", "-q", "-b", "main"); fs.writeFileSync(`${dir}/README.md`, "# x\n"); git(dir, "add", "-A"); git(dir, "commit", "-q", "-m", "first"); return dir; };
const projects = async () => (await get("/api/state")).projects;
const wordOf = async (id) => (await projects()).find((p) => p.id === id)?.workspace ?? "";
const has = (css) => b.evaluate(`!!document.querySelector(${JSON.stringify(css)})`);
// The side column as it reads: each heading, with the projects under it.
const column = () => b.evaluate(`[...document.querySelectorAll('#projects [data-workspace], #projects > .project')].map((e) => e.matches('.project') ? e.querySelector('.project-open').innerText.trim()
  : [e.querySelector('.workspace-name').innerText, ...[...e.querySelectorAll('.project-open')].map((p) => p.innerText.trim())].join(' > ')).join(' | ')`);
const add = async (name, about = "") => {
  await b.click("[data-org=default] .workspace-add"); await b.wait("#workspace-form", 5000); await b.settle();
  await b.type("#workspace-name", name); if (about) await b.type("#workspace-about", about);
  await b.click("#workspace-form-save");
};

try {
  const letters = (await post("/api/projects", { path: repo("letters") })).id, book = (await post("/api/projects", { path: repo("tea-book") })).id;

  // With none, one new thing in all of the page.
  await w.open("orgs"); await b.wait("[data-org=default] .workspace-add", 10000); await b.until("document.querySelectorAll('#projects .project').length === 3", "the projects", 10000);
  const said = await b.evaluate("(document.body.innerText.replace(/pages-workspaces/g, '').match(/workspaces?/gi) ?? []).length");
  ok(said === 1 && !(await has("#projects [data-workspace]")) && !(await has(".project-workspace")), "with no workspace the page says the word once: Add a workspace", String(said));
  await b.evaluate(`location.hash = 'project/${letters}'`); await b.wait("#view-project [role=tab]", 10000); await b.settle();
  await b.evaluate("[...document.querySelectorAll('#view-project [role=tab]')].find((t) => /Settings/.test(t.innerText)).click()"); await b.wait("#pp-settings-parts", 10000);
  ok(!(await has("#pp-settings-parts [data-part=workspace]")), "nor do a project's settings");
  await b.click("#settings-open"); await b.wait("#settings:not([hidden]) #settings-find", 10000); await b.type("#settings-find", "add a workspace"); await b.wait("#settings-workspaces", 5000);
  await b.click("#settings-workspaces"); await b.wait("[data-org=default] .workspace-add", 10000);
  ok(await b.evaluate("document.querySelector('#settings').hidden && location.hash === '#orgs'"), "the search in Settings finds it and leads to the Organizations page");

  // The first one, with no name at first.
  await add(""); await b.wait("#workspace-name-err", 5000);
  ok(!(await get("/api/orgs")).orgs[0].workspaces.length, "without a name nothing is added, and the form says so");
  await b.type("#workspace-name", "Marketing"); await b.type("#workspace-about", "Campaigns and the shop window"); await b.click("#workspace-form-save"); await b.gone("#workspace-form", 5000);
  await b.wait("[data-workspace=marketing]", 10000);
  ok(/No project yet/.test(await b.text("[data-org=default] [data-workspace=marketing]")) && !(await has("#projects [data-workspace]")), "it is on the organization's card, and the side column is as it was while it is empty");
  await add("Marketing"); await b.wait("#workspace-why", 5000);
  ok(/already/.test(await b.text("#workspace-why")), "a second of that name is refused, and the form says why", await b.text("#workspace-why"));
  await b.key("Escape"); await b.gone("#workspace-form", 5000);

  // Two projects put in it.
  for (const id of [letters, book]) {
    await pick(`#org-projects [data-project="${id}"] .project-workspace`, "Marketing");
    await waitFor(async () => await wordOf(id) === "marketing", `project ${id} to be in it`, 10000);
  }
  await b.until("document.querySelectorAll('#projects [data-workspace=marketing] .project').length === 2", "the side column to follow", 10000);
  ok(await column() === "Marketing > letters > tea-book | Other projects > repo", "the side column lists both under Marketing, and the rest last", await column());
  ok(/2 projects/.test(await b.text("[data-org=default] [data-workspace=marketing]")), "and its line counts them");

  // One with projects is not removed, and says which.
  await b.click("[data-workspace=marketing] .workspace-remove"); await b.wait("[role=alertdialog]", 5000); await b.settle();
  ok(/letters, tea-book/.test(await b.text("[role=alertdialog]")), "before it is removed the page says what is still in it", await b.text("[role=alertdialog]"));
  await b.evaluate("[...document.querySelectorAll('[role=alertdialog] button')].find((x) => /Remove it/.test(x.innerText)).click()");
  await b.until("/still has projects/.test(document.querySelector('#toast')?.innerText ?? '')", "the refusal", 10000);
  ok((await get("/api/orgs")).orgs[0].workspaces.length === 1, "and it stays");

  // Renamed.
  await b.click("[data-workspace=marketing] .workspace-edit"); await b.wait("#workspace-form", 5000); await b.settle(); await b.type("#workspace-name", "Shop and marketing"); await b.click("#workspace-form-save"); await b.gone("#workspace-form", 5000);
  await b.until("/^Shop and marketing$/.test(document.querySelector('#projects .workspace-name')?.innerText)", "the new name", 10000);
  ok(/Campaigns/.test(await b.text("[data-org=default] [data-workspace=marketing]")), "a new name shows in the side column at once, and the rest of it stays");

  // In a project's settings.
  await b.evaluate(`location.hash = 'project/${letters}'`); await b.wait("#view-project [role=tab]", 10000); await b.settle();
  await b.evaluate("[...document.querySelectorAll('#view-project [role=tab]')].find((t) => /Settings/.test(t.innerText)).click()");
  await b.click("#pp-settings-parts [data-part=workspace]", 10000); await b.wait("#ps-workspace-pick button", 10000); await b.settle();
  await b.click("#ps-workspace-pick button"); await b.wait("[data-slot=command-item]", 5000);
  ok(/^None/.test(await b.text("[data-slot=command-item]")), "a project's settings offer None first");
  await b.click("[data-slot=command-item]"); await waitFor(async () => await wordOf(letters) === "", "the project to be in none", 10000);
  await b.until("document.querySelectorAll('#projects [data-workspace=\"\"] .project').length === 2", "the column to follow", 10000);
  ok(await column() === "Shop and marketing > tea-book | Other projects > repo > letters" || await column() === "Shop and marketing > tea-book | Other projects > letters > repo", "and the column follows", await column());
  await b.click("#ps-close");

  // As a project is added.
  await b.click("#project-new"); await b.wait("#project-dialog:not([hidden])", 5000); await b.type("#project-path", repo("tins")); await b.click("#project-add");
  await b.wait("#project-check:not([hidden]) #pc-workspace button", 15000); await b.settle();
  ok((await b.evaluate("document.querySelector('#pc-workspace').dataset.value")) === "", "adding a project offers a workspace, with None picked");
  await pick("#pc-workspace", "Shop and marketing"); await b.click("#pc-add");
  const tins = await waitFor(async () => (await projects()).find((p) => p.name === "tins"), "the project", 15000);
  ok(await waitFor(async () => await wordOf(tins.id) === "marketing", "its workspace", 5000), "and the project is in the one picked");
  await b.until("document.querySelectorAll('#projects [data-workspace=marketing] .project').length === 2", "the column to follow", 10000);

  // A file that is wrong, a second organization, twelve workspaces and a long name.
  const dir = `${w.base}/workspaces/labs`; fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(`${dir}/workspace.md`, "---\nschema_version: 1\nname: Labs\nrules.commands: ask\n---\n");
  await post("/api/orgs", { name: "Tea lab" }); await post("/api/orgs/tea-lab/workspaces", { name: "Marketing" });
  for (const name of ["Research", LONG, ...Array.from({ length: 8 }, (_, i) => `Part ${i + 1}`)]) await post("/api/orgs/default/workspaces", { name, about: name === LONG ? LONG : "" });
  await post(`/api/projects/${book}/settings`, { key: "workspace", value: (await get("/api/orgs")).orgs[0].workspaces.find((x) => x.name === LONG).id });
  await w.open("orgs"); await b.reload(); await b.wait("[data-org=default] [data-workspace=labs]", 10000);
  ok(/Not used until its file is mended: .*rules\.commands/.test(await b.text("[data-workspace=labs]")) && !(await has("[data-workspace=labs] .workspace-edit")) && !(await has("[data-org=default] .org-problems")),
    "one whose file is wrong says why, once, and is not edited", await b.text("[data-workspace=labs]"));
  ok(await b.evaluate("document.querySelector('[data-org=tea-lab] .workspace-add').getAttribute('aria-label')") === "Add a workspace to Tea lab", "with two organizations each button names its own");
  for (const theme of ["light", "dark"]) {
    await b.evaluate(`localStorage.setItem('workroom.theme', '${theme}')`);
    for (const [width, height] of [[1280, 900], [390, 844]]) {
      await b.viewport(width, height); await b.reload(); await b.wait("[data-org=default] [data-workspace=research]", 10000); await b.settle();
      ok(await fits() && await b.evaluate("[...document.querySelectorAll('.org-workspaces *, #org-projects *')].every((e) => e.getBoundingClientRect().right <= innerWidth + 1)"), `twelve workspaces and a long name fit at ${width}, ${theme}`);
      await w.shot(`workspaces-${width}-${theme}.png`);
    }
  }
  await b.click("#tab-more"); await b.wait("#projects .workspace-name", 5000); await b.settle();
  ok(await b.evaluate("[...document.querySelectorAll('#projects .workspace-name')].every((e) => e.getBoundingClientRect().right <= innerWidth)"), "and in the column on a phone");
  await w.shot("workspaces-column-phone.png"); await b.key("Escape"); await b.viewport();

  // An empty one goes.
  await b.reload(); await b.click("[data-workspace=research] .workspace-remove", 10000); await b.wait("[role=alertdialog]", 5000); await b.settle();
  await b.evaluate("[...document.querySelectorAll('[role=alertdialog] button')].find((x) => /Remove it/.test(x.innerText)).click()");
  await b.gone("[data-org=default] [data-workspace=research]", 10000);
  ok(!(await get("/api/orgs")).orgs[0].workspaces.some((x) => x.id === "research"), "an empty workspace is removed");

  // One whose folder holds a file of the person's goes too, and the page says that the file stays.
  const answer = () => b.evaluate("[...document.querySelectorAll('[role=alertdialog] button')].find((x) => /Remove it/.test(x.innerText)).click()");
  fs.writeFileSync(`${w.base}/workspaces/part-1/plan.txt`, "mine\n");
  await b.click("[data-workspace=part-1] .workspace-remove", 10000); await b.wait("[role=alertdialog]", 5000); await b.settle(); await answer();
  await b.until("/Part 1 is removed\\. .*part-1 holds other files, which are left as they are/.test(document.querySelector('#toast')?.innerText ?? '')", "the page to say what is left", 10000);
  await b.gone("[data-org=default] [data-workspace=part-1]", 10000);
  ok(fs.existsSync(`${w.base}/workspaces/part-1/plan.txt`), "a workspace with a file of the person's in its folder leaves the list, and the page says the file stays");

  // An organization takes its workspaces along, and the question says so.
  await b.click("[data-org=tea-lab] .org-remove"); await b.wait("[role=alertdialog]", 5000); await b.settle();
  ok(/and its 1 workspace with it/.test(await b.text("[role=alertdialog]")), "before an organization is removed the page says that its workspaces go with it", await b.text("[role=alertdialog]"));
  await answer(); await b.gone("[data-org=tea-lab]", 10000);
  ok(!fs.existsSync(`${w.base}/orgs/tea-lab`), "and its card goes, with nothing of it left");
} catch (e) { await w.done(e); }
await w.done();
