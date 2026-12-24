// seconds: 12
// A tab left open while Workroom is updated: a restart that changed nothing on the page says nothing; once a program
// with another page is there, a line under the top bar says that this tab shows the version from before and offers the
// reload, which asks first when a box holds words not sent. The reload shows the new page, and the line is gone.
//   node pages-updated.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import path from "node:path";
import { startWorkroom, waitFor } from "./kitpage.mjs";

// The page the program holds, also where the quick check serves the others from a folder: this test changes that page.
const w = await startWorkroom("pages-updated", { env: { WORKROOM_TEST_WEB_DIR: undefined } });
const { b, ok, get, post, answer } = w;
const LINE = "#page-updated";
const there = () => b.evaluate(`!!document.querySelector('${LINE}')`);
const mark = () => b.evaluate("window.__same === 1");
const build = () => b.evaluate("document.querySelector('meta[name=page-build]').content");
// The page asked for the state once more, so what it says of the update is what it knows now.
const readAgain = () => b.until("window.__states > 0", "the page to read the state again", 40000);
const counting = () => b.evaluate(`(() => { window.__same = 1; window.__states = 0; if (!window.__fetch) { window.__fetch = window.fetch; window.fetch = async (...a) => { const r = await window.__fetch(...a); if (String(a[0]).split("?")[0] === "/api/state") r.clone().text().then(() => setTimeout(() => window.__states++, 50)); return r; }; } })()`);

// The program as an update puts it there: the same one, with another title in the page it holds.
function updated() {
  const dir = path.join(w.base, "updated"); fs.mkdirSync(dir);
  const from = path.dirname(path.resolve(w.bin));
  for (const f of ["workroom", "workroom-fence"]) fs.copyFileSync(path.join(from, f), path.join(dir, f));
  const bin = path.join(dir, "workroom");
  const held = fs.readFileSync(bin), was = Buffer.from("<title>Workroom</title>"), now = Buffer.from("<title>Workr00m</title>");
  let n = 0;
  for (let at = held.indexOf(was); at >= 0; at = held.indexOf(was, at + 1)) { now.copy(held, at); n++; }
  if (!n) throw new Error("the program holds no page title to change");
  fs.writeFileSync(bin, held); fs.chmodSync(bin, 0o755);
  return bin;
}

try {
  const t = (await post("/api/tasks", { project_id: w.project.id, title: "Letters", prompt: "say Ready." })).id;
  await post(`/api/tasks/${t}/start`);
  await waitFor(async () => (await get(`/api/tasks/${t}`)).task.state === "idle", "the first turn");
  await b.goto(`${w.url}#task-${t}`);
  await b.wait("#stream", 20000); await b.settle();
  ok(!(await there()), "a page just loaded says nothing of an update");

  const before = await build();

  await counting();
  await w.restart();
  await readAgain();
  ok(!(await there()), "nor does a restart of the same Workroom");

  await counting();
  await w.restart(undefined, updated());
  await b.wait(LINE, 40000);
  ok(/Workroom was updated\. This tab still shows the version from before/.test(await b.text(LINE)) && await mark(),
    "after an update the open tab says that it shows the version from before, and has not reloaded by itself", await b.text(LINE));
  for (const [width, height] of [[1280, 800], [950, 865], [390, 844]]) {
    await b.viewport(width, height, width < 641); await b.settle();
    ok(await w.fits() && await b.evaluate(`(() => { const r = document.querySelector('${LINE}-reload').getBoundingClientRect(); return r.width > 40 && r.right <= innerWidth && r.top >= 0 && r.bottom <= innerHeight; })()`),
      `the line and its button fit at ${width} px`);
    await w.shot(`updated-${width}.png`);
  }
  await b.viewport(1280, 800, false); await b.settle();

  // ------------------------------------------------------------------------------------- words not sent yet
  const box = "#followup [contenteditable=true]";
  await b.evaluate(`document.querySelector('${box}').focus()`); await b.send("Input.insertText", { text: "Not sent yet" });
  await b.click(`${LINE}-reload`);
  await b.wait("[data-slot=alert-dialog-content]", 5000);
  ok(/What you typed here and have not sent will be lost/.test(await b.text("[data-slot=alert-dialog-content]")), "with words not sent, Reload asks first");
  await answer("Not yet");
  ok(await mark() && /Not sent yet/.test(await b.text(box)) && await there(), "Not yet keeps the tab and the words");
  await b.click(`${LINE}-reload`); await answer("Reload");
  await b.until("window.__same === undefined && document.readyState === 'complete'", "the page to load again", 20000);
  await b.wait("#stream", 20000); await b.settle();
  const now = (await get("/api/state")).page_build;
  ok(now !== before && (await build()) === now && !(await there()) && (await b.evaluate("location.hash")) === `#task-${t}`,
    "Reload shows the new page at the same place, and the line is gone", `${before} ${now} ${await build()}`);
} catch (e) { await w.done(e); }
await w.done();
