// seconds: 12
// Web search and web pages, as a person sets and answers them: where searches go is chosen in Settings, the person's own
// server only once its address is there, and "Before you start" asks again, naming it; and an agent's search and the
// page it wants to read are asked in plain words, with where the words go, on the task and on Needs you.
//   node pages-web.mjs WORKROOM [PICTURE-FOLDER]
import http from "node:http";
import path from "node:path";
import { startWorkroom, waitFor } from "./kitpage.mjs";

// A stand-in for the person's own SearXNG server, and for a web page.
const seen = [];
const site = http.createServer((req, res) => {
  seen.push(req.url);
  if (req.url === "/away") return void res.writeHead(302, { location: "http://other.example/there" }).end();
  const search = req.url.startsWith("/search?");
  res.writeHead(200, { "content-type": search ? "application/json" : "text/html" });
  res.end(search ? JSON.stringify({ results: [{ title: "Tide tables", url: "http://tides.example/today", content: "found at home" }] }) : "<title>Tide tables</title><p>High water is at 06:12.</p>");
});
await new Promise((r) => site.listen(0, "127.0.0.1", r));
const at = `127.0.0.1:${site.address().port}`;

const w = await startWorkroom("pages-web", { env: { WORKROOM_AGENT_KIND: "acp", WORKROOM_AGENT_ARGS: "acp", WORKROOM_AGENT_PROGRAM: path.join(import.meta.dirname, "fake_acp.py"),
  WORKROOM_TEST_WEB_HOSTS: `tides.example=8.8.4.6=${at},other.example=8.8.4.7=${at}` } });
const { b, ok, get, post, pick } = w;
const row = (key) => `#settings .setting[data-key="${key}"]`;
const value = async (key) => (await get("/api/settings")).settings.find((r) => r.key === key)?.file_value ?? null;

let error;
try {
  await w.open("overview");
  await b.click("#settings-open"); await b.wait(row("web.search"), 10000);
  const said = await b.text(row("web.search"));
  ok(/Web searches go to/.test(said) && /Exa/.test(said) && /You are asked before each one/.test(said), "Settings says in words where web searches go: Exa, when nothing is chosen", said);
  await pick(row("web.search"), "My own SearXNG server");
  await b.until(`/address/.test(document.querySelector(${JSON.stringify(`${row("web.search")} .setting-error`)})?.innerText ?? "")`, "the refusal", 10000);
  ok(!(await value("web.search")), "the person's own server is not taken before its address is there, and the row says so", await b.text(row("web.search")));
  await w.shot("web-settings.png");
  await b.type(`${row("web.searxng")} input`, `http://${at}`);
  await b.evaluate(`document.querySelector(${JSON.stringify(`${row("web.searxng")} input`)}).blur()`);
  await waitFor(async () => (await value("web.searxng")) === `http://${at}`, "the address to be saved", 10000);
  await pick(row("web.search"), "My own SearXNG server");
  await waitFor(async () => (await value("web.search")) === "searxng", "the choice to be saved", 10000);
  ok(true, "with its address there, the person's own server is chosen");
  await b.wait("#settings-consent:not([hidden]) button", 10000);
  await b.click("#settings-consent button"); await b.wait("#consent:not([hidden]) #consent-body", 10000);
  const terms = await b.text("#consent");
  ok(terms.includes(`your own SearXNG server (${at})`) && /leave this computer/.test(terms) && /where web searches go/.test(terms),
    '"Before you start" is asked again, and names where searches go now', terms);
  await w.shot("web-consent.png");
  await post("/api/consent", { hash: (await get("/api/consent")).hash });

  const line = [`wr web_search ${JSON.stringify({ query: "high water today", results: 4 })}`, `wr read_web_page ${JSON.stringify({ url: "http://tides.example/today" })}`].join("\n");
  const { id } = await post("/api/tasks", { project_id: w.project.id, title: "Tides", prompt: line });
  await post(`/api/tasks/${id}/start`);
  const waits = async (tool) => waitFor(async () => (await get(`/api/tasks/${id}`)).permissions.find((p) => p.tool === tool), tool, 30000);
  const search = await waits("WebSearch");
  await w.open("needs");
  const need = `#needs-list .need[data-perm="${search.id}"]`;
  await b.wait(`${need} .need-allow`, 20000);
  const asked = await b.text(need);
  ok(/Asks to search the web/i.test(asked) && asked.includes("high water today") && asked.includes(`Workroom sends these words to your own SearXNG server (${at})`) && !asked.includes("{"),
    "Needs you shows the words of the search and where they go, in plain words", asked);
  await w.shot("web-needs.png");
  await b.evaluate(`location.hash = 'task-${id}'`);
  const card = (p) => `.ask-card[data-perm="${p.id}"]`;
  await b.wait(`${card(search)} .perm-allow`, 20000);
  const onTask = await b.text(card(search));
  ok(/wants to search the web/.test(onTask) && onTask.includes("high water today") && onTask.includes(`your own SearXNG server (${at})`) && /up to 4 results/.test(onTask) && !onTask.includes("{"),
    "the task's card says the same", onTask);
  ok(seen.length === 0, "nothing is sent before the person allows it", String(seen));
  await w.shot("web-card.png");
  await b.click(`${card(search)} .perm-allow`);
  const page = await waits("WebFetch");
  await b.wait(`${card(page)} .perm-allow`, 20000);
  const reads = await b.text(card(page));
  ok(/wants to read a web page/.test(reads) && reads.includes("http://tides.example/today") && /Workroom reads this address, outside the sandbox/.test(reads) && !reads.includes("{"),
    "the card for a page says which address is read, and by whom", reads);
  await b.click(`${card(page)} .perm-allow`);
  const done = await waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length ? v : null; }, "the turn to end", 30000);
  ok(JSON.stringify(done.events).includes("High water is at 06:12.") && seen.length === 2, "both go ahead once allowed, and the agent has the page's text", `${seen}\n${JSON.stringify(done.events).slice(-3000)}`);
  await b.settle();
  await w.shot("web-done.png");

  // A page that sends on to another site: the person allowed the first address, so the other is not read for it.
  const read = (url) => `wr read_web_page ${JSON.stringify({ url })}`;
  const two = (await post("/api/tasks", { project_id: w.project.id, title: "Away", prompt: `${read("http://tides.example/away")}\n${read("http://other.example/there")}` })).id;
  await post(`/api/tasks/${two}/start`);
  const next = async (url) => waitFor(async () => (await get(`/api/tasks/${two}`)).permissions.find((p) => p.input?.url === url), url, 30000);
  const first = await next("http://tides.example/away");
  await b.evaluate(`location.hash = 'task-${two}'`);
  await b.wait(`${card(first)} .perm-allow`, 20000);
  seen.length = 0;
  await b.click(`${card(first)} .perm-allow`);
  const second = await next("http://other.example/there");
  await b.wait(`${card(second)} .perm-allow`, 20000);
  ok((await b.text(card(second))).includes("http://other.example/there") && seen.join() === "/away", "a page that leads to another site is not followed there: that address comes on a card of its own", String(seen));
  await b.click(`${card(second)} .perm-allow`);
  await waitFor(async () => (await get(`/api/tasks/${two}`)).task.state === "idle", "the second task's turn to end", 30000);
  ok(seen.join() === "/away,/there", "and is read once that card is allowed", String(seen));
} catch (e) { error = e; }
site.close(); site.closeAllConnections();
await w.done(error);
