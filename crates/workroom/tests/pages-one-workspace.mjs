// seconds: 30
// fits: crates/workroom/web-app/src/lib/here.ts crates/workroom/web-app/src/lib/route.ts crates/workroom/web-app/src/pages/Board.tsx crates/workroom/web-app/src/pages/Usage.tsx crates/workroom/web-app/src/pages/budgetRules.ts crates/workroom/web-app/src/views/Overview.tsx crates/workroom/web-app/src/views/Projects.tsx
// A person looks at one workspace at a time on Tasks, Overview, Board and Usage: the choice is the same on all four, goes
// along between them, and comes back with a reload, a kept link and Back. What waits in the part that is not on show is
// still in Needs you, and the Overview says how much it is. Before there is a workspace the four pages have no such choice.
//   node pages-one-workspace.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { drawn, git, MENU_ITEM, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-one-workspace", { env: { WORKROOM_TEST_TRIES: "1" } });
const { b, ok, get, post, fits, choose } = w;
const q = JSON.stringify;
const LONG = "Everything we send to shops, cafes and hotels in the north";
const PAGES = ["tasks", "overview", "board", "usage"];
const repo = (name) => { const dir = `${w.base}/${name}`; fs.mkdirSync(dir); git(dir, "init", "-q", "-b", "main"); fs.writeFileSync(`${dir}/README.md`, "# x\n"); git(dir, "add", "-A"); git(dir, "commit", "-q", "-m", "first"); return dir; };
const has = (css) => b.evaluate(`!!document.querySelector(${q(css)})`);
const text = (css) => b.evaluate(`document.querySelector(${q(css)})?.innerText.replace(/\\s+/g, ' ').trim() ?? ''`);
const hash = () => b.evaluate("location.hash");
const query = async (key) => new URLSearchParams((await hash()).split("?")[1] ?? "").get(key);
const control = (view) => `#view-${view} .workspace-choice`;
const word = (view) => b.evaluate(`document.querySelector(${q(`${control(view)} [data-value]`)})?.dataset.value`);
const becomes = (view, value) => b.until(`document.querySelector(${q(`${control(view)} [data-value]`)})?.dataset.value === ${q(value)}`, `${view} to look at "${value}"`, 10000);
const reads = (css, words) => b.until(`(document.querySelector(${q(css)})?.innerText ?? '').replace(/\\s+/g, ' ').includes(${q(words)})`, `${css} to say ${words}`, 10000);
const goes = async (view) => { await b.click(`#side .nav-item[data-view=${view}]`); await b.wait(drawn(view), 20000); await b.settle(); };
const at = async (place) => { await b.evaluate(`location.hash = ${q(place)}`); await b.wait(drawn(place.split("?")[0]), 20000); await b.settle(); };
const chooses = async (view, name, value) => { await b.click(`${control(view)} button`); await choose(name); await becomes(view, value); await b.settle(); };
// The words of the open menu, first lines only, and its headings.
const menu = async (css) => {
  await b.click(css); await b.wait(MENU_ITEM, 5000); await b.settle();
  const got = await b.evaluate(`({ items: [...document.querySelectorAll(${q(MENU_ITEM)})].map((e) => e.innerText.split('\\n')[0].trim()), heads: [...document.querySelectorAll('[data-slot=popover-content] [cmdk-group-heading]')].map((e) => e.innerText.trim()).filter(Boolean) })`);
  await b.key("Escape"); await b.gone("[data-slot=popover-content]", 5000);
  return got;
};
const rows = () => b.evaluate("[...document.querySelectorAll('#task-table tr[data-task]')].map((e) => Number(e.dataset.task)).sort((a, z) => a - z).join()");
const list = (...ids) => ids.sort((a, z) => a - z).join();
const boardShows = (name) => b.until(`(document.querySelector('#board-bar')?.innerText ?? '').replace(/\\s+/g, ' ').includes(${q(`Project ${name}`)})`, `the board of ${name}`, 10000);
const turnsShown = (n) => waitFor(async () => (await b.evaluate("[...document.querySelectorAll('#view-usage .wb-num')].map((e) => e.innerText.trim())")).includes(String(n)), `Usage to count ${n} turns`, 10000);

