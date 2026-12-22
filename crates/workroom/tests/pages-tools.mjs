// seconds: 15
// The Tools page as a person goes through it, on a phone and at a desktop's width: a new install shows what every agent
// can already do; a row opens to its calls and leads to the setting that decides it; that setting changed there changes
// the row; and a tool of one's own is added and removed below.
//   node pages-tools.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-tools");
const { b, ok, get, post, pick, press, answer, noDialog, fits } = w;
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
  ok(/Claude Code with an Anthropic account uses its own search/.test(await b.text(row("search"))) && /Asks you first/.test(await b.text(row("search")))
    && /its own question tool/.test(await b.text(row("question"))) && /in projects with a check/.test(await b.text(row("check"))),
    `${at}: a row says how it stands, and where agents differ`, page);
  ok(!(await b.evaluate(`!!document.querySelector(${JSON.stringify(`${row("notes")} [data-setting]`)})`)) && !/setting/i.test(await b.text(row("notes"))),
    `${at}: a row nothing decides says nothing of settings`, await b.text(row("notes")));
  ok(/You have added none/.test(await b.text("#tool-list")) && (await b.evaluate("document.querySelectorAll('#view-tools #tool-add').length")) === 1 && !/file lists|tools: \[/.test(page),
    `${at}: with no tool added there is one short line and one Add button, and nothing about editing a file`, await b.text("#tool-list"));
  ok(await fits(), `${at}: nothing runs off the side`);
  await w.shot(`tools-${width}.png`);

  await b.click(`${row("search")} button[aria-expanded]`);
  await says("search", "web_search");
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

  // A tool of one's own.
  await w.open("tools");
  await b.click("#tool-add"); await b.wait("#tool-form");
  await b.type("#tool-form input[name=id]", "docs");
  await b.type("#tool-form input[name=command]", "/bin/cat");
  await b.click("#tool-form-save");
  await press("Later"); await noDialog();
  await b.wait("#tool-list li[data-tool=docs]", 10000);
  ok(!(await b.evaluate("!!document.querySelector('#tools-none')")) && /Choose agents/.test(await b.text("#tool-list")), `${at}: a tool added is in the list, which leads to the agents that may use it`, await b.text("#tool-list"));
  ok(await fits(), `${at}: nothing runs off the side with a tool added`);
  await b.evaluate("document.querySelector('#tool-list li[data-tool=docs]').scrollIntoView({ block: 'center' })"); await b.settle();
  await b.tap("#tool-list li[data-tool=docs] button[aria-label^='More for']");
  await b.click("#tool-remove-docs");
  await b.wait("[data-slot=alert-dialog-content]");
  await answer("Remove tool");
  await b.wait("#tools-none", 10000);
  ok(!(await get("/api/mcp")).tools.length, `${at}: and removed, it is gone`);
  await b.click("#tools-agents");
  await b.wait("#view-agents:not([hidden])", 10000);
  ok(true, `${at}: which agents may use a tool leads to the Agents page`);
}

let error;
try {
  await walk(390, 844, "phone");
  await walk(1280, 900, "desktop");
} catch (e) { error = e; }
await w.done(error);
