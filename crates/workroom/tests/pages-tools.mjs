// seconds: 40
// fits: crates/workroom/web-app/src/pages/added-tools.tsx crates/workroom/web-app/src/components/app/form.tsx
// The Tools page as a person goes through it, on a phone and at a desktop's width: a new install shows what every agent
// can already do; a row opens to its calls and leads to the setting that decides it; that setting changed there changes
// the row; and a tool of one's own is added in plain words, given to an agent and then to every agent, seen on the
// agent's own page, and removed. The form's buttons are in view however long the form is.
//   node pages-tools.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";
import { startServices } from "./services.mjs";

const w = await startWorkroom("pages-tools", { env: (await startServices("mcp.example.com")).env });
const { b, ok, get, post, pick, press, answer, noDialog, fits } = w;
const tool = async (id) => (await get("/api/mcp")).tools.find((t) => t.id === id);
const accept = async () => post("/api/consent", { hash: (await get("/api/consent")).hash });
const dialog = () => b.text("[data-slot=dialog-content]");
const DOCS = "#tool-list li[data-tool=company-documents]";
const row = (id) => `#abilities li[data-ability="${id}"]`;
const setting = (key) => `#settings .setting[data-key="${key}"]`;
const says = (id, words) => b.until(`document.querySelector(${JSON.stringify(row(id))})?.innerText.includes(${JSON.stringify(words)})`, `${id} to say ${words}`, 10000);

