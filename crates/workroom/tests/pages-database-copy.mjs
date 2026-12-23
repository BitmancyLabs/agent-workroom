// seconds: 14
// fits: crates/workroom/src/api/starting.rs crates/workroom/src/database/* crates/workroom/web/starting.html crates/workroom/web/starting.js crates/workroom/web-app/src/views/settings/DatabaseCopies.tsx
// A new version that changes Workroom's data, as a person at the page sees it: what is said while the copy is made and
// when it cannot be made, that Workroom opens by itself after it at the address they were on, and where the copies are
// listed in Settings. The same at every window size.
//   node pages-database-copy.mjs WORKROOM [PICTURE-FOLDER]
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-database-copy", { env: (base) => ({ WORKROOM_TEST_FREE_BYTES_FILE: `${base}/free`, WORKROOM_TEST_COPY_WAITS_FILE: `${base}/waits`,
  WORKROOM_TEST_LOOK_AGAIN_MS: "300" }) });
const { b, ok, base } = w;
const room = (bytes) => fs.writeFileSync(`${base}/free`, String(bytes)), plenty = 2 ** 50;
const older = (home) => execFileSync("python3", ["-c", "import sqlite3,sys; c=sqlite3.connect(sys.argv[1]); c.executescript('DROP TABLE database_log; PRAGMA user_version = 0;')", `${home}/workroom.db`]);
const heading = () => b.evaluate("document.querySelector('main h1')?.textContent ?? ''");
// The page that was open has a heading too: only the page that comes after it counts.
const again = async () => {
  await b.evaluate("window.__before = true; location.reload()");
  await b.until("!window.__before && document.readyState === 'complete' && !!document.querySelector('main h1')", "the page after a reload", 10000);
};
const SIZES = [[1280, 900], [950, 865], [710, 860], [390, 844, true]];
const settings = async (phone) => {
  if (phone) { await b.click("#tab-more"); await b.wait("[data-slot=sidebar][data-mobile=true] #settings-open", 5000); }
  await b.click("#settings-open"); await b.wait("#settings:not([hidden]) .setting", 10000);
  await b.click("#settings-nav [data-section=advanced]"); await b.wait("#settings-copies", 5000); await b.settle();
};

try {
  room(plenty);
  await b.viewport(950, 865, false); await w.open("tasks"); await settings(false);
  ok(/None yet/.test(await b.text("#settings-copies")), "before any update, Settings says there is no copy yet");

  // An update with a full disk. The page that was open stays, and says that Workroom is out of reach, as in any restart.
  room(1000);
  const up = w.restart(older);
  await waitFor(async () => (await fetch(w.url).catch(() => null))?.status === 503, "the page that says why", 20000);
  ok(await b.evaluate("!!document.querySelector('#app')"), "a page that was open is not taken away");
  for (const [width, height, phone] of SIZES) {
    await b.viewport(width, height, !!phone); await again(); await b.settle();
    ok(await heading() === "Workroom cannot open its data yet" && /there is not room on the disk/.test(await b.text("main")) && await b.evaluate(FITS),
      `${width} wide: with no room for the copy the page says why, whole`, await b.text("main"));
    await w.shot(`copy-no-room-${width}.png`);
  }
  await b.evaluate("localStorage.setItem('workroom.theme', 'dark')"); await again();
  ok(await b.evaluate("document.documentElement.classList.contains('dark')"), "it is dark where the page is");
  await b.viewport(950, 865, false); await b.settle(); await w.shot("copy-no-room-dark.png");

  // Room again: the words change by themselves, and then Workroom opens where the person was.
  fs.writeFileSync(`${base}/waits`, ""); room(plenty);
  await waitFor(async () => (await heading()) === "Workroom is being brought up to date", "the words while the copy is made", 20000);
  ok(/^It keeps a copy of its data first/m.test(await b.text("main")), "while the copy is made it says so");
  await w.shot("copy-busy.png");
  fs.rmSync(`${base}/waits`); await up;
  await b.wait("#view-tasks:not([hidden])", 20000);
  ok(await b.evaluate("location.hash") === "#tasks", "then Workroom opens by itself, at the address the person was on");
  await b.evaluate("localStorage.removeItem('workroom.theme')");

  for (const [width, height, phone] of SIZES) {
    await b.viewport(width, height, !!phone); await w.open("tasks"); await settings(phone);
    const said = await b.text("#settings-copies");
    ok(await b.evaluate("document.querySelectorAll('#settings-copies [data-copy]').length") === 1 && /-v0\.db/.test(said) && /put-back NAME/.test(said)
      && await b.evaluate("(() => { const p = document.querySelector('#settings-body'); return p.scrollWidth <= p.clientWidth + 1; })()"),
      `${width} wide: Settings lists the copy, where it is and how to go back, whole`, said);
    await b.evaluate("document.querySelector('#settings-copies').scrollIntoView({ block: 'center' })"); await w.shot(`copy-settings-${width}.png`);
  }
  await w.done();
} catch (e) { await w.done(e); }
