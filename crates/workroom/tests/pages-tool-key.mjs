// seconds: 30
// fits: crates/workroom/web-app/src/pages/tool-key.tsx crates/workroom/web-app/src/pages/added-tools.tsx crates/workroom/src/engine/services/key.rs crates/workroom/tests/servicelib.py crates/workroom/tests/services.mjs
// The key of a service on the Tools page, on a phone and at a desktop's width, with two organizations: a tool is added
// with its key for the open one, the key moves to both, is replaced, is refused by the service, and is taken away. The key
// is in no answer the page gets.
//   node pages-tool-key.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom } from "./kitpage.mjs";
import { startServices } from "./services.mjs";

// Made up for this test.
const HOST = "notes.example", KEY = "made-up-key-of-the-notes-Wx9z", SECOND = "another-made-up-key-of-them-Qr7s";
const away = await startServices(HOST);
const w = await startWorkroom("pages-tool-key", { env: { ...away.env, WORKROOM_TEST_FRESH_MS: "0" } });
const { b, ok, get, post, fits, answer, press, noDialog } = w;
const ROW = "#tool-list li[data-tool=our-notes]", ADD = "#tool-form", FORM = "#tool-key-form";
const tool = async () => (await get("/api/mcp")).tools.find((t) => t.id === "our-notes");
const row = () => b.text(ROW);
const menu = async (what) => {
  await b.evaluate(`document.querySelector(${JSON.stringify(ROW)}).scrollIntoView({ block: "center" })`); await b.settle();
  await b.tap(`${ROW} button[aria-label^='More for']`);
  await b.click(`#${what}-our-notes`);
};
const readAgain = async () => {
  await b.until("/asks you again/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the note that says to read it again", 10000);
  await press("Later"); await noDialog();
};
const accept = async () => post("/api/consent", { hash: (await get("/api/consent")).hash });
await post("/api/orgs", { id: "press", name: "The press" });

async function walk(width, height, at) {
  await b.viewport(width, height);
  await away.set(HOST, { status: null, wants: ["x-api-key", KEY] });
  await accept();
  await w.open("tools"); await b.wait("#tools-none", 10000);

  // Added with its key: the form says for whom, and nothing of the key is asked while there is none.
  await b.click("#tool-add"); await b.wait(`${ADD} input[name=url]`);
  await b.type(`${ADD} input[name=name]`, "Our notes");
  await b.type(`${ADD} input[name=url]`, `https://${HOST}/mcp`);
  ok(!(await b.evaluate("!!document.querySelector('#tool-key-orgs')")), `${at}: with no key typed, nothing more is asked about one`);
  await b.type(`${ADD} input[name=tool-key]`, KEY);
  await b.wait("#tool-key-orgs [data-org=default]", 10000);
  let words = await b.text("#tool-key-orgs");
  ok(/Only the agents of the organization “Default”/.test(words) && /as done by you/.test(words), `${at}: the form says whose agents the key is for: the open organization's`, words);
  await b.click("#tool-key-more"); await b.wait(`${ADD} input[name=tool-key-header]`);
  await b.type(`${ADD} input[name=tool-key-header]`, "X-API-Key");
  await b.click(`${ADD} [data-value=every]`);
  ok(/Every task and quick chat of “Default” gets it/.test(await b.text("#tool-who")), `${at}: every agent then means every one of that organization`, await b.text("#tool-who"));
  ok(await fits(), `${at}: the form does not run off the side`);
  await w.shot(`tool-key-add-${width}.png`);
  await b.click(`${ADD} button[type=submit]`);
  await readAgain();
  let t = await tool();
  ok(t.key.set && t.key.usable && t.key_header === "x-api-key" && t.orgs.join() === "default" && t.every, `${at}: the tool is there with its key`, JSON.stringify(t));
  await accept();

  await w.open("tools"); await b.wait(ROW, 10000);
  await b.click(`${ROW} button[aria-expanded]`);
  await b.wait(`${ROW} [data-offered=find]`, 10000);
  words = await row();
  ok(/Ready/.test(words) && /It has a key ending in Wx9z, given /.test(words) && /for the agents of “Default”\./.test(words), `${at}: the row says that it has a key, and for whom`, words);
  ok(await fits(), `${at}: nor does the row`);
  await b.evaluate("document.querySelector('#tool-list').scrollIntoView({ block: 'start' })");
  await w.shot(`tool-key-row-${width}.png`);

  // For both organizations, without giving the key again; for none is refused in the form.
  await menu("tool-key"); await b.wait(`${FORM} [data-org=press]`, 10000);
  await b.click(`${FORM} [data-org=default]`); await b.click(`${FORM} button[type=submit]`);
  ok(/Choose one at least/.test(await b.text(FORM)), `${at}: a key for no organization is not sent`, await b.text(FORM));
  await b.click(`${FORM} [data-org=default]`); await b.click(`${FORM} [data-org=press]`);
  words = await b.text(FORM);
  ok(/Only the agents of the organizations “Default” and “The press”/.test(words) && /leave this empty to keep it/.test(words), `${at}: the form names both, and keeps the key`, words);
  await w.shot(`tool-key-orgs-${width}.png`);
  await b.click(`${FORM} button[type=submit]`);
  await readAgain();
  t = await tool();
  ok(t.orgs.join() === "default,press" && t.key.last4 === "Wx9z", `${at}: both organizations' agents may use it now, with the same key`, JSON.stringify(t));
  await accept();

  // The service wants another key: it says so in the row, and gets it, with nothing to read again.
  await away.set(HOST, { wants: ["x-api-key", SECOND] });
  await b.click("[data-look=our-notes]"); await b.wait("[data-look-problem]", 10000);
  words = await row();
  ok(/it did not take the key: replace it under Tools/.test(words) && /No answer/.test(words), `${at}: a key the service does not take is said to be`, words);
  await b.click("#tool-key-line-our-notes"); await b.wait(`${FORM} input[name=tool-key]`);
  await b.type(`${FORM} input[name=tool-key]`, SECOND);
  await b.click(`${FORM} button[type=submit]`);
  await b.until(`!document.querySelector('${FORM}') && !document.querySelector('[data-look-problem]')`, "the new key to be taken", 10000);
  ok(/ending in Qr7s/.test(await row()), `${at}: another key takes its place`, await row());

  // Taken away: said, and nothing is sent.
  await menu("tool-key-remove"); await b.wait("[data-slot=alert-dialog-content]");
  ok(/revoke it where it was made/.test(await b.text("[data-slot=alert-dialog-content]")), `${at}: removing the key says what that does not do`);
  await answer("Remove key");
  await b.wait(`${ROW} [data-key=missing]`, 10000);
  words = await row();
  ok(/Needs a key/.test(words) && /Nothing is sent to it until you give it one/.test(words) && !(await tool()).key.set, `${at}: a tool whose key was taken away says that it needs one`, words);
  await w.shot(`tool-key-missing-${width}.png`);
  const all = JSON.stringify([await get("/api/mcp"), await get("/api/record?limit=1000"), await get("/api/state")]) + await b.evaluate("document.documentElement.outerHTML");
  ok(![KEY, SECOND].some((k) => all.includes(k)), `${at}: the page is told of no key`);
  await w.open("overview");
  await post("/api/mcp/our-notes/remove");
}

let error;
try {
  await walk(390, 844, "phone");
  await walk(1280, 900, "desktop");
} catch (e) { error = e; }
await w.done(error);
