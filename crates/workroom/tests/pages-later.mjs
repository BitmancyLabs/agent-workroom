// seconds: 20
// fits: crates/workroom/web-app/src/lib/later.ts crates/workroom/web-app/src/lib/pageSource.ts crates/workroom/web-app/src/lib/openSetup.ts crates/workroom/web-app/src/components/app/fetched.tsx crates/workroom/web-app/src/pages/registry.tsx
// The parts of the page that are a file of their own, ui-pages.js: the page shows without them and fetches them a moment
// later. While they are on their way a page of theirs waits; when they do not come, or belong to another Workroom than
// this tab, the page and the dialogs say so in plain words and offer the reload, on a phone and at a desktop's width.
//   node pages-later.mjs WORKROOM [PICTURE-FOLDER]
import { answerTo, startWorkroom } from "./kitpage.mjs";

const w = await startWorkroom("pages-later");
const { b, ok } = w;
const FILE = "/ui-pages.js", LOST = "[data-not-fetched]";
const go = async (view) => { await b.evaluate(`void (location.hash = "#${view}")`); await b.wait(`#view-${view}:not([hidden])`); await b.settle(); };
const asked = () => b.evaluate(`performance.getEntriesByType("resource").filter((r) => r.name.endsWith("${FILE}")).length`);
// What happens to the file when the page asks for it: it is held until `letGo`, or lost.
// `other`: it comes as another build has it.
let how = "come", held = [];
const other = async (requestId) => {
  const { text } = await answerTo(new URL(FILE, w.url)), theirs = text.replace(/(["'`])[0-9a-f]{16}\1/g, "$1of another build$1");
  ok(theirs !== text, "the file says what it was built from");
  await b.send("Fetch.fulfillRequest", { requestId, responseCode: 200, responseHeaders: [{ name: "Content-Type", value: "text/javascript" }], body: Buffer.from(theirs).toString("base64") });
};
b.listen((m) => {
  if (m.method !== "Fetch.requestPaused") return;
  const { requestId } = m.params;
  if (how === "hold") held.push(requestId);
  else if (how === "other") void other(requestId);
  else void b.send(...(how === "lose" ? ["Fetch.failRequest", { requestId, errorReason: "ConnectionReset" }] : ["Fetch.continueRequest", { requestId }]));
});
// Settings, from the side column, which a phone opens first.
const ask = async () => {
  if (await b.evaluate("innerWidth < 641")) await b.click("button[aria-label='Open the side column']");
  await b.click("#settings-open");
};
const letGo = async () => { how = "come"; for (const requestId of held.splice(0)) await b.send("Fetch.continueRequest", { requestId }); };

async function walk(width, height, at) {
  await b.viewport(width, height, width < 641);
  how = "hold";
  await b.goto(`${w.url}#overview`); await b.reload();
  await b.wait("#view-overview:not([hidden])");
  await go("accounts");
  ok(await b.evaluate("!!document.querySelector('#view-accounts [aria-busy=true]') && !document.querySelector('#account-add')"), `${at}: a page whose file is on its way says that it waits`);
  await letGo();
  await b.wait("#account-add", 10000);
  ok(!(await b.evaluate(`!!document.querySelector('${LOST}')`)), `${at}: and shows as soon as it is here`);

  // Settings asked for while the file is on its way: at once a dialog that waits, then the settings. Closed meanwhile,
  // they do not open by themselves.
  how = "hold";
  await go("overview"); await b.reload(); await b.wait("#view-overview:not([hidden])");
  await ask(); await b.wait("#settings:not([hidden]) [aria-busy=true]", 10000);
  await b.until("document.activeElement?.matches('#settings [data-close]')", "the focus in the dialog that waits", 5000);
  ok(await w.fits(), `${at}: settings asked for before their file is here show a dialog that waits, at once`);
  await w.shot(`later-waits-${width}.png`);
  await b.click("#settings [data-close]");
  await letGo(); await b.until("!!document.querySelector('#settings #settings-close')", "the settings to be here", 10000); await b.settle();
  ok(await b.evaluate("document.querySelector('#settings').hidden"), `${at}: closed meanwhile, they do not open by themselves`);
  how = "hold";
  await b.reload(); await b.wait("#view-overview:not([hidden])");
  await ask(); await b.wait("#settings:not([hidden]) [aria-busy=true]", 10000);
  await letGo();
  await b.until("document.activeElement?.id === 'settings-close'", "the settings, with the focus in them", 10000);
  ok(/Settings/.test(await b.text("#settings")), `${at}: left open, they show as soon as they are here`);
  await b.click("#settings-close");

  // Held for longer than a person waits (shortened here), it counts as not come. It is still taken when it does.
  const quick = await b.onLoad("{ const set = window.setTimeout; window.setTimeout = (fn, ms, ...more) => set(fn, ms === 15000 ? 1500 : ms, ...more); }");
  how = "hold";
  await b.reload(); await b.wait("#view-overview:not([hidden])");
  await go("accounts"); await b.wait(`#view-accounts ${LOST}`, 10000);
  ok(true, `${at}: a file that takes too long is said to have not loaded`);
  await letGo(); await b.wait("#account-add", 10000);
  ok(!(await b.evaluate(`!!document.querySelector('${LOST}')`)), `${at}: and its page shows when it comes after all`);
  await quick();

  // The file does not come: said on the page and in the settings' place, and asked for again the next time.
  how = "lose";
  await go("overview"); await b.reload();
  await go("tools"); await b.wait(LOST, 10000);
  const words = await b.text("#view-tools");
  ok(/did not load/.test(words) && /updated since you opened this page, or the connection dropped/.test(words) && /Reload the page/.test(words), `${at}: a page that did not come says so, and how to go on`, words);
  ok(await w.fits(), `${at}: nor does that run off the side`);
  await w.shot(`later-page-${width}.png`);
  await b.evaluate("document.querySelector('#settings').hidden = false");
  await b.wait(`#settings ${LOST}`, 10000);
  ok(/did not load/.test(await b.text("#settings")) && /Close/.test(await b.text("#settings")), `${at}: so does a dialog, which can be closed`, await b.text("#settings"));
  await w.shot(`later-dialog-${width}.png`);
  await b.click("#settings [data-close]");
  ok(await b.evaluate("document.querySelector('#settings').hidden"), `${at}: closed, it is gone`);
  how = "come";
  await go("overview"); await go("accounts"); await b.wait("#account-add", 10000);
  ok(true, `${at}: with the connection back, the next page opens without a reload`);

  // Workroom was updated since: this tab's file would not fit, and is not even asked for. The reload brings the new one.
  const off = await b.onLoad("document.addEventListener('DOMContentLoaded', () => { document.querySelector('meta[name=page-build]').content = 'the one before'; })");
  await go("overview"); await b.reload(); await b.wait("#page-updated", 10000);
  await go("agents"); await b.wait(LOST, 10000);
  ok((await asked()) === 0, `${at}: a tab from before an update asks for no file of the new one`, String(await asked()));
  await off();
  // Updated a moment ago, before this tab was told: the file itself says that it is another build's.
  how = "other";
  await go("overview"); await b.reload();
  await go("agents"); await b.wait(LOST, 10000);
  ok((await asked()) > 0 && !(await b.evaluate("!!document.querySelector('#page-updated')")), `${at}: a file of another build is not used, also when this tab was not told of an update yet`);
  how = "come";
  await b.evaluate("window.__beforeReload = true");
  await b.click(`#view-agents #part-reload`);
  await b.until("!window.__beforeReload && !!document.querySelector('#view-agents:not([hidden]) h1')", "the page to load again at the same place", 20000);
  ok(!(await b.evaluate(`!!document.querySelector('${LOST}')`)), `${at}: the reload brings it, at the same place`);
}

let error;
try {
  await b.send("Fetch.enable", { patterns: [{ urlPattern: `*${FILE}` }] });
  await walk(390, 844, "phone");
  await walk(1280, 900, "desktop");
  // Left alone, the page fetches them by itself, so that they are there when Workroom is updated.
  await b.goto(`${w.url}#overview`); await b.reload();
  await b.until(`performance.getEntriesByType("resource").some((r) => r.name.endsWith("${FILE}"))`, "the page to fetch the file by itself", 10000);
  ok(true, "a page left at its first view fetches them a moment later");
} catch (e) { error = e; }
await w.done(error);
