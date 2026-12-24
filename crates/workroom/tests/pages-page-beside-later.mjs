// seconds: 20
// fits: crates/workroom/web-app/src/shell/PlaceView.tsx crates/workroom/web-app/src/lib/later.ts crates/workroom/web-app/src/lib/here.ts
// A page beside a task's conversation while something it needs is not here yet: the part of the page it is in
// (ui-pages.js, lib/later.ts), which is on its way, or does not come; and the organization of the task, which is being
// opened. Escape in a dialog that waits for the same part closes that dialog, not the page beside.
//   node pages-page-beside-later.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { git, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-page-beside-later");
const { b, ok, get, post } = w;
const ED = "#main #composer [contenteditable]", LOST = "#beside [data-not-fetched]", REPLY = "say Book the hall for May";
// A value as a literal of the code the browser runs: characters that could end a script or a line in it are escaped too.
const q = (value) => JSON.stringify(value).replace(/[<>\/\u2028\u2029]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const inBox = () => b.evaluate(`(document.querySelector(${q(ED)})?.innerText ?? "").trim()`);
const shown = (css) => b.evaluate(`!!document.querySelector(${q(css)})?.checkVisibility({ visibilityProperty: true })`);
const beside = (id, view) => b.until(`location.hash.startsWith("#task-${id}?beside=${view}") && !!document.querySelector("#beside")?.checkVisibility({ visibilityProperty: true })`, `${view} beside the conversation`, 10000);

// What happens to the calls for `what` when the page makes them: they are held until `letGo`, or lost.
let what = "", how = "come", held = [], lost = 0;
b.listen((m) => {
  if (m.method !== "Fetch.requestPaused") return;
  const { requestId, request } = m.params;
  const it = !!what && new URL(request.url).pathname === what;
  if (it && how === "lose") lost++;
  if (it && how === "hold") held.push(requestId);
  else void answer(...(it && how === "lose" ? ["Fetch.failRequest", { requestId, errorReason: "ConnectionReset" }] : ["Fetch.continueRequest", { requestId }]));
});
// One that a page made before it was loaded again is gone with that page: there is nothing left to answer.
const answer = (method, params) => b.send(method, params).catch((e) => { if (!/Invalid InterceptionId/.test(e.message)) throw e; });
const letGo = async () => { how = "come"; for (const requestId of held.splice(0)) await answer("Fetch.continueRequest", { requestId }); };

try {
  const make = async (project_id, title) => {
    const { id } = await post("/api/tasks", { project_id, title, prompt: "say Ready." });
    await post(`/api/tasks/${id}/start`);
    await waitFor(async () => (await get(`/api/tasks/${id}`)).task.state === "idle", `${title}'s first turn`);
    return id;
  };
  const desk = (await post("/api/orgs", { name: "Letters desk" })).id ?? (await get("/api/orgs")).orgs.find((o) => o.name === "Letters desk").id;
  const dir = `${w.base}/letters`;
  fs.mkdirSync(dir); git(dir, "init", "-q", "-b", "main"); fs.writeFileSync(`${dir}/README.md`, "# letters\n"); git(dir, "add", "-A"); git(dir, "commit", "-q", "-m", "first");
  const letters = (await post("/api/projects", { path: dir, start_tracking: false, org: desk })).id;
  await post("/api/orgs/default/agents", { name: "Gardener", kind: "claude" });
  await post(`/api/orgs/${desk}/agents`, { name: "Letter writer", kind: "claude" });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  const [fair, letter] = await Promise.all([make(w.project.id, "Plan the spring fair"), make(letters, "Write to the neighbours")]);
  await b.viewport(1440, 900, false);
  await b.evaluate("localStorage.setItem('workroom.org', 'default')");
  await b.send("Fetch.enable", { patterns: [{ urlPattern: "*/ui-pages.js" }, { urlPattern: "*/api/state*" }] });

  // ------------------------------------------------------------------------------------- the part is on its way
  what = "/ui-pages.js"; how = "hold";
  await b.goto(`${w.url}#task-${fair}`); await b.reload();
  await b.wait(ED, 20000); await b.settle();
  await b.write(ED, REPLY);
  await b.click("#side .open-beside[data-beside=board]"); await beside(fair, "board");
  await b.wait("#beside-view[data-view=board] [aria-busy=true]", 5000);
  ok(await shown(ED) && (await b.text("#beside-title")).trim() === "Board" && !(await shown("#beside h1")), "a page opens beside the conversation before its part of the page is here: it has its name, and says that it waits", await b.text("#beside"));
  await w.shot("beside-waits.png");

  // Settings are in that part too: their dialog waits over both, and has the first Escape.
  await b.click("#settings-open"); await b.wait("#settings:not([hidden]) [aria-busy=true]", 5000);
  await b.until("document.activeElement?.matches('#settings [data-close]')", "the focus in the dialog that waits", 5000);
  await b.key("Escape");
  await b.until("document.querySelector('#settings').hidden", "the dialog to close", 5000); await b.settle();
  ok(await shown("#beside"), "Escape closes the dialog that waits, and the page beside stays");

  await letGo();
  await b.wait("#beside h1", 10000);
  ok(!(await b.evaluate("!!document.querySelector('#beside-view > [aria-busy=true]')")) && await inBox() === REPLY && !(await shown("#settings")), "as soon as the part is here the page shows, and the half-written reply is untouched", await inBox());
  await b.click("#settings-open"); await b.until("document.activeElement?.id === 'settings-close'", "the settings, with the focus in them", 10000);
  await b.key("Escape");
  await b.until("document.querySelector('#settings').hidden", "the settings to close", 5000); await b.settle();
  ok(await shown("#beside"), "nor does Escape in the settings close it");
  await b.evaluate("document.querySelector('#beside').focus()"); await b.key("Escape");
  await b.until("!document.querySelector('#beside')", "the page beside to close", 5000);
  ok(true, "with the dialog gone, Escape closes the page beside");

  // ------------------------------------------------------------------------------------- the part does not come
  how = "lose";
  await b.reload(); await b.wait(ED, 20000);
  // The page asks for the part by itself a moment after it shows (`fetchSoon`). That try is over first: one that came
  // later would draw the place anew, and the question below with it.
  await waitFor(async () => lost > 0, "the page's own try for the part to be lost", 10000); await b.settle();
  await b.click("#side .open-beside[data-beside=tools]"); await beside(fair, "tools");
  await b.wait(LOST, 10000);
  const words = await b.text(LOST);
  ok(/did not load/.test(words) && /Reload the page/.test(words) && await inBox() === REPLY, "a page that did not come says so beside the conversation, which stays", words);
  ok(await w.fits(), "nor does that run off the side");
  await w.shot("beside-lost.png");
  // The part stays lost until the reload: a newer browser asks for it again and would find it.
  // It asks first, since the reply is not sent; Escape is that question's, not the page's beside.
  await b.click("#beside #part-reload"); await b.wait("[data-slot=alert-dialog-content]", 5000);
  await b.key("Escape"); await b.gone("[data-slot=alert-dialog-content]", 5000);
  ok(await shown(LOST), "the question before a reload is closed with Escape, and the page beside stays");
  await b.click("#beside #part-reload"); await b.wait("[data-slot=alert-dialog-content]", 5000);
  how = "come";
  await w.press("Reload"); await b.wait("#beside h1", 20000); await b.wait(ED, 10000);
  await beside(fair, "tools");
  ok(!(await b.evaluate(`!!document.querySelector(${q(LOST)})`)) && await inBox() === REPLY, "its button loads the page again, with the same page beside the same task and the half-written reply", await inBox());

  // ------------------------------------------------------------------------ the organization is still being opened
  await b.evaluate("location.hash = 'overview'"); await b.wait("#view-overview:not([hidden])", 5000); await b.settle();
  what = "/api/state"; how = "hold";
  await b.evaluate(`location.hash = "task-${letter}?beside=agents"`);
  await waitFor(async () => held.length > 0, "the page to ask for the other organization", 10000); await b.settle();
  ok(!(await b.evaluate("!!document.querySelector('#beside')")) && !/Gardener/.test(await b.evaluate("document.querySelector('#places').innerText")), "while the organization of the task is being opened, the page beside shows nothing of the one before");
  await letGo();
  await b.until("/Letter writer/.test(document.querySelector('#beside')?.innerText ?? '')", "the agents of the task's organization beside it", 10000);
  ok(!/Gardener/.test(await b.text("#beside")), "once it is open, the page beside has its lists", await b.text("#beside"));

  // Something in the page beside opens another organization: what is of this one gives way, as when a person switches.
  await b.evaluate(`location.hash = "task-${letter}?beside=sandbox"`); await b.wait("#beside #sandbox-projects", 10000);
  await b.click("#beside #sandbox-scope");
  const other = `#beside .sandbox-project[data-project="${w.project.id}"] button.link`;
  await b.wait(other, 10000); await b.click(other);
  await b.until("location.hash === '#overview' && !document.querySelector('#beside') && localStorage.getItem('workroom.org') === 'default'", "the Overview of the organization that was opened", 10000);
  await b.wait("#project-settings:not([hidden])", 10000);
  ok(true, "a project's settings opened from the page beside open that project's organization, with its Overview under them");
} catch (e) { await w.done(e); }
await w.done();