try {
  // The built-in organization of a tea company: three projects and a chat. One task of the plans waits for the person.
  const home = w.project, letters = await post("/api/projects", { path: repo("letters") }), book = await post("/api/projects", { path: repo("tea-book") }), plans = await post("/api/projects", { path: repo("plans") });
  const task = async (project, title, prompt) => (await post("/api/tasks", { project_id: project.id, title, prompt })).id;
  const poster = await task(letters, "Write the poster", "say done"), garden = await task(home, "List the garden jobs", "say done"), growers = await task(plans, "Ask the growers", "write growers.txt come");
  for (const id of [poster, growers]) await post(`/api/tasks/${id}/start`);
  await waitFor(async () => (await get(`/api/tasks/${growers}`)).permissions?.length, "the growers' agent to ask");
  await waitFor(async () => (await get(`/api/tasks/${poster}`)).task.state === "idle", "the poster's turn to end");
  const chat = (await post("/api/chats", { title: "Short question", prompt: "say Here it is." })).id;
  await waitFor(async () => (await get(`/api/tasks/${chat}`)).task.state === "idle", "the chat's answer");

  // ------------------------------------------------------------------------------------------------- no workspace at all
  await w.open("overview");
  for (const view of PAGES) {
    await at(`${view}?workspace=marketing`);
    ok(!(await has(".workspace-choice")) && !/workspace/i.test((await text(`#view-${view}`)).replaceAll(w.base, "")), `with no workspace ${view} says nothing of one, whatever its address says`, await text(`#view-${view}`));
  }

  // --------------------------------------------------------------------------------------------------- choose, on Tasks
  for (const name of ["Marketing", "Research"]) await post("/api/orgs/default/workspaces", { name });
  const put = (project, value) => post(`/api/projects/${project.id}/settings`, { key: "workspace", value });
  await put(letters, "marketing"); await put(book, "marketing"); await put(plans, "research");
  // Two attempts at one task of Marketing.
  const tries = (await post(`/api/projects/${letters.id}/tries`, { title: "Write the leaflet", prompt: "say done", attempts: [{ kind: "claude" }, { kind: "claude" }] })).attempts.map((a) => a.task);
  await w.open("tasks"); await b.reload(); await b.wait(control("tasks"), 10000); await b.settle();
  const offered = await menu(`${control("tasks")} button`);
  ok(offered.items.join() === "All workspaces,Marketing,Research,No workspace", "the choice has all of them first, then each by its name, and none last", offered.items.join());
  const every = await rows();
  await chooses("tasks", "Marketing", "marketing");
  const its = (await rows()).split(",").map(Number);
  ok(its.length === 2 && its.includes(poster) && its.some((id) => tries.includes(id)), "Tasks lists Marketing's tasks alone, with two attempts at one task in one row", `${its} of ${every}`);
  ok(/letters/.test(await text("#project-table")) && /tea-book/.test(await text("#project-table")) && !/plans/.test(await text("#project-table")), "and its projects alone in the projects' table", await text("#project-table"));
  ok(await hash() === "#tasks?workspace=marketing", "the choice is in the address", await hash());
  // The poster's answer waits to be read, and the growers' agent asks.
  ok(await text("#needs-count") === "2", "the count beside Needs you still has what waits in Research", await text("#needs-count"));
  await b.reload(); await becomes("tasks", "marketing"); await b.settle();
  ok(await rows() === list(...its), "a reload comes back to it", await rows());
  await w.shot("tasks-marketing.png");

  // --------------------------------------------------------------------------------------- along to the other three, and Back
  await goes("overview");
  ok(await word("overview") === "marketing" && await hash() === "#overview?workspace=marketing", "it goes along to the Overview", await hash());
  await reads("#overview-rest", "1 more waits for you outside Marketing.");
  ok(await text("#needs-n") === "1" && await has(`#needs-cards .need[data-task="${poster}"]`) && !(await has(`#needs-cards .need[data-task="${growers}"]`)) && await text("#needs-count") === "2", "which says that one waits elsewhere, and Needs you keeps its count", await text("#view-overview"));
  await w.shot("overview-marketing.png");
  await goes("board");
  ok(await word("board") === "marketing" && await query("workspace") === "marketing", "and to the board", await hash());
  const onBoard = await menu("#board-bar > button");
  ok(onBoard.items.join() === "letters,tea-book", "whose project menu has Marketing's projects alone", q(onBoard));
  await goes("usage"); await becomes("usage", "marketing");
  await turnsShown(1); await reads("#usage-part", "Showing only what was used in Marketing.");
  ok(true, "and to Usage, which counts Marketing's one turn and says that it shows a part");
  await w.shot("usage-marketing.png");
  await b.evaluate("history.back()"); await b.wait(drawn("board"), 10000); await becomes("board", "marketing");
  await b.evaluate("history.back()"); await b.wait(drawn("overview"), 10000); await becomes("overview", "marketing");
  ok(await hash() === "#overview?workspace=marketing", "Back goes through the same views", await hash());

  // -------------------------------------------------------------------------------- what waits in the hidden part, in one press
  await b.click("#overview-rest"); await becomes("overview", "");
  await b.wait(`#needs-cards .need[data-task="${growers}"]`, 10000);
  ok(!(await has("#overview-rest")) && await query("workspace") === null, "pressing that line shows all, with the task that waits", await hash());
  await chooses("overview", "Marketing", "marketing"); await goes("needs");
  ok(await has(`#needs-list .need[data-task="${growers}"]`) && !(await has("#view-needs .workspace-choice")), "Needs you has it whatever was chosen, and no such choice");

  // ------------------------------------------------------------------------------------- none, one with nothing, a wrong word
  await at("tasks?workspace=-"); await becomes("tasks", "-");
  ok(await rows() === list(garden, chat), "No workspace has the tasks of projects in none, and the quick chats", await rows());
  await at("usage?workspace=-"); await becomes("usage", "-"); await turnsShown(1);
  ok(true, "and Usage counts the chat's turn there");
  await at("tasks?workspace=nobody"); await becomes("tasks", "");
  ok(await rows() === every && every.split(",").length === 5,"a word that names no workspace shows all of them", await rows());
  await post("/api/orgs/default/workspaces", { name: "Fairs" });
  await at("tasks?workspace=fairs"); await b.reload(); await becomes("tasks", "fairs");
  await reads("#task-table", "No tasks in Fairs yet");
  ok(/Show all workspaces/.test(await text("#task-table")), "an empty workspace says that it is empty, and offers all of them", await text("#task-table"));
  await at("usage?workspace=fairs"); await reads("#view-usage", "No usage in Fairs yet");
  await at("board?workspace=fairs"); await reads("#view-board", "No project in Fairs yet");
  ok(await has(control("board")), "so do Usage and the board, which still has the choice");
  await w.shot("board-empty.png");
  await b.evaluate("[...document.querySelectorAll('#view-board button')].find((e) => /Show all workspaces/.test(e.innerText)).click()"); await becomes("board", "");
  ok(await query("workspace") === null, "and one press shows all", await hash());

  // What just happened: only where all that happened was looked through does the page say that nothing did.
  await at("overview?workspace=fairs"); await reads("#happened", "Nothing in Fairs yet.");
  const other = (await post("/api/orgs/default/workspaces", { name: "Shelf" })).workspace.id;
  for (let i = 0; i < 200; i += 20) await Promise.all(Array.from({ length: 20 }, (_, n) => post(`/api/orgs/default/workspaces/${other}`, { about: `Row ${i + n}` })));
  await b.reload(); await becomes("overview", "fairs");
  await reads("#happened", "Nothing in Fairs among the latest things that happened.");
  ok(true, "What just happened says that nothing did only where that is known, and else that nothing is among the latest");
  await post(`/api/orgs/default/workspaces/${other}/remove`);

  // ------------------------------------------------------------------------------------------------------------- the board
  await at("board"); await becomes("board", "");
  const grouped = await menu("#board-bar > button");
  ok(grouped.heads.join().toLowerCase() === "marketing,research,other projects" && grouped.items.length === 4, "with all shown the board's project menu has the projects under their workspaces' names", q(grouped));
  await at(`board?project=${plans.id}&workspace=marketing`); await boardShows("plans");
  ok(await word("board") === "marketing", "a link to a project's board opens that project, whatever is chosen", await text("#board-bar"));
  await chooses("board", "Research", "research");
  ok(await query("project") === String(plans.id), "choosing the workspace it is in keeps the project on show", await hash());
  await chooses("board", "Marketing", "marketing"); await boardShows("letters");
  ok(await query("project") === null, "and choosing another shows one of that one's projects", await hash());

  // ------------------------------------------------------------------------------------------------- another organization
  await post("/api/orgs", { name: "Tea lab" }); await post("/api/orgs/tea-lab/workspaces", { name: "Marketing" });
  await post("/api/projects", { path: repo("tins"), org: "tea-lab", workspace: "marketing" });
  await at("overview?workspace=marketing"); await becomes("overview", "marketing");
  await at("tasks?workspace=marketing"); await b.reload(); await b.wait("#org-switch", 10000); await becomes("tasks", "marketing");
  await b.click("#org-switch"); await b.click("[role=menuitem][data-org=tea-lab]", 5000);
  await reads("#project-table", "tins"); await becomes("tasks", "");
  ok(await query("workspace") === null, "switching organization takes the choice away, also where the other one has a workspace of that name", await hash());
  await b.evaluate("history.back()"); await b.wait(drawn("overview"), 10000); await b.settle();
  ok(await word("overview") === "" && await hash() === "#overview" && /Tea lab/.test(await text("#org-switch")), "and Back to a page that had it shows all workspaces of the organization that is open now", `${await word("overview")} ${await hash()}`);
  await chooses("overview", "Marketing", "marketing"); await goes("tasks"); await becomes("tasks", "marketing");
  await b.evaluate("history.back()"); await b.wait(drawn("overview"), 10000); await becomes("overview", "marketing");
  ok(await hash() === "#overview?workspace=marketing", "a workspace chosen in this one stays, with Back too", await hash());
  await goes("tasks"); await chooses("tasks", "All workspaces", "");
  await b.click("#org-switch"); await b.click("[role=menuitem][data-org=default]", 5000); await reads("#project-table", "plans"); await becomes("tasks", "");
  // With two organizations Usage can show every one's, which are of no workspace of this one.
  await at("usage?workspace=marketing"); await turnsShown(1);
  await b.click("#usage-scope"); await b.until("/every organization/.test(document.querySelector('#view-usage').innerText)", "every organization's use", 10000); await becomes("usage", "");
  ok(await query("workspace") === null && !(await has("#usage-part")), "every organization's use is not of one workspace", await hash());
  await chooses("usage", "Marketing", "marketing"); await turnsShown(1);
  ok(!/every organization/.test(await text("#view-usage")), "and choosing one goes back to this organization's");

  // ------------------------------------------------------------------------------- beside a conversation, and how it all fits
  await b.evaluate(`location.hash = 'task-${garden}?beside=tasks'`);
  await b.wait("#beside .workspace-choice button", 20000); await b.settle();
  await b.click("#beside .workspace-choice button"); await choose("Marketing");
  await b.until("document.querySelector('#beside .workspace-choice [data-value]')?.dataset.value === 'marketing'", "the page beside to look at Marketing", 10000);
  ok((await hash()).startsWith(`#task-${garden}`), "beside a conversation the choice changes the page beside, and the conversation stays", await hash());
  await b.click("#side .open-beside[data-beside=board]"); await b.wait("#beside-view[data-view=board] #board-bar", 10000); await b.settle();
  ok(await b.evaluate("document.querySelector('#beside .workspace-choice [data-value]')?.dataset.value") === "marketing" && await query("beside") === "board?workspace=marketing",
    "and it goes along when another of the four pages is opened there", await hash());

  for (const name of [LONG, ...Array.from({ length: 8 }, (_, i) => `Part ${i + 1}`)]) await post("/api/orgs/default/workspaces", { name });
  const long = (await get("/api/orgs")).orgs[0].workspaces.find((x) => x.name === LONG).id;
  await put(plans, long);
  ok((await get("/api/orgs")).orgs[0].workspaces.length === 12, "twelve workspaces");
  // What fits does not go by the theme: the dark one is for the pictures.
  for (const theme of process.argv[3] ? ["light", "dark"] : ["light"]) {
    await b.evaluate(`localStorage.setItem('workroom.theme', '${theme}')`);
    for (const [width, height] of [[1280, 900], [390, 844]]) {
      await b.viewport(width, height);
      for (const [i, view] of PAGES.entries()) {
        await b.evaluate(`location.hash = ${q(`${view}?workspace=${long}`)}`);
        if (!i) await b.reload();
        await b.wait(drawn(view), 20000); await becomes(view, long); await b.settle();
        const button = await b.evaluate(`document.querySelector(${q(`${control(view)} button`)}).getBoundingClientRect().toJSON()`), out = button.left < 0 || button.right > width;
        ok(await fits() && !out, `twelve workspaces and a long name fit on ${view} at ${width}, ${theme}`);
        await w.shot(`one-${view}-${width}-${theme}.png`);
      }
    }
  }
  await b.click(`${control("usage")} button`); await b.wait(MENU_ITEM, 5000); await b.settle();
  ok(await fits() && await b.evaluate("(() => { const r = document.querySelector('[data-slot=popover-content]').getBoundingClientRect(); return r.left >= 0 && r.right <= innerWidth && r.bottom <= innerHeight; })()"), "and so does the open menu on a phone");
  await w.shot("one-menu-phone.png");
} catch (e) { await w.done(e); }
await w.done();
