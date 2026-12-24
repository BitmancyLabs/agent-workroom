// seconds: 40
// fits: crates/workroom/web-app/src/lib/here.ts crates/workroom/web-app/src/lib/org.ts crates/workroom/web-app/src/pages/OtherOrgs.tsx
// Switching organization switches the whole page: with two organizations, each list of projects and tasks shows only the
// open one's, what waits on the person in the other is a number that names nothing, and an address of the other's opens
// that organization. That nothing of the other shows on any page is pages-org-apart.mjs.
// With one organization the page does not speak of organizations. Walked at a desktop's width and at a phone's.
//   node pages-org-switch.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { git, MENU_ITEM, sleep, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-org-switch");
const { b, ok, get, post, fits } = w;
const DESK = "letters-desk";
const repo = (name) => {
  const dir = `${w.base}/${name}`;
  fs.mkdirSync(dir); git(dir, "init", "-q", "-b", "main"); fs.writeFileSync(`${dir}/README.md`, `# ${name}\n`); git(dir, "add", "-A"); git(dir, "commit", "-q", "-m", "first");
  return dir;
};
const has = (css) => b.evaluate(`!!document.querySelector(${JSON.stringify(css)})`);
const all = (css) => b.evaluate(`[...document.querySelectorAll(${JSON.stringify(css)})].map((e) => e.innerText.replace(/\\s+/g, ' ').trim()).join(' | ')`);
const opened = () => b.evaluate("localStorage.getItem('workroom.org')");

