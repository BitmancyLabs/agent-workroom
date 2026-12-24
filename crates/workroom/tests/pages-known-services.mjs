// seconds: 20
// fits: crates/workroom/web-app/src/pages/known-services.tsx crates/workroom/web-app/src/pages/known-services.json crates/workroom/web-app/src/pages/added-tools.tsx
// The short list of services on the Tools page, on a phone and at a desktop's width: it says what agents can do with each
// and what it needs, asks no service by itself, and a pressed one opens the form filled in: one that needs nothing, one
// with a key, and one the person signs in to, which comes next. All are stand-ins on this computer under the services' names.
//   node pages-known-services.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import path from "node:path";
import { startWorkroom } from "./kitpage.mjs";
import { startServices } from "./services.mjs";

const LIST = JSON.parse(fs.readFileSync(path.join(import.meta.dirname, "../web-app/src/pages/known-services.json"), "utf8"));
const free = LIST.find((s) => s.id === "kiwi"), keyed = LIST.find((s) => s.id === "airtable"), door = LIST.find((s) => s.id === "todoist");
const host = (s) => new URL(s.url).host;
// Made up for this test.
const KEY = "made-up-key-of-the-tables-Wx9z";
const away = await startServices(host(free), host(keyed), `${host(door)}@door.example`);
await away.set(host(keyed), { wants: ["authorization", `Bearer ${KEY}`] });
const w = await startWorkroom("pages-known-services", { env: { ...away.env, WORKROOM_TEST_FRESH_MS: "0" } });
const { b, ok, get, post, fits, press, noDialog } = w;
const FORM = "#tool-form", row = (s) => `#known-services li[data-known="${s.id}"]`;
const accept = async () => post("/api/consent", { hash: (await get("/api/consent")).hash });
const readAgain = async () => {
  await b.until("/asks you again/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the note that says to read it again", 10000);
  await press("Later"); await noDialog();
};
const value = (name) => b.evaluate(`document.querySelector('${FORM} input[name=${name}]')?.value ?? null`);