async function walk(width, height, at) {
  await b.viewport(width, height);
  await w.open("tools");
  await b.wait(row("search"), 10000);
  const page = await b.text("#view-tools");
  ok(page.indexOf("Every agent can already") >= 0 && page.indexOf("Every agent can already") < page.indexOf("Added by you"),
    `${at}: a new install opens with what agents can already do, before what the person added`, page);
  ok(["Search the web", "Read a web page", "Ask you a question", "Message other agents"].every((x) => page.includes(x)) && !page.includes("web_search") && !page.includes("No tool yet"),
    `${at}: each ability has a name in plain words, and no call's own name shows`, page);
  ok(/Finds pages and what they say/.test(await b.text(row("search"))) && /Asks you first/.test(await b.text(row("search"))) && /in projects with a check/.test(await b.text(row("check"))),
    `${at}: a closed row says what it is and how it stands, in one line each`, page);
  // On a phone the whole list was more than three screens long when each row showed everything. So much for each row, the
  // card's head shared among them: a new ability brings its own room, and one row that shows everything is still too much.
  const [tall, rows] = await b.evaluate(`[document.querySelector("#abilities").getBoundingClientRect().height, document.querySelectorAll("#abilities li[data-ability]").length]`);
  ok(rows > 0 && tall < rows * (width < 600 ? 100 : 55), `${at}: all of them take little room`, `${tall}px for ${rows} rows`);
  ok(!(await b.evaluate(`!!document.querySelector(${JSON.stringify(`${row("notes")} [data-setting]`)})`)) && !/setting/i.test(await b.text(row("notes"))),
    `${at}: a row nothing decides says nothing of settings`, await b.text(row("notes")));
  ok(/You have added none/.test(await b.text("#tool-list")) && (await b.evaluate("document.querySelectorAll('#view-tools #tool-add').length")) === 1 && !/file lists|tools: \[/.test(page),
    `${at}: with no tool added there is one short line and one Add button, and nothing about editing a file`, await b.text("#tool-list"));
  ok(await fits(), `${at}: nothing runs off the side`);
  await w.shot(`tools-${width}.png`);

  await b.click(`${row("search")} button[aria-expanded]`);
  await says("search", "web_search");
  await b.click(`${row("question")} button[aria-expanded]`);
  await says("question", "its own question tool");
  await b.click(`${row("messages")} button[aria-expanded]`);
  await b.wait(`${row("messages")} [data-setting="messages.reach"]`);
  ok(/Claude Code with an Anthropic account uses its own search/.test(await b.text(row("search"))), `${at}: an open row says where agents differ`, await b.text(row("search")));
  ok(true, `${at}: a row opens to the calls it is made of, by their own names`);
  ok(await fits(), `${at}: nor does an open row`);

  // Messages: from the row to its setting, off there, and the row says so once Settings is closed.
  await b.click(`${row("messages")} [data-setting="messages.reach"]`);
  const there = `(() => { const r = document.querySelector(${JSON.stringify(setting("messages.reach"))}); if (!r?.offsetParent) return false; const x = r.getBoundingClientRect(); return x.top >= 0 && x.top < innerHeight && r.contains(document.activeElement); })()`;
  await b.until(there, "the messages setting in view, with the focus in it", 10000);
  ok(true, `${at}: the row leads to the very setting that decides it`);
  await w.shot(`tools-setting-${width}.png`);
  await pick(setting("messages.reach"), "Off");
  await waitFor(async () => (await get("/api/settings")).settings.find((r) => r.key === "messages.reach").file_value === "off", "messages to be off", 10000);
  await b.click("#settings-close");
  await b.until(`document.querySelector(${JSON.stringify(row("messages"))})?.dataset.state === "off"`, "the messages row to be off", 10000);
  ok(/\bOff\b/.test(await b.text(row("messages"))) && !/quick chats/.test(await b.text(row("messages"))), `${at}: with messages off in Settings the row says Off`, await b.text(row("messages")));
  await b.click(`${row("search")} [data-setting="web.search"]`);
  await b.until(there.replace(JSON.stringify(setting("messages.reach")), JSON.stringify(setting("web.search"))), "the search setting in view", 10000);
  ok(true, `${at}: and the search row to where searches go, in another section`);
  await b.click("#settings-close");
  await post("/api/settings", { key: "messages.reach", unset: true });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });

  // A tool of one's own, by a person who knows its name and its address and nothing more.
  await w.open("tools");
  await b.click("#tool-add"); await b.wait("#tool-form");
  ok(/Where it runs/.test(await dialog()) && !/\bId\b|Arguments|Variables|stdio|MCP servers of/.test(await dialog()), `${at}: the form asks for a name, where it runs and who may use it; the rest is under More`, await dialog());
  await b.click("#tool-form-save");
  ok(/Give it a name first/.test(await dialog()) && /Give the service’s address/.test(await dialog()) && !(await get("/api/mcp")).tools.length, `${at}: with nothing filled in it says what is missing, and adds nothing`, await dialog());
  await b.type("#tool-form input[name=name]", "Company documents");
  await b.type("#tool-form input[name=url]", "https://mcp.example.com/mcp");
  ok(/Nobody may use it until you pick/.test(await dialog()), `${at}: it says that nobody may use the tool yet`, await dialog());
  await b.settle();
  ok(!(await b.evaluate("!!document.querySelector('#tool-form [aria-invalid=true]')")), `${at}: a field filled in is no longer marked`);
  ok(await fits(), `${at}: the form does not run off the side`);
  await w.shot(`tools-add-${width}.png`);
  await b.click("#tool-form-save");
  await b.until("/asks you again/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the note that Before you start asks again");
  await press("Later"); await noDialog();
  await b.wait(DOCS, 10000);
  let t = await tool("company-documents");
  ok(t?.name === "Company documents" && t.url === "https://mcp.example.com/mcp" && !t.every && !t.agents.length, `${at}: the tool has its name, an id made from it, and nobody who may use it`, JSON.stringify(t));
  ok(/Company documents/.test(await b.text(DOCS)) && /No agent may use it yet/.test(await b.text(DOCS)) && /Not in use/.test(await b.text(DOCS)), `${at}: its row says so`, await b.text(DOCS));
  ok(await fits(), `${at}: nothing runs off the side with a tool added`);
  await accept();

  // Given to one agent, from the row.
  await b.click(`${DOCS} [data-choose]`); await b.wait("#tool-who-form");
  await b.click(`#tool-who-form li[data-agent="default/ada"] [role=switch]`);
  await w.shot(`tools-who-${width}.png`);
  await b.click("#tool-who-form-save");
  await b.until("/asks you again/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the note after giving it");
  await press("Later"); await noDialog();
  await b.until(`/For Ada/.test(document.querySelector(${JSON.stringify(DOCS)})?.innerText ?? '')`, "the row to name Ada", 10000);
  t = await tool("company-documents");
  ok(t.agents.length === 1 && t.agents[0].id === "ada" && (await get("/api/orgs/default/agents")).agents.find((a) => a.id === "ada").tools.includes("company-documents"),
    `${at}: given to Ada, it stands in Ada's own file and in the row`, JSON.stringify(t));
  await accept();

  // To every agent, from its menu; the agent's own page then shows it on, and says where it is changed.
  const menu = async (action) => {
    await b.evaluate(`document.querySelector(${JSON.stringify(DOCS)}).scrollIntoView({ block: 'center' })`); await b.settle();
    await b.tap(`${DOCS} button[aria-label^='More for']`);
    await b.click(`#tool-${action}-company-documents`);
  };
  await menu("who"); await b.wait("#tool-who-form");
  await b.click("#tool-who-form [data-value=every]");
  await b.until("/every quick chat/.test(document.querySelector('#tool-who-form')?.innerText ?? '')", "what every agent means");
  await b.click("#tool-who-form-save");
  await b.until("/asks you again/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the note after giving it to all");
  await press("Later"); await noDialog();
  await b.until(`/For every agent/.test(document.querySelector(${JSON.stringify(DOCS)})?.innerText ?? '')`, "the row to say every agent", 10000);
  await b.click(`${DOCS} button[aria-expanded]`);
  await b.until(`document.querySelector(${JSON.stringify(DOCS)}).innerText.includes("mcp.example.com")`, "the row's address");
  ok((await tool("company-documents")).every && /Ready/.test(await b.text(DOCS)), `${at}: given to every agent, the row says so`, await b.text(DOCS));
  ok(await fits(), `${at}: nor does an open tool run off the side`);
  await w.shot(`tools-added-${width}.png`);
  await accept();
  await w.open("agents");
  await b.evaluate("location.hash = '#agents/default/bo'");
  const onBo = "#ag-uses li[data-tool=company-documents]";
  await b.wait(onBo, 10000);
  ok(/Company documents/.test(await b.text(onBo)) && /For every agent/.test(await b.text(onBo))
    && (await b.evaluate("(() => { const s = document.querySelector('#ag-uses li[data-tool=company-documents] [role=switch]'); return s.getAttribute('aria-checked') === 'true' && (s.disabled || s.getAttribute('aria-disabled') === 'true' || s.hasAttribute('data-disabled')); })()")),
    `${at}: another agent's page shows it on, for every agent, and leads to Tools to change it`, await b.text(onBo));

  // Taken back from all but Ada, it is Ada's alone again; one still given is not removed, and says what to do.
  await w.open("tools"); await b.wait(DOCS, 10000);
  await menu("who"); await b.wait("#tool-who-form");
  await b.click("#tool-who-form [data-value=picked]");
  await b.wait("#tool-who-form li[data-agent]");
  ok((await b.evaluate(`document.querySelector('#tool-who-form li[data-agent="default/ada"] [role=switch]').getAttribute("aria-checked")`)) === "true", `${at}: the agents picked before are still picked`);
  await b.click("#tool-who-form-save"); await noDialog();
  t = await tool("company-documents");
  ok(!t.every && t.agents.length === 1 && (await get("/api/consent")).accepted, `${at}: taking it back asks nothing again`, JSON.stringify(t));
  await menu("remove"); await b.wait("[data-slot=alert-dialog-content]");
  ok(/Ada still has it/.test(await b.text("[data-slot=alert-dialog-content]")), `${at}: removing it says first that Ada still has it`, await b.text("[data-slot=alert-dialog-content]"));
  await answer("Cancel");
  await menu("who"); await b.wait("#tool-who-form");
  await b.click(`#tool-who-form li[data-agent="default/ada"] [role=switch]`);
  await b.click("#tool-who-form-save"); await noDialog();
  await menu("remove"); await b.wait("[data-slot=alert-dialog-content]");
  await answer("Remove tool");
  await b.wait("#tools-none", 10000);
  ok(/Pick a service from the list below/.test(await b.text("#tools-none")), `${at}: with none added, it points to the list below`);
  ok(!(await get("/api/mcp")).tools.length, `${at}: and removed, it is gone`);
  await accept();
}