try {
  // The built-in organization: one project, one task not started. The letters desk: one project, a task not started, and
  // one whose agent asks for something.
  const home = w.project.id, homeName = w.project.name;
  const mow = (await post("/api/tasks", { project_id: home, title: "List the garden jobs", prompt: "say done" })).id;

  // ------------------------------------------------------------------------------------------------- one organization
  // The side column, on a phone the sheet it opens as.
  const phone = () => b.evaluate("innerWidth < 641");
  const side = async () => { if (await phone() && !(await has("#projects"))) await b.click("#tab-more"); await b.wait("#projects .project, #projects .empty-note", 10000); await b.settle(); };
  const shut = async () => { if (await phone() && await has("#projects")) { await b.key("Escape"); await b.gone("#projects", 5000); } };
  const column = () => b.evaluate("document.querySelector('#projects').closest('.kit').innerText");
  const alone = async (at) => {
    await w.open("overview"); await side();
    const words = await column();
    ok(!(await has("#org-switch")) && !/organi[sz]ation/i.test(words) && /How work runs/i.test(words) && /Goals/.test(words),
      `${at}, with one organization the side column has no switcher and does not say organization`, words);
    await shut();
    ok(!/organi[sz]ation/i.test(await b.text("#view-overview")), `${at}, nor does the Overview`, await b.text("#view-overview"));
  };
  await b.viewport(390, 844); await alone("on a phone"); await b.viewport(); await alone("on a desktop");
  await w.shot("one-organization.png");
  // A second one is found in Settings, and in its search.
  await b.click("#settings-open"); await b.wait("#settings:not([hidden]) #settings-find", 10000);
  await b.type("#settings-find", "organization"); await b.wait("#settings-orgs", 5000); await b.settle();
  ok(/Add a second one/.test(await b.text("#settings-orgs")), "Settings says where a second organization is added");
  await w.shot("settings-organizations.png");
  await b.click("#settings-orgs"); await b.wait("#org-new", 10000);
  await b.click("#org-new"); await b.wait("#org-form", 5000);
  await b.type("#org-name", "Letters desk"); await b.click("#org-save");
  await b.wait("#org-switch", 10000);
  ok(/Default/.test(await b.text("#org-switch")) && /Organization/i.test(await b.text("#side-org-label")), "the moment there is a second one, the switcher is there", await column());

  // --------------------------------------------------------------------------------------- an organization with no project
  const open = async (name) => {
    await side(); await b.click("#org-switch"); await b.wait("[role=menuitem][data-org]", 5000);
    const id = name === "Default" ? "default" : DESK;
    await b.click(`[role=menuitem][data-org=${id}]`);
    await b.until(`new RegExp(${JSON.stringify(name)}).test(document.querySelector('#org-switch')?.innerText ?? '')`, `${name} to be open`); await b.settle();
  };
  await w.open("overview"); await open("Letters desk");
  const none = /No project in Letters desk yet/;
  ok(none.test(await b.text("#projects")) && !(await b.text("#projects")).includes(homeName), "an organization without a project says so in the side column", await b.text("#projects"));
  ok(none.test(await b.text("#no-project-here")) && !(await b.text("#board")).includes("List the garden jobs"), "and on the Overview, which lists no work of another", await b.text("#view-overview"));
  await w.shot("no-project.png");
  await w.open("tasks");
  ok(none.test(await b.text("#project-table")) && !(await b.text("#view-tasks")).includes("List the garden jobs"), "and on Tasks", await b.text("#view-tasks"));
  await w.open("board"); await b.until("document.querySelector('#view-board').innerText.includes('No project in')", "the board to say so", 10000).catch(() => {});
  ok(none.test(await b.text("#view-board")), "and on the board", await b.text("#view-board"));
  await b.click("#task-new"); await b.wait("#task-dialog:not([hidden]) #task-form", 5000);
  ok(none.test(await b.text("#task-form")) && !(await b.text("#task-project")).includes(homeName), "and in New task, which offers no project of another", await b.text("#task-form"));
  // Added from there, a project is the open organization's.
  await b.click("#task-no-project button"); await b.wait("#project-dialog:not([hidden]) #project-path", 5000);
  await b.type("#project-path", repo("letters")); await b.click("#project-add");
  await b.wait("#project-check:not([hidden]) #pc-add:not([disabled])", 10000); await b.click("#pc-add");
  await b.wait("#projects .project", 10000); await b.settle();
  const letters = (await get("/api/state")).projects.find((p) => p.name === "letters");
  ok(letters?.org === DESK && /letters/.test(await b.text("#projects")) && !(await b.text("#projects")).includes(homeName),
    "a project added while an organization is open is put in it, and the side column lists it alone", `${JSON.stringify(letters?.org)} ${await b.text("#projects")}`);

  const thanks = (await post("/api/tasks", { project_id: letters.id, title: "Thank the printers", prompt: "say done" })).id;
  const invite = (await post("/api/tasks", { project_id: letters.id, title: "Write the invitation", prompt: "write invitation.txt come" })).id;
  await post(`/api/tasks/${invite}/start`);
  await waitFor(async () => (await get(`/api/tasks/${invite}`)).permissions?.length, "the invitation's agent to ask");

  // --------------------------------------------------------------------------------------------- two, at each width
  const OF = { Default: { mine: [homeName, "List the garden jobs"], other: ["letters", "Thank the printers", "Write the invitation"] },
    "Letters desk": { mine: ["letters", "Thank the printers", "Write the invitation"], other: [homeName, "List the garden jobs"] } };
  const walk = async (name, at) => {
    const { mine, other } = OF[name];
    const only = (text, what, want = mine) => ok(want.every((x) => text.includes(x)) && !other.some((x) => text.includes(x)), `${at}, with ${name} open, ${what} only its own`, text);
    await w.open("overview"); await open(name);
    only(await b.text("#projects"), "the side column lists");
    ok((await b.text("#tasks-count")) === String(mine.length - 1), `${at}, and counts its tasks`, await b.text("#tasks-count"));
    await shut();
    only(await b.text("#board"), "the Overview's board shows");
    const sum = await b.text("#overview-sum");
    ok(sum.startsWith(`${mine.length - 1} task${mine.length === 2 ? "" : "s"} across 1 project`) && (name === "Default" ? / 0 need you · 1 more in other organizations$/ : / 1 needs you$/).test(sum),
      `${at}, the Overview counts its tasks and what waits in it, and says how much waits elsewhere`, sum);
    // Nor does the record's last few lines name what was done in the other.
    await b.until("document.querySelectorAll('#happened .what').length > 0", "what just happened", 10000);
    const happened = await b.text("#happened");
    ok(![...other.slice(1), `added a project ${other[0]}`].some((x) => happened.includes(x)), `${at}, with ${name} open, what just happened is not the other's`, happened);
    const n = other.length - 1;
    const line = await b.text("#overview-elsewhere");
    ok(line.includes(`${n} open task${n === 1 ? "" : "s"} in other organizations`) && await has("#overview-elsewhere [data-switch]") && !line.includes(name === "Default" ? "Letters desk" : "Default"),
      `${at}, one line says how many open tasks the others have, with a way to switch, and names none`, line);
    const cards = await b.text("#needs-cards");
    ok(name === "Default" ? /Nothing waits on you/.test(cards) : await has(`#needs-cards .need[data-task="${invite}"] .need-allow`) && /Write the invitation/.test(cards),
      `${at}, with ${name} open, only what waits in it is asked`, cards);
    ok(await fits(), `${at}, the Overview fits`);
    if (name === "Default") await w.shot(`overview-${at.replace(/\W+/g, "-")}.png`);
    await w.open("tasks");
    only(await b.text("#task-table"), "Tasks lists");
    only(await b.text("#project-table"), "its table of projects lists", [mine[0]]);
    ok(await has("#tasks-elsewhere") && await fits(), `${at}, Tasks says the same of the other, and fits`, await b.text("#tasks-elsewhere"));
    if (name === "Default") await w.shot(`tasks-${at.replace(/\W+/g, "-")}.png`);
    await w.open("board"); await b.wait("#board-bar button", 10000); await b.until("!!document.querySelector('#board-lanes [data-card]')", "the board's cards");
    ok((await all("#board-lanes [data-card]")).includes(mine[1]), `${at}, the board opens on its project`, await all("#board-lanes [data-card]"));
    await b.click("#board-bar button"); await b.wait(MENU_ITEM, 5000);
    only(await all(MENU_ITEM), "the board's menu offers", [mine[0]]);
    await b.key("Escape"); await b.gone("[data-slot=popover-content]", 5000);
    await b.click(await phone() ? "#tab-new" : "#task-new"); await b.wait("#task-dialog:not([hidden]) #task-project", 5000);
    await b.click("#task-project button"); await b.wait(MENU_ITEM, 5000);
    only(await all(MENU_ITEM), "New task offers", [mine[0]]);
    await b.key("Escape"); await b.gone("[data-slot=popover-content]", 5000);
    await b.click("#task-cancel");
    await w.open("triggers"); await b.click("#hook-add"); await b.wait("#hook-form", 5000);
    await b.click("#hook-form button[aria-label^='Project:']"); await b.wait(MENU_ITEM, 5000);
    only(await all(MENU_ITEM), "a new webhook's menu offers", [mine[0]]);
    await b.key("Escape"); await b.gone("[data-slot=popover-content]", 5000);
  };
  // What is found or waits in the other organization, opened by the person, opens that organization with it.
  const follow = async (at) => {
    await w.open("overview"); await open("Default"); await shut();
    ok(await side().then(() => b.text("#org-waiting")).then((t) => /1$/.test(t.trim())), `${at}, the switcher shows that something waits in the other organization`);
    ok(/^0?$/.test(await b.evaluate("document.querySelector('#needs-count')?.innerText ?? ''")), `${at}, which Needs you does not count`, await b.text("#needs-count").catch(() => ""));
    await shut();
    // The search finds what the open organization holds.
    const [box, row] = await phone() ? ["#more-find", `#more-found [data-task="${mow}"]`] : ["#jump", `#jump-menu [data-task="${mow}"]`];
    if (await phone()) await side();
    await b.type(box, "garden"); await b.wait(row, 5000);
    ok(/List the garden jobs/.test(await b.text(row)), `${at}, the search finds a task of the open organization`, await b.text(row));
    await b.type(box, "printers"); await b.gone(row, 5000); await b.settle();
    ok(!(await has(row.replace(`"${mow}"`, `"${thanks}"`))), `${at}, and none of another`);
    if (await phone()) await shut(); else { await b.key("Escape"); await b.key("Escape"); }
    // Needs you says that one waits elsewhere, and switches there.
    await w.open("needs"); await b.wait("#needs-elsewhere", 10000);
    ok(/Showing Default\. 1 waits in other organizations\./.test(await b.text("#needs-elsewhere")) && !/invitation|Letters/.test(await b.text("#view-needs")),
      `${at}, Needs you says how much waits elsewhere, and names nothing of it`, await b.text("#view-needs"));
    await b.click("#needs-elsewhere [data-switch]"); await b.wait(`[role=menuitem][data-org=${DESK}] [data-waiting]`, 5000);
    ok((await b.text(`[role=menuitem][data-org=${DESK}] [data-waiting]`)) === "1", `${at}, and the menu it opens says in which one`);
    await b.click(`[role=menuitem][data-org=${DESK}]`); await b.wait(`#needs-list .need[data-task="${invite}"]`, 10000);
    // By its address, as a browser's notification or a bookmark opens it, from the other organization.
    await open("Default"); await shut();
    await b.evaluate(`location.hash = '#task-${invite}'`);
    await b.until(`location.hash === '#task-${invite}' && localStorage.getItem('workroom.org') === '${DESK}'`, "the task, and its organization").catch(() => {});
    await side();
    ok((await opened()) === DESK && /Letters desk/.test(await b.text("#org-switch")) && /Write the invitation/.test(await b.text("#projects")),
      `${at}, opening its address opens its organization, and the side column shows where the person is`, `${await opened()} ${await b.text("#projects")}`);
    // Switching away does not leave that task open under the other's lists.
    await open("Default"); await b.until("location.hash === '#overview'", "the Overview").catch(() => {});
    ok((await b.evaluate("location.hash")) === "#overview", `${at}, switching from a task goes to the Overview of the one chosen`, await b.evaluate("location.hash"));
    // A link to a project of the other one.
    await b.evaluate(`location.hash = '#project/${letters.id}'`);
    await b.until(`localStorage.getItem('workroom.org') === '${DESK}'`, "the project's organization", 5000).catch(() => {});
    ok((await opened()) === DESK && /letters/.test(await b.text("#project-page")), `${at}, so does a link to a project`, await opened());
    await open("Default"); await shut();
    // A link to the side questions of a task of the other one.
    await b.evaluate(`location.hash = '#side/${invite}'`);
    await b.wait("#main #side-told", 10000).catch(() => {});
    ok((await opened()) === DESK && /Side questions about\s+Write the invitation/.test(await b.text("#view-side h1")) && await has("#main #side-told"),
      `${at}, and a link to a task's side questions`, `${await opened()} ${await b.text("#view-side")}`);
    await open("Default"); await shut();
  };
  await walk("Default", "on a desktop"); await walk("Letters desk", "on a desktop"); await follow("on a desktop");
  await b.viewport(390, 844);
  await walk("Default", "on a phone"); await walk("Letters desk", "on a phone"); await follow("on a phone");
  await b.viewport();

  // The bell holds the open organization's.
  await w.open("overview"); await b.click("#bell"); await b.wait("#notices", 10000); await b.settle();
  ok(/Nothing new/.test(await b.text("#notices")), "the bell has no notice of the other organization", await b.text("#notices"));
  await b.key("Escape");

  // ----------------------------------------------------------------------------------- what the page does not do by itself
  // A turn that ends in the other organization changes no list here and moves nothing.
  await post(`/api/tasks/${thanks}/start`);
  await waitFor(async () => { const v = await get(`/api/tasks/${thanks}`); return v.task.state === "idle" && v.turns.length > 0; }, "the thanks to be written");
  await b.until("/2$/.test((document.querySelector('#org-waiting')?.innerText ?? '').trim())", "the switcher to show it", 10000).catch(() => {});
  await sleep(300);
  ok((await opened()) === "default" && /Default/.test(await b.text("#org-switch")) && /2$/.test((await b.text("#org-waiting")).trim()) && !(await b.text("#projects")).includes("Thank the printers"),
    "a turn that ends in the other organization shows on the switcher, and moves nothing", `${await opened()} ${await b.text("#org-switch")}`);

  // --------------------------------------------------------------------------------- a broken file, and back to one
  const file = `${w.base}/orgs/${DESK}/org.md`, kept = fs.readFileSync(file, "utf8");
  fs.writeFileSync(file, "no header here\n");
  await w.open("overview"); await b.click("#org-switch"); await b.wait(`[role=menuitem][data-org=${DESK}]`, 5000);
  ok(/letters.desk/i.test(await b.text(`[role=menuitem][data-org=${DESK}]`)), "an organization whose file is wrong still counts, by its id where its name cannot be read", await b.text(`[role=menuitem][data-org=${DESK}]`));
  await b.key("Escape");
  fs.writeFileSync(file, kept);
  await post(`/api/projects/${letters.id}/settings`, { key: "org", value: "default" });
  await w.open("orgs"); await b.click(`[data-org=${DESK}] .org-remove`); await w.answer("Remove it");
  await b.gone("#org-switch", 10000).catch(() => {});
  ok(!(await has("#org-switch")) && /letters/.test(await b.text("#projects")) && (await b.text("#projects")).includes(homeName),
    "once the second is removed the switcher goes, and every project is listed", await column());

  // ------------------------------------------------------------------- one made elsewhere while this page is open
  await post("/api/orgs", { name: "Night shift" });
  await post(`/api/projects/${letters.id}/settings`, { key: "org", value: "night-shift" });
  await b.wait("#org-switch", 10000).catch(() => {});
  await b.until("!document.querySelector('#projects').innerText.includes('letters')", "its project to go there", 5000).catch(() => {});
  ok(await has("#org-switch") && !/letters/.test(await b.text("#projects")), "a project put in an organization made in another window is shown as that one's, without opening the page again", await column());
  // ------------------------------------------------------------------------- the organizations cannot be read
  // Such as a page opened while Workroom restarts: the open one's things are there, and the rest is read once that works.
  await b.send("Fetch.enable", { patterns: [{ urlPattern: "*/api/orgs", requestStage: "Request" }] });
  const off = b.listen((msg) => { if (msg.method === "Fetch.requestPaused") void b.send("Fetch.fulfillRequest", { requestId: msg.params.requestId, responseCode: 503, body: "" }); });
  await b.evaluate("location.reload()"); await b.until(`document.querySelector('#projects')?.innerText.includes(${JSON.stringify(homeName)})`, "the open one's project to be listed", 15000).catch(() => {});
  ok((await b.text("#projects")).includes(homeName) && !/letters|undefined/.test(await b.text("#projects")) && !(await has("#org-switch")),
    "while the organizations cannot be read, the open one's projects are listed", await column());
  off(); await b.send("Fetch.disable");
  await post("/api/tasks", { project_id: home, title: "Sweep the yard", prompt: "say done" });
  await b.wait("#org-switch", 10000).catch(() => {});
  ok(await has("#org-switch"), "and with the next change they are read again", await column());
} catch (e) { await w.done(e); }
await w.done();