async function walk(width, height, at) {
  await b.viewport(width, height, width < 641);
  await accept();
  await w.open("tools"); await b.reload(); await b.wait("#known-services li", 10000);
  const words = await b.text("#known-services");
  ok(LIST.every((s) => words.includes(s.name) && words.includes(s.can)), `${at}: each service has its name and what agents can do there`, words);
  ok((words.match(/Needs a key/g) ?? []).length === LIST.filter((s) => s.needs === "key").length && !words.includes("Added"), `${at}: and what it needs; none is added by itself`, words);
  ok((await get("/api/mcp")).tools.length === 0, `${at}: nothing is in the settings for it`);
  ok(await fits(), `${at}: the list does not run off the side`);
  await b.evaluate("document.querySelector('#known-services').scrollIntoView({ block: 'start' })"); await b.settle();
  await w.shot(`known-services-${width}.png`);

  // One that needs nothing: named and addressed already, and no key is asked for.
  await b.click(`${row(free)} button`); await b.wait(`${FORM} input[name=url]`);
  let form = await b.text("[data-slot=dialog-content]");
  ok((await value("name")) === free.name && (await value("url")) === free.url, `${at}: a pressed one opens the form with its name and address`, `${await value("name")} ${await value("url")}`);
  ok(form.includes(`Add ${free.name}`) && /With it, your agents can search for flights/.test(form) && !/Where it runs/.test(form) && (await value("tool-key")) === null, `${at}: which says what it is for, and asks for no key it does not need`, form);
  ok((await b.evaluate(`document.querySelector('[data-slot=dialog-content] a[target=_blank]')?.href`)) === free.page, `${at}: and leads to the service's own help page`);
  await b.type(`${FORM} input[name=url]`, `${free.url}/other`);
  await b.wait(`${FORM} input[name=tool-key]`);
  await b.type(`${FORM} input[name=url]`, free.url);
  ok((await value("url")) === free.url && (await value("tool-key")) === null, `${at}: at another address it can be given a key, since that is another service`);
  await b.click(`${FORM} [data-value=every]`);
  await b.click(`${FORM} button[type=submit]`); await readAgain(); await accept();
  await b.until(`document.querySelector(${JSON.stringify(row(free))}).innerText.includes("Added")`, "the list to say that it is added", 10000);
  ok(true, `${at}: once added, the list says so`);
  await b.click(`${row(free)} button`);
  await b.until(`document.querySelector("#tool-list [data-tool] button")?.getAttribute("aria-expanded") === "true"`, "the row of the added tool to open", 5000);
  await b.click(`${row(free)} button`); await b.settle();
  const there = await b.evaluate(`(() => { const r = document.querySelector("#tool-list [data-tool]"), at = r.getBoundingClientRect(); return { open: r.innerText, form: !!document.querySelector("#tool-form"), seen: at.top >= 0 && at.top < innerHeight }; })()`);
  ok(there.open.includes(free.url) && !there.form && there.seen, `${at}: pressed again it shows the tool that is there, and adds no second one`, JSON.stringify(there));

  // One that needs a key: where to get it stands beside the box.
  await b.click(`${row(keyed)} button`); await b.wait(`${FORM} input[name=tool-key]`);
  form = await b.text("[data-slot=dialog-content]");
  ok(form.includes(keyed.how) && /Paste it here, or give it later/.test(form) && !/Key\s*\(optional\)/.test(form), `${at}: one that needs a key says where to get it, that it goes in here, and does not call it optional`, form);
  await b.type(`${FORM} input[name=tool-key]`, KEY);
  await b.wait("#tool-key-orgs", 10000);
  await b.click(`${FORM} [data-value=every]`);
  ok(await fits(), `${at}: the form does not run off the side`);
  await w.shot(`known-services-form-${width}.png`);
  await b.click(`${FORM} button[type=submit]`); await readAgain(); await accept();
  const t = (await get("/api/mcp")).tools.find((x) => x.url === keyed.url);
  ok(t?.key?.usable && t.every && t.name === keyed.name, `${at}: it is added with its key`, JSON.stringify(t));
  await b.until(`document.querySelectorAll('#known-services li').length === ${LIST.length} && document.querySelector(${JSON.stringify(row(keyed))}).innerText.includes("Added")`, "the list to say that it is added too", 10000);
  // One the person signs in to: no key is asked for, and once it is added the sign-in opens.
  await b.click(`${row(door)} button`); await b.wait("#tool-sign-in-next");
  form = await b.text("[data-slot=dialog-content]");
  ok(form.includes(door.how) && /you sign in on the service’s own page/.test(form) && (await value("tool-key")) === null, `${at}: one that wants a sign-in says so, and asks for no key`, form);
  await b.click(`${FORM} [data-value=every]`);
  await b.click(`${FORM} button[type=submit]`);
  await b.wait("#tool-sign-in-form", 10000);
  ok((await b.text("#tool-sign-in-form")).includes(`Sign in to ${door.name}`) && (await get("/api/mcp")).tools.some((x) => x.url === door.url && !x.sign_in), `${at}: it is added, and the sign-in comes next`);
  await press("Cancel"); await noDialog(); await accept();
  const added = (await get("/api/mcp")).tools.find((x) => x.url === door.url).id;
  await b.until(`/Wants a sign-in/.test(document.querySelector('#tool-list [data-tool="${added}"]').innerText)`, "the row to say that it wants a sign-in", 10000);
  ok(true, `${at}: given up, its row says that it wants one`);
  for (const x of (await get("/api/mcp")).tools) await post(`/api/mcp/${x.id}/remove`, {});
}

let error;
try {
  await walk(390, 844, "phone");
  await walk(1280, 900, "desktop");
} catch (e) { error = e; }
await w.done(error);