// The form is longer than the window: its two buttons are in view all the same, whatever it is scrolled to, and a list of
// agents that goes on looks like one.
async function longForm(width, height, at) {
  await b.viewport(width, height);
  await w.open("tools");
  await b.click("#tool-add"); await b.wait("#tool-form li[data-agent]");
  await b.settle();
  // Both buttons, each whole, inside the window and the dialog, with nothing lying over it.
  const buttons = () => b.evaluate(`(() => {
    const box = document.querySelector("[data-slot=dialog-content]").getBoundingClientRect();
    return [...document.querySelectorAll("#tool-form [data-slot=dialog-footer] button")].map((x) => {
      const r = x.getBoundingClientRect(), on = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2);
      return x.innerText + (r.top >= Math.max(0, box.top) && r.bottom <= Math.min(innerHeight, box.bottom) && x.contains(on) ? " seen" : " hidden");
    }).join(", ");
  })()`);
  const scroll = (to) => b.evaluate(`(() => { const d = document.querySelector("[data-slot=dialog-content]"); d.scrollTop = ${to}; return d.scrollHeight - d.clientHeight; })()`);
  const over = await scroll(0);
  ok(over > 40 && (await buttons()) === "Cancel seen, Add tool seen", `${at}: a form longer than the window opens with Cancel and Add tool in view`, `${over}px more; ${await buttons()}`);
  await w.shot(`tools-add-long-${width}.png`);
  const words = await dialog();
  ok(/lets agents use something outside Workroom/.test(words) && words.indexOf("lets agents use") < words.indexOf("sign in on its own page instead"), `${at}: it says what a tool is before it says what to do for one with a sign-in`, words);
  const list = await b.evaluate(`(() => {
    const ul = document.querySelector("#tool-form li[data-agent]").parentElement, end = ul.getBoundingClientRect().bottom;
    const cut = [...ul.children].some((li) => { const r = li.getBoundingClientRect(); return r.top < end - 8 && r.bottom > end + 8; });
    return { more: ul.scrollHeight > ul.clientHeight, cut };
  })()`);
  ok(list.more && list.cut && /15 agents\. Scroll the list/.test(words), `${at}: a list of 15 agents ends in the middle of a row, and says how many there are`, JSON.stringify(list));
  await scroll(99999);
  ok((await buttons()) === "Cancel seen, Add tool seen", `${at}: scrolled to its end they are there too`, await buttons());
  await b.click("#tool-form-save");
  const seen = (css) => `(() => { const x = document.querySelector("#tool-form ${css}"), foot = document.querySelector("#tool-form [data-slot=dialog-footer]"); if (!x) return false; const r = x.getBoundingClientRect(); return r.top >= 0 && r.bottom <= foot.getBoundingClientRect().top; })()`;
  await b.until(`${seen("input[name=name]")} && document.activeElement?.name === "name"`, "the empty name in view, with the focus in it");
  ok(true, `${at}: pressed there with no name, it goes to the name that is missing`);
  await b.type("#tool-form input[name=name]", "Tracker");
  await b.type("#tool-form input[name=url]", "http://mcp.example.com/mcp");
  await scroll(0);
  await b.click("#tool-form-save");
  await b.until(seen("p[role=alert].rounded-lg"), "the refusal in view");
  ok(!(await get("/api/mcp")).tools.length, `${at}: and what the server refuses comes into view`);
  await press("Cancel"); await noDialog();
}

let error;
try {
  for (const name of ["Ada", "Bo"]) await post("/api/orgs/default/agents", { name, kind: "claude" });
  await walk(390, 844, "phone");
  await walk(1280, 900, "desktop");
  for (let n = 3; n <= 15; n++) await post("/api/orgs/default/agents", { name: `Agent ${n}`, kind: "claude" });
  await longForm(390, 844, "phone, long form");
  await longForm(1440, 900, "desktop, long form");
  // A window too low for both, as a phone on its side: the buttons give the room to the fields, and are at the form's end.
  await b.viewport(844, 390);
  await b.click("#tool-add"); await b.wait("#tool-form"); await b.settle();
  ok((await b.evaluate(`getComputedStyle(document.querySelector("#tool-form [data-slot=dialog-footer]")).position`)) === "static", "a low window: the buttons do not lie over the fields");
  await press("Cancel"); await noDialog();
} catch (e) { error = e; }
await w.done(error);
